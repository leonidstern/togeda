// Waveform overviews (ENG-59) in the peaks-v1 layout described in media.h.
// Level 0 is quantized first; floor and ceil are monotonic, so the coarser
// levels (min of mins, max of maxes) come out the same as from floats.
#include <algorithm>
#include <cmath>
#include <cstring>

#include "daw/media.h"
#include "daw/simd.h"

namespace daw::media {

namespace {

int8_t quantLo(float x) {
    float v = std::floor(x * 127.0f);
    return int8_t(std::clamp(v, -127.0f, 127.0f));
}
int8_t quantHi(float x) {
    float v = std::ceil(x * 127.0f);
    return int8_t(std::clamp(v, -127.0f, 127.0f));
}

void put32(std::vector<uint8_t>& o, uint32_t v) {
    for (int i = 0; i < 4; ++i) o.push_back(uint8_t(v >> (8 * i)));
}

}  // namespace

PeakBuilder::PeakBuilder(uint32_t channels)
    : channels_(channels), lo_(channels, 1.0f), hi_(channels, -1.0f) {}

void PeakBuilder::close() {
    for (uint32_t c = 0; c < channels_; ++c) {
        // NaN reads as silence rather than poisoning the overview.
        float lo = std::isnan(lo_[c]) ? 0.0f : lo_[c];
        float hi = std::isnan(hi_[c]) ? 0.0f : hi_[c];
        level0_.push_back(quantLo(lo));
        level0_.push_back(quantHi(hi));
        lo_[c] = 1.0f;
        hi_[c] = -1.0f;
    }
    inPeak_ = 0;
}

void PeakBuilder::add(const float* in, size_t frames) {
    frames_ += frames;
    while (frames > 0) {
        // Up to the end of the peak being built, a channel at a time (NEON for mono and stereo).
        const size_t run = std::min<size_t>(frames, kPeakLevels[0] - inPeak_);
        if (channels_ == 1) simd::minMax(in, run, lo_[0], hi_[0]);
        else if (channels_ == 2) simd::minMaxStereo(in, run, lo_.data(), hi_.data());
        else
            for (size_t f = 0; f < run; ++f)
                for (uint32_t c = 0; c < channels_; ++c) {
                    const float x = in[f * channels_ + c];
                    lo_[c] = x < lo_[c] ? x : lo_[c];
                    hi_[c] = hi_[c] < x ? x : hi_[c];
                }
        in += run * channels_;
        frames -= run;
        inPeak_ += uint32_t(run);
        if (inPeak_ == kPeakLevels[0]) close();
    }
}

std::vector<uint8_t> PeakBuilder::finish(uint32_t rate) {
    if (inPeak_) close();
    const size_t n0 = level0_.size() / (2 * channels_);
    std::vector<uint8_t> out;
    out.insert(out.end(), {'P', 'K', 'S', '1'});
    put32(out, rate);
    put32(out, channels_);
    put32(out, uint32_t(frames_));
    put32(out, uint32_t(frames_ >> 32));
    put32(out, uint32_t(kPeakLevels.size()));
    std::vector<size_t> counts;
    for (uint32_t fpp : kPeakLevels) {
        size_t per = fpp / kPeakLevels[0];
        counts.push_back((n0 + per - 1) / per);
        put32(out, fpp);
        put32(out, uint32_t(counts.back()));
    }
    for (size_t l = 0; l < kPeakLevels.size(); ++l) {
        size_t per = kPeakLevels[l] / kPeakLevels[0];
        for (size_t p = 0; p < counts[l]; ++p) {
            size_t first = p * per, last = std::min(n0, first + per);
            for (uint32_t c = 0; c < channels_; ++c) {
                int8_t lo = 127, hi = -127;
                for (size_t q = first; q < last; ++q) {
                    lo = std::min(lo, level0_[(q * channels_ + c) * 2]);
                    hi = std::max(hi, level0_[(q * channels_ + c) * 2 + 1]);
                }
                out.push_back(uint8_t(lo));
                out.push_back(uint8_t(hi));
            }
        }
    }
    return out;
}

}  // namespace daw::media
