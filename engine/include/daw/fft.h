// The one FFT (radix 2, in place) for the engine's media code (beats, hits and
// tones, calibration), the app's plug-in spectrum (bridge core/Spectrum.cpp)
// and togeda-render's analysis. Header only, templated on float or double.
#pragma once

#include <cmath>
#include <complex>
#include <cstddef>
#include <utility>
#include <vector>

namespace daw::media {

// `n` values (a power of two) at re[i * stride] and im[i * stride], in place. Forward is e^(-2πi kn/N);
// `inverse` turns the sign and does not scale (divide by n where it's wanted). The twiddles step by a
// complex multiply in T, as std::complex<T> would.
template <class T>
void fft(T* re, T* im, std::size_t n, bool inverse = false, std::size_t stride = 1) {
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
