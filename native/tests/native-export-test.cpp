// Exports made in the app (services/NativeExport.h): the files must hold what the engine's own export code makes
// from the same snapshot, with the plug-ins printed through Togeda's chains in this process lined up and in
// the order the audio flows. A track through Test Delay (latency 1000, x1.5) and Main through Test Gain (x0.5)
// must come out as the same song with those gains on the fader and Main and no plug-ins. Then 44.1 kHz,
// 24-bit with a BWF stamp, stems in their folder, Turn Down, a missing file and Cancel. And an Engine Rate other
// than 48 kHz: the files play at their own pitch, in exports and in Render with Plug-in.
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <map>
#include <tuple>
#include <fstream>
#include <thread>
#include <vector>

#include "Chain.h"
#include "Host.h"
#include "NativeExport.h"
#include "ShareVideo.h"
#include "daw/export.h"
#include "daw/snapshot_io.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

struct Bytes {
    std::vector<uint8_t> b;
    template <typename T>
    void put(T v) {
        const auto* p = reinterpret_cast<const uint8_t*>(&v);
        b.insert(b.end(), p, p + sizeof(T));
    }
};

void record(Bytes& out, uint8_t op, const Bytes& f) {
    out.put(op);
    out.put(uint32_t(f.b.size()));
    out.b.insert(out.b.end(), f.b.begin(), f.b.end());
}

struct Clip {
    int source;
    double start, length, offset;
    int fadeIn, fadeOut;
};

// One track (its fader `gain`, engine link `link`), Main's link `mlink`, the clips on the track.
std::vector<uint8_t> snapshot(const std::vector<Clip>& clips, float pan, int link = -1, int mlink = -1, float gain = 0.8f) {
    Bytes s;
    s.b = {'E', 'S', 'N', '1'};
    s.put(uint16_t(1));
    s.put(uint16_t(0));
    Bytes f;
    f.put(uint32_t(1)), f.put(uint32_t(clips.size()));
    record(s, 1, f);
    f = {};
    f.put(uint32_t(0)), f.put(gain), f.put(pan), f.put(uint8_t(0)), f.put(uint8_t(0)), f.put(int32_t(link));
    record(s, 2, f);
    f = {};
    f.put(1.0f);
    record(s, 8, f);
    if (mlink >= 0) {
        f = {};
        f.put(int32_t(mlink));
        record(s, 9, f);
    }
    int order = 0;
    for (const Clip& c : clips) {
        f = {};
        f.put(int32_t(0)), f.put(c.start), f.put(c.length), f.put(int32_t(c.source)), f.put(c.offset), f.put(int32_t(-1));
        f.put(1.0f), f.put(int32_t(c.fadeIn)), f.put(int32_t(c.fadeOut)), f.put(2.0f), f.put(0.0f), f.put(double(order++));
        f.put(int32_t(-1)), f.put(uint8_t(0)), f.put(int32_t(-1)), f.put(0.0);
        record(s, 11, f);
    }
    return s.b;
}

// A WAV's chunks: the fmt fields, bext's description and time reference, the sample bytes.
struct Wav {
    int channels = 0, rate = 0, bits = 0, format = 0;
    bool bext = false;
    std::string description;
    uint64_t timeRef = 0;
    std::vector<uint8_t> data;
    // Frame i of channel c as a float (16, 24 or 32-bit float).
    float at(int64_t i, int c) const {
        const size_t o = size_t(i * channels + c) * size_t(bits / 8);
        if (format == 3) {
            float v;
            std::memcpy(&v, data.data() + o, 4);
            return v;
        }
        if (bits == 24) {
            const int32_t v = int32_t(uint32_t(data[o]) << 8 | uint32_t(data[o + 1]) << 16 | uint32_t(data[o + 2]) << 24) >> 8;
            return float(v) / 8388608.0f;
        }
        int16_t v;
        std::memcpy(&v, data.data() + o, 2);
        return float(v) / 32768.0f;
    }
    int64_t frames() const { return channels && bits ? int64_t(data.size() / size_t(channels * bits / 8)) : 0; }
};

bool readWav(const fs::path& p, Wav& w) {
    std::ifstream f(p, std::ios::binary);
    std::vector<uint8_t> b((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    if (b.size() < 12 || std::memcmp(b.data(), "RIFF", 4) || std::memcmp(b.data() + 8, "WAVE", 4)) return false;
    const auto u16 = [&](size_t o) { return uint32_t(b[o]) | uint32_t(b[o + 1]) << 8; };
    const auto u32 = [&](size_t o) { return u16(o) | u16(o + 2) << 16; };
    if (u32(4) + 8 != b.size()) return false;  // the RIFF size covers the file
    for (size_t at = 12; at + 8 <= b.size();) {
        const uint32_t n = u32(at + 4);
        const size_t body = at + 8;
        if (body + n > b.size()) return false;
        if (!std::memcmp(b.data() + at, "fmt ", 4)) {
            w.format = int(u16(body));
            if (w.format == 0xFFFE) w.format = int(u16(body + 24));  // WAVE_FORMAT_EXTENSIBLE's sub-format
            w.channels = int(u16(body + 2)), w.rate = int(u32(body + 4)), w.bits = int(u16(body + 14));
        } else if (!std::memcmp(b.data() + at, "bext", 4)) {
            w.bext = true;
            w.description.assign(reinterpret_cast<const char*>(b.data() + body), strnlen(reinterpret_cast<const char*>(b.data() + body), 256));
            w.timeRef = uint64_t(u32(body + 338)) | uint64_t(u32(body + 342)) << 32;
        } else if (!std::memcmp(b.data() + at, "data", 4)) {
            w.data.assign(b.begin() + long(body), b.begin() + long(body + n));
        }
        at = body + n + (n & 1);
    }
    return w.channels > 0 && !w.data.empty();
}

}  // namespace

// Tail Until Silent and the BWF chunk, with no engine: where the tail ends and what the bext chunk holds.
void ringOutAndBext() {
    // Prints from timeline frame 200 (preroll), the end at 1000, 1000 frames of tail; planar, left then right.
    const int64_t at = 200, end = 1000, frames = end - at + 1000;
    const auto print = [&](std::initializer_list<std::tuple<int64_t, int, float>> ring) {
        std::vector<float> p(size_t(frames * 2), 0.0f);
        for (const auto& [i, ch, v] : ring) p[size_t(ch * frames + i)] = v;
        return p;
    };
    const auto tail = [&](std::map<int, std::vector<float>> ps) { return ringOut(ps, at, frames, end); };
    expect(tail({{0, print({{100, 0, 0.5f}})}}) == 0, "ring out: nothing after the end, no tail");
    expect(tail({{0, print({{end - at, 0, 0.5f}})}}) == 1, "ring out: a sound right at the end counts");
    expect(tail({{0, print({{end - at + 300, 0, 0.2f}, {end - at + 50, 0, 0.9f}})}}) == 301, "ring out: the last loud sample ends the tail");
    expect(tail({{0, print({{end - at + 420, 1, 0.01f}})}}) == 421, "ring out: the right channel counts too");
    expect(tail({{0, print({{end - at + 600, 0, kSilent / 2}})}}) == 0, "ring out: below -80 dBFS is silence");
    expect(tail({{0, print({{end - at + 10, 0, 0.5f}})}, {1, print({{end - at + 900, 1, 0.5f}})}}) == 901,
           "ring out: the longest print sets the tail for every file");
    expect(tail({{0, print({{frames - 1, 0, 0.5f}})}}) == 1000, "ring out: still ringing at the print's end, the whole tail");

    std::tm when{};
    when.tm_year = 2026 - 1900, when.tm_mon = 9, when.tm_mday = 28, when.tm_hour = 21, when.tm_min = 5, when.tm_sec = 9, when.tm_isdst = -1;
    const std::time_t now = std::mktime(&when);
    const auto c = bextChunk("Drums Committed", 3603.6, 48000, 2, 24, false, now);
    const auto u32 = [](const std::vector<uint8_t>& b, size_t o) { return uint32_t(b[o]) | uint32_t(b[o + 1]) << 8 | uint32_t(b[o + 2]) << 16 | uint32_t(b[o + 3]) << 24; };
    const auto text = [](const std::vector<uint8_t>& b, size_t o, size_t n) { return std::string(reinterpret_cast<const char*>(b.data() + o), strnlen(reinterpret_cast<const char*>(b.data() + o), n)); };
    expect(text(c, 0, 4) == "bext" && u32(c, 4) == c.size() - 8 && c.size() % 2 == 0, "bext: the chunk is bext, even-sized");
    expect(text(c, 8, 256) == "Drums Committed" && text(c, 8 + 256, 32) == "Togeda", "bext: description and originator");
    expect(text(c, 8 + 320, 10) == "2026-10-28" && text(c, 8 + 330, 8) == "21:05:09", "bext: origination date and time");
    expect(u32(c, 8 + 338) + uint64_t(u32(c, 8 + 342)) * 4294967296ull == uint64_t(std::llround(3603.6 * 48000)), "bext: time reference in samples since midnight");
    expect(c[8 + 346] == 1 && c[8 + 347] == 0, "bext: version 1");
    expect(text(c, 8 + 602, c.size() - 610).rfind("A=PCM,F=48000,W=24,M=stereo,T=Togeda", 0) == 0, "bext: coding history");
    const auto late = bextChunk("", 86399.5, 192000, 1, 32, true, now);
    expect(u32(late, 8 + 342) == 3 && u32(late, 8 + 338) + 3 * 4294967296ull == uint64_t(86399.5 * 192000), "bext: past 2^32 samples the high word counts");
    std::string name = "a";
    for (int i = 0; i < 200; ++i) name += "\xc3\xa9";
    const auto cut = bextChunk(name, 0, 48000, 2, 24, false, now);
    expect(cut[8 + 255] == 0 && cut[8 + 254] == 0xa9, "bext: a long name is cut at a whole character");
}

int main() {
    ringOutAndBext();
    constexpr int kRate = 48000, kFrames = 3 * kRate;
    std::vector<int16_t> pcm(std::size_t(kFrames) * 2);
    for (int i = 0; i < kFrames; ++i) {
        pcm[std::size_t(i) * 2] = int16_t(std::lround(16000 * std::sin(2 * 3.14159265358979323846 * 440 * i / kRate)));
        pcm[std::size_t(i) * 2 + 1] = int16_t(std::lround(12000 * std::sin(2 * 3.14159265358979323846 * 110 * i / kRate)));
    }
    const fs::path dir = fs::temp_directory_path() / ("native-export-test-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    fs::create_directories(dir);
    const fs::path file = dir / "tone.wav";
    {
        Bytes w;
        const uint32_t bytes = uint32_t(pcm.size() * 2);
        w.b = {'R', 'I', 'F', 'F'};
        w.put(uint32_t(36 + bytes));
        for (char c : std::string("WAVEfmt ")) w.put(c);
        w.put(uint32_t(16)), w.put(uint16_t(1)), w.put(uint16_t(2)), w.put(uint32_t(kRate)), w.put(uint32_t(kRate * 4));
        w.put(uint16_t(4)), w.put(uint16_t(16));
        for (char c : std::string("data")) w.put(c);
        w.put(bytes);
        const auto* p = reinterpret_cast<const uint8_t*>(pcm.data());
        w.b.insert(w.b.end(), p, p + bytes);
        writeFile(file, std::string(w.b.begin(), w.b.end()));
    }
    std::vector<float> planar(pcm.size());
    for (int i = 0; i < kFrames; ++i)
        for (int c = 0; c < 2; ++c) planar[std::size_t(c) * kFrames + std::size_t(i)] = pcm[std::size_t(i) * 2 + std::size_t(c)] / 32768.0f;
    const std::string kHash(64, 'a');
    const std::vector<Clip> clips = {{0, 1000, 60000, 0, 4800, 9600}, {0, 70000, 50000, 24000, 0, 2400}};
    constexpr int64_t kEnd = 130000;

    // What the engine's export makes of a snapshot (the page's Wasm runs the same code), planar.
    const auto reference = [&](const std::vector<uint8_t>& bytes, int track, float master, int channels) {
        daw::Snapshot raw;
        daw::readSnapshot(bytes.data(), bytes.size(), raw);
        raw.sources = {daw::Source{planar.data(), kFrames, 2}};
        daw::Exporter ex(daw::exportView(raw, track, daw::StemMode::ForMixing, master), channels, kEnd, 0, track < 0);
        std::vector<float> l(kEnd), r(kEnd);
        int64_t at = 0;
        while (int n = ex.render(l.data() + at, r.data() + at, int(std::min<int64_t>(4096, kEnd - at)))) at += n;
        return std::make_pair(l, r);
    };
    const auto job = [&](const std::vector<uint8_t>& snap, const fs::path& to) {
        ExportJob j;
        j.snapshot = snap;
        j.sources = {{0, file, kHash}};
        j.start = 0, j.end = kEnd;
        j.format = 1;
        j.bext = false;
        j.dir = to;
        j.passes = {{"mix", "Song - mix.wav", -1, 2, true, 1.0f, "Song - mix"}};
        return j;
    };
    std::atomic<bool> no{false};
    const auto worst = [](const Wav& w, const std::pair<std::vector<float>, std::vector<float>>& want, int64_t& off) {
        double d = 0;
        off = 0;
        for (int64_t i = 0; i < w.frames(); ++i) {
            const double e = std::max(std::fabs(w.at(i, 0) - want.first[size_t(i)]), std::fabs(w.at(i, w.channels - 1) - want.second[size_t(i)]));
            d = std::max(d, e);
            if (e > 1e-5) ++off;
        }
        return d;
    };

    // ---- No plug-ins: the mix as the engine exports it, float, every sample ----
    {
        const auto snap = snapshot(clips, -0.3f);
        double last = -1;
        int calls = 0;
        bool rising = true;
        const ExportOut out = runExport(job(snap, dir / "plain"), [&](double p) { rising = rising && p >= last; last = p, ++calls; }, no);
        expect(out.error.empty(), "exports without plug-ins (" + out.error + ")");
        Wav w;
        expect(out.files.size() == 1 && readWav(out.files[0].path, w), "writes one WAV");
        int64_t off;
        const double d = worst(w, reference(snap, -1, 1.0f, 2), off);
        expect(w.frames() == kEnd && w.format == 3 && w.bits == 32 && off == 0,
               "the same samples as the engine's export (" + std::to_string(off) + " off, worst " + std::to_string(d) + ")");
        expect(std::isfinite(out.lufs) && out.lufs < 0 && std::isfinite(out.files[0].peakDb), "measures the mix's loudness and peak");
        expect(calls > 0 && rising && last == 1.0, "tells its progress, up to 1");
    }

    // ---- Plug-ins printed in this process: Test Delay on the track, Test Gain on Main ----
    auto host = makeTestHost();
    const auto make = [&](const std::string& id, float param) {
        std::shared_ptr<Plugin> got;
        host->create(id, kRate, 4096, [&](std::unique_ptr<Plugin> p, std::string) { got = std::move(p); });
        auto slot = std::make_shared<Slot>();
        slot->key = id;
        slot->pluginId = id;
        slot->name = id;
        slot->plugin = got;
        if (got) got->setParam(0, param);
        return slot;
    };
    int pageBlocks = 0;
    const auto toPage = [&](std::vector<uint8_t>) { ++pageBlocks; };
    auto trackChain = std::make_shared<Chain>(1, kRate, toPage, false), mainChain = std::make_shared<Chain>(2, kRate, toPage, false);
    trackChain->setSlots({make("Test:Bridge:Delay:1", 0.75f)});
    mainChain->setSlots({make("Test:Bridge:Gain:1", 0.25f)});
    trackChain->refreshLatency();
    mainChain->refreshLatency();
    const auto fxSnap = snapshot(clips, -0.3f, 0, 1);
    const auto plain = snapshot(clips, -0.3f, -1, -1, 0.8f * 1.5f);
    {
        ExportJob j = job(fxSnap, dir / "printed");
        j.prints = {{-1, mainChain}, {0, trackChain}};  // in any order: Main prints after the track it hears
        j.tail = 24000;
        j.untilSilent = true;
        const ExportOut out = runExport(j, [](double) {}, no);
        expect(out.error.empty(), "prints the plug-ins (" + out.error + ")");
        Wav w;
        expect(out.files.size() == 1 && readWav(out.files[0].path, w), "writes the printed mix");
        int64_t off;
        const auto want = reference(plain, -1, 0.5f, 2);
        const double d = worst(w, want, off);
        expect(out.tail == 0 && w.frames() == kEnd, "Tail Until Silent cuts at the end when the prints are silent there");
        expect(off == 0, "the prints are lined up and heard in order (" + std::to_string(off) + " off, worst " + std::to_string(d) + ")");
        expect(pageBlocks == 0, "nothing goes to the page's connection");
    }

    // ---- 44.1 kHz, 24-bit, with a BWF stamp and Turn Down ----
    {
        ExportJob j = job(snapshot(clips, -0.3f), dir / "cd");
        j.format = 0, j.rate = 44100, j.bext = true, j.stampAt = 3600;
        j.passes[0].gain = 0.5f;
        const ExportOut out = runExport(j, [](double) {}, no);
        Wav w;
        expect(out.error.empty() && out.files.size() == 1 && readWav(out.files[0].path, w), "exports at 44.1 kHz (" + out.error + ")");
        expect(w.rate == 44100 && w.bits == 24 && w.frames() == daw::Resampler::outFrames(kEnd, kRate, 44100) && out.frames == w.frames(),
               "44.1 kHz 24-bit, as many frames as the engine's resampler gives (" + std::to_string(w.frames()) + ")");
        expect(w.bext && w.description == "Song - mix" && w.timeRef == uint64_t(3600) * 44100, "stamped (BWF) at its time");
        float peak = 0;
        for (int64_t i = 0; i < w.frames(); ++i) peak = std::max(peak, std::fabs(w.at(i, 0)));
        expect(peak > 0.1f && peak < 0.45f, "Turn Down lowers it (peak " + std::to_string(peak) + ")");
    }

    // ---- Stems For Mixing: the track's own file next to the mix ----
    {
        ExportJob j = job(snapshot(clips, -0.3f), dir / "stems" / "Song stems");
        j.passes.push_back({"t1", "01 Track.wav", 0, 2, false, 1.0f, "01 Track"});
        const ExportOut out = runExport(j, [](double) {}, no);
        Wav w;
        expect(out.error.empty() && out.files.size() == 2 && fs::exists(dir / "stems" / "Song stems" / "01 Track.wav"),
               "stems go into their own folder (" + out.error + ")");
        int64_t off;
        expect(readWav(out.files[1].path, w) && worst(w, reference(snapshot(clips, -0.3f), 0, 1.0f, 2), off) < 1e-5 && off == 0,
               "a stem is the engine's stem");
    }

    // ---- Engine Rate 96 kHz: the snapshot's frames and the chains at 96 kHz, the 48 kHz file at its own pitch ----
    // Rising zero crossings of channel 0 over `n` frames from `from`: a 440 Hz tone gives 440 a second.
    const auto cycles = [](const Wav& w, int64_t from, int64_t n) {
        int k = 0;
        for (int64_t i = from + 1; i < from + n && i < w.frames(); ++i) k += w.at(i - 1, 0) < 0 && w.at(i, 0) >= 0;
        return k;
    };
    {
        constexpr int kHi = 96000;
        ExportJob j = job(snapshot({{0, 0, 2.0 * kHi, 0, 0, 0}}, 0.0f), dir / "hi");
        j.engineRate = kHi, j.rate = kHi, j.end = 2 * kHi;
        const ExportOut out = runExport(j, [](double) {}, no);
        Wav w;
        expect(out.error.empty() && out.files.size() == 1 && readWav(out.files[0].path, w), "exports at a 96 kHz Engine Rate (" + out.error + ")");
        const int c = cycles(w, kHi / 2, kHi);
        expect(w.rate == kHi && w.frames() == 2 * kHi && c >= 438 && c <= 442,
               "the 48 kHz file plays at its own pitch, not an octave up (" + std::to_string(c) + " Hz)");
    }
    {
        // Render with Plug-in through a chain loaded at 96 kHz: the stretch in 48 kHz frames, the file at 96 kHz.
        constexpr int kHi = 96000;
        std::shared_ptr<Plugin> gain;
        host->create("Test:Bridge:Gain:1", kHi, 4096, [&](std::unique_ptr<Plugin> p, std::string) { gain = std::move(p); });
        auto slot = std::make_shared<Slot>();
        slot->key = slot->pluginId = slot->name = "Test:Bridge:Gain:1";
        slot->plugin = gain;
        if (gain) gain->setParam(0, 0.5f);
        auto chain = std::make_shared<Chain>(3, kHi, toPage, false);
        chain->setSlots({slot});
        chain->refreshLatency();
        ProcessJob p;
        p.file = file, p.from = 0, p.to = kRate, p.chain = chain, p.engineRate = kHi, p.out = dir / "process" / "Tone FX.wav";
        const ProcessOut out = runProcess(p, [](double) {}, no);
        Wav w;
        expect(out.error.empty() && readWav(p.out, w), "renders with a plug-in at 96 kHz (" + out.error + ")");
        const int c = cycles(w, 0, kHi);
        expect(w.rate == kHi && w.frames() == kHi && out.frames == kRate && c >= 438 && c <= 442,
               "one second at 96 kHz, said in 48 kHz frames, at its own pitch (" + std::to_string(c) + " Hz, " + std::to_string(out.frames) + ")");
    }

    // ---- A file that isn't in the folder, and Cancel ----
    {
        ExportJob j = job(snapshot(clips, -0.3f), dir / "missing");
        j.sources[0].file = dir / "not-here.wav";
        const ExportOut out = runExport(j, [](double) {}, no);
        expect(!out.error.empty() && out.missing.size() == 1 && out.missing[0] == kHash && out.files.empty(), "a missing file fails, named");
    }
    {
        std::atomic<bool> cancel{false};
        ExportJob j = job(fxSnap, dir / "cancel");
        j.prints = {{0, trackChain}, {-1, mainChain}};
        // Cancelled from the first word of progress: mid-export however fast the machine is (a timer raced a
        // short export once its watchers stopped waiting out their sleep).
        const ExportOut out = runExport(j, [&](double) { cancel = true; }, cancel);
        std::error_code ec;
        expect(out.error == "cancelled" && out.files.empty() && (!fs::exists(dir / "cancel", ec) || fs::is_empty(dir / "cancel", ec)),
               "Cancel stops it and leaves no half-written file (" + out.error + ")");
    }

    // ---- Before it starts: what will fail, in one line (recs 14) ----
    {
        ExportJob j = job(snapshot(clips, -0.3f), dir / "room");
        setenv("DAW_EXPORT_TEST_FREE", "1000", 1);
        const std::string why = exportPreflight(j);
        const ExportOut out = runExport(j, [](double) {}, no);
        unsetenv("DAW_EXPORT_TEST_FREE");
        expect(why.find("not enough room on the disk") != std::string::npos && why.find("MB") != std::string::npos, "a full disk is said first: " + why);
        expect(out.error == why && out.files.empty(), "and the export doesn't start");
        expect(exportPreflight(j).empty(), "with room it's fine");
        expect(sizeWords(340u << 20) == "340 MB" && sizeWords(uint64_t(1229) << 20) == "1.2 GB", "sizes in words");
        j.dir = file / "under a file";  // a folder that can't be made
        const std::string bad = exportPreflight(j);
        expect(bad.find("can't make the folder") != std::string::npos, "a folder that takes no files is said: " + bad);
        ExportJob k = job(fxSnap, dir / "stopped");
        auto broken = std::make_shared<Chain>(4, kRate, toPage, false);
        auto slot = make("Test:Bridge:Gain:1", 0.5f);
        slot->name = "Big Verb";
        std::snprintf(slot->why, sizeof slot->why, "%s", "it crashed");
        slot->stopped.store(true);
        broken->setSlots({slot});
        k.prints = {{0, broken}};
        const std::string stopped = exportPreflight(k);
        expect(stopped.find("Big Verb stopped working (it crashed)") == 0, "a stopped plug-in is named: " + stopped);
        ProcessJob p;
        p.file = file, p.from = 0, p.to = kRate, p.chain = broken, p.out = dir / "process2" / "x.wav";
        expect(runProcess(p, [](double) {}, no).error == stopped, "Render with Plug-in says the same");
    }
    // ---- A print that stops answering fails, naming the plug-in (recs 14) ----
    {
        class Stuck final : public Plugin {
        public:
            int latency() override { return 0; }
            double tailSeconds() override { return 0; }
            void reset() override {}
            bool process(float*, float*, int, const BlockTime&) override {
                std::this_thread::sleep_for(std::chrono::milliseconds(1500));
                return true;
            }
            std::vector<ParamInfo> params() override { return {}; }
            void setParam(int, float) override {}
            bool paramValue(int, float&, std::string&) override { return false; }
            std::vector<uint8_t> state() override { return {}; }
            bool setState(const std::vector<uint8_t>&) override { return true; }
            bool hasEditor() override { return false; }
            void openEditor(const std::string&) override {}
            void closeEditor() override {}
        };
        auto stuck = std::make_shared<Slot>();
        stuck->key = stuck->pluginId = "Test:Stuck";
        stuck->name = "Stuck Synth";
        stuck->plugin = std::make_shared<Stuck>();
        auto chain = std::make_shared<Chain>(5, kRate, toPage, false);
        chain->setSlots({stuck});
        chain->refreshLatency();
        ExportJob j = job(fxSnap, dir / "stuck");
        j.prints = {{0, chain}};
        setenv("DAW_EXPORT_STALL_MS", "300", 1);
        const auto t0 = std::chrono::steady_clock::now();
        const ExportOut out = runExport(j, [](double) {}, no);
        const auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t0).count();
        unsetenv("DAW_EXPORT_STALL_MS");
        expect(out.error.find("Stuck Synth stopped answering while it printed") == 0 && ms < 1000,
               "a print with no progress fails at the limit, naming the plug-in: " + out.error + " (" + std::to_string(ms) + " ms)");
        expect(stuck->stopped.load() && chain->takeStops(), "and it stops working, so its card offers Reload");
    }

    // ---- To Share's burn-in reads as the page's (web/src/arrange/timecode.ts framesToTc) ----
    {
        const struct { int64_t f; double fps; bool df; const char* tc; } cases[] = {
            {0, 24, false, "00:00:00:00"},           {90000, 25, false, "01:00:00:00"},       {1800, 30000.0 / 1001, true, "00:01:00;02"},
            {17982, 30000.0 / 1001, true, "00:10:00;00"}, {24, 24000.0 / 1001, false, "00:00:01:00"}, {107892, 30000.0 / 1001, true, "01:00:00;00"},
            {3600, 60000.0 / 1001, true, "00:01:00;04"},
        };
        for (const auto& c : cases)
            expect(timecode(c.f, c.fps, c.df) == c.tc, "timecode " + std::to_string(c.f) + " = " + c.tc + " (" + timecode(c.f, c.fps, c.df) + ")");
    }

    std::error_code ec;
    fs::remove_all(dir, ec);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
