// Media library (engine-media.md sections 10, 11 and 15; collab-data.md
// section 9): hashing, decoding, peaks, rate conversion, Opus proxies, FLAC
// takes and latency calibration. One code base for the Togeda app's media
// and the server's media-jobs (daw-media tool), so both
// build identical peaks and proxies.
#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include <vector>

#ifdef __APPLE__
#include <CommonCrypto/CommonDigest.h>
#endif

namespace daw::media {

// ---------- SHA-256 (CD-76) ----------

class Sha256 {
public:
    Sha256();
    void update(const void* data, size_t size);
    std::array<uint8_t, 32> finish();
    static std::string hex(const std::array<uint8_t, 32>& digest);

private:
#ifdef __APPLE__
    CC_SHA256_CTX cc_;  // CommonCrypto does the work on a Mac
#else
    void block(const uint8_t* p);
    uint32_t h_[8];
    uint8_t buf_[64];
    size_t used_ = 0;
    uint64_t total_ = 0;
#endif
};

// ---------- Byte sources ----------

// What the decoders pull from: a file natively, a File/Blob in the browser.
class Reader {
public:
    virtual ~Reader() = default;
    virtual size_t read(void* dst, size_t size) = 0;
    // origin: 0 from start, 1 from current, 2 from end (the dr_libs order).
    virtual bool seek(int64_t offset, int origin) = 0;
    virtual int64_t tell() = 0;
};

class MemoryReader : public Reader {
public:
    MemoryReader(const uint8_t* data, size_t size) : data_(data), size_(size) {}
    size_t read(void* dst, size_t size) override;
    bool seek(int64_t offset, int origin) override;
    int64_t tell() override { return static_cast<int64_t>(pos_); }

private:
    const uint8_t* data_;
    size_t size_;
    size_t pos_ = 0;
};

// ---------- Decoding (ENG-54, ENG-55, ENG-57) ----------

enum class Format { Unknown, Wav, Aiff, Flac, Mp3 };
const char* formatName(Format f);

// Limits shared with CD-78 and PUX-84.
constexpr uint64_t kMaxFileBytes = 2'000'000'000;
constexpr double kMaxSeconds = 3 * 3600;

struct AudioInfo {
    Format format = Format::Unknown;
    uint32_t rate = 0;
    uint32_t channels = 0;
    uint64_t frames = 0;
    uint32_t bits = 0;            // source bit depth; 0 for MP3
    bool floatSamples = false;
    int64_t bwfTimeRef = -1;      // WAV bext time reference in frames, or -1 (ENG-55)
};

class Decoder {
public:
    // Sniffs the format from the first bytes. On failure returns null and
    // sets error to a short reason ("unsupported format", "too long", ...).
    static std::unique_ptr<Decoder> open(Reader& reader, std::string& error);
    virtual ~Decoder() = default;
    const AudioInfo& info() const { return info_; }
    // Reads up to `frames` interleaved float frames; returns frames read (0 at the end).
    virtual size_t read(float* interleaved, size_t frames) = 0;
    // Moves to source frame `frame`, so the next read starts there; false when it can't (read up to it instead).
    virtual bool seekFrame(uint64_t frame) { (void)frame; return false; }

protected:
    AudioInfo info_;
};

// ---------- Peaks (ENG-59, CD-81 peaks-v1) ----------
//
// peaks-v1, little-endian:
//   0  "PKS1"
//   4  u32 source rate
//   8  u32 channels
//   12 u64 source frames
//   20 u32 level count (4)
//   24 per level: u32 frames per peak, u32 peak count
//   then each level's peaks in order: count x channels x [int8 min, int8 max]
// Values are sample x 127, min rounded down and max rounded up, clamped.

constexpr std::array<uint32_t, 4> kPeakLevels = {64, 512, 4096, 32768};

class PeakBuilder {
public:
    explicit PeakBuilder(uint32_t channels);
    void add(const float* interleaved, size_t frames);
    std::vector<uint8_t> finish(uint32_t rate);

private:
    void close();
    uint32_t channels_;
    uint64_t frames_ = 0;
    uint32_t inPeak_ = 0;
    std::vector<float> lo_, hi_;          // current level-0 peak per channel
    std::vector<int8_t> level0_;          // quantized [min, max] per channel per peak
};

// ---------- Rate conversion ----------

// Windowed-sinc converter with no delay: output frame k is the input at time
// k * from / to. Streams; call flush() once at the end.
class Resampler {
public:
    Resampler(uint32_t from, uint32_t to, uint32_t channels);
    void process(const float* in, size_t frames, std::vector<float>& out);
    void flush(std::vector<float>& out);
    static uint64_t outputFrames(uint64_t inFrames, uint32_t from, uint32_t to);

private:
    void run(std::vector<float>& out, bool final);
    float tap(uint64_t phase, int j) const;
    uint32_t from_, to_, channels_;
    uint64_t L_, M_;                      // to/g, from/g
    int W_;                               // half width in input frames
    double fc_;
    std::vector<float> table_;            // L_ x 2W_ taps, empty if L_ is too large
    std::vector<float> buf_;              // input frames from bufStart_
    int64_t bufStart_ = 0;
    uint64_t inTotal_ = 0;
    uint64_t k_ = 0;                      // next output frame
};

// ---------- Opus proxies (CD-84, ENG-128, CD-81 opus-v1) ----------
//
// opus-v1, little-endian:
//   0  "OPX1"
//   4  u32 source rate
//   8  u64 source frames
//   16 u16 channels
//   18 u16 streams (1 for mono or stereo; one mono stream per channel above 2)
//   20 u16 pre-skip at 48 kHz
//   22 u16 frame size (960 = 20 ms)
//   24 u64 frames at 48 kHz after pre-skip
//   32 per 20 ms frame, per stream: u16 packet length, packet bytes
// 80 kbps per channel, so 160 kbps stereo.

class ProxyEncoder {
public:
    ProxyEncoder(uint32_t rate, uint32_t channels);
    ~ProxyEncoder();
    bool ok() const { return ok_; }
    void add(const float* interleaved, size_t frames);
    std::vector<uint8_t> finish();

private:
    void encodePending(bool final);
    uint32_t rate_, channels_;
    uint64_t frames_ = 0;                 // source frames added
    bool ok_ = false;
    Resampler resampler_;
    std::vector<void*> encoders_;         // OpusEncoder*
    std::vector<float> pending_;          // 48 kHz interleaved, not yet encoded
    uint16_t preSkip_ = 0;
    std::vector<uint8_t> out_;
};

// Decodes a whole opus-v1 file to 48 kHz interleaved float, pre-skip removed
// and trimmed to the stored length. Returns false on a malformed file.
bool decodeProxy(const uint8_t* data, size_t size, uint32_t& channels, std::vector<float>& out);

// ---------- FLAC takes (ENG-80, CD-85) ----------

// Encodes 24-bit FLAC with libFLAC's verify mode on, so every frame is
// decoded again and compared before it is written.
class FlacEncoder {
public:
    FlacEncoder(uint32_t rate, uint32_t channels);
    ~FlacEncoder();
    bool add(const float* interleaved, size_t frames);
    // Returns the file, or an empty vector and sets error.
    std::vector<uint8_t> finish(std::string& error);

private:
    void* enc_ = nullptr;                 // FLAC__StreamEncoder*
    uint32_t channels_;
    bool ok_ = false;
    std::vector<int32_t> scratch_;
    std::vector<uint8_t> out_;
    size_t pos_ = 0;                      // libFLAC seeks back to fill in STREAMINFO
    friend struct FlacCallbacks;
};

// Quantizes like FlacEncoder does: round(x * 2^23), clamped to 24 bits.
// The inverse of the decoders' s24 / 2^23, so 24-bit sources round-trip.
int32_t toPcm24(float x);

// ---------- Warped clips (DAWproject import) ----------

// One point of a warp map: an output frame and the source frame heard there,
// both at the same rate. Between neighbouring points the source plays at the
// speed their spacing gives, pitch kept (Signalsmith Stretch).
struct WarpPoint {
    double out;
    double src;
};

// Renders `map` (at least 2 points, `out` increasing) from interleaved source
// audio: output frame 0 is map.front().out, the length is
// map.back().out - map.front().out frames. Source frames outside the file are
// silence. Returns interleaved float, or empty on a bad map.
std::vector<float> renderWarp(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                              const std::vector<WarpPoint>& map);

// ---------- Warped clips at the project tempo (ENG-81) ----------

// Complex keeps the pitch (Signalsmith Stretch); Repitch changes pitch with
// the speed, like tape; Beats cuts the audio at its transients and plays each
// slice unstretched from its warped place. Values match the web app's codes.
enum class WarpMode { Complex = 0, Repitch = 1, Beats = 2 };

struct WarpSettings {
    WarpMode mode = WarpMode::Complex;
    double transpose = 0;   // semitones, -48..48; Complex and Beats (Re-Pitch follows the speed)
    bool formants = false;  // Complex: keep the formants when transposed (Live's Complex Pro)
};

// Renders the whole interleaved source along `map` (warp markers): output
// frame k plays the source frame the map gives at map.front().out + k. The
// points' `out` and `src` both increase; past either end the nearest
// segment's slope continues. The length is round(back.out - front.out).
// Returns interleaved float, or empty for a bad map, a segment faster than 8x
// or slower than 1/8x, or an output over kMaxSeconds. The same input gives
// the same output on every build (fixed-seed stretcher).
std::vector<float> renderClip(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                              const std::vector<WarpPoint>& map, const WarpSettings& settings);

// Plays the whole interleaved source at `speed` source frames per output
// frame (a 92 BPM loop in a 120 BPM project: 120 / 92), from source frame 0:
// renderClip with a straight map, length ceil(srcFrames / speed).
std::vector<float> renderSpeed(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate, double speed,
                               WarpMode mode);

// Transients (attack starts) in interleaved audio, as source frames in
// increasing order: where Beats cuts and where warp markers snap. At most
// one every 30 ms; quiet passages (45 dB under the loudest) have none.
std::vector<uint32_t> findOnsets(const float* src, size_t frames, uint32_t channels, uint32_t rate);

// Hits and tones apart (harmonic-percussive separation by median filters, src/media/hpss.cpp): the mono mix as a
// percussive and a tonal layer that add up to it, each `frames` long. Either may be null.
void splitLayers(const float* src, size_t frames, uint32_t channels, uint32_t rate, std::vector<float>* perc,
                 std::vector<float>* tonal);

// Hits for cutting and Quantize Audio (findOnsets' rules on the percussive layer, plus soft hits on the ring of
// the one before): attack starts as source frames, at most one every 30 ms.
std::vector<uint32_t> findHits(const float* src, size_t frames, uint32_t channels, uint32_t rate);

// How findBeats spreads its independent work (one FFT frame each): fn(0..n-1) in any order and on any
// thread, each call writing only its own results, so the answer is the same however it runs. The default is a
// plain loop (the browser's engine stays on its one thread); native tools (togeda-render) set a thread pool.
using ParallelFor = std::function<void(size_t n, const std::function<void(size_t)>& fn)>;
void setParallelFor(ParallelFor f);

// Beats of a whole song, for Auto-Warp (warping step 4): each beat as a
// source frame (on its transient where it has one), the tempo from their
// median spacing, and which of the first `perBar` beats is a downbeat.
// Follows a drifting tempo beat by beat. Empty when there is no steady beat
// (confidence: the onset strength on the beats over its average; a clear
// beat is above 2).
// Stretches (tempo per stretch, Leo 2026-11-29/30): where the tempo holds, from `frame` (the first at 0), with how
// sure it is (0..1: 1 minus the best other tempo's score over this one's, 4% or more away) and that rival tempo.
struct TempoStretch {
    uint32_t frame = 0;
    double bpm = 0, sure = 0, rivalBpm = 0;
};
struct BeatGrid {
    std::vector<uint32_t> beats;
    double bpm = 0;
    uint32_t downbeat = 0;  // index of the first downbeat in `beats`
    double confidence = 0;
    std::vector<TempoStretch> stretches;
};
BeatGrid findBeats(const float* src, size_t frames, uint32_t channels, uint32_t rate, int perBar = 4);

// ---------- Latency calibration (ENG-76, ENG-77) ----------

// Three 2 s logarithmic sweeps, each after 0.5 s of silence, then 1 s of
// silence: what the engine plays while the input records.
std::vector<float> calibrationSignal(uint32_t rate);

struct Calibration {
    enum Status { Ok = 0, NoSignal = 1, Unreliable = 2 } status = NoSignal;
    double latencyFrames = 0;             // median of the three, sub-frame
    double spreadMs = 0;                  // max minus min of the three
    double lags[3] = {0, 0, 0};
};

// `recorded` must start at the frame where calibrationSignal() started
// playing on the same clock. Latencies above 500 ms count as no signal.
Calibration calibrate(const float* recorded, size_t frames, uint32_t rate);

}  // namespace daw::media
