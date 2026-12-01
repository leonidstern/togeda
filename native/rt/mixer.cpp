#include "daw/mixer.h"

#include <algorithm>
#include <cmath>

namespace daw {

Mixer::Mixer(std::size_t trackCount) : tracks_(trackCount) {}

void Mixer::process(const float* const* inputs, float* outL, float* outR,
                    std::size_t frames) const {
    std::fill(outL, outL + frames, 0.0f);
    std::fill(outR, outR + frames, 0.0f);

    const bool anySolo = std::any_of(tracks_.begin(), tracks_.end(),
                                     [](const TrackState& t) { return t.solo; });

    for (std::size_t t = 0; t < tracks_.size(); ++t) {
        const TrackState& s = tracks_[t];
        if (s.mute || (anySolo && !s.solo) || inputs[t] == nullptr) continue;

        // Equal-power pan: centre is -3 dB on each side.
        const float angle = (std::clamp(s.pan, -1.0f, 1.0f) + 1.0f) * 0.785398163f;
        const float gl = s.gain * std::cos(angle);
        const float gr = s.gain * std::sin(angle);
        const float* in = inputs[t];
        for (std::size_t i = 0; i < frames; ++i) {
            outL[i] += in[i] * gl;
            outR[i] += in[i] * gr;
        }
    }
}

}  // namespace daw
