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
//
//   device-host-test
#include <cmath>
#include <cstdio>
#include <string>
#include <vector>

#include "DeviceHost.h"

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
float peak(const std::vector<float>& x, int from, int to) {
    float m = 0;
    for (int i = from; i < to; ++i) m = std::max(m, std::fabs(x[size_t(i)]));
    return m;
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
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
