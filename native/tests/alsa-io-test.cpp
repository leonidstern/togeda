// Recording and device picking on Linux (plugin_host/HardwareAlsa.cpp, io/NativeOutAlsa.cpp) through ALSA itself,
// silent: the devices are ALSA's file plug-in in front of its null device, set up in an .asoundrc of the test's own
// (HOME points at a scratch folder), so a "microphone" plays a file Togeda must record sample for sample and an
// "output" keeps what Togeda played in a file. No sound card, nothing out loud.
//
//  - the microphone and interface list ALSA's devices with their names, and a device is picked by its ALSA name;
//  - the microphone records every frame in order, no frame lost or repeated, at 48 and 44.1 kHz, both channels,
//    host times in order and never in the future;
//  - the picked input is the one recorded; with none picked TOGEDA_IN_DEVICE, else the system's input;
//  - the interface records and plays in one cycle: what a cycle writes comes out after the two cycles of silence it
//    starts with, sample for sample;
//  - Output Device: the output moves to the picked device with no frame lost or played twice, a picked device that
//    won't open plays the system's output, and "" goes back to it;
//  - with TOGEDA_ALSA_LOOP (tests/alsa-loop.sh: a silent PipeWire whose input hears its output), real time: clicks
//    played come back through the microphone, each the same time later, with no dropouts.
//    And a Hardware Insert on that loop, run inside the interface's cycle as Native runs it: Ping steady and equal to the
//    estimate from the device's queues, every click back to the frame at its level; after a dropout in the middle all
//    in one place again (to the frame, or a whole cycle off where PipeWire's plug-in starts the two streams apart).
//
// Skips (passes) without libasound.
//
//   alsa-io-test
#include <sys/stat.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "AlsaLib.h"
#include "Hardware.h"
#include "NativeOut.h"

using namespace bridge;
namespace fs = std::filesystem;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

uint64_t nowNs() {
    return uint64_t(
        std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
}

// A stereo file of floats: left counts frames from `from`, right is minus that (so a swapped pair shows).
void writeRamp(const fs::path& p, int frames, int from) {
    std::vector<float> v(size_t(frames) * 2);
    for (int i = 0; i < frames; ++i) v[size_t(i) * 2] = float(from + i), v[size_t(i) * 2 + 1] = -float(from + i);
    std::ofstream(p, std::ios::binary).write(reinterpret_cast<const char*>(v.data()), std::streamsize(v.size() * sizeof(float)));
}

std::vector<float> readFloats(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    std::vector<char> b((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    std::vector<float> v(b.size() / sizeof(float));
    std::memcpy(v.data(), b.data(), v.size() * sizeof(float));
    return v;
}

template <class F>
bool waitFor(F f, int ms = 5000) {
    for (int i = 0; i < ms; ++i) {
        if (f()) return true;
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    return f();
}

// What a microphone or interface handed its cycles.
struct Taken {
    std::mutex m;
    std::vector<float> l, r;
    std::vector<uint64_t> hosts;
    bool late = false;  // a host time in the future
    int ins = 0, cycles = 0;
    size_t limit = 1 << 20;
    AudioDuplex::Cycle cycle(bool echo) {
        return [this, echo](const float* const* in, int n, float* const* out, int outs, int frames, uint64_t host) {
            std::lock_guard<std::mutex> lock(m);
            ++cycles;
            ins = n;
            if (!echo && host > nowNs()) late = true;
            hosts.push_back(host);
            if (l.size() < limit)
                for (int i = 0; i < frames; ++i) l.push_back(in[0][i]), r.push_back(n > 1 ? in[1][i] : 0.0f);
            for (int c = 0; c < outs && echo; ++c)  // the interface: back out what came in
                for (int i = 0; i < frames; ++i) out[c][i] = in[std::min(c, n - 1)][i];
        };
    }
    size_t frames() {
        std::lock_guard<std::mutex> lock(m);
        return l.size();
    }
};

// Frames [0, n) of what was taken match the ramp from `from`.
bool ramp(Taken& t, size_t n, int from, std::string& why) {
    std::lock_guard<std::mutex> lock(t.m);
    if (t.l.size() < n) return why = "only " + std::to_string(t.l.size()) + " frames", false;
    for (size_t i = 0; i < n; ++i)
        if (t.l[i] != float(from + int(i)) || t.r[i] != -float(from + int(i))) {
            char buf[120];
            std::snprintf(buf, sizeof buf, "frame %zu is %g/%g, not %d", i, t.l[i], t.r[i], from + int(i));
            return why = buf, false;
        }
    return true;
}

// A Hardware Insert through ALSA, in real time (TOGEDA_ALSA_LOOP: a device whose input hears its output, so the
// "gear" is a cable). As the native engine runs it: inside the interface's own I/O cycle (Hardware.h, Timing).
//  - the interface opens on the picked device and Ping measures the round trip, the same every time;
//  - with Delay from Ping the insert's latency is that round trip, and every click a track sends through the gear comes
//    back exactly that many frames later, at the level it went out: the chain's compensation lines it up to the frame;
//  - with no Delay the estimate is used and named, and it isn't below the real round trip (a click never comes back
//    before the chain expects it).
void hardwareInsert(const std::string& device, const fs::path& dir) {
    constexpr int kRate = 48000, kEvery = 6000, kClick = 8;
    constexpr int32_t kStall = 2 * kRate;  // where the chain stalls for 150 ms, so both sides of the device run dry
    const fs::path hubDir = dir / "gear";
    fs::create_directories(hubDir);
    auto hub = std::make_shared<HardwareHub>(makeSystemDuplex(), nullptr, hubDir, "Test Linux");
    hub->setRate(kRate);
    hub->pick(device);
    auto host = makeHardwareHost(hub);
    std::unique_ptr<Plugin> plug;
    std::string error;
    host->create("Hardware:Insert", kRate, 4096, [&](std::unique_ptr<Plugin> p, std::string e) { plug = std::move(p), error = std::move(e); });
    expect(plug != nullptr, "a Hardware Insert is made on Linux " + error);
    if (!plug) return;
    const std::string route = R"({"v":1,"out":0,"in":0})";  // Out 1-2 back into In 1-2: the loop has two channels
    plug->setState(std::vector<uint8_t>(route.begin(), route.end()));
    expect(waitFor([&] { return hub->running(); }), "the interface opens on " + device + " while the insert exists " + hub->status().error);
    const HardwareHub::Status st = hub->status();
    std::printf("     interface %s: %d in, %d out, %d frames a cycle\n", st.info.name.c_str(), st.info.ins, st.info.outs, st.info.buffer);
    waitFor([&] { return hub->now() > 2 * kRate / 10; });  // a moment of cycles: the device's queues are full

    plug->setCycled(true);  // as the native engine runs it: the latency is the round trip alone
    waitFor([&] { return hub->roundTrip() != 2 * hub->buffer() + 96; }, 1000);  // the device's own round trip, once settled
    const int estimate = plug->latency();
    std::vector<int> pings;
    for (int i = 0; i < 3; ++i) {
        int frames = 0;
        if (hub->ping(0, "", 0, 0, frames, error)) pings.push_back(frames);
        else std::printf("     ping: %s\n", error.c_str());
    }
    std::printf("     round trip estimated %d, pinged", estimate);
    for (int p : pings) std::printf(" %d", p);
    std::printf(" frames\n");
    const bool steady = pings.size() == 3 && *std::max_element(pings.begin(), pings.end()) - *std::min_element(pings.begin(), pings.end()) <= 1;
    expect(steady, "Ping measures the round trip through " + device + ", the same each time");
    expect(!pings.empty() && std::abs(estimate - pings[0]) <= 48,
           "before a Ping the estimate is what the device's queues say, within a millisecond of the real round trip");
    if (pings.empty()) return;

    auto* control = dynamic_cast<HardwareControl*>(plug.get());
    std::mutex m;
    bool pinged = false;
    int pingFrames = 0;
    std::string pingError;
    control->ping([&](bool ok, int frames, std::string e) {
        std::lock_guard<std::mutex> l(m);
        pinged = true, pingFrames = ok ? frames : -1, pingError = std::move(e);
    });
    waitFor([&] { std::lock_guard<std::mutex> l(m); return pinged; });
    if (pingFrames < 0) std::printf("     the insert's Ping: %s\n", pingError.c_str());
    const int latency = plug->latency();
    expect(pingFrames > 0 && latency == pingFrames, "the insert's Ping sets its Delay, and in the cycle its latency is just that (" +
                                               std::to_string(latency) + ")");

    // The chain inside the interface's cycle: clicks out, the insert's output kept by stream position.
    struct Run final : CycleClient {
        Plugin* p = nullptr;
        int32_t pos = 0;
        std::vector<float> out = std::vector<float>(size_t(kRate) * 4);
        std::vector<float> l = std::vector<float>(8192), r = std::vector<float>(8192);
        void cycle(int64_t io, int frames) override {
            if (pos + frames > int32_t(out.size())) return;
            if (pos < kStall && pos + frames >= kStall) std::this_thread::sleep_for(std::chrono::milliseconds(150));  // a dropout
            for (int i = 0; i < frames; ++i) {
                const int32_t k = (pos + i) % kEvery;
                l[size_t(i)] = r[size_t(i)] = pos + i >= kEvery && k < kClick ? 0.5f : 0.0f;
            }
            tCycleIo = io;
            p->pace(1, pos, frames, true);
            BlockTime t;
            t.playing = true;
            p->process(l.data(), r.data(), frames, t);
            tCycleIo = INT64_MIN;
            std::copy(l.begin(), l.begin() + frames, out.begin() + pos);
            pos += frames;
        }
    } run;
    run.p = plug.get();
    hub->attach(&run);
    waitFor([&] { return run.pos + 8192 > int32_t(run.out.size()); }, 8000);
    hub->detach(&run);
    // Each click sent at k*kEvery comes back at k*kEvery + latency, as loud as it went. After the dropout both streams
    // start again together; through PipeWire's ALSA plug-in (which can't link them) they can still start one server
    // cycle apart, about one dropout in six, and its queues don't show it: there every click after it is off by the
    // same whole cycle until the interface opens again (docs/dev/bridge.md, Outboard gear on Linux).
    int before = 0, beforeOn = 0, after = 0;
    std::vector<int> offsets;
    float level = 0;
    for (int32_t at = kEvery; at + latency + kClick < run.pos; at += kEvery) {
        if (at + latency > kStall - 2 * kEvery && at < kStall + kRate / 2) continue;  // lost in the dropout, and settling after it
        int first = -1;
        for (int32_t i = std::max(0, at + latency - 3000); i < std::min(run.pos, at + latency + 3000); ++i)
            if (std::fabs(run.out[size_t(i)]) > 0.25f) { first = i; break; }
        const int off = first < 0 ? 99999 : first - (at + latency);
        if (at < kStall) {
            ++before;
            if (off == 0) ++beforeOn, level = std::max(level, std::fabs(run.out[size_t(first)]));
            else std::printf("     click at %d back %+d frames off\n", at, off);
        } else {
            ++after;
            offsets.push_back(off);
        }
    }
    expect(before >= 10 && beforeOn == before, "every click through the gear comes back where the chain's latency puts it, to the frame (" +
                                                   std::to_string(beforeOn) + " of " + std::to_string(before) + ")");
    const bool same = !offsets.empty() && std::all_of(offsets.begin(), offsets.end(), [&](int o) { return o == offsets[0]; });
    const int cycle = hub->buffer();
    std::printf("     after the dropout: %d clicks, %+d frames off\n", after, offsets.empty() ? 0 : offsets[0]);
    expect(after >= 10 && same && (offsets[0] == 0 || std::abs(offsets[0]) == cycle),
           "after a dropout every click comes back in the same place: where it was, or a whole cycle off through an unlinked plug-in");
    expect(std::fabs(level - 0.5f) < 0.01f, "at the level it went out (" + std::to_string(level) + ")");
    plug.reset();
}

}  // namespace

int main() {
    // An ALSA configuration of the test's own: HOME before libasound reads ~/.asoundrc.
    const fs::path dir = fs::temp_directory_path() / ("togeda-alsa-io-" + std::to_string(getpid()));
    fs::create_directories(dir);
    setenv("HOME", dir.c_str(), 1);
    constexpr int kFrames = 96000;
    writeRamp(dir / "mic.raw", kFrames * 2, 0);
    writeRamp(dir / "mic2.raw", kFrames * 2, 1000000);
    writeRamp(dir / "box-in.raw", kFrames * 2, 5000);
    const auto d = dir.string();
    std::ofstream(dir / ".asoundrc") << "pcm.togeda_mic { type file slave.pcm \"null\" file \"/dev/null\" infile \"" << d
                                     << "/mic.raw\" format \"raw\" hint { show on description \"Togeda Test Mic\" } }\n"
                                     << "pcm.togeda_mic2 { type file slave.pcm \"null\" file \"/dev/null\" infile \"" << d
                                     << "/mic2.raw\" format \"raw\" hint { show on description \"Togeda Test Mic 2\" } }\n"
                                     << "pcm.togeda_box { type asym\n"
                                     << "  playback.pcm { type file slave.pcm \"null\" file \"" << d << "/box-out.raw\" format \"raw\" }\n"
                                     << "  capture.pcm { type file slave.pcm \"null\" file \"/dev/null\" infile \"" << d
                                     << "/box-in.raw\" format \"raw\" }\n"
                                     << "  hint { show on description \"Togeda Test Interface\" } }\n"
                                     << "pcm.togeda_out_a { type file slave.pcm \"null\" file \"" << d
                                     << "/out-a.raw\" truncate false format \"raw\" hint { show on description \"Togeda Test Speakers\" } }\n"
                                     << "pcm.togeda_out_b { type file slave.pcm \"null\" file \"" << d
                                     << "/out-b.raw\" format \"raw\" hint { show on description \"Togeda Test Headphones\" } }\n";
    if (!alsa::lib()) {
        std::printf("skip no libasound.so.2\n");
        return 0;
    }
    std::string why;

    // The microphone.
    {
        auto mic = makeAlsaMic();
        expect(mic != nullptr, "the microphone is ALSA's");
        const auto devs = mic->devices();
        const auto named = [&](const std::string& id, const std::string& name) {
            return std::any_of(devs.begin(), devs.end(), [&](const AudioDuplex::Device& x) { return x.id == id && x.name == name && x.ins > 0; });
        };
        expect(named("togeda_mic", "Togeda Test Mic") && named("togeda_mic2", "Togeda Test Mic 2"),
               "inputs are listed by ALSA name with their names (" + std::to_string(devs.size()) + ")");
        for (const int rate : {48000, 44100}) {
            Taken t;
            mic->setRate(rate);
            setenv("TOGEDA_IN_DEVICE", "togeda_mic", 1);
            std::string error;
            expect(mic->start("", t.cycle(false), error), "with none picked, TOGEDA_IN_DEVICE records " + error);
            expect(waitFor([&] { return t.frames() >= size_t(kFrames); }), "a second of input comes in at " + std::to_string(rate));
            mic->stop();
            const auto info = mic->info();
            expect(info.id == "togeda_mic" && info.name == "Togeda Test Mic" && info.ins == 2 && info.buffer > 0,
                   "it says which input it records: " + info.name + ", " + std::to_string(info.ins) + " channels, " +
                       std::to_string(info.buffer) + " frames a cycle");
            expect(ramp(t, kFrames, 0, why), "every frame recorded in order, none lost or twice, both channels " + why);
            bool order = true;
            for (size_t i = 1; i < t.hosts.size(); ++i) order = order && t.hosts[i] >= t.hosts[i - 1];
            expect(order && !t.late, "host times in order and never in the future");
        }
        Taken t2;
        std::string error;
        mic->setRate(48000);
        expect(mic->start("togeda_mic2", t2.cycle(false), error), "a picked input opens " + error);
        waitFor([&] { return t2.frames() >= 4800; });
        mic->stop();
        expect(ramp(t2, 4800, 1000000, why), "the picked input is the one recorded " + why);
        Taken t3;
        expect(!mic->start("togeda_nothing", t3.cycle(false), error) && !error.empty(), "an input that isn't there says so: " + error);
    }

    // The interface: in and out in one cycle.
    {
        auto box = makeAlsaDuplex();
        expect(box != nullptr, "the interface is ALSA's");
        const auto devs = box->devices();
        expect(std::any_of(devs.begin(), devs.end(),
                           [](const AudioDuplex::Device& x) { return x.id == "togeda_box" && x.ins > 0 && x.outs > 0; }),
               "a device with inputs and outputs is an interface");
        Taken t;
        t.limit = kFrames;
        std::string error;
        expect(box->start("togeda_box", t.cycle(true), error), "the picked interface opens " + error);
        waitFor([&] { return t.frames() >= size_t(kFrames); });
        box->stop();
        const auto info = box->info();
        expect(info.ins == 2 && info.outs == 2, "two inputs and two outputs");
        expect(ramp(t, kFrames, 5000, why), "the interface records every frame in order " + why);
        const auto out = readFloats(dir / "box-out.raw");
        const size_t lead = size_t(2 * info.buffer) * 2;  // two cycles of silence first
        bool silent = out.size() > lead, echo = out.size() >= lead + size_t(kFrames) * 2;
        for (size_t i = 0; silent && i < lead; ++i) silent = out[i] == 0.0f;
        for (size_t i = 0; echo && i < size_t(kFrames); ++i)
            echo = out[lead + 2 * i] == float(5000 + int(i)) && out[lead + 2 * i + 1] == -float(5000 + int(i));
        expect(silent && echo, "what a cycle writes plays out after two cycles of silence, sample for sample (" +
                                   std::to_string(out.size() / 2) + " frames out)");
    }

    // Output Device.
    {
        setenv("TOGEDA_OUT_DEVICE", "togeda_out_a", 1);
        auto out = NativeOut::make(false, 48000);
        std::atomic<long> n{0};
        std::string error;
        // A slow engine (1 ms a cycle), so the files stay small: left counts frames, right is minus that.
        const bool started = out->start(
            [&](float* l, float* r, int frames, uint64_t) {
                for (int i = 0; i < frames; ++i) {
                    const long k = n.fetch_add(1);
                    l[i] = float(k), r[i] = -float(k);
                }
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            },
            error);
        expect(started, "the output starts on the system's device " + error);
        expect(out->info().uid == "togeda_out_a", "it plays TOGEDA_OUT_DEVICE: " + out->info().uid);
        const auto devs = out->info().devices;
        const auto has = [&](const std::string& id, const std::string& name) {
            return std::any_of(devs.begin(), devs.end(), [&](const NativeOut::Device& x) { return x.uid == id && x.name == name; });
        };
        expect(has("togeda_out_a", "Togeda Test Speakers") && has("togeda_out_b", "Togeda Test Headphones"),
               "the Audio menu lists outputs with their names");
        waitFor([&] { return n.load() > 20000; });
        expect(out->setDevice("togeda_out_b"), "picking another output works");
        expect(waitFor([&] { return out->info().uid == "togeda_out_b"; }), "the output moves to the picked device");
        expect(out->info().picked == "togeda_out_b" && out->info().device == "Togeda Test Headphones", "it says which");
        const long moved = n.load();
        waitFor([&] { return n.load() > moved + 20000; });
        expect(out->setDevice("togeda_gone"), "a picked device that won't open still plays (the system's output)");
        expect(waitFor([&] { return out->info().uid == "togeda_out_a"; }), "on the system's output");
        expect(out->info().picked == "togeda_gone", "and the pick is kept for when it comes");
        const long fell = n.load();
        waitFor([&] { return n.load() > fell + 20000; });
        expect(out->setDevice(""), "\"\" follows the system's output");
        out->stop();
        // Every file the outputs wrote (ALSA's file plug-in starts a numbered file each time the system's output opens
        // again): together they hold each frame once.
        std::vector<float> all;
        size_t onB = 0, files = 0;
        for (const auto& e : fs::directory_iterator(dir)) {
            const std::string name = e.path().filename().string();
            if (name.rfind("out-", 0) != 0) continue;
            const auto v = readFloats(e.path());
            if (v.empty()) continue;
            ++files;
            std::printf("     %s: %zu frames, %g..%g\n", name.c_str(), v.size() / 2, v[0], v[v.size() - 2]);
            if (name.rfind("out-b", 0) == 0) onB += v.size() / 2;
            for (size_t i = 0; i + 1 < v.size(); i += 2) all.push_back(v[i]);
        }
        std::sort(all.begin(), all.end());
        bool exact = all.size() > 60000;
        for (size_t i = 0; exact && i < all.size(); ++i) exact = all[i] == float(i);
        expect(onB > 0 && files >= 2 && exact, "moving between outputs loses no frame and plays none twice (" + std::to_string(all.size()) +
                                                   " frames in " + std::to_string(files) + " files, " + std::to_string(onB) +
                                                   " on the picked one)");
    }

    // Round trip in real time (TOGEDA_ALSA_LOOP=<device>, a device whose input hears its output: tests/alsa-loop.sh
    // makes a silent PipeWire one): the output plays a click every half second and the microphone records it back.
    // The clicks must all come back, each the same time after it played (Calibrate measures that once; a take is only
    // in time if it never moves), with no dropouts.
    if (const char* loop = std::getenv("TOGEDA_ALSA_LOOP"); loop && *loop) {
        constexpr int kRate = 48000, kEvery = kRate / 2;
        auto mic = makeAlsaMic();
        mic->setRate(kRate);
        struct Cyc {
            size_t at;
            uint64_t host;
        };
        std::mutex m;
        std::vector<float> heardL;
        std::vector<Cyc> cycles;
        std::string error;
        expect(mic->start(loop, [&](const float* const* in, int, float* const*, int, int frames, uint64_t host) {
            std::lock_guard<std::mutex> lock(m);
            cycles.push_back({heardL.size(), host});
            heardL.insert(heardL.end(), in[0], in[0] + frames);
        }, error), std::string("the microphone records ") + loop + " " + error);
        setenv("TOGEDA_OUT_DEVICE", loop, 1);
        auto out = NativeOut::make(false, kRate);
        std::vector<uint64_t> played;
        long frame = 0;
        expect(out->start([&](float* l, float* r, int frames, uint64_t host) {
            for (int i = 0; i < frames; ++i, ++frame) {
                const long k = frame % kEvery;
                l[i] = r[i] = frame >= kRate && k < 8 ? 0.5f : 0.0f;  // a second of quiet, then clicks
                if (frame >= kRate && k == 0) {
                    std::lock_guard<std::mutex> lock(m);
                    played.push_back(host + uint64_t(i) * 1000000000ull / kRate);
                }
            }
        }, error), std::string("the output plays ") + loop + " " + error);
        std::this_thread::sleep_for(std::chrono::seconds(7));
        out->stop();
        std::this_thread::sleep_for(std::chrono::milliseconds(300));
        mic->stop();
        // Each click heard: where it starts in the recording, on the host clock.
        std::vector<uint64_t> heard;
        for (size_t i = 0, quiet = 0; i < heardL.size(); ++i) {
            if (std::abs(heardL[i]) > 0.25f && quiet > 2000) {
                const auto c = std::upper_bound(cycles.begin(), cycles.end(), i, [](size_t v, const Cyc& x) { return v < x.at; }) - 1;
                heard.push_back(c->host + uint64_t(i - c->at) * 1000000000ull / kRate);
                quiet = 0;
            }
            quiet = std::abs(heardL[i]) > 0.25f ? 0 : quiet + 1;
        }
        std::vector<double> trip;
        for (const uint64_t h : heard) {  // the nearest click played (a loop inside PipeWire takes no time at all)
            double best = 1e9;
            for (const uint64_t p : played)
                if (std::abs(double(int64_t(h - p)) / 1e6) < std::abs(best)) best = double(int64_t(h - p)) / 1e6;
            trip.push_back(best);
        }
        std::sort(trip.begin(), trip.end());
        if (!trip.empty())
            std::printf("     %zu clicks played, %zu heard; round trip %.2f ms, spread %.3f ms; %ld dropouts\n", played.size(),
                        heard.size(), trip[trip.size() / 2], trip.back() - trip.front(), out->overloads());
        expect(played.size() >= 8 && heard.size() + 1 >= played.size() && heard.size() <= played.size() + 1,
               "every click played comes back through the microphone");
        expect(!trip.empty() && trip.front() > -5 && trip.back() < 250,
               "each is heard where the host clock says it played, plus the device's own delay");
        expect(!trip.empty() && trip.back() - trip.front() < 2.0, "the round trip never moves by 2 ms or more: takes stay in time");
        expect(out->overloads() == 0, "no dropouts");
        hardwareInsert(loop, dir);
    }
    // The same insert on another system's loop (TOGEDA_INSERT_DEVICE, e.g. pw:togeda-loop under pipewire-loop.sh:
    // PipeWire's own duplex, whose two sides are one graph cycle, so a dropout can't set them a cycle apart).
    if (const char* gear = std::getenv("TOGEDA_INSERT_DEVICE"); gear && *gear) hardwareInsert(gear, dir);

    unsetenv("TOGEDA_OUT_DEVICE");
    unsetenv("TOGEDA_IN_DEVICE");
    std::error_code ec;
    fs::remove_all(dir, ec);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
