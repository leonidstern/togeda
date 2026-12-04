// MIDI Clock out of a Hardware Instrument (plugin_host/MidiClock.h; after Ardour's MIDI clock tests, Leo 2026-12-04,
// pick 5 of the Ardour test gaps). No interface, no synth, no sound: blocks are handed in as the engine hands them to
// a chain (bridge.cpp: the tempo map's beat and tempo at each block's first frame), and every tick must be:
//
//   - on its frame: tick k at quarter k / 24 of the song's tempo map, within a frame (a ramp: within a few), at
//     44.1, 48 and 96 kHz, in any block size, the same ticks whatever the block size;
//   - sent once: numbered 0, 1, 2 ... with none twice and none missing, across tempo steps (on a block's edge or
//     inside a block) and ramps;
//   - started again after a jump or a loop going round, from the first tick on or after it, with Song Position
//     counting its sixteenths (14 bits).
//
// A block plays at its first frame's tempo: ticks after a step inside a block may be off by up to the block times the
// tempo ratio until the next block (128 frames in the engine).
//
// Before this test the clock counted ticks from frame 0 at the block's tempo, so after a tempo change its ticks (and
// the synth's beats) left the song's beats, and the tick count jumped.
//
//   midi-clock-test      well under a second
#include <cmath>
#include <cstdio>
#include <string>
#include <vector>

#include "MidiClock.h"
#include "daw/bridge.h"

using bridge::BlockTime;
using bridge::MidiClockSchedule;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    std::fflush(stdout);
    if (!ok) bad++;
}

// A tempo map from points: at quarter q the tempo is bpm, held to the next point or, with ramp, moving there in a
// straight line (Togeda's tempo track). The frames come from the closed forms, as the snapshot's map does.
struct Point { double q, bpm; bool ramp; };
daw::TempoMap mapOf(const std::vector<Point>& pts, double rate) {
    daw::TempoMap m;
    m.rate = rate;
    double frame = 0;
    for (size_t i = 0; i < pts.size(); ++i) {
        const bool last = i + 1 == pts.size();
        const double q1 = last ? INFINITY : pts[i + 1].q;
        const double b1 = !last && pts[i].ramp ? pts[i + 1].bpm : pts[i].bpm;
        m.segs.push_back({frame, pts[i].q, q1, pts[i].bpm, b1});
        if (!last) {
            const double k = (b1 - pts[i].bpm) / (q1 - pts[i].q);
            frame += std::fabs(k) < 1e-12 ? (q1 - pts[i].q) * 60.0 * rate / pts[i].bpm : 60.0 * rate / k * std::log(b1 / pts[i].bpm);
        }
    }
    m.sigs.push_back({0, 4, 4});
    return m;
}
// The frame quarter q is heard on (quarterAt backwards, exactly).
double frameOf(const daw::TempoMap& m, double q) {
    size_t i = 0;
    while (i + 1 < m.segs.size() && m.segs[i + 1].q0 <= q) ++i;
    const auto& g = m.segs[i];
    const double k = std::isfinite(g.q1) && g.q1 > g.q0 ? (g.b1 - g.b0) / (g.q1 - g.q0) : 0.0;
    if (std::fabs(k) < 1e-12) return g.frame + (q - g.q0) * 60.0 * m.rate / g.b0;
    return g.frame + 60.0 * m.rate / k * std::log((g.b0 + k * (q - g.q0)) / g.b0);
}

struct Tick { int64_t k; int64_t frame; };

// Plays [from, to) in blocks of `block` frames as the engine hands them to a chain, with the map's beat and tempo at
// each block's start (no map: the steady bpm, beats from frame 0). Returns the ticks with their absolute frames.
std::vector<Tick> play(MidiClockSchedule& c, const daw::TempoMap* map, double bpm, double rate, int64_t from, int64_t to, int block,
                       int* restarts = nullptr) {
    std::vector<Tick> out;
    for (int64_t f = from; f < to; f += block) {
        const int n = int(std::min<int64_t>(block, to - f));
        BlockTime t;
        t.sample = double(f), t.rate = rate, t.playing = true, t.bpm = bpm;
        if (map) t.beat = map->quarterAt(t.sample), t.beatAt = t.sample, t.bpm = map->bpmAt(t.beat);
        const bool r = c.run(t, n, rate, [&](int64_t k, int off) {
            if (off < 0 || off >= n) expect(false, "an offset inside its block (" + std::to_string(off) + " of " + std::to_string(n) + ")");
            out.push_back({k, f + off});
        });
        if (r && restarts) ++*restarts;
    }
    return out;
}

// Ticks numbered on from `first` with none twice or missing.
bool counted(const std::vector<Tick>& ts, int64_t first) {
    for (size_t i = 0; i < ts.size(); ++i) if (ts[i].k != first + int64_t(i)) return false;
    return !ts.empty();
}
// The furthest a tick is from its quarter's frame.
double worst(const std::vector<Tick>& ts, const daw::TempoMap& m) {
    double w = 0;
    for (const Tick& t : ts) w = std::max(w, std::fabs(double(t.frame) - frameOf(m, double(t.k) / 24.0)));
    return w;
}
std::string num(double v) { char b[32]; std::snprintf(b, sizeof b, "%.2f", v); return b; }

}  // namespace

int main() {
    const int blocks[] = {1, 13, 64, 128, 1000, 4096};

    {  // A steady tempo: at 120 BPM and 48 kHz a tick every 1,000 frames exactly, in any block size.
        bool all = true;
        for (int b : blocks) {
            MidiClockSchedule c;
            const auto ts = play(c, nullptr, 120, 48000, 0, 480000, b);
            bool ok = counted(ts, 0) && ts.size() == 480;
            for (const Tick& t : ts) ok = ok && t.frame == t.k * 1000;
            if (!ok) expect(false, "120 BPM in blocks of " + std::to_string(b));
            all = all && ok;
        }
        expect(all, "120 BPM at 48 kHz: tick k on frame 1000 k, numbered 0, 1, 2 ..., in blocks of 1 to 4096");
    }

    for (double rate : {44100.0, 48000.0, 96000.0}) {  // Ticks between frames: every block size gives the same ticks.
        const daw::TempoMap m = mapOf({{0, 133, false}}, rate);
        std::vector<Tick> first;
        bool same = true, ok = true;
        for (int b : blocks) {
            MidiClockSchedule c;
            const auto ts = play(c, &m, 133, rate, 0, int64_t(rate * 10), b);
            ok = ok && counted(ts, 0) && worst(ts, m) < 1.0;
            if (first.empty()) first = ts;
            else same = same && ts.size() == first.size() && std::equal(ts.begin(), ts.end(), first.begin(), [](const Tick& a, const Tick& z) { return a.k == z.k && a.frame == z.frame; });
        }
        expect(ok && same, "133 BPM at " + num(rate / 1000) + " kHz: each tick within a frame of its quarter, the same in every block size");
    }

    {  // A tempo step on a block's edge (120 to 150 at bar 3, frame 192,000): the ticks follow the song's beats.
        const daw::TempoMap m = mapOf({{0, 120, false}, {8, 150, false}}, 48000);
        MidiClockSchedule c;
        const auto ts = play(c, &m, 120, 48000, 0, 480000, 128);
        expect(counted(ts, 0), "tempo step on a block's edge: ticks numbered on, none twice or missing");
        expect(worst(ts, m) < 1.0, "tempo step on a block's edge: every tick within a frame of its quarter (worst " + num(worst(ts, m)) + ")");
        bool beats = true;
        for (const Tick& t : ts) if (t.k % 24 == 0) beats = beats && std::llabs(t.frame - int64_t(std::llround(frameOf(m, double(t.k) / 24)))) <= 1;
        expect(beats, "tempo step: every 24th tick on a beat of the song");
    }

    {  // A step inside a block: the block after it puts the ticks back on the map; none twice, none missing.
        const daw::TempoMap m = mapOf({{0, 120, false}, {8.3, 97, false}, {13.1, 171, false}}, 48000);
        for (int b : {1000, 4096}) {
            MidiClockSchedule c;
            const auto ts = play(c, &m, 120, 48000, 0, 600000, b);
            expect(counted(ts, 0), "tempo steps inside blocks of " + std::to_string(b) + ": ticks numbered on, none twice or missing");
            // Within a block of the steps (a block plays at its first frame's tempo), within a frame elsewhere.
            double far = 0, near = 0;
            for (const Tick& t : ts) {
                const double want = frameOf(m, double(t.k) / 24.0), e = std::fabs(double(t.frame) - want);
                const bool after = (want >= frameOf(m, 8.3) && want < frameOf(m, 8.3) + 2 * b) || (want >= frameOf(m, 13.1) && want < frameOf(m, 13.1) + 2 * b);
                (after ? near : far) = std::max(after ? near : far, e);
            }
            expect(far < 1.0 && near <= b, "tempo steps inside blocks of " + std::to_string(b) + ": on the map within a frame, " + num(near) + " frames in the block of a step");
        }
    }

    {  // A big slowdown inside a block (120 to 30 BPM at quarter 8.05): the block plays on at 120, so its ticks after
       // the step come early, by at most the block times the tempo ratio; the next block is back on the map.
        const daw::TempoMap m = mapOf({{0, 120, false}, {8.05, 30, false}}, 48000);
        const double step = frameOf(m, 8.05);
        for (int b : {128, 4096}) {
            MidiClockSchedule c;
            const auto ts = play(c, &m, 120, 48000, 0, 480000, b);
            double near = 0, far = 0;
            const int64_t blockOfStep = int64_t(step) / b * b;
            for (const Tick& t : ts) {
                const double e = std::fabs(double(t.frame) - frameOf(m, double(t.k) / 24.0));
                (t.frame >= blockOfStep && t.frame < blockOfStep + b ? near : far) = std::max(t.frame >= blockOfStep && t.frame < blockOfStep + b ? near : far, e);
            }
            expect(counted(ts, 0) && far < 1.0 && near <= 4.0 * b,
                   "120 to 30 BPM inside blocks of " + std::to_string(b) + ": on the map within a frame outside the step's block, " + num(near) + " frames in it (at most " + std::to_string(4 * b) + ")");
        }
    }

    {  // The tempo map changed while playing: the same frame is now 6 quarter notes later. The clock starts again there
       // (Song Position, Continue) instead of sending the 144 ticks in between at once.
        const daw::TempoMap a = mapOf({{0, 120, false}}, 48000), b = mapOf({{0, 120, false}, {1, 360, false}}, 48000);
        MidiClockSchedule c;
        int restarts = 0;
        play(c, &a, 120, 48000, 0, 96000, 128, &restarts);
        BlockTime t;
        t.sample = 96000, t.rate = 48000, t.playing = true, t.beat = b.quarterAt(96000), t.beatAt = 96000, t.bpm = b.bpmAt(t.beat);
        expect(!c.follows(t, 48000), "a tempo map changed under the playhead: the next block doesn't carry on (beat " + num(t.beat) + ", clock at 4)");
        const auto ts = play(c, &b, 120, 48000, 96000, 96000 + 1280, 128, &restarts);
        expect(restarts == 2 && ts.size() <= 5 && (ts.empty() || ts.front().k >= int64_t(std::floor(t.beat * 24))),
               "it starts again at the new beat with no burst of ticks (" + std::to_string(ts.size()) + " in 10 blocks)");
    }

    {  // A ramp from 90 to 150 BPM over 8 bars: the clock speeds up with the song's beats.
        const daw::TempoMap m = mapOf({{0, 90, false}, {4, 90, true}, {36, 150, false}}, 48000);
        for (int b : {64, 128, 1000}) {
            MidiClockSchedule c;
            const auto ts = play(c, &m, 90, 48000, 0, int64_t(frameOf(m, 44)), b);
            const double w = worst(ts, m), limit = b <= 128 ? 2.0 : 8.0;
            expect(counted(ts, 0) && ts.back().k >= 44 * 24 - 1 && w <= limit,
                   "ramp 90 to 150 BPM in blocks of " + std::to_string(b) + ": ticks numbered on, worst " + num(w) + " frames from its quarter");
        }
    }

    {  // A loop going round (bars 2 to 4 at 120 BPM): the clock starts again at the loop's start.
        const daw::TempoMap m = mapOf({{0, 120, false}}, 48000);
        MidiClockSchedule c;
        int restarts = 0;
        // The loop starts 300 frames after a tick: the first tick after it is the next one on.
        const int64_t s = 96000 + 300, e = 192000;
        auto a = play(c, &m, 120, 48000, 0, e, 128, &restarts);
        expect(c.follows(BlockTime{double(e)}, 48000) && !c.follows(BlockTime{double(s)}, 48000), "a block at the loop's end would carry on; one at its start doesn't");
        auto b = play(c, &m, 120, 48000, s, e, 128, &restarts);
        expect(restarts == 2, "the clock started at play and again where the loop went round (" + std::to_string(restarts) + ")");
        expect(!b.empty() && b.front().k == 97 && b.front().frame == 97000, "after the loop: tick 97 first, on frame 97,000");
        expect(counted(b, 97) && b.back().k == 191, "after the loop: ticks 97 to 191 again");
        // The synth starts on a sixteenth: the first tick there that is a sixteenth's (k % 6 == 0) and its Song Position.
        int64_t k = b.front().k;
        while (k % 6) ++k;
        expect(k == 102 && MidiClockSchedule::songPosition(k) == 17, "Song Position at the loop: sixteenth 17 (tick 102)");
    }

    {  // A locate: far into the song, and past what Song Position can say.
        const daw::TempoMap m = mapOf({{0, 120, false}, {64, 100, true}, {128, 140, false}}, 48000);
        MidiClockSchedule c;
        const int64_t at = int64_t(frameOf(m, 200.0)) + 17;
        play(c, &m, 120, 48000, 0, 4096, 128);
        const auto ts = play(c, &m, 120, 48000, at, at + 48000, 128);
        expect(!ts.empty() && ts.front().k == int64_t(std::ceil(200.0 * 24 + 17.0 / (60.0 * 48000 / 140) * 24 - 1e-9)) && worst(ts, m) < 1.0,
               "a locate past a ramp: the first tick after it, on the map");
        expect(MidiClockSchedule::songPosition(16383 * 6) == 16383 && MidiClockSchedule::songPosition(20000 * 6) == 16383,
               "Song Position holds at its 14 bits (16,383 sixteenths) past that");
    }

    {  // A long session: 13 hours at 96 kHz, past 2^32 frames.
        const daw::TempoMap m = mapOf({{0, 120, false}}, 96000);
        MidiClockSchedule c;
        const int64_t at = int64_t(96000) * 3600 * 13;
        const auto ts = play(c, &m, 120, 96000, at, at + 96000, 128);
        if (!ts.empty()) std::printf("  first tick %lld at %lld, %zu ticks, worst %s\n", (long long)ts.front().k, (long long)ts.front().frame, ts.size(), num(worst(ts, m)).c_str());
        expect(counted(ts, ts.empty() ? 0 : ts.front().k) && ts.front().frame % 2000 == 0 && worst(ts, m) < 1.0,
               "13 hours in at 96 kHz: ticks every 2,000 frames, on their frames");
    }

    {  // Stopped or no tempo: nothing.
        MidiClockSchedule c;
        BlockTime t;
        t.bpm = 0;
        int n = 0;
        c.run(t, 128, 48000, [&](int64_t, int) { ++n; });
        expect(n == 0 && !c.running(), "no tempo: no ticks");
    }

    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
