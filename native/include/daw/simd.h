// Small vector kernels with a NEON path on Apple silicon (and any arm64) and a plain loop elsewhere. Each gives the
// same values as its plain loop, bit for bit: these are only min, max, multiply and add done four lanes at a time
// in the same order per lane, never a reordered float sum. The plain loops stay the reference (tests compare).
//
// Use these where the compiler leaves a loop scalar: running minima and maxima (it won't reorder them without
// -ffast-math), strided reads (interleaved stereo) and conversions with rounding.
#pragma once

#include <cstddef>
#include <cstdint>

#if defined(__ARM_NEON) || defined(__ARM_NEON__)
#include <arm_neon.h>
#define DAW_SIMD_NEON 1
#endif

namespace daw::simd {

namespace detail {
#if DAW_SIMD_NEON
// x < lo ? x : lo and hi < x ? x : hi per lane: vbsl on a compare, not vminq, which would make a NaN the result.
inline float32x4_t lessOf(float32x4_t x, float32x4_t lo) { return vbslq_f32(vcltq_f32(x, lo), x, lo); }
inline float32x4_t moreOf(float32x4_t x, float32x4_t hi) { return vbslq_f32(vcltq_f32(hi, x), x, hi); }
// Folds the lanes into lo and hi. No lane holds a NaN (each starts from lo or hi, which a NaN never replaces).
inline void fold(float32x4_t l, float32x4_t h, float& lo, float& hi) {
    float lv[4], hv[4];
    vst1q_f32(lv, l);
    vst1q_f32(hv, h);
    for (int j = 0; j < 4; ++j) {
        lo = lv[j] < lo ? lv[j] : lo;
        hi = hi < hv[j] ? hv[j] : hi;
    }
}
#endif
}  // namespace detail

// lo and hi folded with in[0..n), as `lo = x < lo ? x : lo` and `hi = hi < x ? x : hi` sample by sample
// (std::min / std::max): a NaN is passed over.
inline void minMax(const float* in, std::size_t n, float& lo, float& hi) {
    std::size_t i = 0;
#if DAW_SIMD_NEON
    if (n >= 8) {
        float32x4_t l0 = vdupq_n_f32(lo), l1 = l0, h0 = vdupq_n_f32(hi), h1 = h0;
        for (; i + 8 <= n; i += 8) {
            const float32x4_t a = vld1q_f32(in + i), b = vld1q_f32(in + i + 4);
            l0 = detail::lessOf(a, l0), l1 = detail::lessOf(b, l1);
            h0 = detail::moreOf(a, h0), h1 = detail::moreOf(b, h1);
        }
        detail::fold(l0, h0, lo, hi);
        detail::fold(l1, h1, lo, hi);
    }
#endif
    for (; i < n; ++i) {
        lo = in[i] < lo ? in[i] : lo;
        hi = hi < in[i] ? in[i] : hi;
    }
}

// The same for each side of interleaved stereo in[0..2n): lo[0], hi[0] the left, lo[1], hi[1] the right.
inline void minMaxStereo(const float* in, std::size_t n, float* lo, float* hi) {
    std::size_t i = 0;
#if DAW_SIMD_NEON
    if (n >= 4) {
        float32x4_t ll = vdupq_n_f32(lo[0]), lr = vdupq_n_f32(lo[1]), hl = vdupq_n_f32(hi[0]), hr = vdupq_n_f32(hi[1]);
        for (; i + 4 <= n; i += 4) {
            const float32x4x2_t x = vld2q_f32(in + 2 * i);  // 4 frames: left lanes, right lanes
            ll = detail::lessOf(x.val[0], ll), lr = detail::lessOf(x.val[1], lr);
            hl = detail::moreOf(x.val[0], hl), hr = detail::moreOf(x.val[1], hr);
        }
        detail::fold(ll, hl, lo[0], hi[0]);
        detail::fold(lr, hr, lo[1], hi[1]);
    }
#endif
    for (; i < n; ++i)
        for (int c = 0; c < 2; ++c) {
            const float x = in[2 * i + c];
            lo[c] = x < lo[c] ? x : lo[c];
            hi[c] = hi[c] < x ? x : hi[c];
        }
}

// The meters' peak: the largest of `peak` and max(|l[i]|, |r[i]|), i < n, as `x = a < b ? b : a` (a = |l[i]|,
// b = |r[i]|) and `peak = peak < x ? x : peak` frame by frame give it: compares and selects only, so a NaN is passed
// over exactly as there (a NaN |l| drops that frame, a NaN |r| leaves |l|).
inline float peakStereo(float peak, const float* l, const float* r, std::size_t n) {
    std::size_t i = 0;
#if DAW_SIMD_NEON
    if (n >= 8) {
        float32x4_t m0 = vdupq_n_f32(peak), m1 = m0;
        for (; i + 8 <= n; i += 8) {
            const float32x4_t a0 = vabsq_f32(vld1q_f32(l + i)), b0 = vabsq_f32(vld1q_f32(r + i));
            const float32x4_t a1 = vabsq_f32(vld1q_f32(l + i + 4)), b1 = vabsq_f32(vld1q_f32(r + i + 4));
            m0 = detail::moreOf(vbslq_f32(vcltq_f32(a0, b0), b0, a0), m0);
            m1 = detail::moreOf(vbslq_f32(vcltq_f32(a1, b1), b1, a1), m1);
        }
        float lo = 0.0f;
        detail::fold(m0, m0, lo, peak);
        detail::fold(m1, m1, lo, peak);
    }
#endif
    for (; i < n; ++i) {
        const float a = __builtin_fabsf(l[i]), b = __builtin_fabsf(r[i]);
        const float x = a < b ? b : a;
        peak = peak < x ? x : peak;
    }
    return peak;
}

// The largest of `peak` and |a[i]|, i < n. No NaN in a (the caller made them 0): max doesn't depend on the order.
inline float maxAbs(float peak, const float* a, std::size_t n) {
    std::size_t i = 0;
#if DAW_SIMD_NEON
    if (n >= 8) {
        float32x4_t m0 = vdupq_n_f32(peak), m1 = m0;
        for (; i + 8 <= n; i += 8) {
            m0 = vmaxq_f32(m0, vabsq_f32(vld1q_f32(a + i)));
            m1 = vmaxq_f32(m1, vabsq_f32(vld1q_f32(a + i + 4)));
        }
        peak = vmaxvq_f32(vmaxq_f32(m0, m1));
    }
#endif
    for (; i < n; ++i) {
        const float x = __builtin_fabsf(a[i]);
        peak = peak < x ? x : peak;
    }
    return peak;
}

// 24-bit PCM of v[0..n) (no NaN): round(v * 2^23) to nearest, ties to even, clamped to the 24-bit range. Returns how
// many were clamped. v * 2^23 is exact in float, so rounding it in float gives what rounding in double gave.
inline int64_t toInt24(const float* v, std::size_t n, int32_t* q) {
    int64_t overs = 0;
    std::size_t i = 0;
#if DAW_SIMD_NEON
    const float32x4_t scale = vdupq_n_f32(8388608.0f), hi = vdupq_n_f32(8388607.0f), lo = vdupq_n_f32(-8388608.0f);
    uint32x4_t count = vdupq_n_u32(0);
    for (; i + 4 <= n; i += 4) {
        const float32x4_t s = vrndnq_f32(vmulq_f32(vld1q_f32(v + i), scale));  // ties to even, as nearbyint
        const uint32x4_t over = vorrq_u32(vcgtq_f32(s, hi), vcltq_f32(s, lo));
        count = vsubq_u32(count, over);  // a lane over is all ones: -1
        vst1q_s32(q + i, vcvtq_s32_f32(vminq_f32(vmaxq_f32(s, lo), hi)));
    }
    overs += vaddvq_u32(count);
#endif
    for (; i < n; ++i) {
        double s = __builtin_nearbyint(double(v[i]) * 8388608.0);
        if (s > 8388607.0) s = 8388607.0, ++overs;
        if (s < -8388608.0) s = -8388608.0, ++overs;
        q[i] = int32_t(s);
    }
    return overs;
}

}  // namespace daw::simd
