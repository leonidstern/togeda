// MIDI on Linux (io/MidiAlsa.cpp) against the real ALSA sequencer, silent: the test is its own sequencer client with a
// controller port ("Togeda Test Keys", whose messages Togeda reads) and an instrument port ("Togeda Test Synth",
// which gets what Togeda sends), so nothing sounds and no hardware is needed. What it checks is what playing needs:
//
//  - ports show up by name, Bridge hears that they came and went, two of one name are "X" and "X 2";
//  - a controller's messages arrive whole and in order (running status, SysEx of 600 bytes, real-time bytes dropped),
//    within a few milliseconds;
//  - timed sends (MIDI Clock for a Hardware Instrument) leave on their host time, a 24 ppq clock at 120 BPM within a
//    millisecond or two, in order;
//  - no stuck notes: a controller unplugged or closed with keys and the pedal down has them let go in Togeda, and
//    an output closed (or Togeda quitting) with notes on lets them go at the synth;
//  - a controller unplugged and plugged back in while open plays again without Bridge opening it again.
//
// Skips (passes) where there's no sequencer: no libasound, or no /dev/snd/seq this user may open (a container
// without --device /dev/snd/seq).
//
//   alsa-midi-test
#include <poll.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "AlsaLib.h"
#include "Midi.h"

using namespace bridge;
using alsa::Lib;
using Clock = std::chrono::steady_clock;
using Bytes = std::vector<uint8_t>;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

uint64_t nowNs() {
    return uint64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(Clock::now().time_since_epoch()).count());
}

std::string hex(const Bytes& b) {
    std::string s;
    char buf[4];
    for (size_t i = 0; i < b.size() && i < 8; ++i) std::snprintf(buf, sizeof buf, "%02X ", b[i]), s += buf;
    return s + (b.size() > 8 ? "… (" + std::to_string(b.size()) + ")" : "");
}

// The other end: a sequencer client standing in for a USB controller and a hardware synth.
struct Device {
    const Lib& a;
    alsa::Seq* seq = nullptr;
    alsa::MidiCodec* codec = nullptr;
    int keys = -1, synth = -1;
    struct Got {
        uint64_t at;
        Bytes bytes;
    };

    explicit Device(const Lib& lib) : a(lib) {
        if (a.seqOpen(&seq, "default", Lib::kSeqDuplex, Lib::kSeqNonblock) < 0) {
            seq = nullptr;
            return;
        }
        a.seqSetClientName(seq, "Togeda Test Device");
        a.midiNew(4096, &codec);
        a.midiNoStatus(codec, 1);
    }
    ~Device() {
        if (codec) a.midiFree(codec);
        if (seq) a.seqClose(seq);
    }
    int addKeys(const char* name = "Togeda Test Keys") {
        return keys = a.seqCreateSimplePort(seq, name, Lib::kCapRead | Lib::kCapSubsRead, Lib::kTypeMidiGeneric);
    }
    int addSynth(const char* name = "Togeda Test Synth") {
        return synth = a.seqCreateSimplePort(seq, name, Lib::kCapWrite | Lib::kCapSubsWrite, Lib::kTypeMidiGeneric);
    }
    void removeKeys() {
        a.seqDeleteSimplePort(seq, keys);
        keys = -1;
    }
    // Bytes out of the keys port to whoever is subscribed (Togeda), as a USB controller's driver sends them.
    void play(const Bytes& b, int port = -1, int toClient = 254, int toPort = 253) {
        a.midiResetEncode(codec);
        for (size_t at = 0; at < b.size();) {
            alsa::SeqEvent ev;
            const long used = a.midiEncode(codec, b.data() + at, long(b.size() - at), &ev);
            if (used <= 0) break;
            at += size_t(used);
            if (ev.type == Lib::kEvNone) continue;
            ev.queue = Lib::kQueueDirect;
            ev.srcPort = uint8_t(port < 0 ? keys : port);
            ev.dstClient = uint8_t(toClient);  // 254: SND_SEQ_ADDRESS_SUBSCRIBERS
            ev.dstPort = uint8_t(toPort);      // 253: SND_SEQ_ADDRESS_UNKNOWN
            a.seqEventOutputDirect(seq, &ev);
        }
    }
    // What reached the synth port in the next `ms` (or until `count` messages came).
    std::vector<Got> listen(int ms, size_t count = SIZE_MAX) {
        std::vector<Got> got;
        const int nfds = a.seqPollCount(seq, POLLIN);
        std::vector<pollfd> fds(size_t(std::max(1, nfds)));
        a.seqPollDescriptors(seq, fds.data(), unsigned(fds.size()), POLLIN);
        const auto end = Clock::now() + std::chrono::milliseconds(ms);
        unsigned char buf[4096];
        while (got.size() < count) {
            const int left = int(std::chrono::duration_cast<std::chrono::milliseconds>(end - Clock::now()).count());
            if (left <= 0) break;
            poll(fds.data(), nfds_t(fds.size()), left);
            for (;;) {
                alsa::SeqEvent* ev = nullptr;
                const int r = a.seqEventInput(seq, &ev);
                if (r < 0 || !ev) break;
                const uint64_t at = nowNs();
                if (ev->dstPort != synth) continue;
                const long n = a.midiDecode(codec, buf, sizeof buf, ev);
                if (n > 0) got.push_back({at, Bytes(buf, buf + n)});
            }
        }
        return got;
    }
};

// What Togeda's MidiPorts hand Bridge.
struct Heard {
    std::mutex m;
    struct Msg {
        uint64_t at;
        std::string port;
        Bytes bytes;
    };
    std::vector<Msg> msgs;
    std::atomic<int> changed{0};
    MidiPorts::Callbacks callbacks() {
        MidiPorts::Callbacks cb;
        cb.changed = [this] { changed++; };
        cb.message = [this](const std::string& port, const uint8_t* d, size_t n) {
            std::lock_guard<std::mutex> l(m);
            msgs.push_back({nowNs(), port, Bytes(d, d + n)});
        };
        return cb;
    }
    std::vector<Msg> take(size_t count, int ms) {
        const auto end = Clock::now() + std::chrono::milliseconds(ms);
        for (;;) {
            {
                std::lock_guard<std::mutex> l(m);
                if (msgs.size() >= count || Clock::now() > end) {
                    auto out = std::move(msgs);
                    msgs.clear();
                    return out;
                }
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
    }
};

template <class F>
bool waitFor(F f, int ms = 2000) {
    for (int i = 0; i < ms; ++i) {
        if (f()) return true;
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    return f();
}

bool has(const std::vector<std::string>& v, const std::string& s) { return std::find(v.begin(), v.end(), s) != v.end(); }

}  // namespace

int main() {
    const Lib* a = alsa::lib();
    if (!a || access("/dev/snd/seq", R_OK | W_OK) != 0) {
        std::printf("skip no ALSA sequencer here (%s)\n", a ? "no /dev/snd/seq this user may open" : "no libasound.so.2");
        return 0;
    }
    auto ports = makeSystemMidi();
    expect(ports != nullptr, "the system's MIDI ports open on the ALSA sequencer");
    if (!ports) return 1;
    Heard heard;
    ports->start(heard.callbacks());
    expect(ports->notifies(), "Bridge needn't look every second: the sequencer announces ports");

    const std::string keysName = "Togeda Test Device Togeda Test Keys", synthName = "Togeda Test Device Togeda Test Synth";
    Device dev(*a);
    expect(dev.seq != nullptr, "the test device opens its own client");
    if (!dev.seq) return 1;

    // Plugging in.
    heard.changed = 0;
    dev.addKeys();
    dev.addSynth();
    expect(waitFor([&] { return heard.changed > 0; }), "a port plugged in tells Bridge by itself");
    const auto ins = ports->inputs(), outs = ports->outputs();
    expect(has(ins, keysName) || has(ins, "Togeda Test Keys"), "the controller is an input: " + (ins.empty() ? "" : ins[0]));
    const std::string keys = has(ins, keysName) ? keysName : "Togeda Test Keys";
    const std::string synth = has(outs, synthName) ? synthName : "Togeda Test Synth";
    expect(has(outs, synth), "the synth is an output");
    expect(!has(ins, synth) && !has(outs, keys), "the controller isn't an output nor the synth an input");
    expect(std::none_of(ins.begin(), ins.end(), [](const std::string& n) { return n.find("Togeda In") != std::string::npos; }),
           "Togeda's own ports aren't listed");
    std::string error;
    expect(ports->open(true, keys, error), "the controller opens " + error);
    expect(ports->open(false, synth, error), "the synth opens " + error);
    expect(!ports->open(true, "No Such Port", error) && !error.empty(), "a port that isn't there says so");

    // A controller's messages, whole and in order.
    const std::vector<Bytes> sent = {
        {0x90, 60, 100}, {0x80, 60, 0}, {0xB0, 7, 99}, {0xE0, 0x00, 0x40}, {0xC0, 5}, {0xD0, 64}, {0xA0, 60, 30},
    };
    heard.take(SIZE_MAX, 50);  // anything before
    const uint64_t t0 = nowNs();
    for (const auto& b : sent) dev.play(b);
    dev.play({0xF8});  // clock and active sensing: controllers send them all the time
    dev.play({0xFE});
    Bytes sysex = {0xF0, 0x7D};
    for (int i = 0; i < 598; ++i) sysex.push_back(uint8_t(i & 0x7F));
    sysex.push_back(0xF7);
    dev.play(sysex);
    auto got = heard.take(sent.size() + 1, 2000);
    bool same = got.size() == sent.size() + 1;
    for (size_t i = 0; same && i < sent.size(); ++i) same = got[i].bytes == sent[i] && got[i].port == keys;
    expect(same, "notes, controllers, bend, program, pressure arrive whole and in order (" + std::to_string(got.size()) + ")");
    expect(!got.empty() && got.back().bytes == sysex, "a 600-byte SysEx arrives whole: " + (got.empty() ? "" : hex(got.back().bytes)));
    if (!got.empty()) {
        const double ms = double(got.front().at - t0) / 1e6;
        std::printf("     first message in %.3f ms\n", ms);
        expect(ms < 20, "a key press reaches Togeda in under 20 ms");
    }
    // Latency over many presses: each note sent and heard, one at a time.
    std::vector<double> lat;
    for (int i = 0; i < 200; ++i) {
        const uint64_t s = nowNs();
        dev.play({0x90, uint8_t(40 + i % 40), 90});
        auto h = heard.take(1, 500);
        if (h.size() == 1) lat.push_back(double(h[0].at - s) / 1e6);
        dev.play({0x80, uint8_t(40 + i % 40), 0});
        heard.take(1, 500);
    }
    std::sort(lat.begin(), lat.end());
    if (!lat.empty())
        std::printf("     key to Togeda: median %.3f ms, 99th %.3f ms, worst %.3f ms (%zu presses)\n", lat[lat.size() / 2],
                    lat[lat.size() * 99 / 100], lat.back(), lat.size());
    // The best this computer does: the device's keys straight into its own synth port, measured the same way (one
    // program waking another; a busy virtual machine wakes it late).
    std::vector<double> best;
    dev.listen(20);
    for (int i = 0; i < 100; ++i) {
        const uint64_t s = nowNs();
        dev.play({0x90, 40, 90}, dev.keys, a->seqClientId(dev.seq), dev.synth);
        auto h = dev.listen(500, 1);
        if (h.size() == 1) best.push_back(double(h[0].at - s) / 1e6);
    }
    std::sort(best.begin(), best.end());
    if (best.empty()) best.push_back(0);
    std::printf("     the best this computer does: median %.3f ms\n", best[best.size() / 2]);
    expect(lat.size() == 200, "200 presses, 200 heard");
    expect(!lat.empty() && lat[lat.size() / 2] < 1.0 + best[best.size() / 2],
           "half the presses arrive within 1 ms of the best this computer does");

    // Togeda to the synth, now.
    dev.listen(20);
    ports->send(synth, sent[0].data(), sent[0].size());
    ports->send(synth, sysex.data(), sysex.size());
    ports->send(synth, sent[1].data(), sent[1].size());
    auto out = dev.listen(1000, 3);
    expect(out.size() == 3 && out[0].bytes == sent[0] && out[1].bytes == sysex && out[2].bytes == sent[1],
           "what Togeda sends reaches the synth whole and in order (" + std::to_string(out.size()) + ")");

    // MIDI Clock for a Hardware Instrument: 96 clocks (a bar at 120 BPM, 24 ppq) given ahead, each at its time.
    {
        const uint64_t start = nowNs() + 50'000'000, step = 500'000'000 / 24;  // 20.83 ms
        const uint8_t clock = 0xF8, startByte = 0xFA;
        ports->sendAt(synth, &startByte, 1, start);
        for (int i = 0; i < 96; ++i) ports->sendAt(synth, &clock, 1, start + uint64_t(i) * step);
        auto ticks = dev.listen(4000, 97);
        expect(ticks.size() == 97 && ticks[0].bytes == Bytes{0xFA}, "Start and 96 clocks arrive (" + std::to_string(ticks.size()) + ")");
        std::vector<double> err;
        for (size_t i = 1; i < ticks.size(); ++i)
            err.push_back(std::abs(double(int64_t(ticks[i].at) - int64_t(start + (i - 1) * step))) / 1e6);
        std::sort(err.begin(), err.end());
        // What this computer allows: the best a program can do, a thread of the test's own sleeping to each time and
        // sending straight to the synth, measured the same way (a virtual machine's timer is far looser than a
        // computer's own; on Linux itself both are well under 0.1 ms).
        std::vector<double> base;
        {
            Device ideal(*a);
            const int from = ideal.addKeys("Ideal Clock");
            const uint64_t s0 = nowNs() + 50'000'000;
            std::thread t([&] {
                for (int i = 0; i < 96; ++i) {
                    std::this_thread::sleep_until(Clock::time_point(std::chrono::nanoseconds(s0 + uint64_t(i) * step)));
                    alsa::SeqEvent ev;
                    ideal.a.midiResetEncode(ideal.codec);
                    ideal.a.midiEncode(ideal.codec, &clock, 1, &ev);
                    ev.queue = Lib::kQueueDirect;
                    ev.srcPort = uint8_t(from);
                    ev.dstClient = uint8_t(ideal.a.seqClientId(dev.seq)), ev.dstPort = uint8_t(dev.synth);
                    ideal.a.seqEventOutputDirect(ideal.seq, &ev);
                }
            });
            auto got2 = dev.listen(4000, 96);
            t.join();
            for (size_t i = 0; i < got2.size(); ++i)
                base.push_back(std::abs(double(int64_t(got2[i].at) - int64_t(s0 + i * step))) / 1e6);
            std::sort(base.begin(), base.end());
            if (base.empty()) base.push_back(0);
        }
        if (!err.empty())
            std::printf("     clock timing: median %.3f ms off, worst %.3f ms off (the best this computer does: median %.3f, worst %.3f)\n",
                        err[err.size() / 2], err.back(), base[base.size() / 2], base.back());
        expect(!err.empty() && err[err.size() / 2] < 0.5 + base[base.size() / 2],
               "clocks leave on time: half within 0.5 ms of what this computer's timer allows");
        // The 95th of each: one late wake of a busy virtual machine is no test of Togeda.
        expect(!err.empty() && err[err.size() * 95 / 100] < 3.0 + base[base.size() * 95 / 100],
               "95 % of clocks within 3 ms of what this computer's timer allows");
        bool early = false;
        for (size_t i = 1; i < ticks.size(); ++i) early = early || ticks[i].at + 200'000 < start + (i - 1) * step;
        expect(!early, "no clock goes out early");
        // A clock asked for out of order still leaves in time order.
        const uint64_t at = nowNs() + 30'000'000;
        const Bytes late = {0xB0, 1, 2}, soon = {0xB0, 1, 1};
        ports->sendAt(synth, late.data(), late.size(), at + 10'000'000);
        ports->sendAt(synth, soon.data(), soon.size(), at);
        auto two = dev.listen(1000, 2);
        expect(two.size() == 2 && two[0].bytes == soon && two[1].bytes == late, "timed sends leave in time order");
    }

    // No stuck notes at the synth: closing with notes and the pedal down lets them go there.
    {
        const Bytes on1 = {0x90, 60, 100}, on2 = {0x91, 67, 90}, pedal = {0xB0, 64, 127}, off1 = {0x80, 60, 0};
        ports->send(synth, on1.data(), on1.size());
        ports->send(synth, on2.data(), on2.size());
        ports->send(synth, pedal.data(), pedal.size());
        ports->send(synth, off1.data(), off1.size());  // let go by itself: no second Note Off for it
        dev.listen(200, 4);
        ports->close(false, synth);
        auto rel = dev.listen(500);
        bool off67 = false, pedalUp = false, off60 = false;
        for (const auto& g : rel) {
            off67 = off67 || g.bytes == Bytes{0x81, 67, 0};
            pedalUp = pedalUp || g.bytes == Bytes{0xB0, 64, 0};
            off60 = off60 || (g.bytes.size() == 3 && (g.bytes[0] & 0xF0) == 0x80 && g.bytes[1] == 60);
        }
        expect(off67 && pedalUp, "an output closed with a note and the pedal down lets both go at the synth");
        expect(!off60 && rel.size() == 2, "notes already let go aren't sent again (" + std::to_string(rel.size()) + ")");
        const Bytes after = {0x90, 50, 50};
        ports->send(synth, after.data(), after.size());
        expect(dev.listen(100).empty(), "a closed output sends nothing");
        expect(ports->open(false, synth, error), "the synth opens again");
    }

    // No stuck notes in Togeda: the controller closed with keys and the pedal down.
    {
        heard.take(SIZE_MAX, 20);
        dev.play({0x90, 60, 100});
        dev.play({0x92, 64, 80});
        dev.play({0xB2, 64, 127});
        heard.take(3, 1000);
        ports->close(true, keys);
        auto rel = heard.take(3, 500);
        bool k60 = false, k64 = false, ped = false;
        for (const auto& m : rel) {
            k60 = k60 || m.bytes == Bytes{0x80, 60, 0};
            k64 = k64 || m.bytes == Bytes{0x82, 64, 0};
            ped = ped || m.bytes == Bytes{0xB2, 64, 0};
        }
        expect(k60 && k64 && ped && rel.size() == 3, "closing a controller with keys and the pedal down lets them go in Togeda");
        dev.play({0x90, 61, 100});
        expect(heard.take(1, 150).empty(), "a closed controller is heard no more");
    }

    // Unplugged while playing, then plugged back in.
    {
        expect(ports->open(true, keys, error), "the controller opens again");
        heard.take(SIZE_MAX, 20);
        dev.play({0x90, 72, 100});
        dev.play({0x90, 76, 100});
        heard.take(2, 1000);
        heard.changed = 0;
        dev.removeKeys();
        auto rel = heard.take(2, 1000);
        bool k72 = false, k76 = false;
        for (const auto& m : rel) {
            k72 = k72 || m.bytes == Bytes{0x80, 72, 0};
            k76 = k76 || m.bytes == Bytes{0x80, 76, 0};
        }
        expect(k72 && k76, "unplugging a controller with keys down lets them go in Togeda");
        expect(waitFor([&] { return heard.changed > 0; }), "unplugging tells Bridge");
        expect(!has(ports->inputs(), keys), "an unplugged controller isn't listed");
        dev.addKeys();
        expect(waitFor([&] { return has(ports->inputs(), keys); }), "plugged back in, it's listed again");
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        heard.take(SIZE_MAX, 20);
        dev.play({0x90, 48, 70});
        auto back = heard.take(1, 1000);
        expect(back.size() == 1 && back[0].bytes == Bytes{0x90, 48, 70}, "a controller plugged back in plays again by itself");
        dev.play({0x80, 48, 0});
        heard.take(1, 500);
    }

    // Two ports of one name.
    {
        Device twin(*a);
        twin.a.seqSetClientName(twin.seq, "Togeda Test Device");
        twin.addKeys();
        expect(waitFor([&] { return has(ports->inputs(), keys + " 2"); }), "a second controller of the same name is \"" + keys + " 2\"");
    }

    // Togeda quitting with notes on at the synth lets them go.
    {
        const Bytes on = {0x95, 40, 100};
        ports->send(synth, on.data(), on.size());
        dev.listen(200, 1);
        ports.reset();
        auto rel = dev.listen(500);
        expect(rel.size() == 1 && rel[0].bytes == Bytes{0x85, 40, 0}, "quitting with a note on lets it go at the synth");
    }

    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
