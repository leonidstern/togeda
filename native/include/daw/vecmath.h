// Spectrum maths for analysis (beats, hits and tones, togeda-render's ear), on Accelerate and NEON on a Mac.
// Not for playback or export: these round differently from the plain loops (a few units in the last place, as the
// vDSP FFT in daw/fft.h already does), which analysis doesn't hear. Elsewhere they are the plain loops.
#pragma once

#include <cmath>
#include <complex>
#include <cstddef>

#if defined(__APPLE__)
#include <Accelerate/Accelerate.h>
#endif
#if defined(__ARM_NEON) || defined(__ARM_NEON__)
#include <arm_neon.h>
#endif

namespace daw::vec {

// out[k] = |in[k]|, as sqrt(re² + im²) (no hypot: spectra never come near overflow).
inline void magnitudes(const std::complex<float>* in, std::size_t n, float* out) {
    std::size_t k = 0;
#if defined(__ARM_NEON) || defined(__ARM_NEON__)
    const float* p = reinterpret_cast<const float*>(in);
    for (; k + 4 <= n; k += 4) {
        const float32x4x2_t z = vld2q_f32(p + 2 * k);  // 4 bins: re lanes, im lanes
        vst1q_f32(out + k, vsqrtq_f32(vfmaq_f32(vmulq_f32(z.val[0], z.val[0]), z.val[1], z.val[1])));
    }
#endif
    for (; k < n; ++k) out[k] = std::sqrt(in[k].real() * in[k].real() + in[k].imag() * in[k].imag());
}

// v[k] = log1p(scale * v[k]).
inline void log1pScaled(float* v, std::size_t n, float scale) {
#if defined(__APPLE__)
    vDSP_vsmul(v, 1, &scale, v, 1, vDSP_Length(n));
    const int len = int(n);
    vvlog1pf(v, v, &len);
#else
    for (std::size_t k = 0; k < n; ++k) v[k] = std::log1p(scale * v[k]);
#endif
}

// out[k] = log10(in[k]) (in place is fine).
inline void log10Of(const float* in, std::size_t n, float* out) {
#if defined(__APPLE__)
    const int len = int(n);
    vvlog10f(out, in, &len);
#else
    for (std::size_t k = 0; k < n; ++k) out[k] = std::log10(in[k]);
#endif
}

// a[k] = log10(a[k]) and b[k] = ln(b[k]), in doubles.
inline void logs(double* a, double* b, std::size_t n) {
#if defined(__APPLE__)
    const int len = int(n);
    vvlog10(a, a, &len);
    vvlog(b, b, &len);
#else
    for (std::size_t k = 0; k < n; ++k) a[k] = std::log10(a[k]), b[k] = std::log(b[k]);
#endif
}

// v[k] = log10(v[k]) and ln(v[k]), in place, in doubles.
inline void log10d(double* v, std::size_t n) {
#if defined(__APPLE__)
    const int len = int(n);
    vvlog10(v, v, &len);
#else
    for (std::size_t k = 0; k < n; ++k) v[k] = std::log10(v[k]);
#endif
}
inline void lnd(double* v, std::size_t n) {
#if defined(__APPLE__)
    const int len = int(n);
    vvlog(v, v, &len);
#else
    for (std::size_t k = 0; k < n; ++k) v[k] = std::log(v[k]);
#endif
}

}  // namespace daw::vec
