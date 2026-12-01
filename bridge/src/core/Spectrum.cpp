#include "Spectrum.h"

#include "daw/fft.h"

#include <algorithm>
#include <cmath>
#include <utility>

namespace bridge {

namespace {
constexpr double kPi = 3.14159265358979323846;
}  // namespace

Spectrum::Spectrum(double rate)
    : in_(kSize), out_(kSize), window_(kSize), re_(kSize), im_(kSize), first_(kBands + 1) {
    daw::media::fftPrepare<float>(size_t(kSize));  // made here, not on the chain thread's first block
    for (int i = 0; i < kSize; ++i) window_[size_t(i)] = float(0.5 - 0.5 * std::cos(2 * kPi * i / (kSize - 1)));
    const double hz = rate / kSize;
    for (int b = 0; b <= kBands; ++b) {
        const double f = 20.0 * std::pow(1000.0, double(b) / kBands);
        first_[size_t(b)] = std::clamp(int(std::lround(f / hz)), 1, kSize / 2);
    }
}

void Spectrum::reset() {
    std::fill(in_.begin(), in_.end(), 0.0f);
    std::fill(out_.begin(), out_.end(), 0.0f);
    w_ = 0;
}

void Spectrum::feed(const float* inL, const float* inR, const float* outL, const float* outR, int frames,
                    int8_t* bandsIn, int8_t* bandsOut) {
    for (int i = 0; i < frames; ++i) {
        in_[w_] = 0.5f * (inL[i] + inR[i]);
        out_[w_] = 0.5f * (outL[i] + outR[i]);
        w_ = (w_ + 1) % kSize;
    }
    analyse(in_, bandsIn);
    analyse(out_, bandsOut);
}

void Spectrum::analyse(const std::vector<float>& ring, int8_t* bands) {
    for (int i = 0; i < kSize; ++i) {
        re_[size_t(i)] = ring[(w_ + size_t(i)) % kSize] * window_[size_t(i)];
        im_[size_t(i)] = 0;
    }
    daw::media::fft(re_.data(), im_.data(), size_t(kSize));
    // A full-scale sine peaks at kSize/4 in a Hann-windowed bin: that's 0 dB.
    const float norm = 4.0f / kSize;
    for (int b = 0; b < kBands; ++b) {
        const int lo = first_[size_t(b)], hi = std::max(lo + 1, first_[size_t(b) + 1]);
        float p = 0;
        for (int k = lo; k < hi && k < kSize / 2; ++k) p = std::max(p, re_[size_t(k)] * re_[size_t(k)] + im_[size_t(k)] * im_[size_t(k)]);
        const float db = 10.0f * std::log10(std::max(p * norm * norm, 1e-10f));
        bands[b] = int8_t(std::clamp(std::lround(db), -100L, 0L));
    }
}

}  // namespace bridge
