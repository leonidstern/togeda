// Offline export: stems and the mix rendered from a playback Snapshot,
// encoded as WAV, with peak and loudness measurement (engine-media.md
// ENG-86 to ENG-92; mix engineer review, specs/review-mix-engineer-export.md).
//
// MVP rules: every file starts at bar 1 (frame 0) and has the same length;
// no processing (no limiter, no normalising, no dither at 24/32-bit; 16-bit
// gets triangular dither); a track whose clips all read one channel exports
// as a mono file. Files at another rate (44.1 kHz) go through Resampler.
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

enum class SampleFormat : uint8_t { Int24 = 0, Float32 = 1, Int16 = 2 };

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

// BS.1770 K-weighting (a shelf, then a high-pass) and a 4x polyphase
// true-peak interpolator, for both loudness meters below.
struct KBiquad {
    double b0, b1, b2, a1, a2;
    double z1[2] = {0, 0}, z2[2] = {0, 0};
    double run(int ch, double x);
};
void kWeighting(int rate, KBiquad& shelf, KBiquad& highpass);
constexpr int kTruePeakTaps = 12;
std::vector<float> truePeakTaps();  // 4 phases x kTruePeakTaps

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
    using Biquad = KBiquad;
    Biquad shelf_{}, highpass_{};
    int step_;                  // frames per 100 ms
    int filled_ = 0;
    double acc_ = 0;            // weighted energy of the current 100 ms
    std::vector<double> sub_;   // energy sum per complete 100 ms
    std::vector<float> taps_;   // 4 phases x kTaps, polyphase interpolator
    std::vector<float> hist_;   // last kTaps samples per channel
    int histPos_ = 0;
    float truePeak_ = 0, samplePeak_ = 0;
    static constexpr int kTaps = kTruePeakTaps;
};

// The same measures live, on the audio thread (Main's loudness while
// playing): momentary (400 ms) and short-term (3 s) loudness, integrated
// loudness and true peak since the last reset. Realtime safe: no allocation
// after construction. Integrated gating works on a histogram of the 400 ms
// blocks (0.1 LU bins), so it costs the same after an hour as after a minute.
class LiveLoudness {
public:
    explicit LiveLoudness(int rate);
    void add(const float* l, const float* r, int frames) DAW_NONBLOCKING;
    void reset() DAW_NONBLOCKING;  // integrated and true peak start again
    void clear() DAW_NONBLOCKING;  // everything starts again (a new play)

    double momentary() const { return momentary_; }
    double shortTerm() const { return shortTerm_; }
    double integrated() const { return integrated_; }
    double truePeakDb() const DAW_NONBLOCKING;

private:
    void step() DAW_NONBLOCKING;
    KBiquad shelf_{}, highpass_{};
    int step_;
    int filled_ = 0;
    double acc_ = 0;
    static constexpr int kSteps = 30;  // 3 s of 100 ms steps
    double ring_[kSteps] = {};
    int ringPos_ = 0, ringFilled_ = 0;
    static constexpr int kBins = 800;  // -70 to +10 LUFS in 0.1 LU
    double binEnergy_[kBins] = {};
    uint32_t binCount_[kBins] = {};
    std::vector<float> taps_, hist_;
    int histPos_ = 0;
    float truePeak_ = 0;
    double momentary_, shortTerm_, integrated_;
};

// Printed plug-ins (the shell runs each plug-in chain through Togeda Bridge
// first, web/src/arrange/prints.ts (deleted with the web editor)): per track a window of its chain's
// output, planar (left, then right, `frames` each), covering timeline frames
// [at, at + frames). A printed track plays it instead of its clips and its
// input (Player::process ext); `master` is Main's plug-ins' output, played
// instead of the mix before the Main fader. Null entries are not printed.
struct Prints {
    int64_t at = 0;
    int frames = 0;
    std::vector<const float*> tracks;
    const float* master = nullptr;
};

// Renders one export pass block by block from `start` (frame 0 for the
// whole song) to `end`.
class Exporter {
public:
    // master: the pass plays Main's print (the mix; stems leave Main's plug-ins out).
    Exporter(Snapshot view, int channels, int64_t end, int64_t start = 0, bool master = false);

    // Renders up to `frames` into l (and r when stereo). Returns the frames
    // rendered, 0 at the end. prints, when given, must cover what is rendered.
    int render(float* l, float* r, int frames, const Prints* prints = nullptr);
    int channels() const { return channels_; }
    int64_t length() const { return length_; }
    int64_t position() const { return transport_.position; }

private:
    Snapshot view_;
    Player player_;
    Transport transport_;
    int channels_;
    int64_t length_;
    bool master_;
    std::vector<float> peaks_;
    std::vector<float> ext_;  // prints copied into Player's block layout
};

// What a track's plug-ins get in an export (`view` is the mix's exportView):
// its clips plus everything that plays into it, prints in place of printed
// tracks, for `frames` from `pos` into l and r. track -1: the mix before the
// Main fader, what Main's plug-ins get.
void printInput(const Snapshot& view, int track, int64_t pos, float* l, float* r, int frames, const Prints* prints,
                RouteBuffers& rb);
// A track's sidechain for its chain (user devices, TrackPlay::side): that track's audio before its plug-ins, or
// silence when it has none.
void printSide(const Snapshot& view, int track, int64_t pos, float* l, float* r, int frames);

// Each track's routing level in `view` (the mix's exportView): 0 when no other
// track feeds it, else 1 + its deepest feeder's. A level's chains don't hear
// each other, so they print side by side (the page's Export through
// daw_export_levels, the app's NativeExport and togeda-render --order).
std::vector<int> printLevels(const Snapshot& view);

// Offline sample-rate conversion for exports at a lower rate (48 to 44.1
// kHz): a rational polyphase low-pass (Kaiser-windowed sinc, 128 taps per
// phase, about 85 dB of stop band, flat to 20 kHz at 44.1 kHz). Output frame
// n is the input at n * in / out exactly: no delay, so files still line up.
class Resampler {
public:
    Resampler(int inRate, int outRate, int channels);
    // Output frames for `inFrames` input frames: ceil(inFrames * out / in).
    static int64_t outFrames(int64_t inFrames, int inRate, int outRate);
    // Takes `frames` more input (r ignored for mono) and writes the output
    // frames now complete into ol (and or_), at most `room`. Returns them.
    int process(const float* l, const float* r, int frames, float* ol, float* or_, int room);
    // After the last input: the rest of the outputs (the input ends in
    // silence), up to outFrames(all input). Returns them.
    int flush(float* ol, float* or_, int room);
    // The most outputs one process() or flush() can give for `frames` input.
    int maxOut(int frames) const;

private:
    int produce(float* ol, float* or_, int room, bool end);
    int up_, down_, channels_;
    static constexpr int kTaps = 128;   // per phase
    std::vector<float> taps_;           // up_ phases x kTaps, reversed for the dot product
    std::vector<float> buf_[2];         // input from frame base_
    int64_t base_ = 0, inCount_ = 0, n_ = 0;
};

// Canonical WAV header: PCM 16 or 24-bit (44 bytes) or IEEE float with a
// fact chunk (58 bytes); past 4 GB of data an RF64 header with a ds64 chunk
// (36 bytes more, daw/wav.h). Returns the bytes written into out (<= kWavHeaderMax).
constexpr int kWavHeaderMax = 58 + 36;
int wavHeader(uint8_t* out, int channels, int rate, SampleFormat fmt, int64_t frames);

struct EncodeStats {
    float peak = 0;       // absolute peak after gain
    int64_t overs = 0;    // samples past full scale: clipped in Int16/Int24, kept in Float32
    uint32_t noise = 0x9e3779b9u;  // Int16's dither generator (xorshift32), the same for every export
};

// Interleaves planar l/r (r ignored for mono) times `gain` into out. Int24
// clamps at full scale with no dither; Int16 adds triangular (TPDF) dither
// of +-1 LSB first, then clamps; Float32 keeps overs. Returns bytes.
std::size_t encode(const float* l, const float* r, int channels, int frames, SampleFormat fmt,
                   float gain, uint8_t* out, EncodeStats& stats);

}  // namespace daw
