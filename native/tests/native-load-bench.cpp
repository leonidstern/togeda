// Native playback under load (Leo 2026-11-08, "priority cpu thing must be
// best"): a heavy song — many tracks, each through Togeda Bridge's own chain
// of Test Delay and Test Gain doing real work per sample — played by the
// native engine for some seconds while every core is busy with other work at
// normal priority (as with a browser, a build and Mail open). Once with the
// old priorities (DAW_BRIDGE_RT=0: no time constraints, no workgroups) and
// once with rt/AudioPriority.h and rt/Realtime.h on. One line per run:
//
// - dropouts: plug-in returns not back in time, so a track played dry
//   (the gaps a listener hears);
// - late I/O cycles: the output's pull more than 2 ms after it was due;
// - overruns: a render that took longer than its cycle.
//
//   native-load-bench [seconds] [tracks] [load]        (DAW_BRIDGE_TEST_LOAD)
//   NATIVE_OUT_DEVICE=1 native-load-bench ...          (the Mac's real output)
#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <deque>
#include <functional>
#include <mutex>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <unistd.h>
#include <vector>

#include "Host.h"
#include "NativeEngine.h"
#include "NativeOut.h"
#include "Realtime.h"
#include "RemoteHost.h"
#include "Util.h"

using namespace bridge;

namespace {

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

// `tracks` tracks, track k on link k, each one clip of the whole file from 0.
std::vector<uint8_t> song(int tracks, double length) {
    Bytes s;
    s.b = {'E', 'S', 'N', '1'};
    s.put(uint16_t(1));
    s.put(uint16_t(0));
    Bytes f;
    f.put(uint32_t(tracks)), f.put(uint32_t(tracks));
    record(s, 1, f);
    for (int k = 0; k < tracks; ++k) {
        f = {};
        f.put(uint32_t(k)), f.put(0.1f), f.put(0.0f), f.put(uint8_t(0)), f.put(uint8_t(0)), f.put(int32_t(k));
        record(s, 2, f);
    }
    f = {};
    f.put(1.0f);
    record(s, 8, f);
    for (int k = 0; k < tracks; ++k) {
        f = {};
        f.put(int32_t(k)), f.put(0.0), f.put(length), f.put(int32_t(0)), f.put(0.0), f.put(int32_t(-1));
        f.put(1.0f), f.put(int32_t(64)), f.put(int32_t(64)), f.put(2.0f), f.put(0.0f), f.put(double(k));
        f.put(int32_t(-1)), f.put(uint8_t(0)), f.put(int32_t(-1)), f.put(0.0);
        record(s, 11, f);
    }
    return s.b;
}

int run(double seconds, int tracks, bool device) {
    constexpr int kRate = 48000;
    const int frames = int((seconds + 4) * kRate);
    // A 48 kHz stereo WAV: a sine.
    const std::string dir = "/tmp/native-load-bench-" + std::to_string(::getpid());
    fs::create_directories(dir);
    const fs::path file = fs::path(dir) / "sine.wav";
    {
        std::vector<int16_t> pcm(std::size_t(frames) * 2);
        for (int i = 0; i < frames; ++i) pcm[2 * i] = pcm[2 * i + 1] = int16_t(8000 * std::sin(i * 0.05));
        std::FILE* w = std::fopen(file.c_str(), "wb");
        const uint32_t data = uint32_t(pcm.size() * 2), riff = 36 + data, fmt = 16, rate = kRate, bps = kRate * 4;
        const uint16_t pcmFmt = 1, ch = 2, align = 4, bits = 16;
        std::fwrite("RIFF", 1, 4, w), std::fwrite(&riff, 4, 1, w), std::fwrite("WAVEfmt ", 1, 8, w), std::fwrite(&fmt, 4, 1, w);
        std::fwrite(&pcmFmt, 2, 1, w), std::fwrite(&ch, 2, 1, w), std::fwrite(&rate, 4, 1, w), std::fwrite(&bps, 4, 1, w);
        std::fwrite(&align, 2, 1, w), std::fwrite(&bits, 2, 1, w), std::fwrite("data", 1, 4, w), std::fwrite(&data, 4, 1, w);
        std::fwrite(pcm.data(), 2, pcm.size(), w);
        std::fclose(w);
    }
    const std::string hash(64, 'a');

    // NATIVE_BENCH_PROCESS=plugin|instance|together: the plug-ins in helper
    // processes (plugin_host/RemoteHost.h), this program being the helper.
    const char* oop = std::getenv("NATIVE_BENCH_PROCESS");
    std::unique_ptr<Host> host = makeTestHost();
    if (oop && std::string(oop) != "off") {
        setPluginProcess(std::string(oop) == "instance" ? PluginProcess::PerInstance
                         : std::string(oop) == "together" ? PluginProcess::Together
                                                          : PluginProcess::PerPlugin);
        host = makeRemoteHost(std::move(host), selfPath(), fs::temp_directory_path());
    } else {
        setPluginProcess(PluginProcess::Off);
    }
    const auto make = [&](const std::string& id, float param) {
        std::shared_ptr<Plugin> got;
        std::mutex m;
        std::condition_variable cv;
        bool done = false;
        host->create(id, kRate, 4096, [&](std::unique_ptr<Plugin> p, std::string) {
            std::lock_guard<std::mutex> lock(m);
            got = std::move(p);
            done = true;
            cv.notify_all();
        });
        {
            std::unique_lock<std::mutex> lock(m);
            cv.wait_for(lock, std::chrono::seconds(10), [&] { return done; });
        }
        auto slot = std::make_shared<Slot>();
        slot->key = id;
        slot->pluginId = id;
        slot->plugin = got;
        if (got) got->setParam(0, param);
        return slot;
    };
    std::vector<std::shared_ptr<Chain>> chains;
    std::vector<std::pair<int, std::shared_ptr<Chain>>> links;
    for (int k = 0; k < tracks; ++k) {
        auto c = std::make_shared<Chain>(k + 1, kRate, [](std::vector<uint8_t>) {});
        c->setSlots({make("Test:Bridge:Delay:1", 0.75f), make("Test:Bridge:Gain:1", 0.5f)});
        c->refreshLatency();
        chains.push_back(c);
        links.push_back({k, c});
    }
    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == hash ? file : fs::path(); }),
                        fs::path(dir) / "cache");
    engine.setLinks(links);
    engine.setSong(song(tracks, double(frames)), {{0, hash}});
    for (int i = 0; i < 400 && engine.held() == 0; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
    engine.setTempo(120, 4, 4);

    // The output: Core Audio's thread on a device, else the null clock (10 ms cycles).
    std::atomic<long> cycles{0}, late{0}, overruns{0};
    std::atomic<bool> counting{false};
    std::chrono::steady_clock::time_point last{};
    auto out = NativeOut::make(!device);
    std::string error;
    const bool started = out->start([&](float* l, float* r, int n, uint64_t) {
        const auto t0 = std::chrono::steady_clock::now();
        engine.render(l, r, n);
        const auto t1 = std::chrono::steady_clock::now();
        if (counting.load(std::memory_order_relaxed)) {
            const double cycle = double(n) / kRate;
            const double since = std::chrono::duration<double>(t0 - last).count();
            if (last.time_since_epoch().count() && since > cycle + 0.002) late.fetch_add(1, std::memory_order_relaxed);
            if (std::chrono::duration<double>(t1 - t0).count() > cycle) overruns.fetch_add(1, std::memory_order_relaxed);
            cycles.fetch_add(1, std::memory_order_relaxed);
        }
        last = t0;
    }, error);
    if (!started) {
        std::printf("the output didn't start: %s\n", error.c_str());
        return 1;
    }
    engine.play(0);
    std::this_thread::sleep_for(std::chrono::seconds(2));  // cueing and warm-up don't count

    // Every core busy at normal priority.
    std::atomic<bool> hog{true};
    std::vector<std::thread> hogs;
    const unsigned n = std::max(1u, std::thread::hardware_concurrency());
    for (unsigned i = 0; i < n; ++i)
        hogs.emplace_back([&] {
            volatile double x = 1;
            while (hog.load(std::memory_order_relaxed)) x = x * 1.0000001 + 1e-9;
        });
    const int drop0 = engine.dropouts();
    counting = true;
    std::this_thread::sleep_for(std::chrono::duration<double>(seconds));
    counting = false;
    const int drops = engine.dropouts() - drop0;
    hog = false;
    for (auto& t : hogs) t.join();
    engine.stop();
    out->stop();
    std::printf("%s, %u cores busy, %d tracks x 2 plug-ins (load %s), %.0f s on the %s: dropouts %d, late I/O cycles %ld, "
                "overruns %ld, of %ld cycles\n",
                RealtimeThread::enabled() ? "real-time + workgroups" : "old priorities        ", n, tracks,
                std::getenv("DAW_BRIDGE_TEST_LOAD") ? std::getenv("DAW_BRIDGE_TEST_LOAD") : "0", seconds,
                device ? "Mac's output" : "null clock", drops, late.load(), overruns.load(), cycles.load());
    fs::remove_all(dir);
    return 0;
}

}  // namespace

// The helper side (NATIVE_BENCH_PROCESS): plug-ins made here, a small main loop.
std::mutex gM;
std::condition_variable gCv;
std::deque<std::function<void()>> gQ;
bool gQuit = false;
void post(std::function<void()> f) {
    {
        std::lock_guard<std::mutex> l(gM);
        gQ.push_back(std::move(f));
    }
    gCv.notify_one();
}
void loop(const std::function<void(std::function<void()>)>& setQuit) {
    setQuit([] {
        std::lock_guard<std::mutex> l(gM);
        gQuit = true;
        gCv.notify_all();
    });
    for (;;) {
        std::function<void()> f;
        {
            std::unique_lock<std::mutex> l(gM);
            gCv.wait(l, [] { return gQuit || !gQ.empty(); });
            if (gQ.empty()) return;
            f = std::move(gQ.front());
            gQ.pop_front();
        }
        f();
    }
}

int main(int argc, char** argv) {
    if (int rc = 0; runPluginHelper(argc, argv, rc, {[](const std::string&, const fs::path&) { return makeTestHost(); }, post, loop, {}}))
        return rc;
    const double seconds = argc > 1 ? std::atof(argv[1]) : 15;
    const int tracks = argc > 2 ? std::atoi(argv[2]) : 16;
    if (argc > 3) setenv("DAW_BRIDGE_TEST_LOAD", argv[3], 1);
    else if (!std::getenv("DAW_BRIDGE_TEST_LOAD")) setenv("DAW_BRIDGE_TEST_LOAD", "300", 1);
    const bool device = std::getenv("NATIVE_OUT_DEVICE") != nullptr;
    // RealtimeThread::enabled() is read once per process: each mode is its own run.
    if (!std::getenv("NATIVE_BENCH_CHILD")) {
        // NATIVE_BENCH_MODES: which runs ("rt0,rt1" by default; "rt1,oop" compares plug-ins in and out of process).
        const char* m = std::getenv("NATIVE_BENCH_MODES");
        const std::string modes = m ? m : "rt0,rt1";
        std::vector<std::string> list;
        for (size_t a = 0; a <= modes.size();) {
            const size_t b = std::min(modes.find(',', a), modes.size());
            if (b > a) list.push_back(modes.substr(a, b - a));
            a = b + 1;
        }
        for (const std::string& mode : list) {
            const std::string env = mode == "rt0" ? "DAW_BRIDGE_RT=0 NATIVE_BENCH_PROCESS=off"
                                    : mode == "rt1" ? "DAW_BRIDGE_RT=1 NATIVE_BENCH_PROCESS=off"
                                    : mode == "oop" ? "DAW_BRIDGE_RT=1 NATIVE_BENCH_PROCESS=plugin"
                                    : mode == "oop-instance" ? "DAW_BRIDGE_RT=1 NATIVE_BENCH_PROCESS=instance"
                                                             : "";
            if (env.empty()) continue;
            std::printf("[%s]\n", mode.c_str());
            std::fflush(stdout);
            std::string cmd = "NATIVE_BENCH_CHILD=1 " + env + " \"" + argv[0] + "\" " + std::to_string(seconds) + " " +
                              std::to_string(tracks);
            if (std::system(cmd.c_str()) != 0) return 1;
        }
        return 0;
    }
    return run(seconds, tracks, device);
}
