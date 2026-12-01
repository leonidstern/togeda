// The one FFT (radix 2, in place) for the engine's media code (beats, hits and
// tones, calibration), the app's plug-in spectrum (bridge plugin_host/Spectrum.cpp)
// and togeda-render's analysis. Header only, templated on float or double.
// On a Mac, float and double go to Accelerate's vDSP (Leo 2026-12-01, C++ upgrades pick 3: 11-15x faster on a
// MacBook, same results to ~3e-6); the radix-2 code below stays for Linux and Windows. Link Accelerate.
#pragma once

#include <cmath>
#include <complex>
#include <cstddef>
#include <type_traits>
#include <utility>
#include <vector>

#if defined(__APPLE__)
#include <Accelerate/Accelerate.h>

#include <atomic>
#include <bit>
#endif

namespace daw::media {

// `n` values (a power of two) at re[i * stride] and im[i * stride], in place. Forward is e^(-2πi kn/N);
// `inverse` turns the sign and does not scale (divide by n where it's wanted). The twiddles step by a
// complex multiply in T, as std::complex<T> would.
template <class T>
void fft(T* re, T* im, std::size_t n, bool inverse = false, std::size_t stride = 1);

#if defined(__APPLE__)
namespace detail {
// One vDSP setup per size, made the first time and kept (they're read-only once made, so any thread may use one).
// fftPrepare makes it ahead, off a real-time thread.
template <class Setup, Setup (*Make)(vDSP_Length, FFTRadix), void (*Free)(Setup)>
Setup vdspSetup(int lg) {
    static std::atomic<Setup> made[40];
    Setup s = made[lg].load(std::memory_order_acquire);
    if (s) return s;
    Setup mine = Make(vDSP_Length(lg), kFFTRadix2);
    if (made[lg].compare_exchange_strong(s, mine, std::memory_order_acq_rel)) return mine;
    Free(mine);  // another thread made it first
    return s;
}
inline FFTSetup setupF(int lg) { return vdspSetup<FFTSetup, vDSP_create_fftsetup, vDSP_destroy_fftsetup>(lg); }
inline FFTSetupD setupD(int lg) { return vdspSetup<FFTSetupD, vDSP_create_fftsetupD, vDSP_destroy_fftsetupD>(lg); }
inline bool vdspSize(std::size_t n) { return n >= 2 && std::has_single_bit(n) && n < (std::size_t(1) << 40); }
}  // namespace detail

template <>
inline void fft<float>(float* re, float* im, std::size_t n, bool inverse, std::size_t stride) {
    if (!detail::vdspSize(n)) return;
    const int lg = std::countr_zero(n);
    DSPSplitComplex z{re, im};
    vDSP_fft_zip(detail::setupF(lg), &z, vDSP_Stride(stride), vDSP_Length(lg), inverse ? kFFTDirection_Inverse : kFFTDirection_Forward);
}
template <>
inline void fft<double>(double* re, double* im, std::size_t n, bool inverse, std::size_t stride) {
    if (!detail::vdspSize(n)) return;
    const int lg = std::countr_zero(n);
    DSPDoubleSplitComplex z{re, im};
    vDSP_fft_zipD(detail::setupD(lg), &z, vDSP_Stride(stride), vDSP_Length(lg), inverse ? kFFTDirection_Inverse : kFFTDirection_Forward);
}
#endif

// Makes what an n-point fft needs ahead of time (the vDSP setup on a Mac), so a real-time thread's first call
// doesn't allocate. Nothing to do elsewhere.
template <class T>
void fftPrepare(std::size_t n) {
#if defined(__APPLE__)
    if (!detail::vdspSize(n)) return;
    if constexpr (std::is_same_v<T, float>) detail::setupF(std::countr_zero(n));
    if constexpr (std::is_same_v<T, double>) detail::setupD(std::countr_zero(n));
#else
    (void)n;
#endif
}

template <class T>
void fft(T* re, T* im, std::size_t n, bool inverse, std::size_t stride) {
    for (std::size_t i = 1, j = 0; i < n; ++i) {
        std::size_t bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) std::swap(re[i * stride], re[j * stride]), std::swap(im[i * stride], im[j * stride]);
    }
    constexpr double kPi = 3.14159265358979323846;
    for (std::size_t len = 2; len <= n; len <<= 1) {
        const double ang = 2 * kPi / double(len) * (inverse ? 1 : -1);
        const T stepR = T(std::cos(ang)), stepI = T(std::sin(ang));
        for (std::size_t i = 0; i < n; i += len) {
            T wr = 1, wi = 0;
            for (std::size_t k = 0; k < len / 2; ++k) {
                const std::size_t p = (i + k) * stride, q = (i + k + len / 2) * stride;
                const T tr = re[q] * wr - im[q] * wi, ti = re[q] * wi + im[q] * wr;
                re[q] = re[p] - tr, im[q] = im[p] - ti;
                re[p] += tr, im[p] += ti;
                const T nr = wr * stepR - wi * stepI;
                wi = wr * stepI + wi * stepR, wr = nr;
            }
        }
    }
}

// Complex values (std::complex<T> is laid out as T[2]: real, then imaginary).
template <class T>
void fft(std::vector<std::complex<T>>& a, bool inverse = false) {
    T* p = reinterpret_cast<T*>(a.data());
    fft(p, p + 1, a.size(), inverse, 2);
}

// Real and imaginary parts in two vectors of the same size.
template <class T>
void fft(std::vector<T>& re, std::vector<T>& im, bool inverse = false) {
    fft(re.data(), im.data(), re.size(), inverse);
}

}  // namespace daw::media
