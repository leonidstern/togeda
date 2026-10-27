// Offline export: stems and the mix rendered from a playback Snapshot,
// encoded as WAV, with peak and loudness measurement (engine-media.md
// ENG-86 to ENG-92; mix engineer review, specs/review-mix-engineer-export.md).
//
// MVP rules: every file starts at bar 1 (frame 0) and has the same length;
// no processing (no limiter, no normalising, no dither at 24/32-bit); a
// track whose clips all read one channel exports as a mono file.
#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

#include "daw/player.h"

namespace daw {

enum class StemMode : uint8_t {
    ForMixing = 0,  // pre-fader, pre-pan, unity gain (default)
    AsHeard = 1,    // post-fader, post-pan, master gain, always stereo
};

enum class SampleFormat : uint8_t { Int24 = 0, Float32 = 1 };

// Frames from bar 1 to the last clip end: the length of every exported file.
int64_t exportLength(const Snapshot& s);

// 1 when every clip on the track reads one channel (a mono source or a
// picked channel, CD-11 `ch`), else 2. An empty track is mono; a return is
// stereo.
int trackChannels(const Snapshot& s, int track);

// The snapshot one export pass plays, prepared. track -1 is the mix: shared
// mute respected, solo ignored (PUX-152), returns included. track >= 0 is
// that track's stem, alone, its own mute and solo ignored: ForMixing at
// unity and centre, AsHeard with its fader, pan and the master gain. A
// track's stem is its own output, without its sends; a return's stem is the
// sends into it (other tracks' shared mutes kept). ForMixing takes only the
// track's own clips; AsHeard adds the tracks that play into it (Audio To),
// so the AsHeard stems of the tracks and returns that reach the master sum
// to the mix (the shell exports no AsHeard stem for a routed track). `s` is an unprepared snapshot whose
// track gains are the faders without the master.
Snapshot exportView(const Snapshot& s, int track, StemMode mode, float masterGain);

// ITU-R BS.1770-4 integrated loudness, EBU Tech 3342 loudness range and a
// 4x oversampled true peak, for 44.1 or 48 kHz stereo.
class LoudnessMeter {
public:
    explicit LoudnessMeter(int rate);
    void add(const float* l, const float* r, int frames);

    double integrated() const;  // LUFS, -inf when everything is gated out
    double range() const;       // LU
    double truePeakDb() const;  // dBTP
    double samplePeakDb() const;

private:
    struct Biquad {
        double b0, b1, b2, a1, a2;
        double z1[2] = {0, 0}, z2[2] = {0, 0};
        double run(int ch, double x);
    };
    Biquad shelf_{}, highpass_{};
    int step_;                  // frames per 100 ms
    int filled_ = 0;
    double acc_ = 0;            // weighted energy of the current 100 ms
    std::vector<double> sub_;   // energy sum per complete 100 ms
    std::vector<float> taps_;   // 4 phases x kTaps, polyphase interpolator
    std::vector<float> hist_;   // last kTaps samples per channel
    int histPos_ = 0;
    float truePeak_ = 0, samplePeak_ = 0;
    static constexpr int kTaps = 12;
};

// Renders one export pass block by block from `start` (frame 0 for the
// whole song) to `end`.
class Exporter {
public:
    Exporter(Snapshot view, int channels, int64_t end, int64_t start = 0);

    // Renders up to `frames` into l (and r when stereo). Returns the frames
    // rendered, 0 at the end.
    int render(float* l, float* r, int frames);
    int channels() const { return channels_; }
    int64_t length() const { return length_; }
    int64_t position() const { return transport_.position; }

private:
    Snapshot view_;
    Player player_;
    Transport transport_;
    int channels_;
    int64_t length_;
    std::vector<float> peaks_;
};

// Canonical WAV header: PCM 24-bit (44 bytes) or IEEE float with a fact
// chunk (58 bytes). Returns the bytes written into out (>= kWavHeaderMax).
constexpr int kWavHeaderMax = 58;
int wavHeader(uint8_t* out, int channels, int rate, SampleFormat fmt, int64_t frames);

struct EncodeStats {
    float peak = 0;       // absolute peak after gain
    int64_t overs = 0;    // samples past full scale: clipped in Int24, kept in Float32
};

// Interleaves planar l/r (r ignored for mono) times `gain` into out. Int24
// clamps at full scale with no dither; Float32 keeps overs. Returns bytes.
std::size_t encode(const float* l, const float* r, int channels, int frames, SampleFormat fmt,
                   float gain, uint8_t* out, EncodeStats& stats);

}  // namespace daw
