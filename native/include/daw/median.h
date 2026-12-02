// The median of 17 values, many at once: out[i] = the middle (9th smallest) of rows[0][i] .. rows[16][i], i < n.
// For the medians of hits-and-tones splitting (media/hpss.cpp, togeda-render's groove): the same value as sorting
// each window, from a fixed min/max network (Batcher's odd-even merge sort of 32 with 15 +inf, pruned to the middle
// output: 70 compares) run 4 bins a step (NEON on a Mac, SSE2 on x64, a plain loop elsewhere). A sorted window kept by insertion spent most of `onsets`
// in its branches. NaN: not ordered (no NaN reaches these, magnitudes of finite audio).
#pragma once

#include <algorithm>
#include <cstddef>

#if defined(__ARM_NEON) || defined(__ARM_NEON__)
#include <arm_neon.h>
#elif defined(__SSE2__) || defined(_M_X64)
#include <emmintrin.h>
#endif

namespace daw::vec {

// S(a, b, keep min in a, keep max in b), in order. Wires 0-16 are the rows; the median ends in wire 8.
#define DAW_MEDIAN17_NET \
    S(0,1,1,1) S(2,3,1,1) S(4,5,1,1) S(6,7,1,1) S(8,9,1,1) S(10,11,1,1) S(12,13,1,1) S(14,15,1,1) S(0,2,1,1) \
    S(1,3,1,1) S(4,6,1,1) S(5,7,1,1) S(8,10,1,1) S(9,11,1,1) S(12,14,1,1) S(13,15,1,1) S(1,2,1,1) S(5,6,1,1) \
    S(9,10,1,1) S(13,14,1,1) S(0,4,1,1) S(1,5,1,1) S(2,6,1,1) S(3,7,1,1) S(8,12,1,1) S(9,13,1,1) S(10,14,1,1) \
    S(11,15,1,1) S(2,4,1,1) S(3,5,1,1) S(10,12,1,1) S(11,13,1,1) S(1,2,1,1) S(3,4,1,1) S(5,6,1,1) S(9,10,1,1) \
    S(11,12,1,1) S(13,14,1,1) S(0,8,1,1) S(1,9,0,1) S(2,10,1,1) S(3,11,1,1) S(4,12,1,1) S(5,13,1,1) S(6,14,1,0) \
    S(7,15,1,0) S(4,8,1,1) S(5,9,1,1) S(6,10,1,1) S(7,11,1,1) S(2,4,0,1) S(3,5,1,1) S(6,8,1,1) S(7,9,1,1) \
    S(10,12,1,1) S(11,13,1,0) S(3,4,0,1) S(5,6,1,1) S(7,8,1,1) S(9,10,1,1) S(11,12,1,0) S(0,16,0,1) S(8,16,1,0) \
    S(4,8,0,1) S(5,9,0,1) S(6,10,1,0) S(7,11,1,0) S(6,8,0,1) S(7,9,1,0) S(7,8,0,1)

#if defined(__ARM_NEON) || defined(__ARM_NEON__)
inline void median17(const float* const* rows, std::size_t n, float* out) {
    std::size_t i = 0;
    for (; i + 4 <= n; i += 4) {
        float32x4_t v[17];
        for (int j = 0; j < 17; ++j) v[j] = vld1q_f32(rows[j] + i);
#define S(a, b, na, nb) { const float32x4_t lo = vminq_f32(v[a], v[b]), hi = vmaxq_f32(v[a], v[b]); if (na) v[a] = lo; if (nb) v[b] = hi; }
        DAW_MEDIAN17_NET
#undef S
        vst1q_f32(out + i, v[8]);
    }
    for (; i < n; ++i) {
        float v[17];
        for (int j = 0; j < 17; ++j) v[j] = rows[j][i];
        std::nth_element(v, v + 8, v + 17);
        out[i] = v[8];
    }
}
#elif defined(__SSE2__) || defined(_M_X64)
inline void median17(const float* const* rows, std::size_t n, float* out) {
    std::size_t i = 0;
    for (; i + 4 <= n; i += 4) {
        __m128 v[17];
        for (int j = 0; j < 17; ++j) v[j] = _mm_loadu_ps(rows[j] + i);
#define S(a, b, na, nb) { const __m128 lo = _mm_min_ps(v[a], v[b]), hi = _mm_max_ps(v[a], v[b]); if (na) v[a] = lo; if (nb) v[b] = hi; }
        DAW_MEDIAN17_NET
#undef S
        _mm_storeu_ps(out + i, v[8]);
    }
    for (; i < n; ++i) {
        float v[17];
        for (int j = 0; j < 17; ++j) v[j] = rows[j][i];
        std::nth_element(v, v + 8, v + 17);
        out[i] = v[8];
    }
}
#else
inline void median17(const float* const* rows, std::size_t n, float* out) {
    constexpr std::size_t L = 8;  // lanes the compiler vectorizes
    std::size_t i = 0;
    for (; i + L <= n; i += L) {
        float v[17][L];
        for (int j = 0; j < 17; ++j) for (std::size_t l = 0; l < L; ++l) v[j][l] = rows[j][i + l];
#define S(a, b, na, nb) for (std::size_t l = 0; l < L; ++l) { const float x = v[a][l], y = v[b][l]; if (na) v[a][l] = y < x ? y : x; if (nb) v[b][l] = x < y ? y : x; }
        DAW_MEDIAN17_NET
#undef S
        for (std::size_t l = 0; l < L; ++l) out[i + l] = v[8][l];
    }
    for (; i < n; ++i) {
        float v[17];
        for (int j = 0; j < 17; ++j) v[j] = rows[j][i];
        std::nth_element(v, v + 8, v + 17);
        out[i] = v[8];
    }
}
#endif

#undef DAW_MEDIAN17_NET

}  // namespace daw::vec
