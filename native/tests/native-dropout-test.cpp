// Edits while playing at a 64-sample buffer, expecting no dropouts (rec 21, from Live's and Logic's release notes:
// "editing while playing no longer causes dropouts at small buffer sizes"). The native engine plays a project of
// 16 audio tracks, 4 of them through Test Delay chains, a MIDI track into Test Synth and Main through Test Gain,
// pulled 64 frames at a time by an output, while edits land every 20-60 ms: clips moved and added (a new
// snapshot), faders and pans dragged (live controls), plug-in parameters turned, the focus moved. It counts:
//
//   overloads  output cycles whose render took longer than the cycle (the output's own count)
//   late       plug-in returns that weren't back in time (NativeEngine::dropouts: those quanta played dry)
//   disk       frames of streamed files heard silent (Player::takeDiskMisses)
//   render     each cycle's render time: median, 99th percentile and worst, against the 1.33 ms a cycle has
//
// and expects 0, 0, 0. The output is the null clock (NativeOut's real-time thread with no device, as the headless
// host and CI use: the engine's simulated clock), so it runs anywhere; on a Mac NATIVE_OUT_DEVICE=1 plays through
// the real output instead (its overloads are Core Audio's). On a shared Linux container the scheduler alone can
// make a 1.33 ms cycle late: run it on the Mac Studio for the number that counts (docs/dev/bridge.md).
//
//   native-dropout-test [seconds] [buffer]      about 15 s (10 s of edits)
#include <unistd.h>
#include <cstdlib>
#include <cstring>
#include <random>

#include "NativeOut.h"
#include "esn1.h"
#include "native-test-util.h"
#include "daw/player.h"

using namespace bridge;
using ntest::expect;

int main(int argc, char** argv) {
    const int seconds = argc > 1 ? std::max(1, std::atoi(argv[1])) : 10;
    const int buffer = argc > 2 ? std::max(16, std::atoi(argv[2])) : 64;
    constexpr int kRate = 48000;
    const fs::path dir = fs::temp_directory_path() / ("native-dropout-test-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    // Three 20 s files (held in memory: under 30 s) and one 40 s file (played from disk, through the pager).
    std::vector<std::pair<int, std::string>> sources;
    std::map<std::string, fs::path> files;
    for (int k = 0; k < 4; ++k) {
        const std::string hash = std::string(63, 'a') + char('0' + k);
        const fs::path f = dir / ("f" + std::to_string(k) + ".wav");
        esn1::writeBytes(f.string(), esn1::sineWav(kRate, 2, (k == 3 ? 40 : 20) * kRate, 110.0 * (k + 1)));
        files[hash] = f;
        sources.push_back({k, hash});
    }
    std::mt19937 rnd(21);
    const auto r = [&](int64_t n) { return n > 0 ? int64_t(rnd() % uint64_t(n)) : 0; };

    esn1::Song song;
    song.tracks.resize(17);
    for (int t = 0; t < 16; ++t) {
        song.tracks[std::size_t(t)].gain = 0.2f;
        if (t < 4) song.tracks[std::size_t(t)].link = t;
        for (int c = 0; c < 6; ++c) {
            esn1::Clip clip;
            clip.track = t, clip.source = int(r(4)), clip.start = double(r(30 * kRate)), clip.length = double(kRate + r(8 * kRate));
            clip.offset = double(r(4 * kRate)), clip.fadeIn = 480, clip.fadeOut = 480;
            song.clips.push_back(clip);
        }
    }
    song.tracks[16].link = 4;  // the MIDI track
    for (int i = 0; i < 400; ++i) song.notes.push_back({16, double(i * 4800), 3000.0, 48 + int(r(24)), 90, true});
    song.masterLink = 5;

    const auto toPage = [](std::vector<uint8_t>) {};
    std::vector<std::shared_ptr<Chain>> chains;
    std::vector<std::shared_ptr<Plugin>> plugs;
    for (int k = 0; k < 6; ++k) {
        const std::string id = k < 4 ? "Test:Bridge:Delay:1" : k == 4 ? "Test:Bridge:Synth:1" : "Test:Bridge:Gain:1";
        auto p = ntest::testPlugin(id, kRate);
        plugs.push_back(p);
        auto c = std::make_shared<Chain>(k + 1, kRate, toPage);
        c->setSlots({ntest::slotOf(p, id)});
        c->refreshLatency();
        chains.push_back(c);
    }
    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) { auto it = files.find(h); return it == files.end() ? fs::path() : it->second; }),
                        dir / "cache");
    std::vector<std::pair<int, std::shared_ptr<Chain>>> links;
    for (int k = 0; k < 6; ++k) links.push_back({k, chains[std::size_t(k)]});
    engine.setLinks(links);
    engine.setTempo(120, 4, 4);
    engine.setSong(song.bytes(), sources);
    const bool decoded = ntest::waitHeld(engine, 4, 20000);
    expect(decoded, "the files are decoded (" + std::to_string(engine.held()) + " of 4)");

    // The output: render timed per cycle.
    const bool device = std::getenv("NATIVE_OUT_DEVICE") != nullptr;
    auto out = NativeOut::make(!device, kRate);
    out->setBuffer(buffer);
    std::vector<double> times, cpu;  // wall and the audio thread's own CPU time per cycle
    cpu.reserve(size_t(seconds + 8) * kRate / size_t(buffer) + 1024);
    times.reserve(size_t(seconds + 8) * kRate / size_t(buffer) + 1024);
    std::atomic<bool> timing{false};
    std::atomic<long> cycles{0};
    std::string error;
    engine.setHostRate(out->hostRate());
    const bool started = out->start([&](float* l, float* rr, int n, uint64_t host) {
        const auto t0 = std::chrono::steady_clock::now();
        const double c0 = threadCpuMs();
        engine.render(l, rr, n, host);
        const double ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - t0).count();
        if (timing.load(std::memory_order_relaxed) && times.size() < times.capacity()) times.push_back(ms), cpu.push_back(threadCpuMs() - c0);
        cycles.fetch_add(1, std::memory_order_relaxed);
    }, error);
    expect(started, "the output starts (" + out->info().device + (error.empty() ? "" : ", " + error) + ")");
    if (!started) return ntest::finish();
    std::printf("     %s, %d frames a cycle (%.2f ms) at %d Hz\n", out->info().device.c_str(), out->info().buffer, 1000.0 * out->info().buffer / kRate, kRate);

    engine.play(0);
    ntest::sleepMs(1500);  // the cue and the chains' first blocks (warm-up isn't a dropout)
    (void)daw::Player::takeDiskMisses();
    const long over0 = out->overloads();
    const int late0 = engine.dropouts();
    timing = true;
    int edits[5] = {};
    const auto t0 = std::chrono::steady_clock::now();
    while (std::chrono::steady_clock::now() - t0 < std::chrono::seconds(seconds)) {
        const int what = int(r(5));
        ++edits[what];
        switch (what) {
            case 0: {  // a clip moved or trimmed
                auto& c = song.clips[std::size_t(r(int64_t(song.clips.size())))];
                c.start = std::max(0.0, c.start + double(r(kRate) - kRate / 2));
                c.length = std::max(4800.0, c.length + double(r(kRate) - kRate / 2));
                song.notes[std::size_t(r(int64_t(song.notes.size())))].pitch = 48 + int(r(24));
                engine.setSong(song.bytes(), sources);
                break;
            }
            case 1: {  // a clip added near the playhead
                esn1::Clip clip;
                clip.track = int(r(16)), clip.source = int(r(4)), clip.start = double(engine.position() + r(kRate)), clip.length = double(kRate);
                song.clips.push_back(clip);
                engine.setSong(song.bytes(), sources);
                break;
            }
            case 2:  // a fader or pan dragged (several moves)
                for (int k = 0; k < 8; ++k) engine.live(int(r(17)), int(r(2)), float(r(1000)) / 1000.0f), ntest::sleepMs(3);
                break;
            case 3:  // a plug-in knob turned (Gain; Test Delay's latency stays)
                for (int k = 0; k < 8; ++k) plugs[std::size_t(r(4))]->setParam(0, 0.3f + float(r(400)) / 1000.0f), ntest::sleepMs(3);
                break;
            default:  // the person touches another track: its lead shortens (live edits)
                engine.setFocus(uint64_t(1) << r(6));
                break;
        }
        ntest::sleepMs(20 + int(r(40)));
    }
    timing = false;
    const long over = out->overloads() - over0;
    const int late = engine.dropouts() - late0;
    const uint32_t disk = daw::Player::takeDiskMisses();
    out->stop();
    engine.stop();

    std::vector<double> s = times;
    std::sort(s.begin(), s.end());
    const double budget = 1000.0 * buffer / kRate;
    const auto pct = [&](double p) { return s.empty() ? 0.0 : s[std::min(s.size() - 1, size_t(p * double(s.size())))]; };
    std::printf("     %d moves, %d clips added, %d fader runs, %d knob runs, %d focus changes over %d s\n", edits[0], edits[1], edits[2],
                edits[3], edits[4], seconds);
    std::printf("     render %zu cycles: median %.3f ms, 99%% %.3f ms, 99.9%% %.3f ms, worst %.3f ms (a cycle has %.3f ms)\n", s.size(),
                pct(0.5), pct(0.99), pct(0.999), s.empty() ? 0.0 : s.back(), budget);
    std::vector<double> c = cpu;
    std::sort(c.begin(), c.end());
    const long cpuOver = long(std::count_if(c.begin(), c.end(), [&](double x) { return x > budget; }));
    std::printf("     the audio thread's own CPU per cycle: median %.3f ms, worst %.3f ms; %ld cycles over the budget in CPU alone\n",
                c.empty() ? 0.0 : c[c.size() / 2], c.empty() ? 0.0 : c.back(), cpuOver);
    expect(!s.empty() && s.size() + 64 >= size_t(seconds) * kRate / size_t(buffer) * 9 / 10, "the output pulled every cycle");
    // An overload whose render didn't use the cycle's time in CPU was the scheduler (another process ran): said, and
    // failed only on a real device (NATIVE_OUT_DEVICE) or when the engine's own work took it.
    expect(cpuOver == 0, "no cycle's render work is longer than the cycle (" + std::to_string(cpuOver) + ")");
    if (over && !cpuOver && !device) std::printf("     note: %ld overloads with the render's own work in budget: the machine was busy (the scheduler)\n", over);
    else expect(over == 0, "no output overloads while editing (" + std::to_string(over) + ")");
    expect(late == 0, "no plug-in return late (" + std::to_string(late) + " quanta played dry)");
    expect(disk == 0, "no streamed page late (" + std::to_string(disk) + " frames)");
    expect(pct(0.999) < budget, "99.9% of renders fit the cycle");
    fs::remove_all(dir);
    return ntest::finish();
}
