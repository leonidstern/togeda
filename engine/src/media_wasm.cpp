// media.wasm: the media library for the browser's media worker
// (web/src/media/worker.ts). Plain C exports; the worker supplies file
// bytes through Module.readSource (FileReaderSync on a File or Blob) and
// receives results through the Module.on* callbacks below.
#include <emscripten/em_macros.h>
#include <emscripten/em_js.h>

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include "daw/media.h"

using namespace daw::media;

EM_JS(int, js_read, (int src, double offset, void* dst, int size),
      { return Module.readSource(src, offset, dst, size); });
EM_JS(void, js_info, (const char* json), { Module.onInfo(UTF8ToString(json)); });
EM_JS(void, js_pcm, (const float* data, int floats), { Module.onPcm(data, floats); });
EM_JS(void, js_peaks, (const uint8_t* data, int size), { Module.onPeaks(data, size); });
EM_JS(void, js_error, (const char* msg), { Module.onError(UTF8ToString(msg)); });
EM_JS(void, js_progress, (double done), { Module.onProgress(done); });

namespace {

// Reads through a 1 MiB window: each js_read is a FileReaderSync call, far
// too slow for the small reads the decoders make.
class JsReader : public Reader {
public:
    JsReader(int src, double size) : src_(src), size_(size), buf_(1 << 20) {}
    size_t read(void* dst, size_t n) override {
        auto* out = static_cast<uint8_t*>(dst);
        size_t done = 0;
        while (done < n && pos_ < size_) {
            if (pos_ < bufAt_ || pos_ >= bufAt_ + bufLen_) {
                bufAt_ = pos_;
                int got = js_read(src_, pos_, buf_.data(), int(std::min<double>(buf_.size(), size_ - pos_)));
                bufLen_ = got > 0 ? double(got) : 0;
                if (bufLen_ == 0) break;
            }
            size_t off = size_t(pos_ - bufAt_);
            size_t take = std::min(n - done, size_t(bufLen_) - off);
            std::memcpy(out + done, buf_.data() + off, take);
            done += take;
            pos_ += double(take);
        }
        return done;
    }
    bool seek(int64_t off, int origin) override {
        double base = origin == 0 ? 0 : origin == 1 ? pos_ : size_;
        double p = base + double(off);
        if (p < 0 || p > size_) return false;
        pos_ = p;
        return true;
    }
    int64_t tell() override { return int64_t(pos_); }

private:
    int src_;
    double size_, pos_ = 0;
    std::vector<uint8_t> buf_;
    double bufAt_ = 0, bufLen_ = 0;
};

}  // namespace

extern "C" {

// SHA-256 of a source, read in 4 MB chunks (CD-76). Writes 32 bytes to out.
EMSCRIPTEN_KEEPALIVE int media_hash(int src, double size, uint8_t* out) {
    constexpr int kChunk = 4 << 20;
    std::vector<uint8_t> buf(kChunk);
    Sha256 sha;
    for (double pos = 0; pos < size;) {
        int n = js_read(src, pos, buf.data(), int(std::min<double>(kChunk, size - pos)));
        if (n <= 0) return 1;
        sha.update(buf.data(), size_t(n));
        pos += n;
        js_progress(pos / size);
    }
    auto d = sha.finish();
    std::memcpy(out, d.data(), 32);
    return 0;
}

// One-shot SHA-256 of bytes already in memory (recorded takes).
EMSCRIPTEN_KEEPALIVE void media_sha256(const uint8_t* data, int size, uint8_t* out) {
    Sha256 sha;
    sha.update(data, size_t(size));
    auto d = sha.finish();
    std::memcpy(out, d.data(), 32);
}

// Decodes a source: reports info as JSON, streams PCM converted to outRate
// (interleaved float, in blocks), then the peaks-v1 file built at the
// source rate (ENG-59). Returns 0, or 1 after calling onError.
EMSCRIPTEN_KEEPALIVE int media_import(int src, double size, uint32_t outRate) {
    if (size > double(kMaxFileBytes)) {
        js_error("larger than 2 GB");
        return 1;
    }
    JsReader reader(src, size);
    std::string err;
    auto dec = Decoder::open(reader, err);
    if (!dec) {
        js_error(err.c_str());
        return 1;
    }
    const AudioInfo info = dec->info();
    std::string json = "{\"format\":\"" + std::string(formatName(info.format)) +
                       "\",\"rate\":" + std::to_string(info.rate) +
                       ",\"channels\":" + std::to_string(info.channels) +
                       ",\"frames\":" + std::to_string(info.frames) +
                       ",\"bits\":" + std::to_string(info.bits) +
                       ",\"float\":" + (info.floatSamples ? "true" : "false") +
                       ",\"bwf\":" + std::to_string(info.bwfTimeRef) + "}";
    js_info(json.c_str());

    PeakBuilder peaks(info.channels);
    Resampler rs(info.rate, outRate ? outRate : info.rate, info.channels);
    constexpr size_t kBlock = 16384;
    std::vector<float> in(kBlock * info.channels), out;
    uint64_t done = 0;
    for (size_t n; (n = dec->read(in.data(), kBlock)) > 0;) {
        peaks.add(in.data(), n);
        out.clear();
        rs.process(in.data(), n, out);
        if (!out.empty()) js_pcm(out.data(), int(out.size()));
        done += n;
        if (info.frames) js_progress(double(done) / double(info.frames));
    }
    out.clear();
    rs.flush(out);
    if (!out.empty()) js_pcm(out.data(), int(out.size()));
    if (done == 0) {
        js_error("no audio");
        return 1;
    }
    auto p = peaks.finish(info.rate);
    js_peaks(p.data(), int(p.size()));
    return 0;
}

// Decodes an opus-v1 proxy and converts it to outRate. Returns a malloc'ed
// interleaved float buffer (free with _free) or null.
EMSCRIPTEN_KEEPALIVE float* media_proxy_decode(const uint8_t* data, int size, uint32_t outRate,
                                               uint32_t* channels, uint32_t* frames) {
    std::vector<float> pcm;
    if (!decodeProxy(data, size_t(size), *channels, pcm)) return nullptr;
    if (outRate && outRate != 48000) {
        std::vector<float> conv;
        Resampler rs(48000, outRate, *channels);
        rs.process(pcm.data(), pcm.size() / *channels, conv);
        rs.flush(conv);
        pcm.swap(conv);
    }
    *frames = uint32_t(pcm.size() / *channels);
    auto* out = static_cast<float*>(std::malloc(pcm.size() * sizeof(float)));
    if (out) std::memcpy(out, pcm.data(), pcm.size() * sizeof(float));
    return out;
}

// Warped clip (DAWproject import): decodes a whole source at outRate, then
// renders the warp map, `points` pairs of (output frame, source frame) at
// outRate. Returns a malloc'ed interleaved float buffer (free with _free), or
// null after calling onError.
EMSCRIPTEN_KEEPALIVE float* media_warp(int src, double size, uint32_t outRate, const double* map, int points,
                                       uint32_t* channels, uint32_t* frames) {
    JsReader reader(src, size);
    std::string err;
    auto dec = Decoder::open(reader, err);
    if (!dec) {
        js_error(err.c_str());
        return nullptr;
    }
    const AudioInfo info = dec->info();
    Resampler rs(info.rate, outRate, info.channels);
    constexpr size_t kBlock = 16384;
    std::vector<float> in(kBlock * info.channels), pcm;
    uint64_t done = 0;
    for (size_t n; (n = dec->read(in.data(), kBlock)) > 0;) {
        rs.process(in.data(), n, pcm);
        done += n;
        if (info.frames) js_progress(0.5 * double(done) / double(info.frames));
    }
    rs.flush(pcm);
    std::vector<WarpPoint> warp;
    for (int i = 0; i < points; ++i) warp.push_back({map[2 * i], map[2 * i + 1]});
    auto out = renderWarp(pcm.data(), pcm.size() / info.channels, info.channels, outRate, warp);
    if (out.empty()) {
        js_error("bad warp map");
        return nullptr;
    }
    js_progress(1);
    *channels = info.channels;
    *frames = uint32_t(out.size() / info.channels);
    auto* result = static_cast<float*>(std::malloc(out.size() * sizeof(float)));
    if (result) std::memcpy(result, out.data(), out.size() * sizeof(float));
    return result;
}

// A warped clip at the project tempo (web/src/arrange/warp.ts): renders
// interleaved `src` along `map` ([out, src] pairs, `points` of them), mode
// 0 Complex, 1 Re-Pitch, 2 Beats. Returns a malloc'ed interleaved buffer
// (free with _free) and its length in *outFrames, or null after onError.
EMSCRIPTEN_KEEPALIVE float* media_warp_clip(const float* src, int frames, uint32_t channels, uint32_t rate, const double* map,
                                            int points, int mode, double transpose, int formants, uint32_t* outFrames) {
    std::vector<WarpPoint> warp;
    for (int i = 0; i < points; ++i) warp.push_back({map[2 * i], map[2 * i + 1]});
    const WarpSettings settings{mode == 1 ? WarpMode::Repitch : mode == 2 ? WarpMode::Beats : WarpMode::Complex, transpose,
                                formants != 0};
    auto out = renderClip(src, size_t(frames), channels, rate, warp, settings);
    if (out.empty()) {
        js_error("could not warp this audio");
        return nullptr;
    }
    *outFrames = uint32_t(out.size() / channels);
    auto* result = static_cast<float*>(std::malloc(out.size() * sizeof(float)));
    if (result) std::memcpy(result, out.data(), out.size() * sizeof(float));
    return result;
}

// Hits of interleaved `src` (Separate at Transients, Quantize Audio, warp markers snap to them; findHits: the
// transients and the soft hits the percussive layer adds): a malloc'ed array of source frames, its length in *count.
EMSCRIPTEN_KEEPALIVE uint32_t* media_onsets(const float* src, int frames, uint32_t channels, uint32_t rate,
                                            uint32_t* count) {
    auto on = findHits(src, size_t(frames), channels, rate);
    *count = uint32_t(on.size());
    auto* out = static_cast<uint32_t*>(std::malloc(std::max<size_t>(1, on.size()) * sizeof(uint32_t)));
    if (out && !on.empty()) std::memcpy(out, on.data(), on.size() * sizeof(uint32_t));
    return out;
}

// Beats of a whole song (Auto-Warp): a malloc'ed array of source frames,
// with info[0] its length, [1] the tempo, [2] the downbeat's index in it
// and [3] the confidence (on-beat onset strength over the average).
EMSCRIPTEN_KEEPALIVE uint32_t* media_beats(const float* src, int frames, uint32_t channels, uint32_t rate, int perBar,
                                           double* info) {
    auto g = findBeats(src, size_t(frames), channels, rate, perBar);
    info[0] = double(g.beats.size());
    info[1] = g.bpm;
    info[2] = g.downbeat;
    info[3] = g.confidence;
    auto* out = static_cast<uint32_t*>(std::malloc(std::max<size_t>(1, g.beats.size()) * sizeof(uint32_t)));
    if (out && !g.beats.empty()) std::memcpy(out, g.beats.data(), g.beats.size() * sizeof(uint32_t));
    return out;
}

// 24-bit FLAC for recorded takes (ENG-80).
EMSCRIPTEN_KEEPALIVE FlacEncoder* media_flac_new(uint32_t rate, uint32_t channels) {
    return new FlacEncoder(rate, channels);
}
EMSCRIPTEN_KEEPALIVE int media_flac_add(FlacEncoder* e, const float* data, int frames) {
    return e->add(data, size_t(frames)) ? 0 : 1;
}
// Returns a malloc'ed FLAC file and its size, or null after onError.
EMSCRIPTEN_KEEPALIVE uint8_t* media_flac_finish(FlacEncoder* e, uint32_t* size) {
    std::string err;
    auto bytes = e->finish(err);
    delete e;
    if (bytes.empty()) {
        js_error(err.c_str());
        return nullptr;
    }
    *size = uint32_t(bytes.size());
    auto* out = static_cast<uint8_t*>(std::malloc(bytes.size()));
    if (out) std::memcpy(out, bytes.data(), bytes.size());
    return out;
}

// Latency calibration (ENG-77). The signal is malloc'ed; free with _free.
EMSCRIPTEN_KEEPALIVE float* media_cal_signal(uint32_t rate, uint32_t* frames) {
    auto s = calibrationSignal(rate);
    *frames = uint32_t(s.size());
    auto* out = static_cast<float*>(std::malloc(s.size() * sizeof(float)));
    if (out) std::memcpy(out, s.data(), s.size() * sizeof(float));
    return out;
}
// out: [latency frames, spread ms]. Returns 0 ok, 1 no signal, 2 unreliable.
EMSCRIPTEN_KEEPALIVE int media_calibrate(const float* rec, int frames, uint32_t rate, double* out) {
    auto c = calibrate(rec, size_t(frames), rate);
    out[0] = c.latencyFrames;
    out[1] = c.spreadMs;
    return int(c.status);
}

}  // extern "C"
