// User devices (issue #631, DEV-5, DEV-9): the engine's side of a device, with programs written by hand as
// crates/device writes them.
//
// - A delay of exactly 10 ms puts the input 480 frames later at 48 kHz.
// - Programs that don't check out (unknown block, a name out of range, an expr the stack can't hold, a newer line)
//   are refused with a reason, and a device with none passes its input through.
// - Settings come back with the knobs as set; a new version keeps a knob of the same name, and swaps in with a
//   crossfade that never makes a sample louder than both versions.
// - A device that blows up stays finite and never louder than +12 dBFS.
// - An instrument (DEV-11) plays a note from the frame it comes on, at its pitch and velocity, lets go on note off or
//   when the sustain pedal lifts, steals a voice past its count, and keeps held notes through a new version.
// - A MIDI device (DEV-12) makes its rules' notes at their delays and lets each go when the played note ends; its arp
//   steps through held notes on the beat; a rule with its own length rings that long whatever the key did.
// - Voices: a stolen one fades, one voice plays legato, a slew starts at its input, notes on one pitch each end on
//   their own off (a MIDI device's too).
// - Edge cases: the same sound in any block size, NaN and infinity in stay finite, other rates, `bpm`, denormals off
//   only while a device runs, a flood of notes leaves none hanging.
// - `left`, `right` and `channel` (il, ir, ch) read the input's two sides from either channel and which one runs.
//
// - The sources (DEV-15): impulse ticks at its rate, a resonator rung by it rings at its pitch and dies away, pluck
//   repeats one period, fm with index 0 is a sine, noise colors tilt as named, a sample plays its frames and stops,
//   a wavetable morphs between its cycles, grains stay finite and spread across the sides.
//
//   device-host-test
#include <chrono>
#include <cmath>
#if defined(__x86_64__) || defined(_M_X64)
#include <xmmintrin.h>
#endif
#include <cstdio>
#include <string>
#include <vector>

#include "DeviceHost.h"
#include "Util.h"

using namespace bridge;

namespace {

int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) ++failures;
}

const std::string kDelay =
    "TDV1\nname Ten\nby test\nversion 1\ntail 2\n"
    "param mix 0 1 1 lin 0 - Mix\n"
    "node delay 100\nin 0 i\nin 1 k10\nin 2 k0\n"
    "node mix -\nin 0 k0\nin 1 n0 p0 *\n"
    "output 1\nsource\nname = \"Ten\"\n";

void run(Plugin& p, std::vector<float>& l, std::vector<float>& r, int block = 128) {
    BlockTime t;
    for (size_t at = 0; at < l.size(); at += size_t(block)) {
        const int n = int(std::min(size_t(block), l.size() - at));
        t.sample = double(at);
        p.process(l.data() + at, r.data() + at, n, t);
    }
}

std::string withVersion(const std::string& prog, const std::string& from, const std::string& to) {
    std::string s = prog;
    const auto i = s.find(from);
    if (i != std::string::npos) s.replace(i, from.size(), to);
    return s;
}

const std::string kSine =
    "TDV1\nname Sine\nby test\nversion 1\ntail 0\nkind instrument\nvoices 2\n"
    "node osc sine\nin 0 vf\nin 1 k0.5\nin 2 k0\n"
    "node gain -\nin 0 n0 vg * vv *\nin 1 k0\n"
    "output 1\nsource\nname = \"Sine\"\n";

MidiEvent msg(int frame, int status, int d1, int d2) { return MidiEvent{frame, uint8_t(status), uint8_t(d1), uint8_t(d2), 0}; }

// `frames` of an instrument from silence, 128 at a time, each event in the block it falls in.
std::vector<float> play(Plugin& p, int frames, std::vector<MidiEvent> events) {
    std::vector<float> l(size_t(frames), 0.0f), r(size_t(frames), 0.0f);
    BlockTime t;
    for (int at = 0; at < frames; at += 128) {
        const int n = std::min(128, frames - at);
        std::vector<MidiEvent> here;
        for (auto e : events) if (e.frame >= at && e.frame < at + n) { e.frame -= at; here.push_back(e); }
        if (!here.empty()) p.midi(here.data(), int(here.size()));
        t.sample = at;
        p.process(l.data() + at, r.data() + at, n, t);
    }
    return l;
}
// A MIDI device's notes over `frames`, frames from the start (`playing`: the song plays, for a seq).
std::vector<MidiEvent> made(Plugin& p, int frames, std::vector<MidiEvent> events, bool playing = false) {
    std::vector<MidiEvent> got;
    std::vector<float> l(128), r(128);
    BlockTime t;
    t.playing = playing;
    for (int at = 0; at < frames; at += 128) {
        std::vector<MidiEvent> here;
        for (auto e : events) if (e.frame >= at && e.frame < at + 128) { e.frame -= at; here.push_back(e); }
        if (!here.empty()) p.midi(here.data(), int(here.size()));
        t.sample = at;
        p.process(l.data(), r.data(), 128, t);
        MidiEvent out[64];
        const int n = p.midiOut(out, 64);
        for (int i = 0; i < n; ++i) { out[i].frame += at; got.push_back(out[i]); }
    }
    return got;
}
bool has(const std::vector<MidiEvent>& v, int frame, int status, int d1, int d2) {
    for (const auto& e : v) if (e.frame == frame && e.status == status && e.data1 == d1 && (d2 < 0 || e.data2 == d2)) return true;
    return false;
}

float peak(const std::vector<float>& x, int from, int to) {
    float m = 0;
    for (int i = from; i < to; ++i) m = std::max(m, std::fabs(x[size_t(i)]));
    return m;
}

// A program's `sample` line for 16-bit values (as crates/device writes it).
std::string sampleLine(const std::string& name, int rate, int ch, const std::vector<float>& v) {
    std::vector<uint8_t> b;
    for (float x : v) { const auto i = uint16_t(int16_t(std::lround(std::clamp(x, -1.0f, 0.99997f) * 32768.0f))); b.push_back(uint8_t(i & 255)); b.push_back(uint8_t(i >> 8)); }
    return "sample " + name + " " + std::to_string(rate) + " " + std::to_string(ch) + " " + base64Encode(b) + "\n";
}
// One block's output, `frames` long, with no input.
std::vector<float> source(const std::string& nodes, int frames, std::vector<float>* right = nullptr, const std::string& head = "") {
    std::string err;
    auto p = makeDevice("TDV1\nname S\n" + head + nodes + "source\n", 48000, 128, err);
    if (!p) { std::printf("  (%s)\n", err.c_str()); return {}; }
    std::vector<float> l(size_t(frames), 0.0f), r(size_t(frames), 0.0f);
    run(*p, l, r);
    if (right) *right = r;
    return l;
}
int crossings(const std::vector<float>& x, int from, int to) {
    int n = 0;
    for (int i = from + 1; i < to; ++i) n += (x[size_t(i - 1)] < 0) != (x[size_t(i)] < 0);
    return n;
}
// How rough a sound is: the mean step between samples over its RMS (white noise about 1.4, darker less).
double roughness(const std::vector<float>& x) {
    double d = 0, e = 0;
    for (size_t i = 1; i < x.size(); ++i) { d += std::fabs(x[i] - x[i - 1]); e += double(x[i]) * x[i]; }
    return d / double(x.size()) / std::sqrt(e / double(x.size()) + 1e-20);
}

// The level of one frequency in x[from, to) (Goertzel), as a sine's amplitude.
double toneAt(const std::vector<float>& x, int from, int to, double hz, double rate = 48000) {
    const double w = 2 * 3.14159265358979 * hz / rate, c = 2 * std::cos(w);
    double s1 = 0, s2 = 0;
    if (x.size() < size_t(to)) return 0;
    for (int i = from; i < to; ++i) { const double s0 = x[size_t(i)] + c * s1 - s2; s2 = s1; s1 = s0; }
    return 2 * std::sqrt(std::max(0.0, s1 * s1 + s2 * s2 - c * s1 * s2)) / double(to - from);
}

// An effect's output for `in` (mono, both sides), 128 frames a block.
std::vector<float> through(const std::string& prog, std::vector<float> in) {
    std::string err;
    auto p = makeDevice(prog, 48000, 128, err);
    if (!p) { std::printf("  (%s)\n", err.c_str()); return {}; }
    std::vector<float> r = in;
    run(*p, in, r);
    return in;
}
// The steadiest and roughest 5 ms level over x[from, to): highest over lowest RMS.
double wobble(const std::vector<float>& x, int from, int to) {
    double lo = 1e9, hi = 0;
    if (x.size() < size_t(to)) return 1e9;  // nothing played (refused)
    for (int a = from; a + 240 <= to; a += 240) {
        double e = 0;
        for (int i = a; i < a + 240; ++i) e += double(x[size_t(i)]) * x[size_t(i)];
        e = std::sqrt(e / 240);
        lo = std::min(lo, e), hi = std::max(hi, e);
    }
    return hi / std::max(lo, 1e-9);
}

}  // namespace

int main() {
    std::string err;
    {
        auto p = makeDevice(kDelay, 48000, 128, err);
        check(p != nullptr, "a delay program loads");
        std::vector<float> l(2048, 0.0f), r(2048, 0.0f);
        l[100] = r[100] = 1.0f;
        run(*p, l, r);
        check(std::fabs(l[580] - 1.0f) < 1e-4f && std::fabs(l[100]) < 1e-6f, "10 ms is 480 frames later");
        const auto params = p->params();
        check(params.size() == 1 && params[0].name == "Mix" && params[0].text == "1.00", "its knob is named and shown");
    }
    {
        const char* bad[] = {
            "TDV1\nnode reverb -\noutput 0\n",
            "TDV1\nnode gain -\nin 0 i\nin 1 p3\noutput 0\n",
            "TDV1\nnode gain -\nin 0 i +\nin 1 k0\noutput 0\n",
            "TDV1\nnode gain -\nin 0 i\noutput 0\n",
            "TDV1\nwarp 1\n",
            "TDV1\nversion 2147483648\nnode gain -\nin 0 i\nin 1 k0\noutput 0\n",
            "TDV1\nnode gain -\nin 0 i\nin 1 k0\noutput 0.9\n",
            "TDV1\nnode gain -\nin 1 k0\nin 0 i\noutput 0\n",
            "TDNO\n",
        };
        bool all = true;
        for (const char* b : bad) { err.clear(); all = all && !makeDevice(b, 48000, 128, err) && !err.empty(); }
        check(all, "programs that don't check out are refused with a reason");
        std::string deep = "TDV1\nnode gain -\nin 0";
        for (int i = 0; i < 40; ++i) deep += " k1";
        for (int i = 0; i < 39; ++i) deep += " +";
        deep += "\nin 1 k0\noutput 0\n";
        check(!makeDevice(deep, 48000, 128, err), "an expr deeper than the VM's stack is refused");
    }
    {
        auto p = makeDevice("TDV1\nname Nothing\n", 48000, 128, err);
        std::vector<float> l(256, 0.25f), r(256, -0.25f);
        run(*p, l, r);
        check(p && l[200] == 0.25f && r[200] == -0.25f, "a device with no blocks passes its input through");
    }
    {
        auto p = makeDevice(kDelay, 48000, 128, err);
        p->setParam(0, 0.25f);
        const auto st = p->state();
        const std::string s(st.begin(), st.end());
        check(s.find("\nvalues 0.25\nsource\nname = \"Ten\"\n") != std::string::npos, "settings keep the knob and the file");
        auto q = makeDevice(s, 48000, 128, err);
        float v = 0;
        std::string text;
        q->paramValue(0, v, text);
        check(std::fabs(v - 0.25f) < 1e-6f && text == "0.25", "settings read back as set");
        // A new version (time 20 ms) keeps Mix at 0.25 and crossfades in: never louder than the louder of the two.
        std::vector<uint8_t> v2;
        const std::string next = withVersion(withVersion(kDelay, "version 1", "version 2"), "in 1 k10", "in 1 k20");
        v2.assign(next.begin(), next.end());
        std::vector<float> l(4800, 0.5f), r(4800, 0.5f);
        run(*q, l, r);
        q->setState(v2);
        q->paramValue(0, v, text);
        check(std::fabs(v - 0.25f) < 1e-6f, "a new version keeps a knob of the same name");
        std::vector<float> l2(4800, 0.5f), r2(4800, 0.5f);
        run(*q, l2, r2);
        float most = 0;
        for (float x : l2) most = std::max(most, std::fabs(x));
        check(most <= 0.5f * 0.25f * 1.4143f + 1e-4f && std::fabs(l2[4000] - 0.125f) < 1e-4f, "the swap crossfades and settles on the new one");
    }
    {
        // Feedback past 1 is held under 1, and a gain of +200 dB is held at +12 dBFS.
        const std::string loud = "TDV1\nname Loud\nnode delay 10\nin 0 i\nin 1 k1\nin 2 k5\n"
                                 "node gain -\nin 0 n0\nin 1 k200\noutput 1\n";
        auto p = makeDevice(loud, 48000, 128, err);
        std::vector<float> l(48000, 0.5f), r(48000, 0.5f);
        run(*p, l, r);
        bool finite = true;
        float most = 0;
        for (float x : l) { finite = finite && std::isfinite(x); most = std::max(most, std::fabs(x)); }
        check(finite && most <= 4.0f, "a device that blows up stays finite and under +12 dBFS");
    }
    {
        // The VM turns any non-finite step into 0, but a bare knob can still map to NaN
        // (hi - lo overflows): the delay then reads one sample back, with no undefined cast.
        for (const char* def : {"-1e308", "0", "1e308"}) {
            const std::string prog = std::string("TDV1\nname Odd\nparam time -1e308 1e308 ") + def +
                                     " lin 0 - Time\nnode delay 100\nin 0 i\nin 1 p0\nin 2 k0\noutput 0\n";
            auto p = makeDevice(prog, 48000, 128, err);
            check(p != nullptr, "a delay timed by an overflowing knob loads");
            if (!p) continue;
            std::vector<float> l(4800, 0.0f), r(4800, 0.0f);
            l[1000] = r[1000] = 1.0f;
            run(*p, l, r);
            bool finite = true;
            for (float x : l) finite = finite && std::isfinite(x);
            check(finite && std::fabs(l[1001] - 1.0f) < 1e-4f && std::fabs(l[1000]) < 1e-6f && std::fabs(l[1002]) < 1e-6f,
                  "a NaN delay time puts an impulse exactly one sample later");
        }
    }
    {
        auto p = makeDevice(kSine, 48000, 128, err);
        check(p && p->instrument(), "an instrument program loads as an instrument");
        if (p) {
            auto out = play(*p, 9600, {msg(1000, 0x90, 69, 127), msg(5800, 0x80, 69, 0)});
            int ups = 0;
            for (int i = 1001; i < 5800; ++i) ups += out[size_t(i - 1)] < 0 && out[size_t(i)] >= 0;
            check(peak(out, 0, 1000) == 0 && std::fabs(out[1000]) < 1e-6f && std::fabs(out[1006]) > 0.01f, "a note sounds from the frame it comes on");
            check(ups >= 43 && ups <= 45, "A4 plays at 440 Hz");
            check(peak(out, 1000, 5800) > 0.99f && peak(out, 5810, 9600) == 0, "note off lets go");
            p->reset();
            auto soft = play(*p, 4800, {msg(0, 0x90, 60, 64)});
            check(std::fabs(peak(soft, 0, 4800) - 64.0f / 127.0f) < 0.01f, "velocity is 0..1");
            p->reset();
            auto pedal = play(*p, 9600, {msg(0, 0xB0, 64, 127), msg(0, 0x90, 60, 127), msg(1000, 0x80, 60, 0), msg(5000, 0xB0, 64, 0)});
            check(peak(pedal, 2000, 5000) > 0.99f && peak(pedal, 5010, 9600) == 0, "the sustain pedal holds a note until it lifts");
            p->reset();
            auto three = play(*p, 4800, {msg(0, 0x90, 60, 127), msg(0, 0x90, 64, 127), msg(0, 0x90, 67, 127)});
            check(peak(three, 100, 4800) <= 2.0f + 1e-4f, "a third note on two voices steals one");
            p->reset();
            // A new version while a note is held: the note keeps sounding in the new one.
            std::vector<float> l(4864, 0.0f), r(4864, 0.0f);
            auto on = msg(0, 0x90, 69, 127);
            p->midi(&on, 1);
            BlockTime t;
            p->process(l.data(), r.data(), 128, t);
            const std::string v2 = withVersion(kSine, "version 1", "version 2");
            p->setState(std::vector<uint8_t>(v2.begin(), v2.end()));
            for (int at = 128; at < 4864; at += 128) { t.sample = at; p->process(l.data() + at, r.data() + at, 128, t); }
            check(peak(l, 2400, 4800) > 0.99f, "a held note keeps sounding through a new version");
        }
        const std::string effect = withVersion(withVersion(kSine, "kind instrument\n", ""), "voices 2\n", "");
        auto e = makeDevice(effect, 48000, 128, err);
        check(e && !e->instrument(), "a program without `kind instrument` is an effect");
    }
    {
        // Each note, and two echoes an octave up at half and one beat (120 BPM: 12000 and 24000 frames), half as loud.
        const std::string echo =
            "TDV1\nname Echo\nby test\nversion 1\ntail 0\nkind midi\n"
            "param spread 0 24 12 lin 25 - Spread\n"
            "node rule 1\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\n"
            "node rule 2\nin 0 vn p0 +\nin 1 vv k0.5 *\nin 2 vk k1 + k0.5 *\nin 3 k1\n"
            "source\nname = \"Echo\"\n";
        auto p = makeDevice(echo, 48000, 128, err);
        check(p && p->midiEffect() && !p->instrument(), "a MIDI device program loads as a MIDI device");
        if (p) {
            auto got = made(*p, 30000, {msg(10, 0x90, 60, 100), msg(4800, 0x80, 60, 0), msg(5000, 0xE0, 0, 100)});
            check(has(got, 10, 0x90, 60, 100) && has(got, 4800, 0x80, 60, -1), "the played note goes through as played");
            check(has(got, 12010, 0x90, 72, 50) && has(got, 24010, 0x90, 72, 50), "its echoes come at their delays, as loud as the rule says");
            check(has(got, 16800, 0x80, 72, -1) && has(got, 28800, 0x80, 72, -1), "each echo ends as long after its start as the played note did");
            check(has(got, 5000, 0xE0, 0, 100), "a pitch bend goes through as it came");
            int ons = 0;
            for (const auto& e : got) ons += (e.status & 0xF0) == 0x90;
            check(ons == 3, "nothing more");
        }
        const std::string arp =
            "TDV1\nname Arp\nby test\nversion 1\ntail 0\nkind midi\n"
            "node rule 1\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\n"
            "node arp up\nin 0 k0.25\nin 1 k1\nin 2 k0.5\n"
            "source\nname = \"Arp\"\n";
        auto a = makeDevice(arp, 48000, 128, err);
        check(a != nullptr, "an arp loads");
        if (a) {
            // 64 and 60 held from frame 0: sixteenths (6000 frames) up from 60, each half a step long.
            auto got = made(*a, 24000, {msg(0, 0x90, 64, 90), msg(0, 0x90, 60, 90), msg(20000, 0x80, 64, 0), msg(20000, 0x80, 60, 0)});
            check(has(got, 0, 0x90, 60, 90) && has(got, 3000, 0x80, 60, -1) && has(got, 6000, 0x90, 64, 90) && has(got, 12000, 0x90, 60, 90) && has(got, 18000, 0x90, 64, 90),
                  "the arp plays the held notes up, a step a sixteenth, half a step long");
            int after = 0;
            for (const auto& e : got) after += e.frame > 21000 && (e.status & 0xF0) == 0x90;
            check(after == 0, "the arp stops when the keys are let go");
        }
    }
    {
        // A rule's own length (in 4): a strum's notes ring 2 beats (48000 frames at 120 BPM) past a short key press.
        const std::string strum =
            "TDV1\nname Strum\nby test\nversion 1\ntail 0\nkind midi\n"
            "node rule 3\nin 0 vn vk k4 * +\nin 1 vv\nin 2 vk k0.125 *\nin 3 k1\nin 4 k2\n"
            "source\nname = \"Strum\"\n";
        auto p = makeDevice(strum, 48000, 128, err);
        check(p != nullptr, "a rule with a length loads");
        if (p) {
            auto got = made(*p, 80000, {msg(0, 0x90, 60, 100), msg(1000, 0x80, 60, 0)});
            check(has(got, 0, 0x90, 60, 100) && has(got, 3000, 0x90, 64, 100) && has(got, 6000, 0x90, 68, 100), "the strum's notes start an eighth of a beat apart");
            check(has(got, 48000, 0x80, 60, -1) && has(got, 51000, 0x80, 64, -1) && has(got, 54000, 0x80, 68, -1), "each rings its own 2 beats, not the key's 1000 frames");
            int offs = 0;
            for (const auto& e : got) offs += (e.status & 0xF0) == 0x80;
            check(offs == 3, "and ends once");
        }
    }
    {
        // Stereo names: mid/side through left, right and channel. Width 0 makes both sides the mid.
        const std::string ms =
            "TDV1\nname MS\nby test\nversion 1\ntail 0\n"
            "node gain -\nin 0 il ir + k2 / il ir - k2 / k0 * k1 k2 ch * - * +\nin 1 k0\n"
            "node gain -\nin 0 ch\nin 1 k0\n"
            "output 0\nsource\nname = \"MS\"\n";
        auto p = makeDevice(ms, 48000, 128, err);
        check(p != nullptr, "a device reading left, right and channel loads");
        if (p) {
            std::vector<float> l(256, 0.8f), r(256, 0.2f);
            run(*p, l, r);
            check(std::fabs(l[200] - 0.5f) < 1e-4f && std::fabs(r[200] - 0.5f) < 1e-4f, "left and right are read from either channel: width 0 gives the mid on both");
        }
        const std::string side = "TDV1\nname Ch\nby test\nversion 1\ntail 0\nnode gain -\nin 0 ch\nin 1 k0\noutput 0\nsource\n";
        auto q = makeDevice(side, 48000, 128, err);
        if (q) {
            std::vector<float> l(256, 0.0f), r(256, 0.0f);
            run(*q, l, r);
            check(std::fabs(l[200]) < 1e-6f && std::fabs(r[200] - 1.0f) < 1e-6f, "channel is 0 on the left, 1 on the right");
        }
    }
    {  // ---- edge cases ----
        const std::string chain =
            "TDV1\nname Edge\nby test\nversion 1\ntail 1\nparam cut 100 8000 1200 log 0 Hz Cut\n"
            "node lfo sine\nin 0 k3\nin 1 k0\nin 2 k0\n"
            "node filter lp\nin 0 i\nin 1 p0 n0 k0.3 * k1 + *\nin 2 k4\nin 3 k0\n"
            "node delay 200\nin 0 n1\nin 1 k7.5\nin 2 k0.6\n"
            "node mix -\nin 0 n1\nin 1 n2 k0.5 *\n"
            "output 3\nsource\n";
        // The same sound whatever blocks the host cuts it into.
        std::vector<float> ref;
        bool same = true;
        for (int block : {1, 37, 128, 512}) {
            auto p = makeDevice(chain, 48000, 512, err);
            if (!p) { same = false; break; }
            std::vector<float> l(9600), r(9600);
            for (size_t i = 0; i < l.size(); ++i) l[i] = r[i] = float(std::sin(double(i) * 0.05) * 0.5);
            run(*p, l, r, block);
            if (ref.empty()) ref = l;
            else for (size_t i = 0; i < l.size(); ++i) same = same && std::fabs(l[i] - ref[i]) < 1e-6f;
        }
        check(same, "a device sounds the same in blocks of 1, 37, 128 or 512 frames");
        // NaN and infinity in: the output stays finite and comes back once the input does.
        {
            auto p = makeDevice(chain, 48000, 128, err);
            std::vector<float> l(4800, 0.2f), r(4800, 0.2f);
            for (int i = 100; i < 200; ++i) { l[size_t(i)] = std::nanf(""); r[size_t(i)] = INFINITY; }
            if (p) run(*p, l, r);
            bool finite = p != nullptr;
            for (size_t i = 0; i < l.size(); ++i) finite = finite && std::isfinite(l[i]) && std::isfinite(r[i]) && std::fabs(l[i]) <= 4.0f;
            check(finite && peak(l, 4000, 4800) > 0.01f, "NaN or infinity in: the output stays finite and the sound comes back");
        }
        // Other rates: a 10 ms delay is 960 frames at 96 kHz.
        {
            auto p = makeDevice(withVersion(kDelay, "in 1 k10", "in 1 k10"), 96000, 128, err);
            std::vector<float> l(2048, 0.0f), r(2048, 0.0f);
            l[0] = r[0] = 1.0f;
            if (p) run(*p, l, r);
            check(p && std::fabs(l[960] - 1.0f) < 1e-6f && std::fabs(l[959]) < 1e-6f, "a 10 ms delay at 96 kHz is 960 frames");
        }
        // `bpm` is the song's tempo.
        {
            auto p = makeDevice("TDV1\nname B\nnode gain -\nin 0 bpm k0.001 *\nin 1 k0\noutput 0\nsource\n", 48000, 128, err);
            std::vector<float> l(128, 0.0f), r(128, 0.0f);
            BlockTime t;
            t.bpm = 90;
            if (p) p->process(l.data(), r.data(), 128, t);
            check(p && std::fabs(l[64] - 0.09f) < 1e-6f, "bpm reads the song's tempo");
        }
        // The thread's own denormal setting is back after a device ran.
#if defined(__x86_64__) || defined(_M_X64)
        {
            auto p = makeDevice(chain, 48000, 128, err);
            const unsigned was = _mm_getcsr();
            _mm_setcsr(was & ~0x8040u);
            std::vector<float> l(128, 0.1f), r(128, 0.1f);
            BlockTime t;
            if (p) p->process(l.data(), r.data(), 128, t);
            const unsigned after = _mm_getcsr();
            _mm_setcsr(was);
            check(p && (after & 0x8040u) == 0, "a device flushes denormals only while it runs");
        }
#endif
        // A rule repeating 64 times: 64 notes of one key, each its own sixteenth; 65 is refused.
        {
            const std::string gun =
                "TDV1\nname Gun\nkind midi\nnode rule 64\nin 0 vn\nin 1 vv\nin 2 vk k0.25 *\nin 3 k1\nin 4 k0.125\nsource\n";
            auto p = makeDevice(gun, 48000, 128, err);
            auto got = p ? made(*p, 48000 * 9, {msg(0, 0x90, 60, 100), msg(100, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            int ons = 0, offs = 0;
            for (const auto& e : got) ons += (e.status & 0xF0) == 0x90 && e.data2 > 0, offs += (e.status & 0xF0) == 0x80;
            check(p && ons == 64 && offs == 64 && has(got, 63 * 6000, 0x90, 60, 100), (std::string("a rule repeats up to 64 times (") + std::to_string(ons) + " notes)").c_str());
            std::string five;
            for (int i = 0; i < 5; ++i) five += "node rule 64\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\n";
            check(!makeDevice("TDV1\nname Five\nkind midi\n" + five + "source\n", 48000, 128, err), "rules making more than 256 notes of one key are refused");
        }
        // Key release (rule options `h` and `r`): a hold rule's notes stop when the key is let go; an `r` rule plays
        // on the release, as long as the key was held.
        {
            const auto count = [](const std::vector<MidiEvent>& got, int& ons, int& offs) {
                ons = offs = 0;
                for (const auto& e : got) ons += (e.status & 0xF0) == 0x90 && e.data2 > 0, offs += (e.status & 0xF0) == 0x80;
            };
            int ons = 0, offs = 0;
            const std::string gun =  // 64 sixteenths, each an eighth of a beat, stopping with the key
                "TDV1\nname Gun\nkind midi\nnode rule 64h\nin 0 vn\nin 1 vv\nin 2 vk k0.25 *\nin 3 k1\nin 4 k0.125\nsource\n";
            auto p = makeDevice(gun, 48000, 128, err);
            auto got = p ? made(*p, 48000 * 9, {msg(0, 0x90, 60, 100), msg(27000, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            count(got, ons, offs);
            check(p && ons == 5 && offs == 5 && has(got, 24000, 0x90, 60, 100) && has(got, 27000, 0x80, 60, -1),
                  (std::string("a hold rule's repeats stop when the key is let go (") + std::to_string(ons) + " notes of 64)").c_str());
            const std::string echo =  // 4 echoes a sixteenth apart, as long as the key, stopping with it
                "TDV1\nname Echo\nkind midi\nnode rule 4h\nin 0 vn vk +\nin 1 vv\nin 2 vk k0.25 *\nin 3 k1\nin 4 k0\nsource\n";
            p = makeDevice(echo, 48000, 128, err);
            got = p ? made(*p, 48000, {msg(0, 0x90, 60, 100), msg(9000, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            count(got, ons, offs);
            check(p && ons == 2 && offs == 2 && has(got, 9000, 0x80, 60, -1) && has(got, 15000, 0x80, 61, -1),
                  "a hold rule's notes that wait for the key's end: the ones not started never start, nor get an off");
            const std::string up =  // an octave up on the release, as long as the key was held
                "TDV1\nname Up\nkind midi\nnode rule 1\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\n"
                "node rule 1r\nin 0 vn k12 +\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nsource\n";
            p = makeDevice(up, 48000, 128, err);
            got = p ? made(*p, 48000, {msg(0, 0x90, 60, 100), msg(4800, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            count(got, ons, offs);
            check(p && ons == 2 && offs == 2 && has(got, 4800, 0x90, 72, 100) && has(got, 9600, 0x80, 72, -1) && !has(got, 0, 0x90, 72, -1),
                  "a release rule plays when the key is let go, as long as it was held");
        }
        // Tables in rules, and a seq stepping on the transport with no notes in (an empty MIDI track).
        {
            const std::string chord =  // each key a chord from a table: 0, 3, 7 above it
                "TDV1\nname Chord\nkind midi\ntable iv 0 3 7\nnode rule 3\nin 0 vn vk t0 +\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nsource\n";
            auto p = makeDevice(chord, 48000, 128, err);
            auto got = p ? made(*p, 9600, {msg(0, 0x90, 60, 100), msg(4800, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            check(p && has(got, 0, 0x90, 60, 100) && has(got, 0, 0x90, 63, 100) && has(got, 0, 0x90, 67, 100) && has(got, 4800, 0x80, 67, -1),
                  "a rule reads a table by index (note + iv[k])");
            check(!makeDevice("TDV1\nname T\nkind midi\nnode rule 1\nin 0 vn t0 +\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nsource\n", 48000, 128, err),
                  "a table read past the tables there are is refused");
            const std::string seq =  // 3 steps of a table, a sixteenth each, half a step long; step 1 is a rest
                "TDV1\nname Seq\nkind midi\ntable notes 0 3 7\ntable on 1 0 1\nparam run 0 1 1 lin 2 - Run\n"
                "node rule 1\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\n"
                "node seq -\nin 0 k0.25\nin 1 k3\nin 2 k48 vk t0 +\nin 3 k0.5\nin 4 k0\nin 5 p0 k1 == vk t1 k0 > and\nsource\n";
            p = makeDevice(seq, 48000, 128, err);
            got = p ? made(*p, 48000, {}, true) : std::vector<MidiEvent>{};
            int ons = 0;
            for (const auto& e : got) ons += (e.status & 0xF0) == 0x90 && e.data2 > 0;
            check(p && ons == 5 && has(got, 0, 0x90, 48, 64) && !has(got, 6000, 0x90, 51, -1) && has(got, 12000, 0x90, 55, 64) && has(got, 15000, 0x80, 55, -1)
                  && has(got, 18000, 0x90, 48, 64) && has(got, 36000, 0x90, 48, 64),
                  (std::string("a seq plays its steps on an empty track, a sixteenth apart, rests skipped (") + std::to_string(ons) + " notes)").c_str());
            auto q = makeDevice(seq, 48000, 128, err);
            got = q ? made(*q, 48000, {msg(0, 0x90, 60, 100)}, false) : std::vector<MidiEvent>{};
            check(q && got.empty(), "a seq is quiet while the song is stopped, and a played key doesn't sound");
            // A reset (the song jumps back to where it was) plays the step it lands on again.
            auto r = makeDevice(seq, 48000, 128, err);
            if (r) (void)made(*r, 128, {}, true);
            if (r) r->reset();
            got = r ? made(*r, 128, {}, true) : std::vector<MidiEvent>{};
            check(r && has(got, 0, 0x90, 48, 64), "after a reset a seq plays the step it lands on again");
            // A rule reads the seq's step (`vt`): on step 2 of 4 it adds an octave.
            const std::string stepRule =
                "TDV1\nname Steps\nkind midi\nnode rule 1\nin 0 vn vt k2 == k12 * +\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\n"
                "node seq -\nin 0 k0.25\nin 1 k4\nin 2 k48\nin 3 k0.5\nin 4 k0\nin 5 k1\nsource\n";
            auto sr = makeDevice(stepRule, 48000, 128, err);
            got = sr ? made(*sr, 30000, {}, true) : std::vector<MidiEvent>{};
            check(sr && has(got, 0, 0x90, 48, 64) && has(got, 6000, 0x90, 48, 64) && has(got, 12000, 0x90, 60, 64) && has(got, 18000, 0x90, 48, 64) && has(got, 24000, 0x90, 48, 64),
                  (std::string("a rule reads the seq's step (") + (sr ? "" : err) + ")").c_str());
            check(!makeDevice("TDV1\nname S\nnode gain -\nin 0 i vt *\nin 1 k0\noutput 0\nsource\n", 48000, 128, err), "only a MIDI device reads a seq's step");
            // State between notes: each key plays the last key's pitch (the first time its starting value, 50), then
            // remembers its own; reset() starts it over.
            const std::string memo =
                "TDV1\nname Memo\nkind midi\nstate last 50\nnode rule 1=0\nin 0 x0\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0.25\nin 5 vn\nsource\n";
            auto me = makeDevice(memo, 48000, 128, err);
            got = me ? made(*me, 48000, {msg(0, 0x90, 60, 100), msg(100, 0x80, 60, 0), msg(12000, 0x90, 64, 100), msg(12100, 0x80, 64, 0), msg(24000, 0x90, 67, 100)}) : std::vector<MidiEvent>{};
            check(me && has(got, 0, 0x90, 50, 100) && has(got, 12000, 0x90, 60, 100) && has(got, 24000, 0x90, 64, 100),
                  (std::string("a rule remembers the last key in a state (") + (me ? "" : err) + ")").c_str());
            if (me) me->reset();
            got = me ? made(*me, 2000, {msg(0, 0x90, 70, 100)}) : std::vector<MidiEvent>{};
            check(me && has(got, 0, 0x90, 50, 100), "reset() puts a state back to its starting value");
            // `vm`: the note a rule just made. Each note climbs 2 above the one before, whatever the key.
            const std::string climb =
                "TDV1\nname Climb\nkind midi\nstate last 48\nnode rule 1=0\nin 0 x0 k2 +\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0.25\nin 5 vm\nsource\n";
            auto cl = makeDevice(climb, 48000, 128, err);
            got = cl ? made(*cl, 30000, {msg(0, 0x90, 60, 100), msg(12000, 0x90, 30, 100), msg(24000, 0x90, 90, 100)}) : std::vector<MidiEvent>{};
            check(cl && has(got, 0, 0x90, 50, 100) && has(got, 12000, 0x90, 52, 100) && has(got, 24000, 0x90, 54, 100), "a set reads the note it made (vm)");
            check(!makeDevice("TDV1\nname S\nstate a 1\nnode gain -\nin 0 i x0 *\nin 1 k0\noutput 0\nsource\n", 48000, 128, err), "only a MIDI device has state");
            check(!makeDevice("TDV1\nname S\nkind midi\nstate a 1\nnode rule 1=3\nin 0 vn\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nin 5 vm\nsource\n", 48000, 128, err), "a set of a state there isn't is refused");
            check(!makeDevice("TDV1\nname S\nkind midi\nnode rule 1\nin 0 vm\nin 1 vv\nin 2 k0\nin 3 k1\nin 4 k0\nsource\n", 48000, 128, err), "the made pitch is read only in a set");
        }
        // A flood of notes into a MIDI device that repeats each 16 times: no crash, and every note it starts ends.
        {
            const std::string many =
                "TDV1\nname Many\nkind midi\nnode rule 16\nin 0 vn\nin 1 vv\nin 2 vk k0.01 *\nin 3 k1\nin 4 k0\nsource\n";
            auto p = makeDevice(many, 48000, 128, err);
            std::vector<MidiEvent> ev;
            for (int k = 0; k < 120; ++k) ev.push_back(msg(k, 0x90, k, 100));
            for (int k = 0; k < 120; ++k) ev.push_back(msg(6000 + k, 0x80, k, 0));
            auto got = p ? made(*p, 48000, ev) : std::vector<MidiEvent>{};
            int on[128] = {};
            for (const auto& e : got) {
                if ((e.status & 0xF0) == 0x90 && e.data2 > 0) ++on[e.data1];
                else if ((e.status & 0xF0) == 0x80 || (e.status & 0xF0) == 0x90) --on[e.data1];
            }
            int stuck = 0;
            for (int k = 0; k < 128; ++k) stuck += on[k] > 0;
            check(p && !got.empty() && stuck == 0, "a flood of notes through a MIDI device leaves no note hanging");
        }
    }
    {  // ---- voices: stealing, legato, notes on one pitch ----
        // Two voices, a third note steals one: no jump bigger than a sine's own step (a cut would jump ~0.5).
        {
            auto p = makeDevice(kSine, 48000, 128, err);
            auto out = p ? play(*p, 9600, {msg(0, 0x90, 69, 127), msg(1000, 0x90, 76, 127), msg(2011, 0x90, 81, 127)}) : std::vector<float>{};
            float jump = 0;
            for (size_t i = 1990; i < 2100 && i < out.size(); ++i) jump = std::max(jump, std::fabs(out[i] - out[i - 1]));
            check(p && jump < 0.2f, "a stolen voice fades out instead of clicking");
        }
        // One voice: a second key while the first is down is legato (the env doesn't start again); the first key's
        // off doesn't end it, the second's does.
        {
            const std::string mono =
                "TDV1\nname Mono\nversion 1\ntail 0\nkind instrument\nvoices 1\n"
                "node env -\nin 0 vg\nin 1 k50\nin 2 k10\nin 3 k1\nin 4 k10\n"
                "node gain -\nin 0 n0 k0.5 *\nin 1 k0\n"
                "output 1\nsource\n";
            auto p = makeDevice(mono, 48000, 128, err);
            auto out = p ? play(*p, 24000, {msg(0, 0x90, 60, 100), msg(9600, 0x90, 64, 100), msg(12000, 0x80, 60, 0), msg(18000, 0x80, 64, 0)}) : std::vector<float>{};
            check(p && out.size() == 24000 && out[9700] > 0.49f && out[15000] > 0.49f && out[20000] < 0.01f,
                  "one voice plays legato: the env holds over the second key and ends with that key");
        }
        // A slew starts where its input does: a glide from the first note's pitch, not from 0.
        {
            const auto sl = source("node slew -\nin 0 k2\nin 1 k100\noutput 0\n", 8);
            check(!sl.empty() && std::fabs(sl[0] - 2.0f) < 1e-6f, "a slew's first value is its input's");
        }
        // Two notes on one pitch overlap: the first one's off leaves the second sounding.
        {
            auto p = makeDevice(kSine, 48000, 128, err);
            auto out = p ? play(*p, 9600, {msg(0, 0x90, 69, 127), msg(1000, 0x90, 69, 127), msg(2000, 0x80, 69, 0), msg(6000, 0x80, 69, 0)}) : std::vector<float>{};
            check(p && peak(out, 3000, 4000) > 0.5f && peak(out, 9000, 9600) < 0.01f, "overlapping notes on one pitch each end on their own off");
        }
        // A reset (a hard transport jump) drops what a MIDI device still owes: its echo of a note from before
        // doesn't come after, and the next note on that pitch ends on its own off.
        {
            const std::string echo =
                "TDV1\nname Echo\nkind midi\nnode rule 2\nin 0 vn\nin 1 vv\nin 2 vk k0.25 *\nin 3 k1\nin 4 k0\nsource\n";
            auto p = makeDevice(echo, 48000, 128, err);
            if (p) (void)made(*p, 1024, {msg(0, 0x90, 60, 100)});
            if (p) p->reset();
            auto got = p ? made(*p, 24000, {msg(1024, 0x90, 60, 100), msg(2048, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            int stale = 0, on = 0;
            for (const auto& e : got) {
                const bool isOn = (e.status & 0xf0) == 0x90 && e.data2 > 0;
                stale += isOn && e.frame > 3000 && e.frame < 6500;
                if (e.data1 == 60) on = isOn;
            }
            check(p && stale == 0 && on == 0 && has(got, 2048, 0x80, 60, -1), "a reset drops a MIDI device's notes still to come");
        }
        // The same pitch on two channels: channel 2's off ends channel 2's note, not channel 1's older one.
        {
            auto p = makeDevice(kSine, 48000, 128, err);
            auto out = p ? play(*p, 9600, {msg(0, 0x90, 69, 127), msg(1000, 0x91, 69, 10), msg(2000, 0x81, 69, 0)}) : std::vector<float>{};
            check(p && peak(out, 8000, 9600) > 0.4f, "a note-off ends the note on its own channel");
        }
        // A MIDI device's echo over its own note: started again, and only the last off ends it.
        {
            const std::string echo =
                "TDV1\nname Echo\nkind midi\nnode rule 2\nin 0 vn\nin 1 vv\nin 2 vk k0.25 *\nin 3 k1\nin 4 k0\nsource\n";
            auto p = makeDevice(echo, 48000, 128, err);
            auto got = p ? made(*p, 24000, {msg(0, 0x90, 60, 100), msg(12000, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            check(p && has(got, 0, 0x90, 60, 100) && has(got, 6000, 0x80, 60, -1) && has(got, 6000, 0x90, 60, 100) && !has(got, 12000, 0x80, 60, -1) && has(got, 18000, 0x80, 60, -1),
                  "a MIDI device's notes on one pitch: the next starts it again, only the last off ends it");
        }
        // Two notes a MIDI device makes on one pitch at (nearly) the same time: one note lasting to the later end,
        // never one cut to 0 s by the other's start (a chord's note on the played key; bounces landing together).
        {
            const std::string twice =  // the note twice, 24 frames apart; the second rings 1 beat on its own
                "TDV1\nname Twice\nkind midi\nnode rule 2\nin 0 vn\nin 1 vv\nin 2 vk k0.001 *\nin 3 k1\nin 4 vk k1 *\nsource\n";
            auto p = makeDevice(twice, 48000, 128, err);
            auto got = p ? made(*p, 48000, {msg(0, 0x90, 60, 100), msg(4800, 0x80, 60, 0)}) : std::vector<MidiEvent>{};
            int ons = 0, offs = 0, firstOff = -1;
            for (const auto& e : got) {
                if ((e.status & 0xF0) == 0x90 && e.data2 > 0) ++ons;
                else if ((e.status & 0xF0) == 0x80) { ++offs; if (firstOff < 0) firstOff = e.frame; }
            }
            check(p && ons == 1 && offs == 1 && has(got, 0, 0x90, 60, 100) && firstOff == 24 + 24000,
                  "two notes on one pitch at once join: one note, to the later end (no 0 s note)");
        }
        // A reset right after a steal: the stolen voice's fade doesn't play on into silence.
        {
            auto p = makeDevice(kSine, 48000, 128, err);
            if (p) play(*p, 2048, {msg(0, 0x90, 69, 127), msg(1000, 0x90, 76, 127), msg(2011, 0x90, 81, 127)});
            if (p) p->reset();
            auto after = p ? play(*p, 512, {}) : std::vector<float>{};
            check(p && after.size() == 512 && peak(after, 0, 512) < 1e-6f, "a reset ends a stolen voice's fade");
        }
        // Long-delayed notes filling the queue: a note sent always has room for its off, none is left hanging.
        // The first note is soft, so it has no length of its own and waits for its key (one queue entry, not two):
        // the queue then fills to its last entry, where an on without room for its off must not go out.
        {
            const std::string later =  // each note 64 beats later (32 s at 120); a loud one a beat long
                "TDV1\nname Later\nkind midi\nnode rule 1\nin 0 vn\nin 1 vv\nin 2 k64\nin 3 k1\nin 4 vv k0.5 >\nsource\n";
            auto p = makeDevice(later, 48000, 128, err);
            std::vector<MidiEvent> in{msg(0, 0x90, 30, 20)};
            for (int i = 1; i < 1500; ++i) in.push_back(msg(i * 128, 0x90, 36 + i % 48, 100));  // one a block, all queued before the first is due
            auto got = p ? made(*p, 48000 * 38, in) : std::vector<MidiEvent>{};
            int ons = 0, offs = 0;
            for (const auto& e : got) ons += (e.status & 0xf0) == 0x90 && e.data1 != 30, offs += (e.status & 0xf0) == 0x80;
            check(p && ons > 500 && offs == ons, (std::string("a full queue takes a note only with room for its off (") + std::to_string(ons) + " on, " + std::to_string(offs) + " off)").c_str());
        }
        // Keys held while their notes wait 64 beats: the queue fills with ons, and every key's release still gets in,
        // so no pitch is left on at the end.
        {
            const std::string later =  // 16 notes a key, 64 beats later, as long as the key is held
                "TDV1\nname Wait\nkind midi\nnode rule 16\nin 0 vn vk +\nin 1 vv\nin 2 k64\nin 3 k1\nin 4 k0\nsource\n";
            auto p = makeDevice(later, 48000, 128, err);
            std::vector<MidiEvent> in;
            // 1,024 notes asked for, keys over 20 ms apart (a pitch two keys make sooner joins into one note)
            for (int i = 0; i < 64; ++i) in.push_back(msg(i * 1024, 0x90, 36 + i, 100));
            for (int i = 0; i < 64; ++i) in.push_back(msg(70000 + i * 128, 0x80, 36 + i, 0));     // all let go before any is due
            auto got = p ? made(*p, 48000 * 34, in) : std::vector<MidiEvent>{};
            int on[128] = {}, ons = 0, left = 0;
            for (const auto& e : got) {
                const bool isOn = (e.status & 0xf0) == 0x90 && e.data2 > 0;
                on[e.data1 & 0x7f] = isOn, ons += isOn;
            }
            for (int v : on) left += v;
            check(p && ons > 300 && left == 0, (std::string("held keys' releases always fit in a full queue (") + std::to_string(ons) + " on, " + std::to_string(left) + " left on)").c_str());
        }
        // An odd fill: the first key's 15 notes go out at once (each still owes its off), the other keys' notes wait
        // 64 beats, and the first key is let go last. Each note waiting for its key keeps two entries (its on and its off), so every off still fits.
        {
            const std::string later =
                "TDV1\nname Wait\nkind midi\nnode rule 16\nin 0 vn vk +\nin 1 vv\nin 2 k64 vn k36 > *\n"
                "in 3 vn k36 > vk k14.5 < +\nin 4 k0\nsource\n";
            auto p = makeDevice(later, 48000, 128, err);
            std::vector<MidiEvent> in;
            for (int i = 0; i < 33; ++i) in.push_back(msg(i * 128, 0x90, 36 + i, 100));
            for (int i = 1; i <= 33; ++i) in.push_back(msg(20000 + i * 128, 0x80, 36 + i % 33, 0));  // the first key last
            auto got = p ? made(*p, 48000 * 34, in) : std::vector<MidiEvent>{};
            int on[128] = {}, left = 0;
            for (const auto& e : got) if ((e.status & 0xf0) == 0x90 || (e.status & 0xf0) == 0x80) on[e.data1 & 0x7f] = (e.status & 0xf0) == 0x90 && e.data2 > 0;
            for (int v : on) left += v;
            int ons = 0; for (const auto& e : got) ons += (e.status & 0xf0) == 0x90 && e.data2 > 0;
            check(p && left == 0, (std::string("a note waiting for its key keeps room for its on and its off (") + std::to_string(ons) + " on, " + std::to_string(left) + " left on)").c_str());
        }
        // 256 notes overlapping on one pitch: the last, two beats long, isn't ended by the others' offs.
        {
            std::string prog = "TDV1\nname Pile\nkind midi\n";
            for (int r = 0; r < 16; ++r)
                prog += "node rule 16\nin 0 k60\nin 1 k1\nin 2 vk k0.001 * k" + std::to_string(r * 0.016) + " +\nin 3 k1\nin 4 " +
                        (r == 15 ? std::string("vk k14.5 > k1 +") : std::string("k1")) + "\n";
            prog += "source\n";
            auto p = makeDevice(prog, 48000, 128, err);
            auto got = p ? made(*p, 48000 * 2, {msg(0, 0x90, 40, 100)}) : std::vector<MidiEvent>{};
            int early = 0, offs = 0;
            for (const auto& e : got) {
                if ((e.status & 0xf0) != 0x80 || e.data1 != 60) continue;
                ++offs;
                early += e.frame > 24000 * 1.1 && e.frame < 24000 * 2.2;
            }
            check(p && offs > 0 && early == 0, (std::string("256 overlapping notes on a pitch: none ends the longest early (") + std::to_string(early) + " early offs)").c_str());
        }
    }
    {  // ---- a modulator with no blocks at all, only a controller ----
        auto p = makeDevice("TDV1\nname Wheel\nkind modulator\nmod wheel k1 cc\nsource\n", 48000, 512, err);
        check(p != nullptr, "a modulator of mods only loads");
        if (p) {
            std::vector<float> l(512, 0.3f), r(512, -0.3f);
            BlockTime t;
            t.rate = 48000;
            p->process(l.data(), r.data(), 512, t);
            float out[kMaxMods * kModSteps] = {};
            check(p->modOut(out, kMaxMods, kModSteps) == 4 && l[0] == 0.3f, "it runs with no output block");
        }
    }
    {  // ---- a modulator: its sound passes, its outputs come a step every 128 frames (DEV-13) ----
        const std::string m =
            "TDV1\nname Wob\nkind modulator\nnode lfo saw\nin 0 k93.75\nin 1 k0\nin 2 k0\n"
            "mod saw n0\nmod big n0 k4 *\nsource\n";
        auto p = makeDevice(m, 48000, 512, err);
        check(p && p->mods() == 2 && p->modIndex("big") == 1 && p->modIndex("nope") < 0, "a modulator loads with its outputs");
        if (p) {
            std::vector<float> l(512, 0.3f), r(512, -0.3f);
            BlockTime t;
            t.rate = 48000;
            p->process(l.data(), r.data(), 512, t);
            float out[kMaxMods * kModSteps] = {};
            const int n = p->modOut(out, kMaxMods, kModSteps);
            check(n == 4 && l[511] == 0.3f && r[0] == -0.3f, "four steps for 512 frames, the sound untouched");
            // A saw at 93.75 Hz rises over 512 frames: each step higher than the last; the second output clamps at 1.
            check(out[1] > out[0] && out[2] > out[1] && out[3] > out[2], "the steps follow the lfo");
            check(out[kModSteps + 3] == 1.0f && std::fabs(out[kModSteps] - std::clamp(out[0] * 4, -1.0f, 1.0f)) < 1e-6f, "outputs are clamped to -1..1");
            check(p->modOut(out, kMaxMods, kModSteps) == 0, "a step is handed over once");
            std::vector<float> a(128), b(128);
            for (int i = 0; i < 4; ++i) p->process(a.data() + 0, b.data(), 128, t);
            check(p->modOut(out, kMaxMods, kModSteps) == 4, "blocks cut in 128-frame parts add up");
        }
        check(!makeDevice("TDV1\nkind modulator\nnode lfo sine\nin 0 k1\nin 1 k0\nin 2 k0\nsource\n", 48000, 512, err), "a modulator with no mods is refused");
        check(!makeDevice("TDV1\nkind instrument\nnode osc sine\nin 0 vf\nin 1 k0.5\nin 2 k0\noutput 0\nmod a k1\nsource\n", 48000, 512, err), "an instrument with mods is refused");
        check(!makeDevice("TDV1\nnode gain -\nin 0 i\nin 1 k0\noutput 0\nmod a vn\nsource\n", 48000, 512, err), "a mod can't read a note");
    }
    {  // ---- the sources (DEV-15) ----
        const auto imp = source("node impulse -\nin 0 k0\nin 1 k100\noutput 0\n", 4800);
        int ticks = 0;
        for (float x : imp) ticks += x == 1.0f;
        check(ticks >= 9 && ticks <= 10, "impulse ticks 100 times a second");
        const auto res = source("node impulse -\nin 0 k1\nin 1 k0\nnode resonator -\nin 0 n0\nin 1 k1000\nin 2 k0.5\noutput 1\n", 24000);
        check(!res.empty() && std::abs(crossings(res, 0, 4800) - 200) <= 2, "a resonator rung once rings at its pitch");
        check(!res.empty() && peak(res, 0, 480) > 0.5f && peak(res, 23520, 24000) < peak(res, 0, 480) * 0.01f, "and dies away in its decay");
        const auto pl = source("node pluck -\nin 0 k480\nin 1 k1\nin 2 k2\nin 3 k1\noutput 0\n", 4800);
        double dot = 0, e = 0;
        for (int i = 1000; i < 2000; ++i) { dot += double(pl[size_t(i)]) * pl[size_t(i + 100)]; e += double(pl[size_t(i)]) * pl[size_t(i)]; }
        check(!pl.empty() && e > 1 && dot / e > 0.95, "pluck repeats one period (480 Hz: 100 frames)");
        const auto fm = source("node fm -\nin 0 k440\nin 1 k2\nin 2 k0\nin 3 k0\noutput 0\n", 1024);
        double most = 0;
        for (int i = 0; i < 1024; ++i) most = std::max(most, std::fabs(fm[size_t(i)] - std::sin(2 * M_PI * 440.0 * i / 48000.0)));
        check(!fm.empty() && most < 1e-4, "fm with index 0 is a sine");
        const auto fm2 = source("node fm -\nin 0 k440\nin 1 k2\nin 2 k5\nin 3 k0.3\noutput 0\n", 1024);
        check(!fm2.empty() && crossings(fm2, 0, 1024) > crossings(fm, 0, 1024) * 2 && peak(fm2, 0, 1024) <= 1.0f, "a deep index adds partials, still within -1..1");
        double r[5];
        const char* colors[] = {"white", "pink", "brown", "blue", "violet"};
        for (int c = 0; c < 5; ++c) r[c] = roughness(source(std::string("node noise ") + colors[c] + "\noutput 0\n", 48000));
        check(r[2] < r[1] && r[1] < r[0] && r[0] < r[4] && r[3] > r[1], "noise colors: brown, pink, white, violet from dark to bright; blue brighter than pink");
        // A sample of 300 frames at the engine's rate plays them once, from the trigger on.
        std::vector<float> v(300);
        for (int i = 0; i < 300; ++i) v[size_t(i)] = float(i % 50) / 100.0f - 0.25f;
        const std::string smp = sampleLine("hit", 48000, 1, v);
        std::vector<float> right;
        const auto sm = source("node sample hit\nin 0 k1\nin 1 k1\nin 2 k0\nin 3 k0\noutput 0\n", 600, &right, smp);
        bool same = !sm.empty();
        for (int i = 0; same && i < 300; ++i) same = std::fabs(sm[size_t(i)] - v[size_t(i)]) < 1e-4f && right[size_t(i)] == sm[size_t(i)];
        check(same && peak(sm, 301, 600) == 0.0f, "a sample plays its frames, mono in both sides, and stops at its end");
        const auto half = source("node sample hit\nin 0 k1\nin 1 k2\nin 2 k0\nin 3 k1\noutput 0\n", 600, nullptr, smp);
        check(!half.empty() && std::fabs(half[10] - v[20]) < 1e-4f && peak(half, 450, 600) > 0.2f, "speed 2 skips every other frame and loop goes round");
        check(source("node sample nope\nin 0 k1\nin 1 k1\nin 2 k0\nin 3 k0\noutput 0\n", 128, nullptr, smp).empty(), "a block naming no sample is refused");
        // Two cycles: one at +0.5, one at -0.5; pos morphs between them.
        std::vector<float> tab(4096);
        for (int i = 0; i < 4096; ++i) tab[size_t(i)] = i < 2048 ? 0.5f : -0.5f;
        const std::string wt = sampleLine("tab", 48000, 1, tab);
        const auto w0 = source("node wavetable tab\nin 0 k100\nin 1 k0\nin 2 k0\noutput 0\n", 256, nullptr, wt);
        const auto w1 = source("node wavetable tab\nin 0 k100\nin 1 k1\nin 2 k0\noutput 0\n", 256, nullptr, wt);
        const auto wh = source("node wavetable tab\nin 0 k100\nin 1 k0.5\nin 2 k0\noutput 0\n", 256, nullptr, wt);
        check(!w0.empty() && std::fabs(w0[100] - 0.5f) < 1e-3f && std::fabs(w1[100] + 0.5f) < 1e-3f && std::fabs(wh[100]) < 1e-3f, "a wavetable's pos morphs through its cycles");
        std::vector<float> noise(48000);
        uint32_t z = 1;
        for (auto& x : noise) { z = z * 1664525u + 1013904223u; x = float(int32_t(z)) / 4294967296.0f; }
        std::vector<float> gr;
        const auto gl = source("node grain cloud\nin 0 k0.5\nin 1 k50\nin 2 k40\nin 3 k1\nin 4 k0.2\nin 5 k1\noutput 0\n", 48000, &gr, sampleLine("cloud", 48000, 1, noise));
        double diff = 0;
        bool fine = !gl.empty();
        for (size_t i = 0; fine && i < gl.size(); ++i) { fine = std::isfinite(gl[i]) && std::fabs(gl[i]) < 2; diff += std::fabs(gl[i] - gr[i]); }
        check(fine && peak(gl, 4800, 48000) > 0.05f && diff > 100, "grains stay finite, sound, and spread across the sides");
    }
    {  // ---- shaping blocks (DEV-16) ----
        // An osc from before sync and drift (3 inputs) still loads and plays as it did.
        const auto old = source("node osc sine\nin 0 k1000\nin 1 k0.5\nin 2 k0\noutput 0\n", 480);
        check(!old.empty() && std::fabs(old[12] - std::sin(2 * M_PI * 1000 * 12 / 48000.0)) < 1e-6, "an osc of 3 inputs loads with sync and drift off");
        const auto sy = source("node osc saw\nin 0 k1000\nin 1 k0.5\nin 2 k0\nin 3 k300\nin 4 k0\noutput 0\n", 4800);
        int resets = 0;
        for (int i = 1; i < 4800; ++i) resets += sy[size_t(i)] < sy[size_t(i - 1)] - 0.5f;
        check(resets > 1000 * 0.1 + 300 * 0.1 - 3, "sync starts the wave over at the leader's rate too");
        const auto dr = source("node osc sine\nin 0 k1000\nin 1 k0.5\nin 2 k0\nin 3 k0\nin 4 k1\noutput 0\n", 96000);
        const int c1 = crossings(dr, 0, 48000), c2 = crossings(dr, 48000, 96000);
        check(std::abs(c1 - 2000) < 30 && c1 != c2, "drift wanders the pitch a little");
        const auto m0 = source("node morph -\nin 0 k100\nin 1 k0\nin 2 k0.5\nin 3 k0\noutput 0\n", 480);
        const auto m1 = source("node morph -\nin 0 k100\nin 1 k1\nin 2 k0.5\nin 3 k0\noutput 0\n", 480);
        check(!m0.empty() && std::fabs(m0[120] - 1.0f) < 1e-3f && m1[100] > 0.95f && m1[300] < -0.95f, "morph goes from a sine to a square");
        std::vector<float> ur;
        const auto ul = source("node unison saw\nin 0 k220\nin 1 k7\nin 2 k30\nin 3 k1\noutput 0\n", 48000, &ur);
        double ud = 0;
        for (size_t i = 0; i < ul.size(); ++i) ud += std::fabs(ul[i] - ur[i]);
        check(!ul.empty() && peak(ul, 0, 48000) < 2.5f && peak(ul, 0, 48000) > 0.3f && ud > 1000, "unison voices spread across the sides, near one voice's level");
        const auto h = source("node harmonia sine\nin 0 k100\nin 1 k12\nin 2 k0\nin 3 k0\nin 4 k0\noutput 0\n", 4800);
        const auto h2 = source("node harmonia sine\nin 0 k100\nin 1 k12\nin 2 k12\nin 3 k12\nin 4 k1\noutput 0\n", 4800);
        check(!h.empty() && crossings(h, 0, 4800) == crossings(source("node osc sine\nin 0 k100\nin 1 k0.5\nin 2 k0\noutput 0\n", 4800), 0, 4800) && crossings(h2, 0, 4800) > crossings(h, 0, 4800), "harmonia with mix 0 is its oscillator; mix adds the others");
        const std::string tone = "node osc sine\nin 0 k1000\nin 1 k0.5\nin 2 k0\nin 3 k0\nin 4 k0\n";
        const auto rm = source(tone + "node ringmod -\nin 0 n0\nin 1 k0\nin 2 k1\noutput 1\n", 480);
        check(!rm.empty() && peak(rm, 0, 480) < 1e-9f, "ringmod at 0 Hz is silent (sin 0)");
        const auto fs = source(tone + "node freqshift -\nin 0 n0\nin 1 k500\nin 2 k1\noutput 1\n", 48000);
        check(!fs.empty() && std::abs(crossings(fs, 24000, 48000) - 1500) < 40, "freqshift moves 1 kHz to 1.5 kHz");
        const auto fd = source(tone + "node freqshift -\nin 0 n0\nin 1 k-500\nin 2 k1\noutput 1\n", 48000);
        check(!fd.empty() && std::abs(crossings(fd, 24000, 48000) - 500) < 30, "and down to 500 Hz");
        const auto cr = source(tone + "node crush -\nin 0 n0\nin 1 k2\nin 2 k48000\nin 3 k1\noutput 1\n", 480);
        bool steps = !cr.empty();
        for (float x : cr) steps = steps && (x == 0.0f || std::fabs(std::fabs(x) - 0.5f) < 1e-6f || std::fabs(std::fabs(x) - 1.0f) < 1e-6f);
        check(steps, "2 bits leave -1, -0.5, 0, 0.5 and 1");
        // stages: gate for 0.5 s; 10 ms to 1, 200 ms to 0.4, 100 ms to 0.7 (held), then 300 ms to 0.
        const auto sg = source("node lfo square\nin 0 k1\nin 1 k0\nin 2 k0\nnode stages -\nin 0 n0\nin 1 k10\nin 2 k1\nin 3 k200\nin 4 k0.4\nin 5 k100\nin 6 k0.7\nin 7 k300\nin 8 k0\noutput 1\n", 48000);
        check(!sg.empty() && std::fabs(sg[480] - 1.0f) < 0.01f && std::fabs(sg[480 + 9600] - 0.4f) < 0.01f && std::fabs(sg[20000] - 0.7f) < 0.01f && sg[24000 + 14400 + 100] == 0.0f,
              "stages walks its levels, holds the last and releases to 0");
        const auto lz = source("node chaos lorenz\nin 0 k5\nin 1 k1\noutput 0\n", 96000);
        const auto lg = source("node chaos logistic\nin 0 k100\nin 1 k1\noutput 0\n", 48000);
        double jump = 0;
        for (size_t i = 1; i < lz.size(); ++i) jump = std::max(jump, double(std::fabs(lz[i] - lz[i - 1])));
        check(!lz.empty() && peak(lz, 0, 96000) > 0.3f && jump < 0.01, "lorenz wanders smoothly within -1..1");
        int values = 0;
        for (size_t i = 1; i < lg.size(); ++i) values += lg[i] != lg[i - 1];
        check(!lg.empty() && std::abs(values - 100) <= 2, "logistic steps 100 times a second");
    }
    {  // ---- MPE: pressure and slide on a note's own channel, bends ±48 there ----
        auto p = makeDevice("TDV1\nname M\nkind instrument\nvoices 2\nnode gain -\nin 0 vp k0 +\nin 1 k0\nnode gain -\nin 0 vs\nin 1 k0\nnode mix -\nin 0 n0 n1 +\nin 1 vn k100 /\noutput 2\nsource\n", 48000, 128, err);
        check(p != nullptr, "an instrument reading pressure and slide loads");
        if (p) {
            const auto out = play(*p, 1024, {msg(0, 0x91, 60, 100), msg(0, 0xD1, 64, 0), msg(256, 0xB1, 74, 127), msg(512, 0xE1, 0x7F, 0x7F)});
            check(std::fabs(out[100] - (64 / 127.0f + 0.6f)) < 1e-3f, "channel pressure reaches its note");
            check(std::fabs(out[300] - out[100] - 1.0f) < 1e-3f, "slide (CC 74) on its channel reaches it");
            check(std::fabs(out[700] - out[300] - 0.48f) < 0.01f, "a bend on its channel moves its note up to 48 semitones");
        }
    }
    {  // ---- tables and record (DEV-17) ----
        const std::string tb = "table seq 0 0.1 0.2 0.3\n";
        const auto t0 = source("node table seq\nin 0 k2.5\nin 1 k0\noutput 0\n", 8, nullptr, tb);
        const auto tg = source("node table seq\nin 0 k3.75\nin 1 k0.5\noutput 0\n", 8, nullptr, tb);
        const auto tw = source("node table seq\nin 0 k-1\nin 1 k0\noutput 0\n", 8, nullptr, tb);
        check(!t0.empty() && std::fabs(t0[0] - 0.2f) < 1e-6f && std::fabs(tg[0] - 0.15f) < 1e-6f && std::fabs(tw[0] - 0.3f) < 1e-6f, "a table steps, glides into the next value and wraps round");
        check(source("node table nope\nin 0 k0\nin 1 k0\noutput 0\n", 8, nullptr, tb).empty(), "a block naming no table is refused");
        // Record a slow saw for 2400 frames (rec = an lfo square at 10 Hz: high for its first 2400), then loop it.
        std::string err2;
        auto p = makeDevice("TDV1\nname R\nnode lfo square\nin 0 k10\nin 1 k0\nin 2 k0\nnode lfo saw\nin 0 k7\nin 1 k0\nin 2 k0\n"
                            "node record 1\nin 0 n1\nin 1 n0\nin 2 k1\nin 3 k0\noutput 2\nsource\n", 48000, 128, err2);
        check(p != nullptr, "a record block loads");
        if (p) {
            std::vector<float> l(4000, 0.0f), r(4000, 0.0f);
            run(*p, l, r);
            check(std::fabs(l[3000] - l[600]) < 1e-6f && std::fabs(l[2500] - l[100]) < 1e-6f && std::fabs(l[600] - l[100]) > 0.05f, "what it recorded loops after rec lets go");
        }
    }
    {  // ---- history, counter, voice and voices, modulators hearing notes (DEV-18) ----
        // A one-pole low-pass of your own: y = 0.1 x + 0.9 y one sample ago, through history.
        std::string e2;
        auto lp = makeDevice("TDV1\nname LP\nnode history -\nin 0 n1\nnode mix -\nin 0 i k0.1 *\nin 1 n0 k0.9 *\noutput 1\nsource\n", 48000, 128, e2);
        check(lp != nullptr, "blocks may read each other through history");
        if (lp) {
            std::vector<float> l(256, 1.0f), r(256, 1.0f);
            run(*lp, l, r);
            check(std::fabs(l[0] - 0.1f) < 1e-6f && std::fabs(l[1] - 0.19f) < 1e-6f && std::fabs(l[255] - 1.0f) < 1e-3f, "history gives the sample before: a low-pass of your own");
        }
        // counter: an impulse 1000 times a second (its first at frame 48), counting 0..3 from the first.
        const auto cn = source("node impulse -\nin 0 k0\nin 1 k1000\nnode counter -\nin 0 n0\nin 1 k4\nin 2 k0\noutput 1\n", 480);
        check(!cn.empty() && cn[10] == 0.0f && cn[120] == 1.0f && cn[170] == 2.0f && cn[220] == 3.0f && cn[260] == 0.0f, "counter counts rises and wraps at max");
        // voice and voices: each voice plays its index / 10.
        auto vp = makeDevice("TDV1\nname V\nkind instrument\nvoices 4\nnode gain -\nin 0 vi k10 / vc k100 / + vg *\nin 1 k0\noutput 0\nsource\n", 48000, 128, e2);
        check(vp != nullptr, "an instrument reading voice and voices loads");
        if (vp) {
            const auto out = play(*vp, 512, {msg(0, 0x90, 60, 100), msg(256, 0x90, 64, 100)});
            // one voice: 0/10 + 1/100; two: 0/10 + 1/10 + 2 × 2/100
            check(std::fabs(out[100] - 0.01f) < 1e-6f && std::fabs(out[400] - 0.14f) < 1e-6f, "voice is each voice's index, voices how many sound");
        }
        // A modulator hears notes, velocity, the gate and controllers.
        auto mp = makeDevice("TDV1\nname H\nkind modulator\nmod n vn k127 /\nmod g vg\nmod w k1 cc\nsource\n", 48000, 512, e2);
        check(mp != nullptr && mp->hearsNotes(), "a modulator reading notes loads and hears the track");
        if (mp) {
            std::vector<float> l(512), r(512);
            BlockTime t;
            const MidiEvent ev[] = {msg(0, 0x90, 127, 90), msg(0, 0xB0, 1, 127)};
            mp->midi(ev, 2);
            mp->process(l.data(), r.data(), 512, t);
            float out[kMaxMods * kModSteps] = {};
            mp->modOut(out, kMaxMods, kModSteps);
            check(out[0] == 1.0f && out[kModSteps] == 1.0f && out[2 * kModSteps] == 1.0f, "its mods read the note, the gate and cc(1)");
            const MidiEvent off[] = {msg(0, 0x80, 127, 0)};
            mp->midi(off, 1);
            mp->process(l.data(), r.data(), 512, t);
            mp->modOut(out, kMaxMods, kModSteps);
            check(out[kModSteps] == 0.0f && out[0] == 1.0f, "the gate falls when the key lifts; the last note stays");
        }
        check(!makeDevice("TDV1\nnode gain -\nin 0 i\nin 1 k0\noutput 0\nmod a vg\nsource\n", 48000, 512, e2), "an effect's mods still can't read a note");
    }
    {  // ---- displays (DEV-19): each block's lowest and highest of an expr, an XY pad's knobs ----
        std::string e3;
        auto p = makeDevice("TDV1\nname D\nparam a 0 1 0.25 lin 0 - A\nparam b 0 1 0.75 lin 0 - B\nnode gain -\nin 0 i\nin 1 k0\noutput 0\n"
                            "show meter lvl 0 1 i abs\nshow scope wave -1 1 i\nshow xy pad 0 1\nsource\n", 48000, 128, e3);
        check(p != nullptr, "a device with displays loads");
        if (p) {
            std::vector<float> l(128), r(128);
            for (int i = 0; i < 128; ++i) l[size_t(i)] = r[size_t(i)] = float(i % 32) / 32.0f - 0.5f;
            BlockTime t;
            p->process(l.data(), r.data(), 128, t);
            float out[16];
            const int n = p->shown(out, 16);
            check(n == 6 && out[1] == 0.5f && out[2] == -0.5f && std::fabs(out[3] - 15 / 32.0f) < 1e-6f, "a meter and a scope give the block's lowest and highest");
            check(out[4] == 0.25f && out[5] == 0.75f, "an XY pad gives its two knobs");
            p->shown(out, 16);
            check(std::isnan(out[0]), "nothing new since: none");
        }
        check(!makeDevice("TDV1\nnode gain -\nin 0 i\nin 1 k0\noutput 0\nshow xy pad 0 1\nsource\n", 48000, 128, e3), "an XY pad over knobs it lacks is refused");
    }
    {  // ---- the Inside window: Listen Here, Bypass Block and the taps (Leo 2026-12-08) ----
        std::string e4;
        auto p = makeDevice("TDV1\nname I\nnode gain -\nin 0 i k0.5 *\nin 1 k0\nnode gain -\nin 0 n0\nin 1 k-6.0206\noutput 1\nsource\n", 48000, 128, e4);
        check(p != nullptr, "a two-block device loads");
        if (p) {
            std::vector<float> l(128), r(128);
            BlockTime t;
            const auto run = [&]() { std::fill(l.begin(), l.end(), 1.0f), std::fill(r.begin(), r.end(), 1.0f); p->process(l.data(), r.data(), 128, t); return l[127]; };
            check(std::fabs(run() - 0.25f) < 1e-4f, "as written: half of half (the second block a gain of −6 dB)");
            p->setInside(0, -1, -1, -1, false);
            check(std::fabs(run() - 0.5f) < 1e-6f, "Listen Here on the first block hears it alone");
            p->setInside(-1, 1, 0, -1, false);
            check(std::fabs(run() - 0.5f) < 1e-6f, "the last block bypassed passes its input");
            p->setInside(-1, 0, -1, -1, false);
            check(std::fabs(run()) < 1e-6f, "a block bypassed with nothing to pass is silent");
            p->setInside(-1, -1, -1, 1, true);
            run();
            float tp[96];
            const int n = p->taps(tp, 96);
            check(n >= 1 + 2 + 1 + 2 * 2 + 2 && tp[0] == 2 && std::fabs(tp[1] - 0.5f) < 1e-6f && std::fabs(tp[2] - 0.25f) < 1e-4f, "taps: each block's peak");
            check(tp[3] == 2 && std::fabs(tp[4] - 0.5f) < 1e-6f && std::fabs(tp[6] + 6.0206f) < 1e-4f && std::fabs(tp[9] - 0.25f) < 1e-4f, "taps: the picked block's inputs and output");
            check(n == 19 && tp[10] == 2 && tp[11] == 2 && std::fabs(tp[12] - 0.5f) < 1e-6f && std::fabs(tp[13] - 0.5f) < 1e-6f && tp[14] == 0,
                  "taps: each block's output and inputs now (the first)");
            check(tp[15] == 2 && std::fabs(tp[16] - 0.25f) < 1e-4f && std::fabs(tp[17] - 0.5f) < 1e-6f && std::fabs(tp[18] + 6.0206f) < 1e-4f,
                  "taps: each block's output and inputs now (the second)");
            p->setInside(-1, -1, -1, -1, false);
            check(p->taps(tp, 96) == 0, "no taps once the window closes");
            check(std::fabs(run() - 0.25f) < 1e-4f, "and it plays as written again");
        }
    }
    {  // ---- an instrument's post stage: blocks that run once on the voices' sum, after them ----
        // One voice: a sine while the key is down (silent once let go), then an echo on the whole instrument.
        const std::string voice = "TDV1\nname P\nversion 1\ntail 4\nkind instrument\nvoices 1\n"
                                  "node osc sine\nin 0 vf\nin 1 k0.5\nin 2 k0\nnode gain -\nin 0 n0 vg * k0.2 *\nin 1 k0\n";
        const std::string echo = "node delay 1000\nin 0 i\nin 1 k100\nin 2 k0.85\nnode mix -\nin 0 i\nin 1 n2\noutput 3\nsource\n";
        std::string err;
        auto p = makeDevice(voice + "post 1\n" + echo, 48000, 128, err);
        check(p != nullptr && p->instrument(), "an instrument with a post stage loads");
        if (!p) std::printf("  (%s)\n", err.c_str());
        // C4 for 50 ms, then C5 held from 200 ms: it takes the only voice. C4's echoes go on under it in the post
        // stage; in the voice (the same delay before `out`, per voice) the steal cuts them.
        const std::vector<MidiEvent> ev = {msg(0, 0x90, 60, 100), msg(2400, 0x80, 60, 0), msg(9600, 0x90, 72, 100)};
        if (p) {
            const auto l = play(*p, 48000, ev);
            check(toneAt(l, 24000, 33600, 261.63) > 0.01 && toneAt(l, 24000, 33600, 523.25) > 0.05,
                  "a post-stage delay keeps ringing after the note's voice is freed and taken, under the next note");
            auto q = makeDevice(voice + "post 1\n" + echo, 48000, 128, err);
            const auto solo = play(*q, 96000, {msg(0, 0x90, 60, 100), msg(2400, 0x80, 60, 0)});
            check(peak(solo, 48000, 52800) > 0.01f && peak(solo, 4800, 4900) > 0.0f, "with every voice free it still rings a second later");
        }
        auto inVoice = makeDevice("TDV1\nname V\nversion 1\ntail 4\nkind instrument\nvoices 1\n"
                                  "node osc sine\nin 0 vf\nin 1 k0.5\nin 2 k0\nnode gain -\nin 0 n0 vg * k0.2 *\nin 1 k0\n"
                                  "node delay 1000\nin 0 n1\nin 1 k100\nin 2 k0.85\nnode mix -\nin 0 n1\nin 1 n2\noutput 3\nsource\n", 48000, 128, err);
        if (inVoice) {
            const auto l = play(*inVoice, 48000, ev);
            check(toneAt(l, 24000, 33600, 261.63) < 0.002, "(the same delay in the voice: the steal cuts its tail)");
        }
        // Runs once a sample, not once a voice: a counter in the post stage counts frames with four notes down.
        auto c = makeDevice("TDV1\nname C\nversion 1\ntail 0\nkind instrument\nvoices 4\n"
                            "node osc sine\nin 0 vf\nin 1 k0.5\nin 2 k0\npost 0\n"
                            "node history -\nin 0 n2\nnode gain -\nin 0 n1 k1 +\nin 1 k0\nnode gain -\nin 0 n2 k48000 /\nin 1 k0\noutput 3\nsource\n", 48000, 128, err);
        check(c != nullptr, "a post stage with a counter loads");
        if (c) {
            const auto l = play(*c, 48000, {msg(0, 0x90, 60, 100), msg(0, 0x90, 64, 100), msg(0, 0x90, 67, 100), msg(0, 0x90, 72, 100)});
            check(std::fabs(l[47999] - 1.0f) < 1e-4f, "the post stage runs once a sample with four voices sounding (counted once)");
        }
        // Refused: an effect's post stage, a post block reading a voice's block or name, a voice block reading a post one.
        check(!makeDevice("TDV1\nnode gain -\nin 0 i\nin 1 k0\npost 0\nnode gain -\nin 0 i\nin 1 k0\noutput 1\nsource\n", 48000, 128, err), "a post stage in an effect is refused");
        check(!makeDevice(voice + "post 1\nnode gain -\nin 0 n0\nin 1 k0\noutput 2\nsource\n", 48000, 128, err), "a post block reading a voice's block is refused");
        check(!makeDevice(voice + "post 1\nnode gain -\nin 0 i vg *\nin 1 k0\noutput 2\nsource\n", 48000, 128, err), "a post block reading a voice's gate is refused");
        check(!makeDevice(voice + "post 1\nnode gain -\nin 0 i\nin 1 k0\noutput 1\nsource\n", 48000, 128, err), "a post stage whose output is a voice block is refused");
    }
    {  // ---- live grains: `grain` playing a record block's buffer, behind its write head ----
        // record 4 s of the input (rec as given), grains 80 ms long from 0.02 of it (80 ms) behind the head.
        const auto cloud = [](const std::string& rec, const std::string& density, const std::string& speed = "k1", const std::string& spray = "k0.01") {
            return "TDV1\nname G\nnode record 4\nin 0 i\nin 1 " + rec + "\nin 2 k1\nin 3 k0\n"
                   "node grain @0\nin 0 k0.02\nin 1 k80\nin 2 " + density + "\nin 3 " + speed + "\nin 4 " + spray + "\nin 5 k0\noutput 1\nsource\n";
        };
        std::string err;
        check(makeDevice(cloud("k1", "k100"), 48000, 128, err) != nullptr, "a grain of a record block loads");
        check(!makeDevice("TDV1\nnode gain -\nin 0 i\nin 1 k0\nnode grain @0\nin 0 k0\nin 1 k80\nin 2 k10\nin 3 k1\nin 4 k0\nin 5 k0\noutput 1\nsource\n", 48000, 128, err),
              "a grain whose source isn't a record block is refused");
        const auto silent = through(cloud("k1", "k100"), std::vector<float>(48000, 0.0f));
        bool zero = !silent.empty();
        for (float x : silent) zero = zero && x == 0.0f;
        check(zero, "live grains: silence in, silence out");
        // 440 Hz for a second, then 660: the grains follow the input, 80 ms behind.
        std::vector<float> tone(96000);
        for (size_t i = 0; i < tone.size(); ++i) tone[i] = 0.5f * float(std::sin(2 * 3.14159265358979 * (i < 48000 ? 440.0 : 660.0) * double(i) / 48000));
        const auto g = through(cloud("k1", "k100"), tone);
        bool fine = !g.empty();
        for (float x : g) fine = fine && std::isfinite(x) && std::fabs(x) < 2;
        check(fine && toneAt(g, 24000, 43200, 440) > 0.05 && toneAt(g, 24000, 43200, 660) < 0.01, "live grains play the input");
        check(fine && toneAt(g, 62400, 91200, 660) > 0.05 && toneAt(g, 62400, 91200, 440) < 0.01, "and follow it when it changes");
        // Overlap: 100 grains a second of 80 ms (8 at once, none sprayed) make a steady level; 5 a second, one at a
        // time, don't.
        const auto steady = through(cloud("k1", "k100", "k1", "k0"), tone), sparse = through(cloud("k1", "k5", "k1", "k0"), tone);
        const double dense = wobble(steady, 24000, 43200), apart = wobble(sparse, 24000, 43200);
        std::printf("  (5 ms level, highest over lowest: 100/s %.2f, 5/s %.1f)\n", dense, apart);
        check(dense < 1.3 && apart > 10, "overlapping grains (up to 16) keep the level steady");
        // Freeze: rec only for the first half second (beat < 1 at 120 bpm), then silence in: the grains play on.
        std::vector<float> burst(96000, 0.0f);
        for (size_t i = 0; i < 24000; ++i) burst[i] = tone[i];
        const auto fz = through(cloud("beat k1 <", "k100"), burst);
        check(!fz.empty() && toneAt(fz, 48000, 72000, 440) > 0.05, "with rec off the grains freeze what it held");
        // An octave up (speed 2) keeps clear of the head: 880 Hz, steady.
        const auto up = through(cloud("k1", "k100", "k2", "k0"), tone);
        // (Its grains start 480 frames apart, out of phase with each other: the octave's crossings, not one clean tone.)
        const int cu = up.empty() ? 0 : crossings(up, 24000, 43200), cg = g.empty() ? 0 : crossings(g, 24000, 43200);
        std::printf("  (zero crossings in 0.4 s: speed 1 %d, speed 2 %d)\n", cg, cu);
        check(cg > 0 && cu > cg * 17 / 10 && cu < cg * 23 / 10 && wobble(up, 24000, 43200) < 1.6, "grains at speed 2 play an octave up without catching the head");
    }
    {  // ---- a choice knob of 64 choices: each reads as its name, "1/16 T" too ----
        std::string prog = "TDV1\nname C\nparam rate 0 63 0 lin 64 - Rate\n", e4;
        for (int i = 0; i < 64; ++i) prog += "choice 1/" + std::to_string(i + 1) + " T\n";
        prog += "node gain -\nin 0 i\nin 1 p0\noutput 0\nsource\n";
        auto p = makeDevice(prog, 48000, 128, e4);
        check(p != nullptr, (std::string("a choice knob of 64 choices loads") + (e4.empty() ? "" : ": " + e4)).c_str());
        if (p) {
            p->setParam(0, 1.0f);
            float v = 0;
            std::string text;
            p->paramValue(0, v, text);
            check(text == "1/64 T" && p->params()[0].steps == 64, "its last choice reads as its name");
        }
        check(!makeDevice("TDV1\nparam m 0 1 0 lin 2 - M\n" + [] { std::string c; for (int i = 0; i < 65; ++i) c += "choice x\n"; return c; }() + "source\n", 48000, 128, e4),
              "65 choices are refused");
    }
    {  // ---- a momentary button: 1 while held (the card, or automation), 0 again on release, read as On/Off ----
        std::string e5;
        auto p = makeDevice("TDV1\nname B\nparam fire 0 1 0 lin 2 - Fire\nbutton\nnode gain -\nin 0 i p0 *\nin 1 k0\noutput 0\nsource\n", 48000, 128, e5);
        check(p != nullptr, (std::string("a button knob loads") + (e5.empty() ? "" : ": " + e5)).c_str());
        if (p) {
            std::vector<float> l(128, 0.5f), r(128, 0.5f);
            BlockTime t;
            p->process(l.data(), r.data(), 128, t);  // the program starts playing
            std::fill(l.begin(), l.end(), 0.5f);
            p->automate(0, 1.0f);
            p->process(l.data(), r.data(), 128, t);
            float v = 0;
            std::string text;
            p->paramValue(0, v, text);
            const bool held = l[0] == 0.5f && l[127] == 0.5f;
            p->automate(0, 0.0f);
            std::fill(l.begin(), l.end(), 0.5f);
            p->process(l.data(), r.data(), 128, t);
            check(held && l[0] == 0.0f && l[127] == 0.0f, "a button is 1 from the first frame it is held and 0 from the first after");
            p->setParam(0, 1.0f);
            p->paramValue(0, v, text);
            check(text == "On", "a held button reads On");
        }
    }
    {  // ---- long buffers: a delay up to 20 s and a record up to 120 s, within a device's memory ----
        std::string e6;
        // At 2 kHz to keep the test small: 15 s is 30000 frames.
        auto d = makeDevice("TDV1\nname D\nnode delay 20000\nin 0 i\nin 1 k15000\nin 2 k0\noutput 0\nsource\n", 2000, 512, e6);
        check(d != nullptr, (std::string("a 20 s delay loads") + (e6.empty() ? "" : ": " + e6)).c_str());
        if (d) {
            std::vector<float> l(31000, 0.0f), r(31000, 0.0f);
            l[10] = r[10] = 1.0f;
            run(*d, l, r, 512);
            check(std::fabs(l[30010] - 1.0f) < 1e-4f && peak(l, 0, 30000) < 1e-6f, "a 15 s delay plays 15 s later");
            // A reset clears it without touching 20 s of buffer: the old echo never comes.
            std::vector<float> a(512, 0.0f), b(512, 0.0f);
            a[0] = b[0] = 1.0f;
            BlockTime t;
            d->process(a.data(), b.data(), 512, t);
            d->reset();
            std::vector<float> rest(31000, 0.0f), rest2(31000, 0.0f);
            run(*d, rest, rest2, 512);
            check(peak(rest, 0, 31000) < 1e-6f, "a delay after a reset plays nothing it took before");
        }
        auto rec = makeDevice("TDV1\nname R\nnode record 120\nin 0 i\nin 1 k1\nin 2 k1\nin 3 k0\noutput 0\nsource\n", 1000, 512, e6);
        check(rec != nullptr, "a 120 s record loads");
        // 16 voices of a 120 s record: more memory than a device may have.
        check(!makeDevice("TDV1\nname R\nkind instrument\nvoices 16\nnode record 120\nin 0 k0\nin 1 vg\nin 2 k1\nin 3 k0\noutput 0\nsource\n", 48000, 512, e6)
              && e6.find("memory") != std::string::npos, "a device past the memory cap is refused, naming memory");
        // The same 120 s record in an instrument's post stage is kept once, not once a voice.
        check(makeDevice("TDV1\nname R\nkind instrument\nvoices 16\nnode osc sine\nin 0 vf\nin 1 k0.5\nin 2 k0\nin 3 k0\nin 4 k0\npost 0\n"
                         "node record 120\nin 0 i\nin 1 k1\nin 2 k1\nin 3 k0\noutput 1\nsource\n", 48000, 512, e6) != nullptr,
              (std::string("a post stage's record counts once against the cap") + (e6.empty() ? "" : ": " + e6)).c_str());
    }
    {  // ---- knob-only parts of an expr are worked out once a block, not each sample: they cost next to nothing ----
        std::string e7;
        // in * f(a), f a long run of maths on the knob only; against in * a.
        std::string heavy = "TDV1\nname H\nparam a 0 1 0.5 lin 0 - A\nnode gain -\nin 0 i p0";
        for (int i = 0; i < 24; ++i) heavy += " sin k0.5 * exp k0.3 *";
        heavy += " *\nin 1 k0\noutput 0\nsource\n";
        const std::string light = "TDV1\nname L\nparam a 0 1 0.5 lin 0 - A\nnode gain -\nin 0 i p0 *\nin 1 k0\noutput 0\nsource\n";
        const auto timeOf = [&](const std::string& prog) {
            auto p = makeDevice(prog, 48000, 512, e7);
            if (!p) return -1.0;
            std::vector<float> l(48000 * 4, 0.1f), r(48000 * 4, 0.1f);
            run(*p, l, r, 512);  // warm
            double best = 1e30;
            for (int k = 0; k < 3; ++k) {
                const auto t0 = std::chrono::steady_clock::now();
                run(*p, l, r, 512);
                best = std::min(best, std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count());
            }
            return best;
        };
        const double h = timeOf(heavy), li = timeOf(light);
        check(h > 0 && li > 0 && h < li * 3 + 0.002, (std::string("a long knob-only expr costs about what a plain one does (") + std::to_string(h * 1000) + " vs " + std::to_string(li * 1000) + " ms)").c_str());
        // A gain of knobs only read by another block gives what it did when the block was read (its maths inlined).
        auto st = makeDevice("TDV1\nname S\nparam a 0 1 0.5 lin 0 - A\nnode gain -\nin 0 p0 k3 *\nin 1 k-6\nnode gain -\nin 0 i n0 *\nin 1 k0\noutput 1\nsource\n", 48000, 512, e7);
        if (st) {
            std::vector<float> l(1024, 0.5f), r(1024, 0.5f);
            run(*st, l, r, 512);
            check(std::fabs(l[1000] - float(0.5 * 1.5 * std::pow(10.0, -6.0 / 20.0))) < 1e-6f, "a block reading a gain of knobs only plays its value");
        }
        // While a knob glides the parts follow it each sample; settled, they are exact.
        auto g = makeDevice("TDV1\nname G\nparam a 0 1 0 lin 0 - A\nnode gain -\nin 0 i p0 k2 * k1 + *\nin 1 k0\noutput 0\nsource\n", 48000, 512, e7);
        if (g) {
            std::vector<float> l(512, 1.0f), r(512, 1.0f);
            BlockTime t;
            g->process(l.data(), r.data(), 512, t);
            g->setParam(0, 1.0f);
            std::vector<float> a(48000, 1.0f), b(48000, 1.0f);
            run(*g, a, b, 512);
            check(a[0] > 1.0f && a[0] < 1.01f && a[480] > 1.5f && a[480] < 3.0f && a[47999] == 3.0f, "a cached part glides with its knob and settles exactly");
        }
    }
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
