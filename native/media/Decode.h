// A file decoded whole into memory at the engine's rate (48 kHz unless told), planar, and a warped clip's
// render made from it (the engine's media code: daw::media::Decoder,
// Resampler, renderClip). Shared by togeda-render (headless bounces) and
// the app's own exports (NativeExport.h), so both hear what NativeEngine plays.
#pragma once

#include <algorithm>
#include <cstdlib>
#include <cstdio>
#include <filesystem>
#include <memory>
#include <optional>
#include <string>
#include <vector>

#include "daw/media.h"

namespace bridge {

class FileReader : public daw::media::Reader {
public:
    explicit FileReader(std::FILE* f) : f_(f) {}
    size_t read(void* dst, size_t n) override { return std::fread(dst, 1, n, f_); }
    bool seek(int64_t off, int origin) override {
        const int whence = origin == 0 ? SEEK_SET : origin == 1 ? SEEK_CUR : SEEK_END;
#ifdef _WIN32
        return _fseeki64(f_, off, whence) == 0;
#else
        return fseeko(f_, off, whence) == 0;
#endif
    }
#ifdef _WIN32
    int64_t tell() override { return _ftelli64(f_); }
#else
    int64_t tell() override { return ftello(f_); }
#endif

private:
    std::FILE* f_;
};

// A file decoded whole, planar, at `rate` (NativeEngine::decode's in-memory path).
struct Decoded {
    std::vector<float> planar;
    int64_t frames = 0;
    int channels = 0;
    // Read back from the decode cache: the samples mapped from its file, not copied (see keptDecode).
    std::shared_ptr<void> mapped;
    const float* view = nullptr;
    const float* data() const { return view ? view : planar.data(); }
};

inline bool decode(const std::filesystem::path& path, Decoded& d, int kRate = 48000) {
#ifdef _WIN32
    std::FILE* f = _wfopen(path.c_str(), L"rb");  // path.string() loses names outside the code page
#else
    std::FILE* f = std::fopen(path.c_str(), "rb");
#endif
    if (!f) return false;
    const std::unique_ptr<std::FILE, int (*)(std::FILE*)> owner(f, &std::fclose);  // closed after the decoder, a throw too
    FileReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) return false;
    const auto info = dec->info();
    const int channels = int(std::max<uint32_t>(1, info.channels));
    const std::size_t ch = std::size_t(channels);
    // Straight into the planar buffer, sized from the header (the resampler fed piece by piece), so a file
    // is held once, not also interleaved: half the memory. Grows if the header said less; trimmed if more.
    const bool resample = info.rate != uint32_t(kRate) && info.rate > 0;
    std::size_t cap = std::size_t(resample ? daw::media::Resampler::outputFrames(info.frames, info.rate, uint32_t(kRate)) : info.frames), pos = 0;
    d.planar.assign(cap * ch, 0.0f);
    const auto put = [&](const float* in, std::size_t n) {
        if (pos + n > cap) {
            const std::size_t nc = std::max(pos + n, cap * 2);
            std::vector<float> grown(nc * ch, 0.0f);
            for (std::size_t c = 0; c < ch; ++c) std::copy_n(d.planar.data() + c * cap, pos, grown.data() + c * nc);
            d.planar.swap(grown), cap = nc;
        }
        for (std::size_t c = 0; c < ch; ++c) {
            float* dst = d.planar.data() + c * cap + pos;
            for (std::size_t i = 0; i < n; ++i) dst[i] = in[i * ch + c];
        }
        pos += n;
    };
    std::vector<float> buf(4096 * ch), out;
    std::optional<daw::media::Resampler> rs;
    if (resample) rs.emplace(info.rate, uint32_t(kRate), uint32_t(channels));
    for (size_t n; (n = dec->read(buf.data(), 4096)) > 0;) {
        if (!rs) { put(buf.data(), n); continue; }
        out.clear();
        rs->process(buf.data(), n, out);
        put(out.data(), out.size() / ch);
    }
    if (rs) out.clear(), rs->flush(out), put(out.data(), out.size() / ch);
    if (pos < cap) {
        for (std::size_t c = 1; c < ch; ++c) std::copy_n(d.planar.data() + c * cap, pos, d.planar.data() + c * pos);
        d.planar.resize(pos * ch);
    }
    if (pos == 0 && info.frames > 0) return false;  // a header with sound and none after it: cut short
    d.channels = channels;
    d.frames = int64_t(pos);
    return true;
}

// Only frames [from, to) of a file decoded (Leo 2026-11-30, recs 5 and 6: Commit Track and Render with Plug-in
// decode what they play, not every file whole). The result is the whole file's length, so frame numbers stay the
// file's own, but the buffer is the system's zero pages (calloc) outside the stretch: memory isn't touched there.
// Frames are at `rate`: a file at that rate seeks to `from`; another is resampled from its start (the resampler's
// phase) up to `to` only.
inline bool decodeRange(const std::filesystem::path& path, Decoded& d, int64_t from, int64_t to, int kRate = 48000) {
#ifdef _WIN32
    std::FILE* f = _wfopen(path.c_str(), L"rb");
#else
    std::FILE* f = std::fopen(path.c_str(), "rb");
#endif
    if (!f) return false;
    const std::unique_ptr<std::FILE, int (*)(std::FILE*)> owner(f, &std::fclose);
    FileReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) return false;
    const auto info = dec->info();
    const bool resample = info.rate != uint32_t(kRate) && info.rate > 0;
    const int64_t total = int64_t(resample ? daw::media::Resampler::outputFrames(info.frames, info.rate, uint32_t(kRate)) : info.frames);
    if (total <= 0) return decode(path, d, kRate);  // no length in the header: the whole file, as before
    from = std::clamp<int64_t>(from, 0, total);
    to = std::clamp<int64_t>(to, from, total);
    const int channels = int(std::max<uint32_t>(1, info.channels));
    const std::size_t ch = std::size_t(channels);
    float* buf = static_cast<float*>(std::calloc(std::size_t(total) * ch, sizeof(float)));
    if (!buf) return false;
    d.mapped = std::shared_ptr<void>(buf, &std::free);
    d.view = buf;
    d.planar.clear();
    d.channels = channels;
    d.frames = total;
    int64_t pos = 0;  // frame (at kRate) of the next sample in
    if (!resample && from > 0) {
        if (!dec->seekFrame(uint64_t(from))) {  // a decoder that can't: read up to it
            std::vector<float> skip(4096 * ch);
            while (pos < from) {
                const size_t n = dec->read(skip.data(), size_t(std::min<int64_t>(4096, from - pos)));
                if (!n) break;
                pos += int64_t(n);
            }
        }
        pos = from;
    }
    const auto put = [&](const float* in, int64_t n) {
        for (int64_t i = 0; i < n; ++i, ++pos)
            if (pos >= from && pos < to)
                for (std::size_t c = 0; c < ch; ++c) buf[c * std::size_t(total) + std::size_t(pos)] = in[std::size_t(i) * ch + c];
    };
    std::vector<float> in(4096 * ch), out;
    std::optional<daw::media::Resampler> rs;
    if (resample) rs.emplace(info.rate, uint32_t(kRate), uint32_t(channels));
    while (pos < to) {
        const size_t n = dec->read(in.data(), 4096);
        if (!n) break;
        if (!rs) { put(in.data(), int64_t(n)); continue; }
        out.clear();
        rs->process(in.data(), n, out);
        put(out.data(), int64_t(out.size() / ch));
    }
    if (rs && pos < to) out.clear(), rs->flush(out), put(out.data(), int64_t(out.size() / ch));
    return true;
}

// A file's waveform overview (peaks-v1, ENG-59), as the page's media worker builds it on import: the window takes
// it with a file the app made, instead of reading the file back to build it (Leo 2026-11-30, rec 1). Empty: unreadable.
inline std::vector<uint8_t> peaksOf(const std::filesystem::path& path) {
#ifdef _WIN32
    std::FILE* f = _wfopen(path.c_str(), L"rb");
#else
    std::FILE* f = std::fopen(path.c_str(), "rb");
#endif
    if (!f) return {};
    const std::unique_ptr<std::FILE, int (*)(std::FILE*)> owner(f, &std::fclose);
    FileReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) return {};
    const auto info = dec->info();
    const uint32_t ch = std::max<uint32_t>(1, info.channels);
    daw::media::PeakBuilder pb(ch);
    std::vector<float> buf(8192 * std::size_t(ch));
    for (size_t n; (n = dec->read(buf.data(), 8192)) > 0;) pb.add(buf.data(), n);
    return pb.finish(info.rate);
}

// A decoded file made into a warped clip's render (NativeEngine::render: daw::media::renderClip), in place. `rate`
// is the one it was decoded at, which the map's frames count in.
inline bool warp(Decoded& d, const std::vector<daw::media::WarpPoint>& map, const daw::media::WarpSettings& settings, int rate = 48000) {
    if (map.size() < 2 || d.frames <= 0) return false;
    const auto ch = std::size_t(d.channels), n = std::size_t(d.frames);
    std::vector<float> inter(n * ch);
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t c = 0; c < ch; ++c) inter[i * ch + c] = d.planar[c * n + i];
    const auto out = daw::media::renderClip(inter.data(), n, uint32_t(ch), uint32_t(rate), map, settings);
    if (out.empty()) return false;
    d.frames = int64_t(out.size() / ch);
    d.planar.assign(out.size(), 0.0f);
    for (int64_t i = 0; i < d.frames; ++i)
        for (std::size_t c = 0; c < ch; ++c) d.planar[c * std::size_t(d.frames) + std::size_t(i)] = out[std::size_t(i) * ch + c];
    return true;
}

}  // namespace bridge
