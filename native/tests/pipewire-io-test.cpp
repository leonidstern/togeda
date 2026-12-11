// Togeda's own PipeWire and JACK paths on Linux (io/NativeOutPipeWire.cpp, io/NativeOutJack.cpp,
// io/NativeOutLinux.cpp, plugin_host/HardwarePipeWire.cpp, HardwareJack.cpp, io/MidiPipeWire.cpp), silent: run under
// tests/pipewire-loop.sh, a PipeWire of the test's own with a "Togeda Loop" node whose input comes back out of its
// output (nowhere to hear) and a MIDI loop of two ports.
//
//  - PipeWire is found and lists the loop as an output, a microphone and an interface ("pw:togeda-loop");
//  - the output plays into the picked device: clicks come back through the microphone, every one, each the same
//    time later (host times agree), with no dropouts;
//  - the interface records and plays in the same graph cycle: a click it writes comes back the same number of frames
//    later every time, on every start (outboard gear's Delay and Calibrate rely on it);
//  - Buffer Size reaches the graph; the Output Device moves between "pw:" ids and back to the default;
//  - the Linux output moves between PipeWire, JACK and ALSA by id, and the microphone follows;
//  - JACK through PipeWire's own libjack (when installed): the same clicks through a JACK client, and an interface
//    whose round trip is fixed;
//  - MIDI: another program's PipeWire MIDI port is listed by name, messages sent come back in order.
//
// Skips (passes) without libpipewire or a running PipeWire, and each JACK part without PipeWire's libjack.
//
//   native/tests/pipewire-loop.sh build/pipewire-io-test
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Hardware.h"
#include "JackLib.h"
#include "LinuxAudio.h"
#include "Midi.h"
#include "NativeOut.h"
#include "PipeWireLib.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    std::fflush(stdout);
    if (!ok) bad++;
}

void sleepMs(int ms) { std::this_thread::sleep_for(std::chrono::milliseconds(ms)); }

template <class F>
bool waitFor(F f, int ms = 5000) {
    for (int i = 0; i < ms / 5; ++i) {
        if (f()) return true;
        sleepMs(5);
    }
    return f();
}

constexpr int kRate = 48000;
constexpr int kEvery = 4800;  // a click every 0.1 s

// Clicks played by an output: one sample of 0.8 every kEvery frames, and the host time each was heard.
struct Clicks {
    std::mutex m;
    std::vector<uint64_t> played;
    long frame = 0;
    NativeOut::Render render() {
        return [this](float* l, float* r, int n, uint64_t host) {
            std::fill(l, l + n, 0.0f), std::fill(r, r + n, 0.0f);
            std::lock_guard<std::mutex> lock(m);
            for (int i = 0; i < n; ++i, ++frame)
                if (frame % kEvery == 0) {
                    l[i] = r[i] = 0.8f;
                    played.push_back(host + uint64_t(i) * 1000000000ull / kRate);
                }
        };
    }
};

// Clicks heard by a microphone: the host time of each sample over 0.4.
struct Heard {
    std::mutex m;
    std::vector<uint64_t> at;
    int cycles = 0, ins = 0;
    AudioDuplex::Cycle cycle() {
        return [this](const float* const* in, int n, float* const*, int, int frames, uint64_t host) {
            std::lock_guard<std::mutex> lock(m);
            ++cycles;
            ins = n;
            for (int i = 0; i < frames; ++i)
                if (in[0][i] > 0.4f) at.push_back(host + uint64_t(i) * 1000000000ull / kRate);
        };
    }
};

// Pairs each heard click with the played one just before it: the spread of (heard - played) in ms, and how many
// played clicks came back.
struct Match {
    double minMs = 1e9, maxMs = -1e9;
    int back = 0, played = 0;
};
Match match(const std::vector<uint64_t>& played, const std::vector<uint64_t>& heard) {
    Match m;
    m.played = int(played.size());
    for (uint64_t h : heard) {
        auto it = std::upper_bound(played.begin(), played.end(), h + 50'000'000ull);  // allow heard a bit early
        if (it == played.begin()) continue;
        --it;
        const double ms = (double(h) - double(*it)) / 1e6;
        if (std::fabs(ms) > 90) continue;  // not this click's
        m.minMs = std::min(m.minMs, ms), m.maxMs = std::max(m.maxMs, ms);
        ++m.back;
    }
    return m;
}

// The interface: a click every kEvery frames out, frames until it's back in; every round trip seen.
struct RoundTrip {
    std::mutex m;
    long frame = 0, lastOut = -1;
    std::vector<long> trips;
    AudioDuplex::Cycle cycle() {
        return [this](const float* const* in, int n, float* const* out, int outs, int frames, uint64_t) {
            std::lock_guard<std::mutex> lock(m);
            for (int i = 0; i < frames; ++i, ++frame) {
                if (n > 0 && in[0][i] > 0.4f && lastOut >= 0) trips.push_back(frame - lastOut);
                for (int c = 0; c < outs; ++c) out[c][i] = 0.0f;
                if (frame % kEvery == 0 && outs > 0) {
                    for (int c = 0; c < outs; ++c) out[c][i] = 0.8f;
                    lastOut = frame;
                }
            }
        };
    }
};

bool listed(const std::vector<NativeOut::Device>& ds, const std::string& uid) {
    return std::any_of(ds.begin(), ds.end(), [&](const NativeOut::Device& d) { return d.uid == uid; });
}
bool listedIo(const std::vector<AudioDuplex::Device>& ds, const std::string& id) {
    return std::any_of(ds.begin(), ds.end(), [&](const AudioDuplex::Device& d) { return d.id == id && d.ins > 0; });
}

// Output into `dev`, microphone from `mic`: every click back, the delay steady.
void clicksBack(NativeOut& out, const std::string& dev, AudioDuplex& mic, const std::string& micId, const std::string& what) {
    Clicks clicks;
    Heard heard;
    mic.setRate(kRate);
    std::string error;
    expect(mic.start(micId, heard.cycle(), error), what + ": the microphone opens " + micId + " " + error);
    out.setDevice(dev);
    expect(out.start(clicks.render(), error), what + ": the output starts " + error);
    sleepMs(2500);
    out.stop();
    sleepMs(200);
    mic.stop();
    std::vector<uint64_t> played, at;
    {
        std::lock_guard<std::mutex> l(clicks.m);
        played = clicks.played;
    }
    {
        std::lock_guard<std::mutex> l(heard.m);
        at = heard.at;
    }
    const Match m = match(played, at);
    char buf[200];
    std::snprintf(buf, sizeof buf, "%s: %d of %d clicks back (heard %zu), delay %.2f..%.2f ms", what.c_str(), m.back,
                  m.played, at.size(), m.minMs, m.maxMs);
    expect(m.played >= 15 && m.back >= m.played - 3, buf);  // the last ones may still be on their way at stop
    expect(m.back > 0 && m.maxMs - m.minMs < 1.0, what + ": every click the same time later (within 1 ms)");
    expect(out.overloads() == 0, what + ": no dropouts (" + std::to_string(out.overloads()) + ")");
}

// The interface on `id`: a fixed round trip, on two starts.
void roundTrip(AudioDuplex& box, const std::string& id, const std::string& what) {
    box.setRate(kRate);
    long first = -1;
    for (int run = 0; run < 2; ++run) {
        RoundTrip rt;
        std::string error;
        expect(box.start(id, rt.cycle(), error), what + ": the interface opens " + id + " " + error);
        sleepMs(1500);
        const auto info = box.info();
        const int hint = box.roundTripHint();
        box.stop();
        std::lock_guard<std::mutex> l(rt.m);
        long lo = 1L << 40, hi = -1;
        for (long t : rt.trips) lo = std::min(lo, t), hi = std::max(hi, t);
        char buf[200];
        std::snprintf(buf, sizeof buf, "%s: start %d, %zu round trips of %ld..%ld frames (%d in, %d out, buffer %d)",
                      what.c_str(), run + 1, rt.trips.size(), lo, hi, info.ins, info.outs, info.buffer);
        expect(rt.trips.size() >= 10 && lo == hi, buf);
        if (run == 0) first = lo;
        else expect(lo == first, what + ": the same round trip on the second start");
        // The hint is the estimate before a Ping: it should land within a cycle of what came back.
        std::snprintf(buf, sizeof buf, "%s: hint %d frames, measured %ld", what.c_str(), hint, lo);
        expect(hint > 0 && std::labs(long(hint) - lo) <= info.buffer, buf);
    }
}


// Another program's MIDI: a PipeWire node "Togeda Test MIDI Loop" whose input port's messages come back out of its
// output port in the same cycle.
struct MidiLoop {
    const pw::Lib& a;
    pw::Graph& g;
    void* filter = nullptr;
    void *in = nullptr, *out = nullptr;
    pw::SpaHook hook{};
    pw::FilterEvents events{};
    MidiLoop(pw::Graph& graph) : a(graph.lib()), g(graph) {
        pw::Graph::Guard lock(g);
        const pw::SpaDictItem items[] = {{"media.type", "Midi"}, {"node.name", "togeda-test-midi-loop"},
                                         {"node.description", "Togeda Test MIDI Loop"}};
        const pw::SpaDict dict{0, 3, items};
        filter = a.filterNew(g.core(), "Togeda Test MIDI Loop", a.propertiesNewDict(&dict));
        events.process = [](void* self, pw::SpaIoClock*) { static_cast<MidiLoop*>(self)->process(); };
        a.filterAddListener(filter, &hook, &events, this);
        const pw::SpaDictItem pi[] = {{"format.dsp", "8 bit raw midi"}, {"port.name", "in"}};
        const pw::SpaDict pd{0, 2, pi};
        in = a.filterAddPort(filter, pw::Lib::kDirInput, pw::Lib::kFilterPortMapBuffers, 0, a.propertiesNewDict(&pd), nullptr, 0);
        const pw::SpaDictItem po[] = {{"format.dsp", "8 bit raw midi"}, {"port.name", "out"}};
        const pw::SpaDict od{0, 2, po};
        out = a.filterAddPort(filter, pw::Lib::kDirOutput, pw::Lib::kFilterPortMapBuffers, 0, a.propertiesNewDict(&od), nullptr, 0);
        a.filterConnect(filter, pw::Lib::kFilterRtProcess, nullptr, 0);
    }
    ~MidiLoop() {
        pw::Graph::Guard lock(g);
        pw::hookRemove(hook);
        a.filterDestroy(filter);
    }
    void process() {
        pw::PwBuffer* bi = a.filterDequeueBuffer(in);
        pw::PwBuffer* bo = a.filterDequeueBuffer(out);
        std::vector<std::vector<uint8_t>> msgs;
        std::vector<uint32_t> at;
        if (bi) {
            pw::SpaData& d = bi->buffer->datas[0];
            if (d.data && d.chunk)
                pw::readMidi(static_cast<uint8_t*>(d.data) + d.chunk->offset, d.chunk->size, [&](uint32_t o, const uint8_t* m, uint32_t n) {
                    msgs.emplace_back(m, m + n);
                    at.push_back(o);
                });
        }
        if (bo) {
            pw::SpaData& d = bo->buffer->datas[0];
            std::vector<pw::MidiEvent> ev;
            for (size_t i = 0; i < msgs.size(); ++i) ev.push_back({at[i], msgs[i].data(), uint32_t(msgs[i].size())});
            const uint32_t used = pw::writeMidi(d.data, d.maxsize, ev.data(), ev.size());
            d.chunk->offset = 0, d.chunk->size = used, d.chunk->stride = 1;
            a.filterQueueBuffer(out, bo);
        }
        if (bi) a.filterQueueBuffer(in, bi);
    }
};

}  // namespace

int main() {
    std::setvbuf(stdout, nullptr, _IOLBF, 0);
    if (!pw::lib()) {
        std::printf("skip: no libpipewire-0.3.so.0\n");
        return 0;
    }
    pw::Graph* g = pw::Graph::get();
    if (!g) {
        std::printf("skip: PipeWire isn't running\n");
        return 0;
    }
    expect(waitFor([&] {
               for (const auto& n : g->nodes())
                   if (n.name == "togeda-loop") return true;
               return false;
           }),
           "PipeWire lists the loop node");
    const std::string loop = "pw:togeda-loop";

    // ---- PipeWire output and microphone ----
    {
        std::string why;
        auto out = makePipeWireOut(kRate, why);
        expect(out != nullptr, "the PipeWire output is made " + why);
        if (!out) return 1;
        expect(listed(out->info().devices, loop), "the output lists the loop as an Output Device");
        auto mic = makePipeWireMic();
        expect(listedIo(mic->devices(), loop), "the microphone lists the loop");
        clicksBack(*out, loop, *mic, loop, "PipeWire");
        // Buffer Size reaches the graph.
        Clicks quiet;
        std::string error;
        out->setBuffer(1024);
        out->start(quiet.render(), error);
        const bool sized = waitFor([&] { return out->info().buffer == 1024; }, 3000);
        expect(sized, "Buffer Size 1024 reaches the graph (cycle " + std::to_string(out->info().buffer) + ")");
        out->setBuffer(128);
        expect(waitFor([&] { return out->info().buffer == 128; }, 3000),
               "Buffer Size 128 while playing (cycle " + std::to_string(out->info().buffer) + ")");
        expect(waitFor([&] { return out->info().uid == loop; }, 3000), "the output plays the picked device: " + out->info().uid);
        out->setDevice("pw:");
        expect(out->info().picked == "pw:", "\"pw:\" follows the default output");
        out->stop();
    }

    // ---- the interface: one cycle, fixed round trip ----
    {
        auto box = makePipeWireDuplex();
        expect(listedIo(box->devices(), loop), "the interface lists the loop");
        roundTrip(*box, loop, "PipeWire interface");
    }

    // ---- the Linux output moves between systems; the microphone follows ----
    {
        std::string why;
        unsetenv("TOGEDA_OUT_DEVICE");
        auto out = makeLinuxOut(kRate, why);
        expect(out != nullptr, "the Linux output is made " + why);
        const auto info = out->info();
        expect(info.system == "pw:", "PipeWire plays first when it runs (" + info.system + ")");
        expect(std::any_of(info.systems.begin(), info.systems.end(), [](const NativeOut::Device& d) { return d.uid == "pw:"; }) &&
                   std::any_of(info.systems.begin(), info.systems.end(), [](const NativeOut::Device& d) { return d.uid == "alsa:"; }),
               "the sound systems are listed (" + std::to_string(info.systems.size()) + ")");
        auto mic = makeSystemMic();
        expect(listedIo(mic->devices(), loop), "the microphone lists PipeWire's devices while PipeWire plays");
        clicksBack(*out, loop, *mic, loop, "Linux output on PipeWire");
        expect(out->setDevice("alsa:"), "the output moves to ALSA");
        expect(out->info().system == "alsa:" && linux_audio::current() == linux_audio::System::Alsa, "ALSA plays now");
        expect(!listedIo(mic->devices(), loop), "the microphone lists ALSA's devices now");
        expect(out->setDevice(loop) && out->info().system == "pw:", "a pw: id moves it back to PipeWire");
        if (jack::running()) {
            expect(out->setDevice("jack:") && out->info().system == "jack:", "jack: moves it to JACK");
            out->setDevice("");
            expect(out->info().system == "pw:", "\"\" is PipeWire again");
        }
    }

    // ---- JACK through PipeWire's own libjack ----
    if (!jack::running()) {
        std::printf("skip: JACK parts (no PipeWire libjack)\n");
    } else {
        std::string why;
        auto out = makeJackOut(kRate, why);
        expect(out != nullptr, "the JACK output is made " + why);
        if (out) {
            std::string dev;
            for (const auto& d : out->info().devices)
                if (d.name.find("Loop") != std::string::npos) dev = d.uid;
            expect(!dev.empty(), "JACK lists the loop: " + dev);
            auto mic = makeJackMic();
            clicksBack(*out, dev, *mic, dev, "JACK");
            auto box = makeJackDuplex();
            roundTrip(*box, dev, "JACK interface");
        }
    }

    // ---- MIDI: another program's PipeWire ports ----
    {
        MidiLoop loopMidi(*g);
        auto midi = makeSystemMidi();
        std::mutex m;
        std::vector<std::vector<uint8_t>> got;
        std::atomic<int> changes{0};
        MidiPorts::Callbacks cb;
        cb.changed = [&] { changes++; };
        cb.message = [&](const std::string&, const uint8_t* d, size_t n) {
            std::lock_guard<std::mutex> l(m);
            got.emplace_back(d, d + n);
        };
        midi->start(cb);
        const std::string port = "Togeda Test MIDI Loop";
        const bool in = waitFor([&] {
            const auto v = midi->inputs();
            return std::find(v.begin(), v.end(), port) != v.end();
        });
        const bool out = waitFor([&] {
            const auto v = midi->outputs();
            return std::find(v.begin(), v.end(), port) != v.end();
        });
        expect(in && out, "a PipeWire program's MIDI ports are listed by name");
        std::string error;
        expect(midi->open(true, port, error) && midi->open(false, port, error), "they open " + error);
        sleepMs(300);
        for (uint8_t i = 0; i < 20; ++i) {
            const uint8_t on[3] = {0x90, uint8_t(60 + i), 100};
            midi->send(port, on, 3);
            sleepMs(5);
        }
        const bool all = waitFor([&] {
            std::lock_guard<std::mutex> l(m);
            return got.size() >= 20;
        });
        bool order = all;
        {
            std::lock_guard<std::mutex> l(m);
            for (size_t i = 0; i < got.size() && i < 20; ++i)
                order = order && got[i].size() == 3 && got[i][0] == 0x90 && got[i][1] == 60 + i;
            expect(all && order, "20 notes sent come back in order (" + std::to_string(got.size()) + ")");
        }
        midi->close(true, port);
        midi->close(false, port);
    }

    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
