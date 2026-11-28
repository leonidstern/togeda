// togeda-render: a project's mix with no app and no window (headless
// agents, Leo 2026-11-28; web/scripts/headless/togeda.ts `bounce`). The
// same engine the Togeda window plays through (daw::Player, as
// core/NativeEngine.h runs it: native-engine-test checks the two give the
// same samples), run as fast as it goes into a WAV.
//
//   togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav | -> [--from <frame>]
//                 [--stem <track>=<out.wav>]... [--heard]
//   togeda-render probe <file>
//   togeda-render au
//
// sources.tsv: one line per engine source, "<id>\t<sha256>\t<file>". The
// snapshot is what the page sends the engine (ESN1). Files are decoded on
// all cores (the engine's media code, resampled to 48 kHz as the app does).
// Writes 24-bit stereo 48 kHz and prints one JSON line: frames, seconds,
// LUFS, true peak, sample peak, missing files. Plug-ins aren't played (dry).
// --from: start at that frame (a range: <frames> long from there). --stem:
// a track's stem as the app's Export makes it (daw::exportView: For Mixing,
// or As Heard with --heard), one file each; the files are decoded once for
// all of them. "-" for the mix: stems only. One JSON line per file, the mix
// first. TOGEDA_RENDER_TIMES=1 prints where the time went (stderr).
//
// au: the Audio Units effects installed (Mac), one JSON line each, as the
// app lists them: {"id":"AU:aufx:dely:appl","name","vendor","category"}.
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

#ifdef __APPLE__
#include <AudioToolbox/AudioToolbox.h>
#endif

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
};

bool decode(const fs::path& path, Decoded& d) {
    std::FILE* f = std::fopen(path.string().c_str(), "rb");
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

std::string esc(const std::string& s);
// A decoded file made into a warped clip's render (NativeEngine::render: daw::media::renderClip), in place.
bool warp(Decoded& d, const std::vector<daw::media::WarpPoint>& map, const daw::media::WarpSettings& settings) {
    if (map.size() < 2 || d.frames <= 0) return false;
    const auto ch = std::size_t(d.channels), n = std::size_t(d.frames);
    std::vector<float> inter(n * ch);
    for (std::size_t i = 0; i < n; ++i)
        for (std::size_t c = 0; c < ch; ++c) inter[i * ch + c] = d.planar[c * n + i];
    const auto out = daw::media::renderClip(inter.data(), n, uint32_t(ch), uint32_t(kRate), map, settings);
    if (out.empty()) return false;
    d.frames = int64_t(out.size() / ch);
    d.planar.assign(out.size(), 0.0f);
    for (int64_t i = 0; i < d.frames; ++i)
        for (std::size_t c = 0; c < ch; ++c) d.planar[c * std::size_t(d.frames) + std::size_t(i)] = out[std::size_t(i) * ch + c];
    return true;
}

int listAu() {
#ifdef __APPLE__
    const auto cc = [](OSType t) { std::string s(4, ' '); for (int i = 0; i < 4; ++i) s[size_t(i)] = char((t >> (24 - 8 * i)) & 0xff); return s; };
    for (OSType type : {kAudioUnitType_Effect, kAudioUnitType_MusicEffect}) {
        AudioComponentDescription want = {};
        want.componentType = type;
        for (AudioComponent c = AudioComponentFindNext(nullptr, &want); c; c = AudioComponentFindNext(c, &want)) {
            AudioComponentDescription d = {};
            if (AudioComponentGetDescription(c, &d) != noErr) continue;
            CFStringRef cfName = nullptr;
            std::string full;
            if (AudioComponentCopyName(c, &cfName) == noErr && cfName) {
                char buf[512];
                if (CFStringGetCString(cfName, buf, sizeof buf, kCFStringEncodingUTF8)) full = buf;
                CFRelease(cfName);
            }
            // "Vendor: Name", as Apple writes it.
            const auto colon = full.find(": ");
            const std::string vendor = colon == std::string::npos ? "" : full.substr(0, colon), name = colon == std::string::npos ? full : full.substr(colon + 2);
            std::printf("{\"id\":\"AU:%s:%s:%s\",\"format\":\"AU\",\"name\":\"%s\",\"vendor\":\"%s\",\"category\":\"%s\"}\n", esc(cc(d.componentType)).c_str(),
                        esc(cc(d.componentSubType)).c_str(), esc(cc(d.componentManufacturer)).c_str(), esc(name).c_str(), esc(vendor).c_str(),
                        type == kAudioUnitType_Effect ? "Effect" : "Music Effect");
        }
    }
#endif
    return 0;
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
    if (argc == 2 && std::string(argv[1]) == "au") return listAu();
    if (argc < 5) {
        std::fprintf(stderr, "usage: togeda-render <snapshot.esn1> <sources.tsv> <frames> <out.wav|-> [--from <frame>] [--stem <track>=<out.wav>]... [--heard]\n       togeda-render probe <file>\n");
        return 1;
    }
    long long from = 0;
    bool heard = false;
    std::vector<std::pair<int, std::string>> stems;
    for (int i = 5; i < argc; ++i) {
        const std::string a = argv[i];
        if (a == "--from" && i + 1 < argc) from = std::max(0LL, std::atoll(argv[++i]));
        else if (a == "--heard") heard = true;
        else if (a == "--stem" && i + 1 < argc) {
            const std::string v = argv[++i];
            const auto eq = v.find('=');
            if (eq != std::string::npos) stems.emplace_back(std::atoi(v.substr(0, eq).c_str()), v.substr(eq + 1));
        }
    }
    const auto tStart = std::chrono::steady_clock::now();
    const auto bytes = readAll(argv[1]);
    daw::Snapshot snap;
    if (!daw::readSnapshot(bytes.data(), bytes.size(), snap)) {
        std::printf("{\"error\":\"not a snapshot\"}\n");
        return 2;
    }
    // A line: id, hash, file; a warped clip's render adds "render", mode, transpose, formants and the map's
    // [out, src] pairs, comma separated (web/src/arrange/warp.ts RenderSpec, made as NativeEngine::render does).
    struct Src {
        int id;
        std::string hash;
        fs::path path;
        bool render = false;
        std::vector<daw::media::WarpPoint> map;
        daw::media::WarpSettings settings;
    };
    std::vector<Src> list;
    {
        std::ifstream f(argv[2]);
        for (std::string line; std::getline(f, line);) {
            std::vector<std::string> col;
            std::istringstream in(line);
            for (std::string c; std::getline(in, c, '\t');) col.push_back(c);
            if (col.size() < 2) continue;
            Src s{std::stoi(col[0]), col[1], col.size() > 2 ? col[2] : ""};
            if (col.size() >= 8 && col[3] == "render") {
                s.render = true;
                const int mode = std::atoi(col[4].c_str());
                s.settings.mode = mode == 1 ? daw::media::WarpMode::Repitch : mode == 2 ? daw::media::WarpMode::Beats : daw::media::WarpMode::Complex;
                s.settings.transpose = std::clamp(std::atof(col[5].c_str()), -48.0, 48.0);
                s.settings.formants = col[6] == "1";
                std::vector<double> v;
                std::istringstream nums(col[7]);
                for (std::string n; std::getline(nums, n, ',');) v.push_back(std::atof(n.c_str()));
                for (size_t i = 0; i + 1 < v.size(); i += 2) s.map.push_back({v[i], v[i + 1]});
            }
            list.push_back(std::move(s));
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
                    if (ok[i] && list[i].render) ok[i] = warp(decoded[i], list[i].map, list[i].settings);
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
    const daw::Snapshot raw = snap;  // exportView takes an unprepared snapshot
    snap.prepare();
    const auto tDecoded = std::chrono::steady_clock::now();

    // As an export: from `from` at full level (no declick at the start).
    const long long frames = std::max(0LL, std::atoll(argv[3]));
    auto num = [](double v) { return std::isfinite(v) ? std::to_string(std::round(v * 10) / 10) : std::string("null"); };
    std::string miss;
    for (auto& m : missing) miss += (miss.empty() ? "\"" : ",\"") + esc(m) + "\"";
    int failed = 0;
    std::atomic<int> failedAt{0};
    // One pass as the page's export makes it (arrange_main.cpp daw_export_*): exportView, daw::Exporter, daw::encode.
    // The mix and As Heard stems are stereo; a For Mixing stem has its track's channels (a mono track: a mono file).
    const auto render = [&](int track, const std::string& out) -> std::string {
        const auto t0 = std::chrono::steady_clock::now();
        const auto mode = heard ? daw::StemMode::AsHeard : daw::StemMode::ForMixing;
        const int channels = track < 0 || heard ? 2 : daw::trackChannels(raw, track);
        daw::Exporter ex(daw::exportView(raw, track, mode, raw.master), channels, from + frames, from, track < 0);
        const int ch = ex.channels();
        std::vector<uint8_t> wav(64 + size_t(frames) * size_t(ch) * 3);
        size_t at = size_t(daw::wavHeader(wav.data(), ch, kRate, daw::SampleFormat::Int24, frames));
        daw::LoudnessMeter meter(kRate);
        daw::EncodeStats stats;
        std::vector<float> l(8192), r(8192);
        for (int n; (n = ex.render(l.data(), r.data(), 8192)) > 0;) {
            if (ch == 2) meter.add(l.data(), r.data(), n);
            at += daw::encode(l.data(), r.data(), ch, n, daw::SampleFormat::Int24, 1.0f, wav.data() + at, stats);
        }
        wav.resize(at);
        const auto t1 = std::chrono::steady_clock::now();
        std::ofstream f(out, std::ios::binary);
        f.write(reinterpret_cast<const char*>(wav.data()), std::streamsize(wav.size()));
        if (!f) {
            ++failedAt;
            return "{\"track\":" + std::to_string(track) + ",\"error\":\"can't write " + esc(out) + "\"}";
        }
        if (std::getenv("TOGEDA_RENDER_TIMES")) {
            const auto ms = [](auto a, auto b) { return std::chrono::duration<double, std::milli>(b - a).count(); };
            std::fprintf(stderr, "%s: render %.0f ms, write %.0f ms\n", track < 0 ? "mix" : ("stem " + std::to_string(track)).c_str(), ms(t0, t1),
                         ms(t1, std::chrono::steady_clock::now()));
        }
        const double peakDb = stats.peak > 0 ? 20 * std::log10(double(stats.peak)) : -INFINITY;
        char line[512];
        std::snprintf(line, sizeof line, "\",\"channels\":%d,\"from\":%lld,\"frames\":%lld,\"seconds\":%.3f,\"lufs\":%s,\"truePeak\":%s,\"samplePeak\":%s,\"missing\":[",
                      ch, from, frames, double(frames) / kRate, ch == 2 ? num(meter.integrated()).c_str() : "null",
                      ch == 2 ? num(meter.truePeakDb()).c_str() : "null", num(peakDb).c_str());
        return "{\"track\":" + std::to_string(track) + ",\"file\":\"" + esc(out) + line + miss + "]}";
    };
    if (std::getenv("TOGEDA_RENDER_TIMES"))
        std::fprintf(stderr, "decode %.0f ms\n", std::chrono::duration<double, std::milli>(tDecoded - tStart).count());
    if (std::string(argv[4]) != "-") std::printf("%s\n", render(-1, argv[4]).c_str());
    // Stems side by side, a few at once (each holds its whole file in memory).
    std::vector<std::string> lines(stems.size());
    {
        std::atomic<size_t> next{0};
        const unsigned n = std::max(1u, std::min<unsigned>({std::thread::hardware_concurrency(), 8u, unsigned(stems.size())}));
        std::vector<std::thread> pool;
        for (unsigned w = 0; w < n && !stems.empty(); ++w)
            pool.emplace_back([&] {
                for (size_t i; (i = next++) < stems.size();) {
                    const auto& [track, out] = stems[i];
                    if (track < 0 || track >= int(raw.tracks.size())) {
                        ++failedAt;
                        lines[i] = "{\"track\":" + std::to_string(track) + ",\"error\":\"no such track\"}";
                        continue;
                    }
                    lines[i] = render(track, out);
                }
            });
        for (auto& t : pool) t.join();
    }
    for (const auto& l : lines) std::printf("%s\n", l.c_str());
    failed += failedAt.load();
    return failed ? 1 : 0;
}
