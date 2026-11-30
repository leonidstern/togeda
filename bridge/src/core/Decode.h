// A file decoded whole into memory at 48 kHz, planar, and a warped clip's
// render made from it (the engine's media code: daw::media::Decoder,
// Resampler, renderClip). Shared by togeda-render (headless bounces) and
// the app's own exports (NativeExport.h), so both hear what NativeEngine plays.
#pragma once

#include <algorithm>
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

// A file decoded whole, planar, at 48 kHz (NativeEngine::decode's in-memory path).
struct Decoded {
    std::vector<float> planar;
    int64_t frames = 0;
    int channels = 0;
    // Read back from the decode cache: the samples mapped from its file, not copied (see keptDecode).
    std::shared_ptr<void> mapped;
    const float* view = nullptr;
    const float* data() const { return view ? view : planar.data(); }
};

inline bool decode(const std::filesystem::path& path, Decoded& d) {
    constexpr int kRate = 48000;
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

// A decoded file made into a warped clip's render (NativeEngine::render: daw::media::renderClip), in place.
inline bool warp(Decoded& d, const std::vector<daw::media::WarpPoint>& map, const daw::media::WarpSettings& settings) {
    if (map.size() < 2 || d.frames <= 0) return false;
    const auto ch = std::size_t(d.channels), n = std::size_t(d.frames);
    std::vector<float> inter(n * ch);
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t c = 0; c < ch; ++c) inter[i * ch + c] = d.planar[c * n + i];
    const auto out = daw::media::renderClip(inter.data(), n, uint32_t(ch), 48000u, map, settings);
    if (out.empty()) return false;
    d.frames = int64_t(out.size() / ch);
    d.planar.assign(out.size(), 0.0f);
    for (int64_t i = 0; i < d.frames; ++i)
        for (std::size_t c = 0; c < ch; ++c) d.planar[c * std::size_t(d.frames) + std::size_t(i)] = out[std::size_t(i) * ch + c];
    return true;
}

}  // namespace bridge
