// The native engine while the person edits (optimization round 2, 2026-12-01): a 100-track, 5,000-clip project of
// long files played from disk, a new snapshot every 30 ms (an edit), the output pulling 256 frames at its real pace.
//
//   native-edit-bench [tracks] [clips per track] [seconds] [files]
//
// Lines:
//   message   the nativeSong message's own cost before the engine sees it (JSON parse + base64 of the snapshot)
//   setSong   NativeEngine::setSong per edit on the main thread (parse, copy, plan, prepare, publish)
//   render    the output's 256-frame cycles: steady, then while editing (median, 99th percentile, worst), disk misses
//   idle      the process's CPU while stopped and while playing with no edits (the pager, publisher, link and warp threads)
//   hash      the samples of 4 s played from 0 once every page is in (the same project gives the same hash)
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>
#include <thread>
#include <unistd.h>
#include <vector>

#include <nlohmann/json.hpp>
#include <sys/resource.h>

#include "NativeEngine.h"
#include "Util.h"

using namespace bridge;

namespace {

using clk = std::chrono::steady_clock;
double msSince(clk::time_point t0) { return std::chrono::duration<double, std::milli>(clk::now() - t0).count(); }
double cpuMs() {
    rusage u{};
    getrusage(RUSAGE_SELF, &u);
    return double(u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1000.0 + double(u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1000.0;
}

// Linux: each thread's CPU time (ms) by thread id, to say which thread an idle or playing figure belongs to.
// Threads in the order they were made: main, publisher, link, pager, stream workers and loaders, then the output.
std::vector<std::pair<int, double>> threadCpu() {
    std::vector<std::pair<int, double>> out;
#ifdef __linux__
    std::error_code ec;
    for (const auto& e : std::filesystem::directory_iterator("/proc/self/task", ec)) {
        std::FILE* f = std::fopen((e.path() / "schedstat").c_str(), "r");
        if (!f) continue;
        unsigned long long ns = 0;
        if (std::fscanf(f, "%llu", &ns) == 1) out.push_back({std::atoi(e.path().filename().c_str()), double(ns) / 1e6});
        std::fclose(f);
    }
    std::sort(out.begin(), out.end());
#endif
    return out;
}
void threadsSince(const char* name, const std::vector<std::pair<int, double>>& a, double wallMs) {
    const auto b = threadCpu();
    if (b.empty()) return;
    std::printf("%-16s", name);
    for (std::size_t i = 0; i < b.size(); ++i) {
        double was = 0;
        for (const auto& [id, ms] : a)
            if (id == b[i].first) was = ms;
        const double pc = 100.0 * (b[i].second - was) / wallMs;
        if (pc >= 0.05) std::printf(" #%zu %.2f%%", i, pc);
    }
    std::printf("  (threads by creation order, %% of a core)\n");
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

// `tracks` tracks of `per` clips each over `seconds`, clip k of track t from file (t + k) % files; lanes on every
// third track, a gain line on every fifth clip, two returns. `nudge`: that clip is 64 frames longer (an edit).
std::vector<uint8_t> song(int tracks, int per, double seconds, int files, int64_t fileFrames, int nudge) {
    Bytes s;
    s.b = {'E', 'S', 'N', '1'};
    s.put(uint16_t(1)), s.put(uint16_t(0));
    Bytes f;
    f.put(uint32_t(tracks + 2)), f.put(uint32_t(tracks * per));
    record(s, 1, f);
    const int64_t total = int64_t(seconds * 48000), len = std::max<int64_t>(256, total / per);
    uint32_t x = 12345;
    auto rnd = [&] { x ^= x << 13, x ^= x >> 17, x ^= x << 5; return x; };
    for (int t = 0; t < tracks + 2; ++t) {
        f = {};
        f.put(uint32_t(t)), f.put(0.05f + 0.01f * float(t % 7)), f.put(float(t % 5 - 2) * 0.3f), f.put(uint8_t(0)), f.put(uint8_t(0)), f.put(int32_t(-1));
        record(s, 2, f);
        if (t >= tracks) {
            f = {};
            f.put(uint32_t(t)), f.put(uint32_t(t - tracks));
            record(s, 4, f);
            continue;
        }
        if (t % 2) {
            f = {};
            f.put(uint32_t(t)), f.put(uint32_t(0)), f.put(0.1f), f.put(uint8_t(0));
            record(s, 5, f);
        }
        if (t % 3 == 0)
            for (uint8_t kind = 0; kind < 2; ++kind) {
                f = {};
                f.put(int32_t(t)), f.put(kind), f.put(uint32_t(total / 24000 + 1));
                for (int64_t at = 0; at <= total; at += 24000)
                    f.put(double(at)), f.put(kind ? float(rnd() % 200) / 100.0f - 1.0f : 0.5f + 0.3f * float(rnd() % 100) / 100.0f);
                record(s, 7, f);
            }
    }
    f = {};
    f.put(1.0f);
    record(s, 8, f);
    int env = 0;
    for (int t = 0; t < tracks; ++t)
        for (int k = 0; k < per; ++k) {
            const int64_t start = k * len, length = len + (t * per + k == nudge ? 64 : 0);
            int e = -1;
            if (k % 5 == 0) {
                Bytes g;
                g.put(uint32_t(3));
                for (int p = 0; p < 3; ++p) g.put(double(start + p * len / 2)), g.put(float(rnd() % 120) / 10.0f - 9.0f);
                record(s, 10, g);
                e = env++;
            }
            f = {};
            f.put(int32_t(t)), f.put(double(start)), f.put(double(length)), f.put(int32_t((t + k) % files));
            f.put(double(rnd() % uint32_t(std::max<int64_t>(1, fileFrames - len - 64)))), f.put(int32_t(-1));
            f.put(0.5f + float(rnd() % 100) / 100.0f), f.put(int32_t(std::min<int64_t>(len / 4, 480))), f.put(int32_t(std::min<int64_t>(len / 4, 960)));
            f.put(0.0f), f.put(0.0f), f.put(double(k)), f.put(int32_t(e)), f.put(uint8_t(0)), f.put(int32_t(-1)), f.put(0.0);
            record(s, 11, f);
        }
    return s.b;
}

void wav(const fs::path& file, int64_t frames, int which) {
    std::vector<int16_t> pcm(std::size_t(frames) * 2);
    for (int64_t i = 0; i < frames; ++i) {
        pcm[std::size_t(2 * i)] = int16_t(6000 * std::sin(double(i) * (0.02 + 0.003 * which)));
        pcm[std::size_t(2 * i + 1)] = int16_t(6000 * std::sin(double(i) * (0.031 + 0.002 * which)));
    }
    std::FILE* w = std::fopen(file.c_str(), "wb");
    const uint32_t data = uint32_t(pcm.size() * 2), riff = 36 + data, fmt = 16, rate = 48000, bps = 48000 * 4;
    const uint16_t pcmFmt = 1, ch = 2, align = 4, bits = 16;
    std::fwrite("RIFF", 1, 4, w), std::fwrite(&riff, 4, 1, w), std::fwrite("WAVEfmt ", 1, 8, w), std::fwrite(&fmt, 4, 1, w);
    std::fwrite(&pcmFmt, 2, 1, w), std::fwrite(&ch, 2, 1, w), std::fwrite(&rate, 4, 1, w), std::fwrite(&bps, 4, 1, w);
    std::fwrite(&align, 2, 1, w), std::fwrite(&bits, 2, 1, w), std::fwrite("data", 1, 4, w), std::fwrite(&data, 4, 1, w);
    std::fwrite(pcm.data(), 2, pcm.size(), w);
    std::fclose(w);
}

struct Stats {
    std::vector<double> us;
    void show(const char* name, uint32_t misses) {
        if (us.empty()) return;
        std::sort(us.begin(), us.end());
        std::printf("%-16s median %7.1f us  p99 %7.1f us  max %8.1f us  of %zu cycles, disk misses %u frames\n", name, us[us.size() / 2],
                    us[us.size() * 99 / 100], us.back(), us.size(), misses);
    }
};

}  // namespace

int main(int argc, char** argv) {
    const int tracks = argc > 1 ? std::atoi(argv[1]) : 100;
    const int per = argc > 2 ? std::atoi(argv[2]) : 50;
    const double seconds = argc > 3 ? std::atof(argv[3]) : 20;
    const int files = argc > 4 ? std::atoi(argv[4]) : 16;
    const int64_t fileFrames = 60 * 48000;
    const std::string dir = "/tmp/native-edit-bench-" + std::to_string(::getpid());
    fs::create_directories(dir);
    std::vector<std::string> hashes;
    std::vector<std::pair<int, std::string>> sources;
    for (int i = 0; i < files; ++i) {
        char h[65];
        std::snprintf(h, sizeof h, "%064d", i + 1);
        hashes.push_back(h);
        sources.push_back({i, h});
        wav(fs::path(dir) / (hashes.back() + ".wav"), fileFrames, i);
    }
    const double songSeconds = 300;
    const auto a = song(tracks, per, songSeconds, files, fileFrames, -1);
    const auto b = song(tracks, per, songSeconds, files, fileFrames, tracks * per / 2);
    std::printf("%d tracks, %d clips, %d files of 60 s from disk, snapshot %zu bytes\n", tracks, tracks * per, files, a.size());

    {  // the message as the page sends it
        nlohmann::json msg = {{"t", "nativeSong"}, {"snap", base64Encode(a)}};
        msg["sources"] = nlohmann::json::array();
        for (const auto& [id, h] : sources) msg["sources"].push_back({id, h});
        const std::string text = msg.dump();
        double best = 1e30, bestJson = 1e30, best64 = 1e30;
        std::size_t got = 0;
        for (int i = 0; i < 10; ++i) {
            const auto t0 = clk::now();
            const auto parsed = nlohmann::json::parse(text);
            const double j = msSince(t0);
            std::vector<uint8_t> bytes;
            const auto t1 = clk::now();
            base64Decode(parsed["snap"].get<std::string>(), bytes);
            best64 = std::min(best64, msSince(t1));
            bestJson = std::min(bestJson, j);
            best = std::min(best, msSince(t0));
            got = bytes.size();
        }
        std::printf("%-16s %7.2f ms for %zu bytes of JSON (%zu of snapshot): JSON parse %.2f ms, base64 %.2f ms\n", "message", best,
                    text.size(), got, bestJson, best64);
    }

    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) -> fs::path { return fs::path(dir) / (h + ".wav"); }), fs::path(dir) / "cache");
    {
        const auto t0 = clk::now();
        engine.setSong(a, sources);
        std::printf("%-16s %7.2f ms (the first: every file looked for)\n", "setSong", msSince(t0));
        for (int i = 0; i < 3000 && engine.held() < std::size_t(files); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
        std::printf("%-16s %7.0f ms to decode %d files into the cache (%zu held)\n", "open", msSince(t0), files, engine.held());
    }
    engine.setTempo(120, 4, 4);

    // The output: 256 frames every 5.33 ms.
    std::atomic<int> phase{0};  // 1 steady, 2 editing, 3 hashing
    std::atomic<bool> quit{false};
    Stats steady, editing;
    uint64_t hash = 1469598103934665603ull;
    int64_t hashed = 0;
    std::thread out([&] {
        float l[256], r[256];
        auto next = clk::now();
        while (!quit.load(std::memory_order_relaxed)) {
            const int ph = phase.load(std::memory_order_relaxed);
            const int64_t before = engine.position();
            const auto t0 = clk::now();
            engine.render(l, r, 256);
            const double us = msSince(t0) * 1000.0;
            if (ph == 1) steady.us.push_back(us);
            if (ph == 2) editing.us.push_back(us);
            if (ph == 3 && engine.position() > before && hashed < 4 * 48000) {
                for (int i = 0; i < 256; ++i) {
                    uint32_t u;
                    std::memcpy(&u, l + i, 4), hash = (hash ^ u) * 1099511628211ull;
                    std::memcpy(&u, r + i, 4), hash = (hash ^ u) * 1099511628211ull;
                }
                hashed += 256;
            }
            next += std::chrono::microseconds(5333);
            std::this_thread::sleep_until(next);
        }
    });

    // Stopped: what the engine's own threads cost with the project open.
    {
        std::this_thread::sleep_for(std::chrono::milliseconds(300));
        const double c0 = cpuMs();
        const auto th = threadCpu();
        const auto t0 = clk::now();
        std::this_thread::sleep_for(std::chrono::seconds(2));
        std::printf("%-16s %7.2f%% of a core, stopped (the output's cycles included)\n", "idle", 100.0 * (cpuMs() - c0) / msSince(t0));
        threadsSince("idle threads", th, msSince(t0));
    }
    (void)daw::Player::takeDiskMisses();
    engine.play(0);
    std::this_thread::sleep_for(std::chrono::seconds(1));
    {
        phase = 1;
        const double c0 = cpuMs();
        const auto th = threadCpu();
        const auto t0 = clk::now();
        std::this_thread::sleep_for(std::chrono::duration<double>(seconds / 2));
        phase = 0;
        std::printf("%-16s %7.2f%% of a core, playing\n", "playing", 100.0 * (cpuMs() - c0) / msSince(t0));
        threadsSince("playing threads", th, msSince(t0));
    }
    const uint32_t missSteady = daw::Player::takeDiskMisses();
    {
        phase = 2;
        std::vector<double> ms;
        const double c0 = cpuMs();
        const auto t0 = clk::now();
        for (int i = 0; msSince(t0) < seconds * 1000.0; ++i) {
            const auto e0 = clk::now();
            engine.setSong(i % 2 ? a : b, sources);
            ms.push_back(msSince(e0));
            (void)engine.take();  // as the app's timer: retired songs are freed here
            std::this_thread::sleep_for(std::chrono::milliseconds(30));
        }
        phase = 0;
        std::sort(ms.begin(), ms.end());
        std::printf("%-16s median %7.2f ms  p99 %7.2f ms  max %7.2f ms  over %zu edits (one every 30 ms)\n", "setSong", ms[ms.size() / 2],
                    ms[ms.size() * 99 / 100], ms.back(), ms.size());
        std::printf("%-16s %7.2f%% of a core, playing and editing\n", "editing", 100.0 * (cpuMs() - c0) / msSince(t0));
    }
    const uint32_t missEditing = daw::Player::takeDiskMisses();
    engine.stop();
    std::this_thread::sleep_for(std::chrono::milliseconds(200));
    engine.setSong(a, sources);
    phase = 3;  // before play: a stopped engine's position doesn't move, so only blocks after play(0) are hashed
    engine.play(0);
    std::this_thread::sleep_for(std::chrono::seconds(6));
    phase = 0;
    const uint32_t missHash = daw::Player::takeDiskMisses();
    quit = true;
    out.join();
    steady.show("render steady", missSteady);
    editing.show("render editing", missEditing);
    std::printf("hash %016llx over %lld frames from 0 (%u disk misses: with any, the hash isn't the song's)\n", static_cast<unsigned long long>(hash),
                static_cast<long long>(hashed), missHash);
    fs::remove_all(dir);
    return 0;
}
