// Arrangement playback: audio clips on tracks, summed to a stereo master.
// Pure and realtime safe. The Wasm layer (src/arrange_main.cpp) owns
// threads and publishing; native tests drive it directly.
//
// Units: frames at the playback rate. In the MVP the AudioContext runs at
// the project rate (48 kHz), so source frames and timeline frames match.
#pragma once

#include <cstdint>
#include <vector>

namespace daw {

// Planar float audio: channel c starts at data + c * frames.
struct Source {
    const float* data = nullptr;
    int64_t frames = 0;
    int channels = 0;
};

enum class FadeShape : uint8_t { Linear = 0, EqualPower = 1 };

struct ClipPlay {
    int track = 0;
    int64_t start = 0;      // timeline frame of the first sample
    int64_t length = 0;     // frames
    int source = -1;        // index into Snapshot::sources; -1 plays silence (ENG-116)
    int64_t offset = 0;     // source frame at `start`
    int channel = -1;       // source channel, -1 for all (CD-11 `ch`)
    float gain = 1.0f;      // linear clip gain
    int32_t fadeIn = 0;     // frames
    int32_t fadeOut = 0;
    FadeShape inShape = FadeShape::Linear;
    FadeShape outShape = FadeShape::Linear;
    int64_t order = 0;      // CD-28: higher plays on top where clips overlap
};

struct TrackPlay {
    float gain = 1.0f;  // linear
    float pan = 0.0f;   // -1 left .. +1 right (balance law, unity at centre)
    bool mute = false;
    bool solo = false;
    int link = -1;      // bridge link (daw/bridge.h) when the track runs through plug-ins
};

struct Snapshot {
    std::vector<TrackPlay> tracks;
    std::vector<ClipPlay> clips;
    std::vector<Source> sources;

    // Call once after filling, before handing to the audio thread: sorts
    // clips by track then order (top first), and drops the edge fade where
    // a clip continues seamlessly into its neighbour (a split, PUX-66).
    void prepare();
};

struct Transport {
    bool playing = false;
    int64_t position = 0;
    bool loop = false;
    int64_t loopStart = 0;
    int64_t loopEnd = 0;
};

class Player {
public:
    static constexpr int kMaxBlock = 128;

    // Renders `frames` (<= kMaxBlock) into outL/outR (overwritten) and
    // advances the transport. trackPeaks (size >= tracks) and masterPeak
    // receive the block's absolute peaks, post fader, or zero when stopped.
    // ext (optional, size >= tracks): a track's audio for this block, already
    // processed (left at ext[t], right at ext[t] + kMaxBlock), used instead of
    // its clips; null entries render the clips.
    void process(const Snapshot& s, Transport& t, float* outL, float* outR, int frames,
                 float* trackPeaks, float& masterPeak, const float* const* ext = nullptr);

    // One track's clips, before fader and pan, for `frames` (<= kMaxBlock)
    // from `pos` with no loop: what the bridge's plug-ins get (ENG-110).
    static void renderDry(const Snapshot& s, int track, int64_t pos, float* outL, float* outR,
                          int frames);

private:
    void renderSpan(const Snapshot& s, int64_t pos, float* outL, float* outR, int frames,
                    float* trackPeaks, const float* const* ext, int extOffset);
};

}  // namespace daw
