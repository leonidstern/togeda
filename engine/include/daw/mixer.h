// MVP mixer: volume, pan, mute, solo per track, summed to a stereo master.
// No effects in the MVP (specs/README.md, Leo 2026-10-26 11:23).
#pragma once

#include <cstddef>
#include <vector>

namespace daw {

struct TrackState {
    float gain = 1.0f;  // linear
    float pan = 0.0f;   // -1 left .. +1 right
    bool mute = false;
    bool solo = false;
};

class Mixer {
public:
    explicit Mixer(std::size_t trackCount);

    std::size_t trackCount() const { return tracks_.size(); }
    TrackState& track(std::size_t i) { return tracks_[i]; }
    const TrackState& track(std::size_t i) const { return tracks_[i]; }

    // Mixes mono track inputs (inputs[t][0..frames)) into outL/outR.
    // Equal-power pan. Overwrites the outputs. Realtime safe: no allocation.
    void process(const float* const* inputs, float* outL, float* outR,
                 std::size_t frames) const;

private:
    std::vector<TrackState> tracks_;
};

}  // namespace daw
