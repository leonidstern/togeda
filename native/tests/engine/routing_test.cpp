// Engine behavior spec EB-R1..R10 (routing and mixing): docs/specs/engine-behavior.md.
// Tracks play constants (or dyadic values) so every sum is exact or easy to state.
#include "daw/player.h"
#include "rt_alloc.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <vector>

namespace {

int failures = 0;
int knownBugs = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}
[[maybe_unused]] void knownBug(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "KNOWN BUG: %s\n", what);
        ++knownBugs;
    }
}
bool near(float a, float b, float eps = 1e-6f) { return std::fabs(a - b) < eps; }

constexpr int64_t kLen = 8192;

struct Mix {
    std::vector<std::vector<float>> data;  // inner buffers keep their address
    daw::Snapshot s;
    Mix() { data.reserve(64); }
    // A track whose clip plays `v` on every frame (mono), or a stereo pair; returns its index.
    int track(float v, float vr = 0.0f, bool stereo = false) {
        std::vector<float> d(std::size_t(kLen) * (stereo ? 2 : 1), v);
        if (stereo) std::fill(d.begin() + kLen, d.end(), vr);
        data.push_back(std::move(d));
        s.sources.push_back({data.back().data(), kLen, stereo ? 2 : 1});
        s.tracks.push_back({});
        daw::ClipPlay c;
        c.track = int(s.tracks.size()) - 1;
        c.length = kLen;
        c.source = int(s.sources.size()) - 1;
        s.clips.push_back(c);
        return c.track;
    }
    int ret(int r) {
        s.tracks.push_back({});
        s.tracks.back().ret = r;
        return int(s.tracks.size()) - 1;
    }
    daw::TrackPlay& operator[](int t) { return s.tracks[std::size_t(t)]; }
};

struct Out {
    std::vector<float> l, r, peaks;
    float master = 0;
};

// Renders `frames` from `pos` with a fresh player, in blocks of `block`.
Out render(Mix& m, int frames = 128, int64_t pos = 0, int block = 128) {
    m.s.prepare();
    daw::Player p;
    daw::Transport t;
    t.playing = true;
    t.position = pos;
    Out o;
    o.peaks.assign(m.s.tracks.size() + 1, 0.0f);
    float l[128], r[128];
    for (int done = 0; done < frames; done += block) {
        const int n = std::min(block, frames - done);
        RT(p.process(m.s, t, l, r, n, o.peaks.data(), o.master));
        o.l.insert(o.l.end(), l, l + n);
        o.r.insert(o.r.end(), r, r + n);
    }
    return o;
}

float db(float x) { return std::pow(10.0f, x / 20.0f); }

}  // namespace

int main() {
    {  // EB-R1: the fader law.
        check(near(daw::faderGain(0.8f), 1.0f), "EB-R1 fader 0.8 is 0 dB");
        check(near(daw::faderGain(1.0f), db(6.0f)), "EB-R1 fader 1 is +6 dB");
        check(near(daw::faderGain(0.4f), db(-30.0f)) && near(daw::faderGain(0.5f), db(-22.5f), 1e-5f),
              "EB-R1 below 0.8 the law is straight in dB down to -60 dB");
        check(near(daw::faderGain(0.9f), db(3.0f)), "EB-R1 above 0.8 the law is straight in dB up to +6 dB");
        check(near(daw::faderGain(0.0011f), db(-59.9175f), 1e-6f), "EB-R1 just above 0.001 the gain is about -60 dB");
        check(daw::faderGain(0.001f) == 0.0f && daw::faderGain(0.0005f) == 0.0f && daw::faderGain(-1.0f) == 0.0f,
              "EB-R1 at and below 0.001 the fader is silence");
        // Spec text says "0 -> -60 dB" and "below 0.001 silence": position 0 is below 0.001, so it is silent.
        check(daw::faderGain(0.0f) == 0.0f, "EB-R1 fader 0 is silence (the bottom of the range)");
        bool mono = true;
        for (int i = 1; i <= 100; ++i) mono = mono && daw::faderGain(float(i) / 100.0f) >= daw::faderGain(float(i - 1) / 100.0f);
        check(mono, "EB-R1 the fader law never falls as the fader goes up");
    }
    {  // EB-R2: balance pan, unity at center.
        Mix m;
        m.track(0.75f, 0.25f, true);
        Out o = render(m);
        check(o.l[5] == 0.75f && o.r[5] == 0.25f, "EB-R2 a centered stereo track is unchanged");
        m[0].pan = -1.0f;
        o = render(m);
        check(o.l[5] == 0.75f && o.r[5] == 0.0f, "EB-R2 full left leaves the left channel at unity and silences the right");
        m[0].pan = 1.0f;
        o = render(m);
        check(o.l[5] == 0.0f && o.r[5] == 0.25f, "EB-R2 full right leaves the right channel at unity and silences the left");
        m[0].pan = 0.5f;
        o = render(m);
        check(near(o.l[5], 0.375f) && o.r[5] == 0.25f, "EB-R2 half right halves the left channel and keeps the right");
        m[0].pan = -0.25f;
        o = render(m);
        check(o.l[5] == 0.75f && near(o.r[5], 0.1875f), "EB-R2 a quarter left scales the right channel by 0.75");
        Mix mono;
        mono.track(1.0f);
        mono[0].pan = -1.0f;
        o = render(mono);
        check(o.l[5] == 1.0f && o.r[5] == 0.0f, "EB-R2 a mono track panned left plays at unity on the left only");
    }
    {  // EB-R3: solo, Live's rules. Tracks 1 and 2, returns A (fed by 1) and B (fed by 2).
        auto build = [](Mix& m) {
            m.track(1.0f);
            m.track(2.0f);
            const int a = m.ret(0), b = m.ret(1);
            (void)a; (void)b;
            m[0].send[0] = 0.5f;
            m[1].send[1] = 0.1f;
        };
        Mix m;
        build(m);
        check(near(render(m).l[9], 1.0f + 2.0f + 0.5f + 0.2f), "EB-R3 with no solo every track and return plays");
        m[0].solo = true;
        Out o = render(m);
        check(near(o.l[9], 1.0f + 0.5f), "EB-R3 a soloed track silences the other tracks and their sends; returns stay audible");
        m[1].solo = true;
        check(near(render(m).l[9], 3.7f), "EB-R3 two soloed tracks play together with their sends");
        m[0].solo = m[1].solo = false;
        m[2].solo = true;
        o = render(m);
        check(near(o.l[9], 0.5f), "EB-R3 a soloed return silences other returns and the tracks' own outputs; its send stays");
        m[2].solo = false;
        m[0].mute = true;
        check(near(render(m).l[9], 2.0f + 0.2f), "EB-R3 a muted track's sends are silent too");
        m[0].mute = false;
        m[0].solo = true;
        m[2].mute = true;
        check(near(render(m).l[9], 1.0f), "EB-R3 a muted return stays silent even when its sender is soloed");
    }
    {  // EB-R4: mute and solo with tracks that play into each other: 0 and 1 into bus 2, 3 apart.
        Mix m;
        m.track(1.0f);
        m.track(2.0f);
        m.track(4.0f);
        m.track(8.0f);
        m[0].out = 2;
        m[1].out = 2;
        check(near(render(m).l[3], 15.0f), "EB-R4 the bus sums what plays into it and its own clip");
        m[2].mute = true;
        check(near(render(m).l[3], 8.0f), "EB-R4 muting a bus silences the tracks that play into it");
        m[2].mute = false;
        m[0].mute = true;
        check(near(render(m).l[3], 14.0f), "EB-R4 muting a source silences only that source");
        m[0].mute = false;
        m[0].solo = true;
        check(near(render(m).l[3], 5.0f), "EB-R4 soloing a source keeps the bus it plays into (and its own clip)");
        m[0].solo = false;
        m[2].solo = true;
        check(near(render(m).l[3], 7.0f), "EB-R4 soloing a bus keeps every track that plays into it");
        m[2].solo = false;
        m[3].solo = true;
        check(near(render(m).l[3], 8.0f), "EB-R4 soloing an unrelated track silences the buses and their sources");
    }
    {  // EB-R5: a route that would close a loop is dropped, in track order; that track plays to Main.
        Mix m;
        m.track(1.0f);
        m.track(2.0f);
        m.track(4.0f);
        m[0].out = 1;
        m[1].out = 2;
        m[2].out = 0;
        m.s.prepare();
        check(m[0].out == 1 && m[1].out == 2 && m[2].out == -1, "EB-R5 of a closed ring, the last route in track order is dropped");
        check(near(render(m).l[3], 7.0f), "EB-R5 the ring plays as a chain into Main with no feedback");
        Mix self;
        self.track(1.0f);
        self[0].out = 0;
        self.s.prepare();
        check(self[0].out == -1, "EB-R5 a track routed to itself plays to Main");
        Mix far;
        far.track(1.0f);
        far.track(2.0f);
        far[0].out = 99;
        far[1].out = -5;
        far.s.prepare();
        check(far[0].out == -1 && far[1].out == -1 && near(render(far).l[3], 3.0f), "EB-R5 a route to a track that does not exist plays to Main");
        Mix two;  // 0 -> 1, 1 -> 0 and 2 plays into 0: track order drops 1's route, 2 stays routed
        two.track(1.0f);
        two.track(2.0f);
        two.track(4.0f);
        two[0].out = 1;
        two[1].out = 0;
        two[2].out = 0;
        two.s.prepare();
        check(two[0].out == 1 && two[1].out == -1 && two[2].out == 0 && near(render(two).l[3], 7.0f),
              "EB-R5 only the route that closes the loop is dropped");
    }
    {  // EB-R6: pre-fader sends ignore fader and pan, post-fader sends follow both.
        for (bool pre : {true, false}) {
            Mix m;
            m.track(1.0f);
            m.ret(0);
            m[0].gain = 0.5f;
            m[0].pan = -1.0f;
            m[0].send[0] = 0.5f;
            m[0].sendPre[0] = pre;
            Out o = render(m);
            if (pre)
                check(near(o.l[5], 0.5f + 0.5f) && near(o.r[5], 0.5f), "EB-R6 a pre-fader send ignores the track's fader and pan");
            else
                check(near(o.l[5], 0.5f + 0.25f) && o.r[5] == 0.0f, "EB-R6 a post-fader send follows the track's fader and pan");
        }
        Mix z;  // fader down: the track is silent, a pre-fader send is not
        z.track(1.0f);
        z.ret(0);
        z[0].gain = 0.0f;
        z[0].send[0] = 0.5f;
        z[0].sendPre[0] = true;
        check(near(render(z).l[5], 0.5f), "EB-R6 a pre-fader send plays with the fader at zero");
        z[0].sendPre[0] = false;
        check(render(z).l[5] == 0.0f, "EB-R6 a post-fader send is silent with the fader at zero");
    }
    {  // EB-R7: automation is straight between points, flat outside, same at any block size.
        daw::AutoLane lane{{1000, 3000, 3500}, {0.0f, 1.0f, 0.5f}};
        check(lane.valueAt(0) == 0.0f && lane.valueAt(999) == 0.0f && lane.valueAt(1000) == 0.0f, "EB-R7 a lane is flat before its first point");
        check(near(lane.valueAt(2000), 0.5f) && near(lane.valueAt(1500), 0.25f) && near(lane.valueAt(3250), 0.75f),
              "EB-R7 a lane is a straight line between points");
        check(lane.valueAt(3500) == 0.5f && lane.valueAt(99999) == 0.5f, "EB-R7 a lane is flat after its last point");
        // A pan lane 0 -> 1 is straight in the left gain: 1 - pan.
        Mix m;
        m.track(1.0f);
        m.s.lanes.push_back(lane);
        m[0].panLane = 0;
        // player.cpp reads a lane at a block's ends and ramps straight between them (documented in the header), so a
        // block that holds a corner of the lane rounds it off (up to slope * block). Everywhere else it is exact.
        auto nearCorner = [&](int f) {
            for (int64_t c : lane.at)
                if (f > c - 256 && f < c + 256) return true;
            return false;
        };
        const Out ref = render(m, 4096, 0, 1);
        bool exact = true, rounded = true;
        for (int f = 0; f < 4096; ++f) {
            const float want = 1.0f - lane.valueAt(f);
            exact = exact && near(ref.l[std::size_t(f)], want, 2e-5f) && ref.r[std::size_t(f)] == 1.0f;
        }
        check(exact, "EB-R7 the engine plays a pan lane's straight lines, flat before and after");
        bool same = true;
        for (int blk : {128, 64, 37}) {
            const Out b = render(m, 4096, 0, blk);
            for (int f = 0; f < 4096; ++f) {
                const float d = std::fabs(b.l[std::size_t(f)] - ref.l[std::size_t(f)]);
                if (nearCorner(f)) rounded = rounded && d < 0.06f;
                else same = same && d < 2e-5f;
            }
        }
        check(same, "EB-R7 away from a lane's corners the value at a frame is the same at any block size");
        check(rounded, "EB-R7 at a corner a block rounds the lane off by less than a block's slope");
        // A volume lane holds fader positions: the gain at a frame is the fader law of the lane's value.
        Mix v;
        v.track(1.0f);
        v.s.lanes.push_back({{0, 4096}, {0.4f, 0.8f}});
        v[0].volLane = 0;
        const Out one = render(v, 4096, 0, 1);
        bool law = true;
        for (int f = 0; f < 4096; ++f) law = law && near(one.l[std::size_t(f)], daw::faderGain(v.s.lanes[0].valueAt(f)), 1e-6f);
        check(law, "EB-R7 a volume lane is the fader law of its straight line, frame by frame");
        const Out big = render(v, 4096, 0, 128);
        float worst = 0.0f;
        for (int f = 0; f < 4096; ++f) worst = std::max(worst, std::fabs(big.l[std::size_t(f)] - one.l[std::size_t(f)]));
        check(worst < 5e-3f && big.l[0] == one.l[0] && near(big.l[128], one.l[128], 1e-6f),
              "EB-R7 a volume lane at 128-frame blocks is exact at block starts and close between");
    }
    {  // EB-R8: changes ramp. The fader and pan approach with a 5 ms time constant, mute and solo gates run over 256 frames.
        // (Documented in player.cpp; the spec's "within one declick window" is looser than the code's 5 ms.)
        auto trial = [](auto change, auto value, const char* what) {
            Mix m;
            m.track(1.0f);
            m.ret(0);
            m[0].send[0] = 0.0f;
            m.s.prepare();
            daw::Player p;
            p.declick = true;
            daw::Transport t;
            t.playing = true;
            std::vector<float> peaks(4);
            float master = 0, l[128], r[128];
            for (int i = 0; i < 4; ++i) RT(p.process(m.s, t, l, r, 128, peaks.data(), master));
            change(m);
            std::vector<float> out;
            for (int i = 0; i < 40; ++i) {  // 5120 frames
                RT(p.process(m.s, t, l, r, 128, peaks.data(), master));
                for (int k = 0; k < 128; ++k) out.push_back(value(l[k], r[k]));
            }
            float step = std::fabs(out[0] - 1.0f);
            for (std::size_t i = 1; i < out.size(); ++i) step = std::max(step, std::fabs(out[i] - out[i - 1]));
            (void)what;
            return std::pair<std::vector<float>, float>(out, step);
        };
        auto left = [](float l, float) { return l; };
        auto right = [](float, float r) { return r; };
        {
            auto [o, step] = trial([](Mix& m) { m[0].gain = 0.0f; }, left, "fader");
            check(step < 0.01f && o[0] > 0.98f && o[127] < o[0] && o[127] > 0.0f && o.back() == 0.0f,
                  "EB-R8 a fader drop ramps with no step and reaches its target");
            size_t at = 0;
            while (at < o.size() && o[at] != 0.0f) ++at;
            check(at < 3200, "EB-R8 a fader move settles within about 13 time constants of 5 ms");
        }
        {
            auto [o, step] = trial([](Mix& m) { m[0].pan = -1.0f; }, right, "pan");
            check(step < 0.01f && o[0] > 0.98f && o.back() == 0.0f, "EB-R8 a pan move ramps with no step and reaches its target");
        }
        {
            auto [o, step] = trial([](Mix& m) { m[0].mute = true; }, left, "mute");
            check(step <= 1.0f / 256.0f + 1e-6f && o[0] > 0.99f && o[255] <= 1.0f / 256.0f + 1e-6f && o[256] == 0.0f && o.back() == 0.0f,
                  "EB-R8 mute fades out over 256 frames without a click");
        }
        {
            auto [o, step] = trial([](Mix& m) { m[0].send[0] = 0.5f; }, left, "send");
            check(step < 0.005f && o.back() > 1.4999f && o.back() < 1.5001f && o[0] < 1.01f, "EB-R8 a send level ramps up with no step");
        }
        {
            Mix m;  // soloing another track gates this one off over 256 frames
            m.track(1.0f);
            m.track(2.0f);
            m.s.prepare();
            daw::Player p;
            p.declick = true;
            daw::Transport t;
            t.playing = true;
            std::vector<float> peaks(4);
            float master = 0, l[128], r[128];
            for (int i = 0; i < 4; ++i) RT(p.process(m.s, t, l, r, 128, peaks.data(), master));
            m[1].solo = true;
            m.s.prepare();
            std::vector<float> out;
            for (int i = 0; i < 4; ++i) {
                RT(p.process(m.s, t, l, r, 128, peaks.data(), master));
                out.insert(out.end(), l, l + 128);
            }
            float step = std::fabs(out[0] - 3.0f);
            for (std::size_t i = 1; i < out.size(); ++i) step = std::max(step, std::fabs(out[i] - out[i - 1]));
            check(step <= 1.0f / 256.0f + 1e-5f && near(out[0], 3.0f, 0.02f) && out[300] == 2.0f, "EB-R8 a solo fades the silenced track over 256 frames");
        }
    }
    {  // EB-R9: summing is plain addition; no limiter, no normalising.
        for (int n : {1, 2, 3, 8, 32}) {
            Mix m;
            std::vector<float> ref;
            for (int i = 0; i < n; ++i) m.track(0.75f);
            const Out o = render(m);
            check(o.l[10] == 0.75f * float(n) && o.r[10] == 0.75f * float(n), "EB-R9 N identical tracks at unity sum to exactly N times one");
        }
        Mix loud;
        for (int i = 0; i < 8; ++i) loud.track(0.9f);
        const Out o = render(loud);
        check(near(o.l[10], 7.2f, 1e-5f) && o.master > 7.0f, "EB-R9 a sum over full scale is not limited, and the meter reads it");
        Mix quiet;
        quiet.track(0.001f);
        check(near(render(quiet).l[10], 0.001f, 1e-9f), "EB-R9 a quiet signal is not normalised up");
        Mix buses;  // the same sum through a bus and a return
        for (int i = 0; i < 4; ++i) buses.track(0.5f);
        buses.track(0.0f);
        for (int i = 0; i < 4; ++i) buses[i].out = 4;
        check(near(render(buses).l[10], 2.0f), "EB-R9 summing into a bus is plain addition too");
    }
    {  // EB-R10: a VCA multiplies its members' faders; a lane automates it.
        Mix m;
        m.track(1.0f);
        m.track(1.0f);
        m[0].gain = 0.5f;
        m[0].vca = 0.5f;
        m[1].vca = 0.25f;
        const Out o = render(m);
        check(near(o.l[3], 0.25f + 0.25f), "EB-R10 the VCA gain multiplies each member's own fader");
        m.s.lanes.push_back({{0, 100000}, {0.8f, 0.8f}});
        m[0].vcaLane = 0;
        m[1].vcaLane = 0;
        check(near(render(m).l[3], 0.5f + 1.0f), "EB-R10 a VCA lane is used instead of the VCA's fader value");
        Mix r;  // a lane that moves: -30 dB at frame 0, 0 dB at frame 1280
        r.track(1.0f);
        r.s.lanes.push_back({{0, 1280}, {0.4f, 0.8f}});
        r[0].vcaLane = 0;
        const Out ramp = render(r, 1408, 0, 128);
        check(near(ramp.l[0], db(-30.0f), 1e-6f) && near(ramp.l[1280], 1.0f, 1e-6f) && ramp.l[700] > ramp.l[100] && ramp.l[1400] == 1.0f,
              "EB-R10 a VCA lane moves its members' gain");
        Mix w;  // a member's own volume lane multiplies with the VCA
        w.track(1.0f);
        w.s.lanes.push_back({{0, 100000}, {0.8f, 0.8f}});
        w[0].volLane = 0;
        w[0].vca = 0.5f;
        check(near(render(w).l[3], 0.5f), "EB-R10 a member's volume lane and the VCA multiply");
    }

    {  // EB-R11: cue (pre-listen): cued tracks before their faders into the cue bus; Main unchanged.
        struct Cued { Out o; std::vector<float> l, r; float peak = 0; };
        auto cueRender = [](Mix& m) {
            m.s.prepare();
            daw::Player p;
            daw::Transport t;
            t.playing = true;
            float l[128], r[128], c0[128], c1[128], master = 0;
            std::vector<float> peaks(m.s.tracks.size() + 1);
            p.cueL = c0;
            p.cueR = c1;
            RT(p.process(m.s, t, l, r, 128, peaks.data(), master));
            Cued c;
            c.o.l.assign(l, l + 128);
            c.o.r.assign(r, r + 128);
            c.l.assign(c0, c0 + 128);
            c.r.assign(c1, c1 + 128);
            c.peak = p.cuePeak;
            return c;
        };
        Mix m;  // tracks 1 and 2, return A fed post-fader by track 1
        m.track(1.0f);
        m.track(2.0f);
        const int a = m.ret(0);
        m[0].send[0] = 0.5f;
        m[0].gain = 0.5f;
        m[1].gain = 0.25f;
        const Cued none = cueRender(m);
        check(near(none.o.l[5], 0.5f + 0.5f + 0.25f) && none.l[5] == 0.0f && none.peak == 0.0f,
              "EB-R11 with no cue on the cue bus is silent");
        m[1].cue = true;
        Cued c = cueRender(m);
        check(c.o.l[5] == none.o.l[5] && c.o.r[5] == none.o.r[5], "EB-R11 a cue leaves Main unchanged (PFL, not solo in place)");
        check(c.l[5] == 2.0f && c.r[5] == 2.0f && c.peak == 2.0f, "EB-R11 a cued track is heard before its fader");
        m[1].pan = -1.0f;
        m[1].mute = true;
        c = cueRender(m);
        check(c.l[5] == 2.0f && c.r[5] == 2.0f && near(c.o.l[5], 0.75f), "EB-R11 the cue ignores the track's pan and mute");
        m[1].mute = false;
        m[1].pan = 0.0f;
        m[0].cue = true;
        m[a].cue = true;
        c = cueRender(m);
        check(near(c.l[5], 1.0f + 2.0f + 0.25f), "EB-R11 cued tracks and a cued return (its input, before its fader) sum");
        m[0].cue = m[a].cue = false;
        m.s.cueGain = 0.5f;
        c = cueRender(m);
        check(near(c.l[5], 1.0f), "EB-R11 the cue volume scales the cue bus");
        m.s.cueGain = 1.0f;
        m[1].cue = false;
        m[1].cueOnly = true;
        c = cueRender(m);
        check(c.l[5] == 2.0f && near(c.o.l[5], 0.75f), "EB-R11 a track heard on the cue alone leaves Main");
        check(near(render(m).l[5], 1.25f), "EB-R11 without cue buffers (an export) a cue-only track plays to Main");
        Mix q;  // a soloed other track: the cued track is still heard on the cue
        q.track(1.0f);
        q.track(2.0f);
        q[0].solo = true;
        q[1].cue = true;
        c = cueRender(q);
        check(c.o.l[5] == 1.0f && c.l[5] == 2.0f, "EB-R11 a track silenced by another's solo is still heard on the cue");
        check(render(q).l[5] == 1.0f, "EB-R11 a player with no cue buffers plays Main as before");
    }

    check(rt::allocs == 0, "EB-R9 the audio path (process) allocates nothing");
    {  // EB-R8: a send at zero in the snapshot dragged up live reaches a return's plug-ins (renderInput) as it
       // reaches a return without plug-ins (the mix).
        Mix m;
        m.track(0.5f);
        const int a = m.ret(0);
        m.s.seq = 7;
        m.s.prepare();
        daw::LiveControls lv;
        lv.set(0, 2, 1.0f, 7);  // track 0's send to return A, dragged from 0 to 1
        daw::RouteBuffers rb;
        std::vector<daw::TrackSmooth> smIn(daw::kMaxTracks), smMix(daw::kMaxTracks);
        float l[128], r[128], peaks[2];
        float in = 0, mixed = 0;
        for (int b = 0; b < 20; ++b) {
            RT(daw::Player::renderInput(m.s, a, b * 128, l, r, 128, rb, nullptr, smIn.data(), &lv));
            in = std::max(in, l[127]);
            RT(daw::Player::renderMix(m.s, b * 128, l, r, 128, rb, nullptr, peaks, smMix.data(), &lv));
            mixed = std::max(mixed, peaks[a]);
        }
        check(near(mixed, 0.5f, 1e-4f) && near(in, 0.5f, 1e-4f),
              "EB-R8 a send dragged up live from zero is heard in its return's plug-in input, as in the mix");
    }
    {  // Live drags without smoothing (renderInput's lv with no sm): the send's live level is used as it is.
        Mix m;
        m.track(0.5f);
        const int a = m.ret(0);
        m.s.seq = 9;
        m.s.prepare();
        daw::LiveControls lv;
        lv.set(0, 2, 0.5f, 9);  // send to A dragged from 0 to 0.5
        daw::RouteBuffers rb;
        float l[128], r[128];
        RT(daw::Player::renderInput(m.s, a, 0, l, r, 128, rb, nullptr, nullptr, &lv));
        check(near(l[0], 0.25f) && near(l[127], 0.25f), "EB-R8 renderInput takes a live send level without smoothing");
    }
    {  // Live controls nobody dragged, over a snapshot of seq 0: the track plays at the snapshot's level, not silent.
        Mix m;
        m.track(0.5f);
        m.s.prepare();
        daw::LiveControls lv;
        daw::RouteBuffers rb;
        float l[128], r[128], peaks[2];
        RT(daw::Player::renderMix(m.s, 0, l, r, 128, rb, nullptr, peaks, nullptr, &lv));
        check(near(l[64], 0.5f, 1e-4f), "EB-R8 live controls nobody dragged leave a seq-0 snapshot's levels as they are");
    }
    if (failures || knownBugs) std::fprintf(stderr, "%d failed, %d known bugs\n", failures, knownBugs);
    else std::puts("routing_test: all passed");
    return failures ? 1 : 0;
}
