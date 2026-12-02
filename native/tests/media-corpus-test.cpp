// Old, broken and odd audio files through the app's import (rec 12, from Pro Tools', Logic's and Live's release
// notes: imports that crashed or hung on unusual files). Every file here is made by this program (no one's
// recordings): WAV at 8, 16, 24 and 32-bit, 32 and 64-bit float, mono and 6 channels, 8 kHz and 192 kHz,
// WAVE_FORMAT_EXTENSIBLE, chunks in odd orders, odd-sized chunks, BWF, RF64, a data size of 0xFFFFFFFF, an empty
// one and a long one; AIFF and AIFC (big and little endian, float); FLAC made by the app's own encoder; and
// each of them cut short at several places and with bytes flipped, plus files that are only headers, MP3 frame
// headers over noise and an M4A box with nothing in it.
//
// Each file goes through MediaStore's "import" (what the editor's drop and Import Audio call) in a process of
// its own with a time limit. Rules:
//   - a whole file of a format the engine reads imports, with the right rate, channels and length, and its
//     decoded sound is the sine it holds;
//   - any other file imports or fails with a reason; never a crash, never longer than 30 s;
//   - one import of all of them in a row (one process, as an import of many files) still takes every good one.
//
//   media-corpus-test [--keep]     about 20 s
#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <random>
#include <string>
#include <thread>
#include <vector>

#include <signal.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>

#include <nlohmann/json.hpp>

#include "MediaStore.h"

extern char** environ;

using namespace bridge;
using json = nlohmann::json;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    std::fflush(stdout);
    if (!ok) bad++;
}

struct B {
    std::vector<uint8_t> b;
    void raw(const void* p, size_t n) { b.insert(b.end(), static_cast<const uint8_t*>(p), static_cast<const uint8_t*>(p) + n); }
    void tag(const char* s) { raw(s, 4); }
    void le(uint64_t v, int n) {
        for (int i = 0; i < n; ++i) b.push_back(uint8_t(v >> (8 * i)));
    }
    void be(uint64_t v, int n) {
        for (int i = n - 1; i >= 0; --i) b.push_back(uint8_t(v >> (8 * i)));
    }
    void chunk(const char* id, const std::vector<uint8_t>& body, bool big = false) {
        tag(id);
        big ? be(body.size(), 4) : le(body.size(), 4);
        raw(body.data(), body.size());
        if (body.size() & 1) b.push_back(0);
    }
};

double sample(int64_t i, int c, int rate) { return 0.5 * (1.0 - 0.1 * c) * std::sin(2 * M_PI * 440.0 * double(i) / rate); }

// Little-endian (or big-endian) PCM samples of the sine: bits 8 (unsigned), 16, 24, 32 int; 32 or 64 float.
std::vector<uint8_t> pcm(int bits, bool isFloat, int ch, int rate, int64_t frames, bool big = false) {
    B o;
    for (int64_t i = 0; i < frames; ++i)
        for (int c = 0; c < ch; ++c) {
            const double v = sample(i, c, rate);
            if (isFloat && bits == 32) {
                float f = float(v);
                uint32_t u;
                std::memcpy(&u, &f, 4);
                big ? o.be(u, 4) : o.le(u, 4);
            } else if (isFloat) {
                uint64_t u;
                std::memcpy(&u, &v, 8);
                big ? o.be(u, 8) : o.le(u, 8);
            } else if (bits == 8) {
                o.b.push_back(uint8_t(std::lround(128 + v * 127)));  // WAV's 8-bit is unsigned
            } else {
                const int64_t s = std::llround(v * double((int64_t(1) << (bits - 1)) - 1));
                big ? o.be(uint64_t(s), bits / 8) : o.le(uint64_t(s), bits / 8);
            }
        }
    return o.b;
}

struct WavOpts {
    bool extensible = false, dataFirst = false, junkFirst = false, oddChunk = false, bext = false, rf64 = false;
    bool streaming = false;  // RIFF and data sizes 0xFFFFFFFF (a recorder that never closed the file)
    bool sizeLie = false;    // data says more than the file has
};
std::vector<uint8_t> wav(int bits, bool isFloat, int ch, int rate, int64_t frames, WavOpts o = {}) {
    const auto data = pcm(bits, isFloat, ch, rate, frames);
    B fmt;
    const int tagv = o.extensible ? 0xFFFE : isFloat ? 3 : 1;
    fmt.le(tagv, 2), fmt.le(ch, 2), fmt.le(rate, 4), fmt.le(uint64_t(rate) * ch * bits / 8, 4), fmt.le(ch * bits / 8, 2), fmt.le(bits, 2);
    if (o.extensible) {
        fmt.le(22, 2), fmt.le(bits, 2), fmt.le(ch == 6 ? 0x3F : ch == 2 ? 3 : 4, 4);
        fmt.le(isFloat ? 3 : 1, 2);
        const uint8_t guid[14] = {0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71};
        fmt.raw(guid, 14);
    } else if (isFloat) {
        fmt.le(0, 2);  // cbSize
    }
    B body;
    const auto put = [&](const char* id, const std::vector<uint8_t>& v) { body.chunk(id, v); };
    if (o.junkFirst) put("JUNK", std::vector<uint8_t>(28, 0)), put("LIST", {'I', 'N', 'F', 'O', 'I', 'N', 'A', 'M', 3, 0, 0, 0, 'a', 'b', 0, 0});
    if (o.bext) {
        std::vector<uint8_t> bx(602 + 20, 0);
        const char d[] = "corpus";
        std::memcpy(bx.data(), d, sizeof d);
        const uint64_t ref = 3600ull * uint64_t(rate);
        for (int i = 0; i < 8; ++i) bx[size_t(338 + i)] = uint8_t(ref >> (8 * i));
        bx[346] = 1;
        put("bext", bx);
    }
    const auto dataChunk = [&] {
        if (o.streaming || o.rf64) {
            body.tag("data"), body.le(0xFFFFFFFFu, 4), body.raw(data.data(), data.size());
            if (data.size() & 1) body.b.push_back(0);
        } else if (o.sizeLie) {
            body.tag("data"), body.le(data.size() * 4 + 1000, 4), body.raw(data.data(), data.size());
        } else {
            put("data", data);
        }
    };
    if (o.dataFirst) dataChunk();
    put("fmt ", fmt.b);
    if (o.oddChunk) put("odd ", {1, 2, 3});
    if (!o.dataFirst) dataChunk();
    B w;
    if (o.rf64) {
        w.tag("RF64"), w.le(0xFFFFFFFFu, 4), w.tag("WAVE");
        B ds;
        ds.le(4 + 36 + body.b.size(), 8), ds.le(data.size(), 8), ds.le(uint64_t(frames), 8), ds.le(0, 4);
        w.chunk("ds64", ds.b);
    } else {
        w.tag("RIFF"), w.le(o.streaming ? 0xFFFFFFFFu : 4 + body.b.size(), 4), w.tag("WAVE");
    }
    w.raw(body.b.data(), body.b.size());
    return w.b;
}

// An 80-bit IEEE extended (AIFF's sample rate).
std::vector<uint8_t> ext80(double v) {
    int e = 0;
    const double m = std::frexp(v, &e);  // v = m * 2^e, 0.5 <= m < 1
    const uint64_t mant = uint64_t(std::ldexp(m, 64));
    B o;
    o.be(uint64_t(e - 1 + 16383), 2), o.be(mant, 8);
    return o.b;
}
// AIFF (big-endian ints) or AIFC with `comp`: NONE, sowt (little-endian), fl32.
std::vector<uint8_t> aiff(int bits, int ch, int rate, int64_t frames, const char* comp = nullptr) {
    const bool aifc = comp != nullptr;
    const bool isFloat = aifc && !std::strcmp(comp, "fl32");
    const bool little = aifc && !std::strcmp(comp, "sowt");
    B comm;
    comm.be(ch, 2), comm.be(uint64_t(frames), 4), comm.be(bits, 2);
    const auto r = ext80(rate);
    comm.raw(r.data(), r.size());
    if (aifc) {
        comm.tag(comp);
        comm.b.push_back(4), comm.raw("none", 4), comm.b.push_back(0);  // a pascal string, padded to even
    }
    B ssnd;
    ssnd.be(0, 4), ssnd.be(0, 4);
    const auto s = pcm(bits, isFloat, ch, rate, frames, !little);
    ssnd.raw(s.data(), s.size());
    B body;
    body.tag(aifc ? "AIFC" : "AIFF");
    if (aifc) {
        B v;
        v.be(0xA2805140u, 4);
        body.chunk("FVER", v.b, true);
    }
    body.chunk("COMM", comm.b, true);
    body.chunk("SSND", ssnd.b, true);
    B f;
    f.tag("FORM"), f.be(body.b.size(), 4), f.raw(body.b.data(), body.b.size());
    return f.b;
}

struct Case {
    std::string name;
    std::vector<uint8_t> bytes;
    bool whole = false;  // a good file: must import, with these
    int rate = 0, channels = 0;
    int64_t frames = 0;
};

// ---- One import, in a process of its own ----
json importOne(const fs::path& store, const fs::path& file, const std::string& name) {
    MediaStore m(store);
    std::vector<uint8_t> out;
    json r;
    try {
        r = m.run({{"t", "media"}, {"id", 1}, {"op", "import"}, {"rate", 48000}, {"name", name}}, out, file);
    } catch (const std::exception& e) {
        return {{"error", std::string(e.what())}};
    }
    // The decoded sound's loudest sample (the cache at 48 kHz), the sine's 0.5 when it's right.
    const json meta = r.value("meta", json::object());
    if (meta.contains("hash")) {
        std::ifstream f(store / "cache" / (meta["hash"].get<std::string>() + "@48000.f32"), std::ios::binary);
        std::vector<float> v(65536);
        double peak = 0;
        uint64_t n = 0;
        bool finite = true;
        while (f.read(reinterpret_cast<char*>(v.data()), std::streamsize(v.size() * 4)) || f.gcount()) {
            const size_t k = size_t(f.gcount()) / 4;
            for (size_t i = 0; i < k; ++i) {
                if (!std::isfinite(v[i])) finite = false;
                else peak = std::max(peak, double(std::fabs(v[i])));
            }
            n += k;
        }
        r["peak"] = peak, r["floats"] = n, r["finite"] = finite;
    }
    return r;
}

int child(int argc, char** argv) {
    // --one <store> <file> <out>  |  --batch <store> <list> <out>
    const fs::path store = argv[2];
    json res;
    if (!std::strcmp(argv[1], "--one")) {
        res = importOne(store, argv[3], fs::path(argv[3]).filename().string());
    } else {
        std::ifstream list(argv[3]);
        res = json::array();
        for (std::string line; std::getline(list, line);) res.push_back(importOne(store, line, fs::path(line).filename().string()));
    }
    std::ofstream(argv[4]) << res.dump(-1, ' ', false, json::error_handler_t::replace);
    return 0;
}

// Runs this program as a child; "" when it finished, else why not.
std::string spawnChild(const char* self, std::vector<std::string> args, int seconds) {
    std::vector<char*> av = {const_cast<char*>(self)};
    for (auto& a : args) av.push_back(a.data());
    av.push_back(nullptr);
    pid_t pid = 0;
    if (posix_spawn(&pid, self, nullptr, nullptr, av.data(), environ) != 0) return "couldn't start";
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(seconds);
    int st = 0;
    for (;;) {
        if (waitpid(pid, &st, WNOHANG) == pid) break;
        if (std::chrono::steady_clock::now() > end) {
            kill(pid, SIGKILL);
            waitpid(pid, &st, 0);
            return "hung (over " + std::to_string(seconds) + " s)";
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    if (WIFSIGNALED(st)) return "crashed (signal " + std::to_string(WTERMSIG(st)) + ")";
    return WIFEXITED(st) && WEXITSTATUS(st) == 0 ? "" : "exited " + std::to_string(WEXITSTATUS(st));
}

}  // namespace

int main(int argc, char** argv) {
    if (argc == 5 && (!std::strcmp(argv[1], "--one") || !std::strcmp(argv[1], "--batch"))) return child(argc, argv);
    const bool keep = argc > 1 && !std::strcmp(argv[1], "--keep");
    const auto began = std::chrono::steady_clock::now();
    const fs::path root = fs::temp_directory_path() / ("media-corpus-test-" + std::to_string(::getpid()));
    fs::create_directories(root / "corpus");

    std::vector<Case> cases;
    const auto good = [&](std::string name, std::vector<uint8_t> b, int rate, int ch, int64_t frames) {
        cases.push_back({std::move(name), std::move(b), true, rate, ch, frames});
    };
    // ---- Whole files ----
    good("pcm8-mono-8k.wav", wav(8, false, 1, 8000, 8000), 8000, 1, 8000);
    good("pcm16-stereo-44k.wav", wav(16, false, 2, 44100, 44100), 44100, 2, 44100);
    good("pcm24-6ch-48k.wav", wav(24, false, 6, 48000, 24000), 48000, 6, 24000);
    good("pcm32-stereo-96k.wav", wav(32, false, 2, 96000, 48000), 96000, 2, 48000);
    good("float32-stereo-192k.wav", wav(32, true, 2, 192000, 96000), 192000, 2, 96000);
    good("float64-mono-48k.wav", wav(64, true, 1, 48000, 24000), 48000, 1, 24000);
    good("extensible-24-6ch.wav", wav(24, false, 6, 48000, 12000, {.extensible = true}), 48000, 6, 12000);
    good("extensible-float.wav", wav(32, true, 2, 44100, 22050, {.extensible = true}), 44100, 2, 22050);
    good("data-before-fmt.wav", wav(16, false, 2, 48000, 12000, {.dataFirst = true}), 48000, 2, 12000);
    good("junk-and-list-first.wav", wav(16, false, 2, 48000, 12000, {.junkFirst = true}), 48000, 2, 12000);
    good("odd-sized-chunk.wav", wav(24, false, 1, 48000, 12001, {.oddChunk = true}), 48000, 1, 12001);
    good("bwf.wav", wav(24, false, 2, 48000, 12000, {.bext = true}), 48000, 2, 12000);
    good("rf64.wav", wav(24, false, 2, 48000, 12000, {.rf64 = true}), 48000, 2, 12000);
    good("streaming-sizes.wav", wav(16, false, 2, 48000, 12000, {.streaming = true}), 48000, 2, 12000);
    good("long-10min-8k.wav", wav(16, false, 1, 8000, 10 * 60 * 8000), 8000, 1, 10 * 60 * 8000);
    good("aiff-16.aif", aiff(16, 2, 44100, 22050), 44100, 2, 22050);
    good("aiff-24-mono-96k.aif", aiff(24, 1, 96000, 48000), 96000, 1, 48000);
    good("aifc-none.aifc", aiff(16, 2, 48000, 12000, "NONE"), 48000, 2, 12000);
    good("aifc-sowt.aifc", aiff(16, 2, 48000, 12000, "sowt"), 48000, 2, 12000);
    good("aifc-fl32.aifc", aiff(32, 2, 48000, 12000, "fl32"), 48000, 2, 12000);
    // FLAC from the app's own encoder (a take), at its rates and channel counts.
    {
        MediaStore made(root / "maker");
        for (auto [rate, ch, frames] : {std::tuple{48000, 2, 24000}, std::tuple{8000, 1, 8000}, std::tuple{192000, 6, 48000}}) {
            std::vector<float> f(size_t(frames) * size_t(ch));
            for (int64_t i = 0; i < frames; ++i)
                for (int c = 0; c < ch; ++c) f[size_t(i * ch + c)] = float(sample(i, c, rate));
            const fs::path tmp = root / "take.f32";
            std::ofstream(tmp, std::ios::binary).write(reinterpret_cast<const char*>(f.data()), std::streamsize(f.size() * 4));
            std::vector<uint8_t> none;
            try {
                const json r = made.run({{"op", "take"}, {"rate", rate}, {"channels", ch}, {"name", "take"}}, none, tmp);
                const fs::path orig = made.original(r["meta"]["hash"].get<std::string>());
                std::ifstream in(orig, std::ios::binary);
                good("flac-" + std::to_string(ch) + "ch-" + std::to_string(rate) + ".flac",
                     std::vector<uint8_t>(std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>()), rate, ch, frames);
            } catch (const std::exception& e) {
                expect(false, std::string("the app's FLAC encoder makes a take (") + e.what() + ")");
            }
        }
    }
    {
        // A float file with NaN and infinity in it (a damaged recording): imports, and plays them as silence.
        auto w = wav(32, true, 2, 48000, 4800);
        const float odd[3] = {NAN, INFINITY, -INFINITY};
        for (int k = 0; k < 30; ++k) std::memcpy(w.data() + w.size() - 4 * size_t(1 + k * 37), &odd[k % 3], 4);
        good("nan-and-infinity.wav", w, 48000, 2, 4800);
    }
    const size_t wholeCount = cases.size();

    // ---- Broken and odd: each whole file cut short and with bytes flipped; then oddities of their own ----
    std::mt19937 rnd(12);
    for (size_t k = 0; k < wholeCount; ++k) {
        const Case c = cases[k];
        if (c.bytes.size() > 4u << 20) continue;  // the long one: its cuts say nothing new
        for (size_t cut : {size_t(0), size_t(3), size_t(12), size_t(44), c.bytes.size() / 2, c.bytes.size() - 1})
            if (cut < c.bytes.size())
                cases.push_back({c.name + ".cut" + std::to_string(cut), std::vector<uint8_t>(c.bytes.begin(), c.bytes.begin() + long(cut))});
        for (int f = 0; f < 3; ++f) {
            std::vector<uint8_t> b = c.bytes;
            const size_t n = 1 + rnd() % 16;
            for (size_t i = 0; i < n; ++i) b[rnd() % std::min<size_t>(b.size(), f == 0 ? 128 : b.size())] ^= uint8_t(1 + rnd() % 255);
            cases.push_back({c.name + ".flip" + std::to_string(f), std::move(b)});
        }
    }
    cases.push_back({"zero-length-data.wav", wav(16, false, 2, 48000, 0)});
    cases.push_back({"size-lie.wav", wav(16, false, 2, 48000, 4800, {.sizeLie = true})});
    {
        auto w = wav(16, false, 2, 48000, 4800);
        w[22] = 0, w[23] = 0;  // 0 channels
        cases.push_back({"zero-channels.wav", w});
        w = wav(16, false, 2, 48000, 4800);
        for (int i = 24; i < 28; ++i) w[size_t(i)] = 0;  // rate 0
        cases.push_back({"zero-rate.wav", w});
        w = wav(16, false, 2, 48000, 4800);
        w[34] = 13;  // 13-bit samples
        cases.push_back({"13-bit.wav", w});
        w = wav(16, false, 2, 48000, 4800);
        w[22] = 0xFF, w[23] = 0xFF;  // 65535 channels
        cases.push_back({"65535-channels.wav", w});
        w = wav(16, false, 2, 48000, 4800);
        w[20] = 0x55;  // an MP3-in-WAV format tag
        cases.push_back({"mp3-in-wav.wav", w});
    }
    {
        B o;
        o.tag("RIFF"), o.le(4, 4), o.tag("WAVE");
        cases.push_back({"header-only.wav", o.b});
        B f;
        f.tag("FORM"), f.be(4, 4), f.tag("AIFF");
        cases.push_back({"header-only.aif", f.b});
        B flac;
        flac.tag("fLaC");
        cases.push_back({"magic-only.flac", flac.b});
        // MP3: an ID3 tag with a size past the file, and frame headers over noise.
        B mp3;
        mp3.raw("ID3", 3), mp3.b.push_back(4), mp3.b.push_back(0), mp3.b.push_back(0), mp3.be(0x7F7F7F7F, 4);
        cases.push_back({"id3-only.mp3", mp3.b});
        B frames;
        for (int i = 0; i < 400; ++i) {
            frames.b.push_back(0xFF), frames.b.push_back(0xFB), frames.b.push_back(uint8_t(0x90 | (rnd() % 16))), frames.b.push_back(0x64);
            for (int k = 0; k < 413; ++k) frames.b.push_back(uint8_t(rnd()));
        }
        cases.push_back({"frames-over-noise.mp3", frames.b});
        B m4a;
        m4a.be(20, 4), m4a.tag("ftyp"), m4a.tag("M4A "), m4a.be(0, 4), m4a.tag("isom");
        m4a.be(8, 4), m4a.tag("mdat");
        cases.push_back({"empty-boxes.m4a", m4a.b});
        std::vector<uint8_t> noise(100000);
        for (auto& x : noise) x = uint8_t(rnd());
        cases.push_back({"noise.wav", noise});
        cases.push_back({"zeros.aif", std::vector<uint8_t>(100000, 0)});
    }

    // ---- One process per file ----
    int whole = 0, wholeOk = 0, failedWithReason = 0, imported = 0, problems = 0;
    std::string wholeBad, problemList;
    double slowest = 0;
    std::string slowestName;
    std::vector<std::string> list;
    for (size_t i = 0; i < cases.size(); ++i) {
        const Case& c = cases[i];
        const fs::path f = root / "corpus" / c.name;
        std::ofstream(f, std::ios::binary).write(reinterpret_cast<const char*>(c.bytes.data()), std::streamsize(c.bytes.size()));
        list.push_back(f.string());
        const fs::path out = root / ("out" + std::to_string(i) + ".json");
        const auto t0 = std::chrono::steady_clock::now();
        const std::string why = spawnChild(argv[0], {"--one", (root / "store").string(), f.string(), out.string()}, 30);
        const double secs = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        if (secs > slowest) slowest = secs, slowestName = c.name;
        json r;
        if (why.empty()) {
            try {
                r = json::parse(std::ifstream(out));
            } catch (...) {
                r = {{"error", ""}};
            }
        }
        if (!why.empty()) {
            ++problems, problemList += "\n       " + c.name + ": " + why;
            continue;
        }
        const bool ok = !r.contains("error");
        if (ok && c.whole && !r.value("finite", true)) ++problems, problemList += "\n       " + c.name + ": samples that aren't numbers";
        if (!ok && r["error"].get<std::string>().empty()) ++problems, problemList += "\n       " + c.name + ": failed without a reason";
        else if (!ok) ++failedWithReason;
        else ++imported;
        if (c.whole) {
            ++whole;
            const json m = ok ? r["meta"] : json::object();
            const double peak = r.value("peak", 0.0);
            const int64_t want48 = int64_t(std::llround(double(c.frames) * 48000.0 / c.rate));
            const int64_t floats = r.value("floats", int64_t(0));
            const bool right = ok && m.value("rate", 0) == c.rate && m.value("channels", 0) == c.channels && m.value("frames", int64_t(0)) == c.frames &&
                               std::llabs(floats / c.channels - want48) <= 64 && peak > 0.45 && peak < 0.56;
            if (right) ++wholeOk;
            else
                wholeBad += "\n       " + c.name + ": " +
                            (ok ? "rate " + std::to_string(m.value("rate", 0)) + ", " + std::to_string(m.value("channels", 0)) + " ch, " +
                                      std::to_string(m.value("frames", int64_t(0))) + " frames, " + std::to_string(floats / std::max(1, c.channels)) +
                                      " at 48 kHz, peak " + std::to_string(peak)
                                : r["error"].get<std::string>());
        } else if (ok) {
            // A broken file that imports must decode to something finite.
            if (!r.value("finite", true)) ++problems, problemList += "\n       " + c.name + ": imported with samples that aren't numbers";
        }
    }
    expect(wholeOk == whole, std::to_string(wholeOk) + " of " + std::to_string(whole) +
                                 " whole files of odd formats import with their rate, channels, length and sound" + wholeBad);
    expect(problems == 0, std::to_string(cases.size() - size_t(whole)) + " broken and odd files: " + std::to_string(imported - wholeOk) +
                              " import, " + std::to_string(failedWithReason) + " fail with a reason, none crash or hang" + problemList);
    std::printf("     slowest: %s, %.2f s\n", slowestName.c_str(), slowest);
    {  // a file that can't be played leaves no copy in originals/ (each kept original has its decoded sound)
        int orphans = 0;
        std::error_code ec;
        for (fs::directory_iterator it(root / "store" / "originals", ec), end; !ec && it != end; it.increment(ec))
            if (!fs::exists(root / "store" / "cache" / (it->path().filename().string() + "@48000.f32"), ec)) ++orphans;
        expect(orphans == 0, "no copy is kept of a file that failed to import (" + std::to_string(orphans) + " left)");
    }

    // ---- All of them in one import, in a row ----
    {
        std::ofstream l(root / "list.txt");
        for (const auto& f : list) l << f << "\n";
    }
    const fs::path out = root / "batch.json";
    const std::string why = spawnChild(argv[0], {"--batch", (root / "store2").string(), (root / "list.txt").string(), out.string()}, 300);
    int batchGood = 0;
    if (why.empty()) {
        const json r = json::parse(std::ifstream(out));
        for (size_t i = 0; i < cases.size() && i < r.size(); ++i)
            if (cases[i].whole && !r[i].contains("error")) ++batchGood;
    }
    expect(why.empty() && batchGood == whole, "all " + std::to_string(cases.size()) + " in one import, in a row: every good one still comes in (" +
                                                  std::to_string(batchGood) + " of " + std::to_string(whole) + (why.empty() ? "" : ", " + why) + ")");

    if (!keep) fs::remove_all(root);
    else std::printf("     kept in %s\n", root.string().c_str());
    std::printf("     %zu files, %.1f s\n", cases.size(), std::chrono::duration<double>(std::chrono::steady_clock::now() - began).count());
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
