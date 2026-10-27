// Spectrum of what goes into and comes out of a plug-in, for the page's EQ
// pictures (Leo 2026-10-27): the sound behind the curve, and a measured
// curve for EQs whose parameters don't say their bands. Fed every block on
// the chain thread; everything is allocated up front.
#pragma once

#include <cstdint>
#include <vector>

namespace bridge {

class Spectrum {
public:
    static constexpr int kBands = 48;  // log-spaced, 20 Hz to 20 kHz (about 1/5 octave)
    static constexpr int kSize = 2048; // FFT frames: 43 ms at 48 kHz, so 20 Hz still gets a bin

    explicit Spectrum(double rate);
    // Chain thread: one block of stereo audio before and after the plug-in;
    // writes each side's band levels in dB (-100 to 0, 0 = full-scale sine).
    void feed(const float* inL, const float* inR, const float* outL, const float* outR, int frames,
              int8_t* bandsIn, int8_t* bandsOut);
    void reset();

private:
    void analyse(const std::vector<float>& ring, int8_t* bands);

    std::vector<float> in_, out_;  // mono rings, kSize
    size_t w_ = 0;
    std::vector<float> window_, re_, im_;
    std::vector<int> first_;        // first FFT bin of each band (kBands + 1 edges)
};

}  // namespace bridge
