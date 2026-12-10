// Plug-ins in their own process (plugin_host/RemoteHost.h), without a window or a
// page: this program is both the bridge's side and the helper.
//
// - The test plug-ins give the same samples in a helper as in this process
//   (Test Delay ×1.5, then Test Gain ×0.5), block after block.
// - Parameters, state, latency changes and presets cross over.
// - A helper that crashes (DAW_BRIDGE_TEST_CRASH, set for the helper only)
//   makes the instance fail its blocks at once while this process goes on,
//   and a new instance works again.
// - The round trip per block, in and out of process (median and worst).
//
//   remote-host-test [blocks]
#include <fstream>
#include <unistd.h>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <deque>
#include <functional>
#include <mutex>
#include <thread>
#include <vector>

#include "Host.h"
#include "RemoteHost.h"
#include "Util.h"

using namespace bridge;


namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

// A tiny main loop for the helper side.
std::mutex gMutex;
std::condition_variable gCv;
std::deque<std::function<void()>> gQueue;
bool gQuit = false;
void post(std::function<void()> fn) {
    {
        std::lock_guard<std::mutex> lock(gMutex);
        gQueue.push_back(std::move(fn));
    }
    gCv.notify_one();
}
void loop(const std::function<void(std::function<void()>)>& setQuit) {
    setQuit([] {
        std::lock_guard<std::mutex> lock(gMutex);
        gQuit = true;
        gCv.notify_all();
    });
    for (;;) {
        std::function<void()> fn;
        {
            std::unique_lock<std::mutex> lock(gMutex);
            gCv.wait(lock, [] { return gQuit || !gQueue.empty(); });
            if (gQueue.empty()) return;
            fn = std::move(gQueue.front());
            gQueue.pop_front();
        }
        fn();
    }
}

std::unique_ptr<Plugin> make(Host& host, const std::string& id) {
    std::mutex m;
    std::condition_variable cv;
    bool done = false;
    std::unique_ptr<Plugin> out;
    std::string error;
    host.create(id, 48000, 512, [&](std::unique_ptr<Plugin> p, std::string e) {
        std::lock_guard<std::mutex> lock(m);
        out = std::move(p);
        error = e;
        done = true;
        cv.notify_all();
    });
    std::unique_lock<std::mutex> lock(m);
    cv.wait_for(lock, std::chrono::seconds(10), [&] { return done; });
    if (!out) std::printf("     (%s: %s)\n", id.c_str(), error.c_str());
    return out;
}

double ms(std::chrono::steady_clock::duration d) { return std::chrono::duration<double, std::milli>(d).count(); }

}  // namespace

int main(int argc, char** argv) {
    if (int rc = 0; runPluginHelper(argc, argv, rc, {[](const std::string&, const fs::path&) { return makeTestHost(); }, post, loop, {}}))
        return rc;
    const int blocks = argc > 1 ? std::atoi(argv[1]) : 2000;
    const fs::path data = fs::temp_directory_path() / "remote-host-test";
    fs::create_directories(data);
    auto local = makeTestHost();
    auto remote = makeRemoteHost(makeTestHost(), selfPath(), data);
    setPluginProcess(PluginProcess::PerPlugin);

    auto inDelay = make(*local, "Test:Bridge:Delay:1"), inGain = make(*local, "Test:Bridge:Gain:1");
    auto outDelay = make(*remote, "Test:Bridge:Delay:1"), outGain = make(*remote, "Test:Bridge:Gain:1");
    expect(outDelay && outGain, "test plug-ins made in a helper");
    if (!outDelay || !outGain) return 1;
    expect(outDelay->latency() == 1000, "latency comes across (" + std::to_string(outDelay->latency()) + ")");

    for (Plugin* p : {inDelay.get(), outDelay.get()}) p->setParam(0, 0.75f);  // ×1.5
    for (Plugin* p : {inGain.get(), outGain.get()}) p->setParam(0, 0.25f);   // ×0.5
    float v = 0;
    std::string text;
    expect(outGain->paramValue(0, v, text) && std::fabs(v - 0.25f) < 1e-6 && text == "0.50x", "parameter value and text (" + text + ")");
    expect(outDelay->params().size() == 2, "parameter list");

    // Same samples in and out of process, every block.
    const int frames = 128;
    std::vector<float> a[2], b[2];
    double worst = 0;
    std::vector<double> inT, outT;
    BlockTime t;
    t.playing = true;
    uint32_t seed = 1;
    for (int n = 0; n < blocks; ++n) {
        for (int c = 0; c < 2; ++c) {
            a[c].resize(frames);
            for (auto& x : a[c]) x = float((seed = seed * 1664525u + 1013904223u) >> 8) / float(1 << 24) - 0.5f;
            b[c] = a[c];
        }
        const auto t0 = std::chrono::steady_clock::now();
        bool ok = inDelay->process(a[0].data(), a[1].data(), frames, t) && inGain->process(a[0].data(), a[1].data(), frames, t);
        const auto t1 = std::chrono::steady_clock::now();
        ok = ok && outDelay->process(b[0].data(), b[1].data(), frames, t) && outGain->process(b[0].data(), b[1].data(), frames, t);
        const auto t2 = std::chrono::steady_clock::now();
        if (!ok) {
            expect(false, std::string("every block processed (block ") + std::to_string(n) + ": " + outDelay->failure() + " / " + outGain->failure() + ")");
            break;
        }
        if (n >= 20) {  // after the helpers' threads have settled
            inT.push_back(ms(t1 - t0));
            outT.push_back(ms(t2 - t1));
        }
        for (int c = 0; c < 2; ++c)
            for (int i = 0; i < frames; ++i) worst = std::max(worst, double(std::fabs(a[c][size_t(i)] - b[c][size_t(i)])));
        t.sample += frames;
    }
    expect(worst == 0, "out of process = in process, sample for sample (worst difference " + std::to_string(worst) + ")");
    const auto stat = [](std::vector<double> v, double q) {
        std::sort(v.begin(), v.end());
        return v.empty() ? 0.0 : v[std::min(v.size() - 1, size_t(q * double(v.size())))];
    };
    std::printf("     two plug-ins, %d blocks of %d (after 20): in process median %.4f ms, worst %.4f; out of process median %.4f ms, p99 %.4f, worst %.4f\n",
                int(inT.size()), frames, stat(inT, 0.5), stat(inT, 1.0), stat(outT, 0.5), stat(outT, 0.99), stat(outT, 1.0));

    // State, presets and a latency change.
    const auto state = outGain->state();
    outGain->setParam(0, 0.5f);
    expect(outGain->setState(state) && outGain->paramValue(0, v, text) && std::fabs(v - 0.25f) < 1e-6, "state goes out and back");
    expect(outGain->presets().size() == 2 && outGain->loadPreset(1), "presets");
    std::atomic<int> latencyCalls{0};
    outDelay->onLatencyChanged = [&] { latencyCalls++; };
    outDelay->setParam(1, 1.0f);
    for (int i = 0; i < 100 && !latencyCalls; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
    expect(latencyCalls > 0 && outDelay->latency() == 2000, "a latency change comes back (" + std::to_string(outDelay->latency()) + ")");

    // An output deadline (Chain::playLive on the output's thread): a block not back by then plays silence and
    // doesn't count as a failure; its late answer is dropped, and the blocks after it line up again.
    {
        auto late = make(*remote, "Test:Bridge:Gain:1");
        expect(late != nullptr, "an instance for deadlines");
        if (late) {
            late->setParam(0, 0.25f);  // ×0.5
            late->paramValue(0, v, text);  // answered after the setParam: it's in
            int silent = 0, wrong = 0, failed = 0;
            for (int n = 0; n < 400; ++n) {
                std::vector<float> l(frames, 0.1f), r(frames, 0.1f);
                BlockTime d = t;
                // Every other block with a deadline already past.
                if (n % 2 == 0)
                    d.deadlineNs = std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count() - 1;
                if (!late->process(l.data(), r.data(), frames, d)) {
                    ++failed;
                    continue;
                }
                const bool zero = l[0] == 0.0f && r[frames - 1] == 0.0f;
                const bool right = std::fabs(l[0] - 0.05f) < 1e-6f && std::fabs(r[frames - 1] - 0.05f) < 1e-6f;
                if (zero) ++silent;
                if (!(zero && d.deadlineNs) && !right) ++wrong;
            }
            expect(failed == 0 && wrong == 0, "blocks past an output deadline play silence, the others line up (" + std::to_string(silent) +
                                                  " silent, " + std::to_string(wrong) + " wrong, " + std::to_string(failed) + " failed)");
        }
    }

    // Copies of one plug-in made at once load side by side (rec 1, Leo 2026-12-05: 11 Omnisphere one after another in
    // one helper, 8.7 s): 8 copies that each keep their helper's main thread 300 ms are made in well under 8 × 300 ms,
    // in up to 4 helpers. With DAW_BRIDGE_PLUGIN_SPREAD=1 (one helper a plug-in, as before) they take the full 2.4 s.
    {
        setPluginProcess(PluginProcess::PerPlugin);
        setenv("DAW_BRIDGE_TEST_SLOW_CREATE", "300", 1);  // read by the helpers started from here
        const auto copies = [&](const std::string& group) {
            std::mutex m;
            std::condition_variable cv;
            int made = 0, answered = 0;
            std::vector<std::unique_ptr<Plugin>> got;
            const auto t1 = std::chrono::steady_clock::now();
            for (int i = 0; i < 8; ++i) {
                Host::Start start;
                start.group = group;  // helpers of their own, started after the setenv
                remote->createStarted("Test:Bridge:Gain:1", 48000, 512, start, [&](std::unique_ptr<Plugin> p, std::string, std::shared_ptr<const Host::Started>) {
                    std::lock_guard<std::mutex> lock(m);
                    if (p) made++, got.push_back(std::move(p));
                    answered++;
                    cv.notify_all();
                });
            }
            std::unique_lock<std::mutex> lock(m);
            cv.wait_for(lock, std::chrono::seconds(20), [&] { return answered == 8; });
            const double took = ms(std::chrono::steady_clock::now() - t1);
            bool work = true;
            for (auto& p : got) {
                std::vector<float> l(frames, 0.1f), r(frames, 0.1f);
                work = work && p->process(l.data(), r.data(), frames, t);
            }
            lock.unlock();
            got.clear();
            return std::make_tuple(made, took, work);
        };
        const auto [made, took, work] = copies("spread");
        expect(made == 8 && work, "8 copies made at once all work (" + std::to_string(made) + ")");
        expect(took < 1400, "side by side in helpers: " + std::to_string(int(took)) + " ms, not 8 x 300");
        setenv("DAW_BRIDGE_PLUGIN_SPREAD", "1", 1);
        const auto [made1, took1, work1] = copies("one");
        unsetenv("DAW_BRIDGE_PLUGIN_SPREAD");
        expect(made1 == 8 && work1 && took1 >= 2400, "in one helper they load one after another: " + std::to_string(int(took1)) + " ms");
        unsetenv("DAW_BRIDGE_TEST_SLOW_CREATE");
    }

    // A helper that crashes: its instance fails at once, this process goes on, a new one works.
    // MIDI that waits behind a late block (a CPU spike in the helper) still plays: a note off given to a block the
    // output gave up on ends the note in the next block that goes, even a shorter one and after 1,200 controller moves.
    {
        const fs::path pause = data / "pause";
        setenv("DAW_BRIDGE_TEST_PAUSE", pause.c_str(), 1);  // read by the synth's helper, started next
        auto synth = make(*remote, "Test:Bridge:Synth:1");
        unsetenv("DAW_BRIDGE_TEST_PAUSE");
        bool failed = false;
        auto peak = [&](int n, int64_t deadline) {
            std::vector<float> l(size_t(n), 0.0f), r(size_t(n), 0.0f);
            BlockTime d = t;
            d.deadlineNs = deadline;
            if (!synth->process(l.data(), r.data(), n, d)) failed = true;  // a failed block never counts as silence
            float m = 0;
            for (float x : l) m = std::max(m, std::fabs(x));
            return m;
        };
        auto past = [] { return int64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count() - 1); };
        double distinctMs = 0;
        auto held = [&](int moves, int offAt, int next, bool pedal = false, int distinct = 0) {
            const MidiEvent on{0, 0x90, 69, 100, 0}, off{offAt, 0x80, 69, 0, 0};
            const MidiEvent down{0, 0xB0, 64, 127, 0}, up{0, 0xB0, 64, 0, 0};
            synth->midi(pedal ? &down : &up, 1);  // no pedal left down by the case before
            synth->midi(&on, 1);
            const bool played = peak(128, 0) > 0;
            { std::ofstream f(pause); }
            peak(128, past());  // sent, not back in time
            if (pedal) {  // the pedal comes up, the note ends, the pedal goes down: then the moves fill the holding
                synth->midi(&up, 1), synth->midi(&off, 1), synth->midi(&down, 1);
                peak(128, past());
            }
            for (int b = 0; b < moves; ++b) {
                const MidiEvent cc[3] = {{0, 0xB0, 1, uint8_t(b & 127), 0}, {40, 0xB0, 1, uint8_t(b & 127), 0}, {80, 0xB0, 1, uint8_t(b & 127), 0}};
                synth->midi(cc, 3);
                peak(128, past());
            }
            // Pressure on 1,100 different keys of other channels: nothing replaces anything, the holding is full.
            const auto t0 = std::chrono::steady_clock::now();
            for (int b = 0; b < distinct; ++b) {
                const MidiEvent at{0, uint8_t(0xA1 + b / 128 % 15), uint8_t(b % 128), 64, 0};
                synth->midi(&at, 1);
            }
            distinctMs = ms(std::chrono::steady_clock::now() - t0);
            if (distinct) {  // a controller first in the same batch as the off: the off still comes
                const MidiEvent both[2] = {{0, 0xAF, 1, 64, 0}, off};
                synth->midi(both, 2);
            } else if (!pedal) synth->midi(&off, 1);
            peak(128, past());  // still late: silence, the off waits
            fs::remove(pause);
            peak(next, 0);
            float after = 0;
            for (int i = 0; i < 10; ++i) after = std::max(after, peak(128, 0));
            return played && after == 0.0f && !failed;
        };
        expect(synth && held(0, 100, 64), "a note off held behind a late block ends the note in a shorter next block");
        expect(synth && held(400, 0, 128), "and after 1,200 controller moves held with it");
        expect(synth && held(400, 0, 128, true), "and a sustain pedal's up and down held with them both still count");
        expect(synth && held(0, 0, 128, false, 1100), "and with the holding full of controllers nothing replaces, the note off still goes");
        expect(synth && held(0, 0, 128, false, 1920) && distinctMs < 10,
               "and 900 more events into a full holding don't each scan it again (" + std::to_string(distinctMs) + " ms)");
    }

    setenv("DAW_BRIDGE_TEST_CRASH", "5", 1);  // read by the next helper started
    setPluginProcess(PluginProcess::PerInstance);
    auto crashing = make(*remote, "Test:Bridge:Delay:1");
    unsetenv("DAW_BRIDGE_TEST_CRASH");
    expect(crashing != nullptr, "an instance in a helper that will crash");
    int failedAt = -1;
    double failMs = 0;
    for (int n = 0; crashing && n < 50; ++n) {
        std::vector<float> l(frames, 0.1f), r(frames, 0.1f);
        const auto t0 = std::chrono::steady_clock::now();
        const bool ok = crashing->process(l.data(), r.data(), frames, t);
        if (!ok) {
            failedAt = n;
            failMs = ms(std::chrono::steady_clock::now() - t0);
            expect(std::string(crashing->failure()).find("ended") != std::string::npos, std::string("it says why: ") + crashing->failure());
            break;
        }
    }
    expect(failedAt == 4, "the block its helper crashed in fails (block " + std::to_string(failedAt + 1) + ", after " + std::to_string(failMs) + " ms)");
    std::vector<float> l(frames, 0.1f), r(frames, 0.1f);
    const auto t0 = std::chrono::steady_clock::now();
    const bool again = crashing && crashing->process(l.data(), r.data(), frames, t);
    expect(!again && ms(std::chrono::steady_clock::now() - t0) < 1.0, "later blocks fail at once (no wait)");
    auto fresh = make(*remote, "Test:Bridge:Delay:1");
    bool freshOk = fresh != nullptr;
    for (int n = 0; fresh && n < 10; ++n) freshOk = freshOk && fresh->process(l.data(), r.data(), frames, t);
    expect(freshOk, "Reload: a new instance in a new helper works");
    expect(outGain->process(l.data(), r.data(), frames, t), "other helpers kept going");

    // Time limits (recs 23): a plug-in that hangs while it's made, or while it's let go of, ends its helper.
    setenv("DAW_BRIDGE_PLUGIN_START_MS", "800", 1);
    setenv("DAW_BRIDGE_PLUGIN_STOP_MS", "800", 1);
    setenv("DAW_BRIDGE_TEST_HANG", "create", 1);
    {
        std::mutex m;
        std::condition_variable cv;
        bool done = false;
        std::string error;
        std::unique_ptr<Plugin> got;
        const auto t1 = std::chrono::steady_clock::now();
        remote->create("Test:Bridge:Gain:1", 48000, 512, [&](std::unique_ptr<Plugin> p, std::string e) {
            std::lock_guard<std::mutex> lock(m);
            got = std::move(p);
            error = e;
            done = true;
            cv.notify_all();
        });
        std::unique_lock<std::mutex> lock(m);
        cv.wait_for(lock, std::chrono::seconds(10), [&] { return done; });
        const double took = ms(std::chrono::steady_clock::now() - t1);
        expect(done && !got && startTimedOut(error), "a plug-in that hangs while it starts fails in its time limit: " + error +
                                                         " (" + std::to_string(int(took)) + " ms)");
        expect(took < 3000, "and the window doesn't wait for it");
    }
    setenv("DAW_BRIDGE_TEST_HANG", "destroy", 1);
    setPluginProcess(PluginProcess::Together);  // two instances in one helper
    {
        auto a = make(*remote, "Test:Bridge:Gain:1"), b = make(*remote, "Test:Bridge:Gain:1");
        unsetenv("DAW_BRIDGE_TEST_HANG");
        expect(a && b, "two instances in a helper that hangs when one is let go of");
        a.reset();  // hangs in the helper; the bridge goes on at once
        bool failed = false;
        for (int n = 0; b && n < 400 && !failed; ++n) {
            failed = !b->process(l.data(), r.data(), frames, t);
            if (!failed) std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        expect(failed, "its helper is ended after the time limit: the other instance stops working");
        expect(b && std::string(b->failure()).find("stopped answering") != std::string::npos, std::string("it says why: ") + (b ? b->failure() : ""));
    }
    unsetenv("DAW_BRIDGE_TEST_HANG");

    // Plug-ins that didn't load (Leo 2026-12-03, SSL's "Fatal Error" once per agent's run): kept for the computer;
    // with nobody at the app they fail at once, never opened again; the app tries again and a load that works clears it.
    setPluginProcess(PluginProcess::PerInstance);  // a new helper each time, which reads DAW_BRIDGE_TEST_HANG
    {
        const fs::path failedFile = data / ("load-failed-" + std::to_string(getpid()) + ".json");  // this run's own
        setenv("DAW_BRIDGE_LOAD_FAILED", failedFile.c_str(), 1);
        const auto attempt = [&](std::string& error, double& took) {
            std::mutex m;
            std::condition_variable cv;
            bool done = false;
            std::unique_ptr<Plugin> got;
            const auto t1 = std::chrono::steady_clock::now();
            remote->create("Test:Bridge:Gain:1", 48000, 512, [&](std::unique_ptr<Plugin> p, std::string e) {
                std::lock_guard<std::mutex> lock(m);
                got = std::move(p);
                error = e;
                done = true;
                cv.notify_all();
            });
            std::unique_lock<std::mutex> lock(m);
            cv.wait_for(lock, std::chrono::seconds(10), [&] { return done; });
            took = ms(std::chrono::steady_clock::now() - t1);
            return got;
        };
        std::string error;
        double took = 0;
        setenv("DAW_BRIDGE_TEST_HANG", "create", 1);
        expect(!attempt(error, took) && startTimedOut(error), "a plug-in that doesn't start fails: " + error);
        unsetenv("DAW_BRIDGE_TEST_HANG");
        expect(readFile(failedFile).find("Test:Bridge:Gain:1") != std::string::npos, "and is kept as one that didn't load");
        auto skipped = attempt(error, took);
        expect(!skipped && error.find("didn't load on this computer before") != std::string::npos && took < 200,
               "with nobody at the app it isn't opened again: " + error + " (" + std::to_string(int(took)) + " ms)");
        setPluginsAttended(true);
        auto tried = attempt(error, took);
        expect(tried != nullptr, "the app tries it again: " + error);
        expect(readFile(failedFile).find("Test:Bridge:Gain:1") == std::string::npos, "and a load that works takes it off the list");
        tried.reset();
        setPluginsAttended(false);
        unsetenv("DAW_BRIDGE_LOAD_FAILED");
    }
    unsetenv("DAW_BRIDGE_PLUGIN_START_MS");
    unsetenv("DAW_BRIDGE_PLUGIN_STOP_MS");

    crashing.reset();
    fresh.reset();
    outDelay.reset();
    outGain.reset();
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
