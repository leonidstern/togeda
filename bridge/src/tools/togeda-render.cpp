// togeda-render: a project's mix with no app and no window (headless
// agents, Leo 2026-11-28; web/scripts/headless/togeda.ts `bounce`). The
// same engine the Togeda window plays through (daw::Player, as
// core/NativeEngine.h runs it: native-engine-test checks the two give the
// same samples), run as fast as it goes into a WAV.
//
//   togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav>
//   togeda-render probe <file>
//
// sources.tsv: one line per engine source, "<id>\t<sha256>\t<file>". The
// snapshot is what the page sends the engine (ESN1). Files are decoded on
// all cores (the engine's media code, resampled to 48 kHz as the app does).
// Writes 24-bit stereo 48 kHz and prints one JSON line: frames, seconds,
// LUFS, true peak, sample peak, missing files. Plug-ins aren't played (dry).
// TOGEDA_RENDER_TIMES=1 prints where the time went (stderr).
//
// probe: an audio file's format from its header (no decode), for import:
// {"rate","channels","frames"}, or {"error"} with exit code 2.
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <string>
#include <thread>
#include <vector>

#include "daw/export.h"
#include "daw/media.h"
#include "daw/player.h"
#include "daw/snapshot_io.h"

namespace fs = std::filesystem;

namespace {

constexpr int kRate = 48000;

class FileReader : public daw::media::Reader {
public:
    explicit FileReader(std::FILE* f) : f_(f) {}
    size_t read(void* dst, size_t n) override { return std::fread(dst, 1, n, f_); }
    bool seek(int64_t off, int origin) override { return fseeko(f_, off, origin == 0 ? SEEK_SET : origin == 1 ? SEEK_CUR : SEEK_END) == 0; }
    int64_t tell() override { return ftello(f_); }

private:
    std::FILE* f_;
};

// A file decoded whole, planar, at 48 kHz (NativeEngine::decode's in-memory path).
struct Decoded {
    std::vector<float> planar;
    int64_t frames = 0;
    int channels = 0;
};

bool decode(const fs::path& path, Decoded& d) {
    std::FILE* f = std::fopen(path.c_str(), "rb");
    if (!f) return false;
    FileReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) return std::fclose(f), false;
    const auto info = dec->info();
    const int channels = int(std::max<uint32_t>(1, info.channels));
    std::vector<float> inter;
    inter.reserve(std::size_t(info.frames) * std::size_t(channels));
    std::vector<float> buf(4096 * std::size_t(channels));
    for (size_t n; (n = dec->read(buf.data(), 4096)) > 0;) inter.insert(inter.end(), buf.begin(), buf.begin() + std::ptrdiff_t(n * std::size_t(channels)));
    std::fclose(f);
    if (info.rate != uint32_t(kRate) && info.rate > 0) {
        daw::media::Resampler rs(info.rate, uint32_t(kRate), uint32_t(channels));
        std::vector<float> out;
        rs.process(inter.data(), inter.size() / std::size_t(channels), out);
        rs.flush(out);
        inter.swap(out);
    }
    d.channels = channels;
    d.frames = int64_t(inter.size() / std::size_t(channels));
    d.planar.resize(inter.size());
    for (int c = 0; c < channels; ++c) {
        float* dst = d.planar.data() + std::size_t(c) * std::size_t(d.frames);
        for (int64_t i = 0; i < d.frames; ++i) dst[i] = inter[std::size_t(i) * std::size_t(channels) + std::size_t(c)];
    }
    return true;
}

int probe(const char* path) {
    std::FILE* f = std::fopen(path, "rb");
    if (!f) return std::printf("{\"error\":\"can't open\"}\n"), 2;
    FileReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) {
        std::fclose(f);
        return std::printf("{\"error\":\"not audio\"}\n"), 2;
    }
    const auto info = dec->info();
    std::fclose(f);
    std::printf("{\"rate\":%u,\"channels\":%u,\"frames\":%llu}\n", info.rate, info.channels, (unsigned long long)info.frames);
    return 0;
}

std::vector<uint8_t> readAll(const char* path) {
    std::ifstream f(path, std::ios::binary);
    return std::vector<uint8_t>((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
}

bool writeWav(const char* path, const std::vector<float>& l, const std::vector<float>& r) {
    const uint32_t frames = uint32_t(l.size()), data = frames * 6;
    std::vector<uint8_t> b(44 + size_t(data));
    uint8_t* p = b.data();
    const auto put = [&](uint32_t v, int n) { for (int i = 0; i < n; ++i) *p++ = uint8_t(v >> (8 * i)); };
    const auto tag = [&](const char* s) { for (int i = 0; i < 4; ++i) *p++ = uint8_t(s[i]); };
    tag("RIFF"), put(36 + data, 4), tag("WAVE"), tag("fmt "), put(16, 4), put(1, 2), put(2, 2), put(kRate, 4), put(kRate * 6, 4), put(6, 2), put(24, 2);
    tag("data"), put(data, 4);
    for (uint32_t i = 0; i < frames; ++i)
        for (float s : {l[i], r[i]}) {
            const double c = std::max(-1.0, std::min(1.0, double(s)));
            put(uint32_t(int32_t(std::lround(c * 8388607.0))), 3);
        }
    std::ofstream f(path, std::ios::binary);
    f.write(reinterpret_cast<const char*>(b.data()), std::streamsize(b.size()));
    return bool(f);
}

std::string esc(const std::string& s) {
    std::string o;
    for (char c : s) o += (c == '"' || c == '\\') ? std::string("\\") + c : std::string(1, c);
    return o;
}

}  // namespace

int main(int argc, char** argv) {
    if (argc == 3 && std::string(argv[1]) == "probe") return probe(argv[2]);
    if (argc != 5) {
        std::fprintf(stderr, "usage: togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav>\n       togeda-render probe <file>\n");
        return 1;
    }
    const auto tStart = std::chrono::steady_clock::now();
    const auto bytes = readAll(argv[1]);
    daw::Snapshot snap;
    if (!daw::readSnapshot(bytes.data(), bytes.size(), snap)) {
        std::printf("{\"error\":\"not a snapshot\"}\n");
        return 2;
    }
    struct Src {
        int id;
        std::string hash;
        fs::path path;
    };
    std::vector<Src> list;
    {
        std::ifstream f(argv[2]);
        for (std::string line; std::getline(f, line);) {
            std::istringstream in(line);
            std::string id, hash, path;
            if (!std::getline(in, id, '\t') || !std::getline(in, hash, '\t')) continue;
            std::getline(in, path);
            list.push_back({std::stoi(id), hash, path});
        }
    }
    // The files on all cores at once.
    std::vector<Decoded> decoded(list.size());
    std::vector<char> ok(list.size(), 0);
    {
        std::atomic<size_t> next{0};
        const unsigned n = std::max(1u, std::min<unsigned>(std::thread::hardware_concurrency(), unsigned(list.size())));
        std::vector<std::thread> pool;
        for (unsigned w = 0; w < n; ++w)
            pool.emplace_back([&] {
                for (size_t i; (i = next++) < list.size();) {
                    std::error_code ec;
                    ok[i] = !list[i].path.empty() && fs::is_regular_file(list[i].path, ec) && decode(list[i].path, decoded[i]);
                }
            });
        for (auto& t : pool) t.join();
    }
    std::vector<std::string> missing;
    int maxId = -1;
    for (const auto& s : list) maxId = std::max(maxId, s.id);
    snap.sources.assign(size_t(std::max(0, maxId + 1)), daw::Source{});
    for (size_t i = 0; i < list.size(); ++i) {
        if (!ok[i]) {
            missing.push_back(list[i].hash);
            continue;
        }
        if (list[i].id >= 0) snap.sources[size_t(list[i].id)] = daw::Source{decoded[i].planar.data(), decoded[i].frames, decoded[i].channels};
    }
    snap.prepare();
    const auto tDecoded = std::chrono::steady_clock::now();

    // As an export: from frame 0 at full level (no declick at the start).
    const long long frames = std::max(0LL, std::atoll(argv[3]));
    std::vector<float> l(static_cast<size_t>(frames)), r(static_cast<size_t>(frames));
    daw::Player player;
    daw::Transport t;
    t.playing = true;
    float peaks[daw::kMaxTracks];
    for (long long at = 0; at < frames; at += daw::Player::kMaxBlock) {
        float master = 0;
        player.process(snap, t, l.data() + at, r.data() + at, int(std::min<long long>(daw::Player::kMaxBlock, frames - at)), peaks, master);
    }
    const auto tMixed = std::chrono::steady_clock::now();
    daw::LoudnessMeter meter(kRate);
    for (long long at = 0; at < frames; at += 8192) meter.add(l.data() + at, r.data() + at, int(std::min<long long>(8192, frames - at)));
    const auto tMeasured = std::chrono::steady_clock::now();
    if (!writeWav(argv[4], l, r)) {
        std::printf("{\"error\":\"can't write %s\"}\n", esc(argv[4]).c_str());
        return 1;
    }
    if (std::getenv("TOGEDA_RENDER_TIMES")) {
        const auto ms = [](auto a, auto b) { return std::chrono::duration<double, std::milli>(b - a).count(); };
        std::fprintf(stderr, "decode %.0f ms, mix %.0f ms, loudness %.0f ms, write %.0f ms\n", ms(tStart, tDecoded), ms(tDecoded, tMixed),
                     ms(tMixed, tMeasured), ms(tMeasured, std::chrono::steady_clock::now()));
    }
    auto num = [](double v) { return std::isfinite(v) ? std::to_string(std::round(v * 10) / 10) : std::string("null"); };
    std::string miss;
    for (auto& m : missing) miss += (miss.empty() ? "\"" : ",\"") + esc(m) + "\"";
    std::printf("{\"frames\":%lld,\"seconds\":%.3f,\"lufs\":%s,\"truePeak\":%s,\"samplePeak\":%s,\"missing\":[%s]}\n", frames,
                double(frames) / kRate, num(meter.integrated()).c_str(), num(meter.truePeakDb()).c_str(), num(meter.samplePeakDb()).c_str(),
                miss.c_str());
    return 0;
}
