// Engine behavior spec (docs/specs/engine-behavior.md): TM (tempo map, bars and click) and M (MIDI timing).
// Deterministic: no clocks, no threads, fixed seeds.
#include "daw/bridge.h"
#include "daw/metronome.h"
#include "rt_alloc.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <memory>
#include <tuple>
#include <vector>

namespace {

using namespace daw;

int failures = 0, checks = 0;
void check(bool ok, const char* what) {
    ++checks;
    if (!ok) {
        std::printf("FAIL: %s\n", what);
        ++failures;
    }
}
void knownBug(bool ok, const char* what) {
    ++checks;
    if (!ok) std::printf("KNOWN BUG: %s\n", what);
}

constexpr double kRate = 48000;

TempoMap steady(double bpm) {
    TempoMap m;
    m.rate = kRate;
    m.segs = {{0, 0, INFINITY, bpm, bpm}};
    return m;
}

struct Hit {
    int64_t f;
    bool accent;
    bool operator==(const Hit& o) const { return f == o.f && accent == o.accent; }
};

// Every click hit in [0, total) asked in pieces of `block` frames, as absolute frames.
std::vector<Hit> hitsOf(const TempoMap* map, double bpm, int num, int den, int64_t total, int block) {
    std::vector<Hit> all;
    for (int64_t from = 0; from < total; from += block) {
        const int n = int(std::min<int64_t>(block, total - from));
        ClickHit h[64];
        const int k = RT(clickHits(from, n, map, bpm, num, den, kRate, h, 64));
        for (int i = 0; i < k; ++i) all.push_back({from + h[i].offset, h[i].accent});
    }
    return all;
}

// ---------------------------------------------------------------- TM
void tempoTests() {
    // TM1: steady tempo.
    for (const double bpm : {120.0, 90.0, 133.3, 47.5}) {
        const TempoMap m = steady(bpm);
        bool ok = true;
        for (const double f : {0.0, 1.0, 100.0, 24000.0, 48000.0, 123456.0, 4800000.0})
            ok = ok && std::fabs(m.quarterAt(f) - f * bpm / (60.0 * kRate)) < 1e-9 * std::max(1.0, f * bpm / (60 * kRate));
        check(ok && m.bpmAt(3.0) == bpm, "EB-TM1: at a steady tempo the quarter at frame f is f * bpm / (60 * rate)");
    }
    const TempoMap s120 = steady(120);
    check(std::fabs(s120.quarterAt(48000) - 2.0) < 1e-12, "EB-TM1: 120 BPM at 48 kHz is two quarters in the first second");

    // TM2: a step at frame F.
    TempoMap step;
    step.rate = kRate;
    step.segs = {{0, 0, 8, 120, 120}, {192000, 8, INFINITY, 60, 60}};
    check(step.quarterAt(191999) < 8 && std::fabs(step.quarterAt(191999) - 191999 * 120 / (60 * kRate)) < 1e-9,
          "EB-TM2: before the step the old tempo counts");
    check(std::fabs(step.quarterAt(192000) - 8) < 1e-12, "EB-TM2: quarters are continuous across the step (8 at frame F)");
    check(std::fabs(step.quarterAt(192000 + 48000) - 9) < 1e-12 && std::fabs(step.quarterAt(192000 + 96000) - 10) < 1e-12,
          "EB-TM2: from the step the new tempo counts (60 BPM is a quarter a second)");
    check(step.bpmAt(7.999) == 120 && step.bpmAt(8) == 60, "EB-TM2: the tempo at the step is the new one, just before it the old one");

    // TM3: a linear ramp 60 -> 120 over quarters 0..4 (tempo linear in quarters), then steady 120.
    const double f1 = 4.0 * std::log(2.0) * kRate;
    TempoMap ramp;
    ramp.rate = kRate;
    ramp.segs = {{0, 0, 4, 60, 120}, {f1, 4, INFINITY, 120, 120}};
    check(std::fabs(ramp.bpmAt(0) - 60) < 1e-9 && std::fabs(ramp.bpmAt(2) - 90) < 1e-9 && std::fabs(ramp.bpmAt(4) - 120) < 1e-9 &&
              std::fabs(ramp.bpmAt(1) - 75) < 1e-9,
          "EB-TM3: the tempo is linear in quarters across a ramp");
    check(std::fabs(ramp.quarterAt(f1) - 4) < 1e-6 && std::fabs(ramp.quarterAt(f1 - 1e-3) - ramp.quarterAt(f1 + 1e-3)) < 1e-4,
          "EB-TM3: quarters are continuous where the ramp ends");
    bool mono = true, integral = true;
    double prev = ramp.quarterAt(0);
    double acc = 0;  // numerically integrated bpm / (60 * rate) per frame
    for (int64_t f = 1; f <= int64_t(f1) + 48000; ++f) {
        const double q = ramp.quarterAt(double(f));
        if (!(q > prev)) mono = false;
        acc += ramp.bpmAt(0.5 * (q + prev)) / (60.0 * kRate);
        prev = q;
        if (f % 20000 == 0 && std::fabs(acc - q) > 2e-4) integral = false;
    }
    check(mono, "EB-TM3: frame to quarter is strictly increasing through a ramp");
    check(integral, "EB-TM3: frame to quarter is the integral of the tempo (a numeric sum agrees)");
    bool inverse = true;  // invertible: bisect a frame back from a quarter
    for (const double q : {0.25, 1.0, 2.5, 3.99, 4.0, 6.0}) {
        double lo = 0, hi = 1e6;
        for (int i = 0; i < 80; ++i) (ramp.quarterAt((lo + hi) / 2) < q ? lo : hi) = (lo + hi) / 2;
        if (std::fabs(ramp.quarterAt(lo) - q) > 1e-7) inverse = false;
    }
    check(inverse, "EB-TM3: every quarter maps back to one frame (invertible)");

    // TM4: bars. 4/4 from 0, 6/8 from quarter 8 (3 quarters a bar), 3/4 from 17.
    TempoMap sig;
    sig.rate = kRate;
    sig.segs = {{0, 0, INFINITY, 120, 120}};
    sig.sigs = {{0, 4, 4}, {8, 6, 8}, {17, 3, 4}};
    auto bar = [&](double q, int& n, int& d) {
        double bs = -1;
        n = d = 0;
        sig.barAt(q, n, d, bs);
        return bs;
    };
    int n, d;
    check(bar(5.5, n, d) == 4 && n == 4 && d == 4 && bar(0, n, d) == 0 && bar(7.99, n, d) == 4, "EB-TM4: 4/4 bars start on 0, 4 and 8");
    check(bar(8, n, d) == 8 && n == 6 && d == 8 && bar(10.9, n, d) == 8 && bar(11, n, d) == 11 && bar(16.9, n, d) == 14,
          "EB-TM4: 6/8 counts eighths, a bar is 3 quarters (8, 11, 14)");
    check(bar(17, n, d) == 17 && n == 3 && d == 4 && bar(19.9, n, d) == 17 && bar(20, n, d) == 20, "EB-TM4: the next signature lands on its bar line");
    const TempoMap none = steady(100);
    double bs = -1;
    int n0 = 4, d0 = 4;
    none.barAt(5, n0, d0, bs);
    check(bs == 0 && n0 == 4 && d0 == 4, "EB-TM4: with no signature changes the bar starts at 0 and the caller's signature stays");

    // TM5: the click.
    {
        const int64_t total = 480000;  // 10 s at 120 BPM: a hit every 24000 frames
        std::vector<Hit> want;
        for (int k = 0; k * 24000 < total; ++k) want.push_back({k * 24000, k % 4 == 0});
        bool same = true;
        for (const int block : {128, 64, 37, 100, 1024})
            same = same && hitsOf(nullptr, 120, 4, 4, total, block) == want;
        check(same, "EB-TM5: at 120 BPM in 4/4 one hit per beat on its frame, accent on beat 1, at any block size");
        ClickHit h[8];
        // A long block starting just after a beat (the tempo puts that beat a hair before it): the look behind
        // doesn't take one of its 64 beats.
        ClickHit many[64];
        check(RT(clickHits(96000, 1536000, nullptr, 120.000006, 4, 4, kRate, many, 64)) == 64,
              "EB-TM5: a block with 64 beats gets all 64 when one sits just before it");
        check(RT(clickHits(23900, 100, nullptr, 120, 4, 4, kRate, h, 8)) == 0, "EB-TM5: a beat on the block's end edge is not in that block");
        check(RT(clickHits(24000, 100, nullptr, 120, 4, 4, kRate, h, 8)) == 1 && h[0].offset == 0 && !h[0].accent,
              "EB-TM5: and the next block that starts on the beat has it at offset 0 (heard exactly once)");
        // A tempo whose beats fall between frames: 130 BPM, every block size agrees and each beat is its own frame.
        const int64_t total2 = int64_t(kRate) * 40;
        std::vector<Hit> ref = hitsOf(nullptr, 130, 4, 4, total2, 128);
        bool agree = true, once = true, exact = true;
        for (const int block : {64, 37, 1000})
            agree = agree && hitsOf(nullptr, 130, 4, 4, total2, block) == ref;
        for (std::size_t k = 0; k < ref.size(); ++k) {
            exact = exact && ref[k].f == int64_t(std::floor(double(k) * 60.0 * kRate / 130.0 + 1e-6));
            once = once && (k == 0 || ref[k].f > ref[k - 1].f);
        }
        check(agree && once && exact && ref.size() == 130 * 40 / 60 + 1,
              "EB-TM5: at 130 BPM the beat frames are rounded the same way at 128, 64, 37 and 1000 frames");
        // A beat a hair (0.001 frame) before a block's edge is on that frame: heard once, at frame 25600, at any block size.
        {
            const double bpm = 60.0 * kRate / 25599.999;  // beat 1 at frame 25599.999, the edge of block 200
            bool onceEdge = true;
            for (const int block : {128, 64, 37, 1}) {
                const auto hs = hitsOf(nullptr, bpm, 4, 4, 30000, block);
                onceEdge = onceEdge && hs.size() == 2 && hs[1].f == 25600;
            }
            check(onceEdge, "EB-TM5: a beat just before a block edge is heard once, on the same frame at any block size");
            // Beats that land a hair before whole frames (every 5th eighth at this tempo in 3/8).
            const auto ref = hitsOf(nullptr, 74.154942762, 3, 8, 48000 * 8, 128);
            bool agreeFine = hitsOf(nullptr, 74.154942762, 3, 8, 48000 * 8, 1) == ref, distinct = true;
            for (std::size_t k = 1; k < ref.size(); ++k) distinct = distinct && ref[k].f - ref[k - 1].f > 19000;
            check(agreeFine && distinct, "EB-TM5: beats just before whole frames are heard once, the same at 1 and 128 frames");
        }
        // A tempo a hair off a whole one (120.000003 BPM): beat 4 lies within a hair of frame 96000, a block edge.
        // It is heard once, on that frame, whether the edge is there or not (it was dropped: CodeRabbit on PR #666).
        {
            bool once4 = true;
            for (const int block : {128, 64, 37, 1, 96000}) {
                const auto hs = hitsOf(nullptr, 120.000003, 4, 4, 110000, block);
                once4 = once4 && hs.size() == 5 && hs[4].f == 96000 && hs[4].accent;
            }
            check(once4, "EB-TM5: a beat within a hair of a block edge is never dropped, at any block size");
        }
        // A signature change on a block edge (4/4, then 3/8 from quarter 4 = frame 96000): the new bar's first click
        // is heard, accented, then every eighth.
        {
            TempoMap m = steady(120.000003);
            m.sigs = {{0, 4, 4}, {4, 3, 8}};
            bool sigOk = true;
            for (const int block : {128, 64, 37, 1}) {
                const auto hs = hitsOf(&m, 120.000003, 4, 4, 96000 + 3 * 12000 + 100, block);
                const double fq = 60.0 * kRate / 120.000003;  // frames a quarter
                sigOk = sigOk && hs.size() == 8 && hs[4].f == 96000 && hs[4].accent && std::fabs(double(hs[5].f) - 4.5 * fq) < 1 &&
                        !hs[5].accent && std::fabs(double(hs[7].f) - 5.5 * fq) < 1 && hs[7].accent;
            }
            check(sigOk, "EB-TM5: on a signature change at a block edge the new bar's first click is heard, accented");
        }
        // 6/8 counts eighths: a hit every eighth, accent on every sixth.
        const auto h68 = hitsOf(nullptr, 120, 6, 8, 96000, 128);
        bool g68 = h68.size() == 8 && true;
        for (std::size_t k = 0; k < h68.size(); ++k) g68 = g68 && h68[k].f == int64_t(k) * 12000 && h68[k].accent == (k % 6 == 0);
        check(g68, "EB-TM5: in 6/8 at 120 BPM there is a hit every eighth (12000 frames), the accent every six");
        check(RT(clickHits(0, 128, nullptr, 120, 4, 4, kRate, h, 0)) == 0 && RT(clickHits(0, 0, nullptr, 120, 4, 4, kRate, h, 8)) == 0 &&
                  RT(clickHits(0, 128, nullptr, 0, 4, 4, kRate, h, 8)) == 0,
              "EB-TM5: no room, no frames or no tempo gives no hits");

        // The voice: the tick starts on the hit's frame, whatever the block size.
        ClickVoice v;
        float l[128] = {}, r[128] = {};
        const ClickHit one{37, true};
        RT(v.add(l, r, 128, &one, 1, 1.0f, ClickVoice::kBeep, kRate));
        bool before = true;
        for (int i = 0; i < 37; ++i) before = before && l[i] == 0 && r[i] == 0;
        check(before && l[37] != 0 && l[37] == r[37] && v.ringing(), "EB-TM5: the click's first sample is on the hit's frame, nothing before it");
        // Same stretch asked as 128-frame and as 37-frame blocks: the same samples to the bit.
        const int hitAt[2] = {37, 300};
        auto render = [&](int block) {
            std::vector<float> o(400, 0.0f), dm(400, 0.0f);
            ClickVoice cv;
            for (int done = 0; done < 400;) {
                const int len = std::min(block, 400 - done);
                ClickHit hh[2];
                int nh = 0;
                for (int i = 0; i < 2; ++i)
                    if (hitAt[i] >= done && hitAt[i] < done + len) hh[nh++] = {hitAt[i] - done, i == 0};
                RT(cv.add(o.data() + done, dm.data() + done, len, hh, nh, 1.0f, ClickVoice::kWood, kRate));
                done += len;
            }
            return o;
        };
        check(render(128) == render(37) && render(128) == render(400), "EB-TM5: the click's samples are bit-identical whether asked in 128, 37 or 400-frame blocks");
        ClickVoice tail;
        std::vector<float> long1(4800, 0.0f), dm(4800, 0.0f);
        RT(tail.add(long1.data(), dm.data(), 4800, &one, 1, 1.0f, ClickVoice::kBeep, kRate));
        check(!tail.ringing() && long1[4799] == 0, "EB-TM5: a tick dies out within its 60 ms");
    }

    // TM6: the click follows steps, ramps and signatures.
    {
        TempoMap m;
        m.rate = kRate;
        m.segs = {{0, 0, 8, 120, 120}, {192000, 8, INFINITY, 60, 60}};
        m.sigs = {{0, 4, 4}, {8, 6, 8}};
        std::vector<Hit> want;
        for (int k = 0; k < 8; ++k) want.push_back({k * 24000, k % 4 == 0});            // 4/4 at 120 BPM: two bars
        for (int j = 0; j < 12; ++j) want.push_back({192000 + j * 24000, j % 6 == 0});  // 6/8 at 60 BPM: eighths of 24000 frames
        bool same = true;
        for (const int block : {128, 64}) same = same && hitsOf(&m, 120, 4, 4, 192000 + 12 * 24000, block) == want;
        check(same, "EB-TM6: the click follows a tempo step and a signature change (hits, accents and spacing)");

        // A step inside a block: the beat sits at the step (block 37 over frame 192000). A straight line through
        // the block put it at 192004 before the fix of 2026-12-03.
        check(hitsOf(&m, 120, 4, 4, 192000 + 12 * 24000, 37) == want,
                 "EB-TM6: a beat at a tempo step inside a block is on its frame");
        TempoMap rm;
        rm.rate = kRate;
        rm.segs = {{0, 0, 4, 60, 120}, {f1, 4, INFINITY, 120, 120}};
        rm.sigs = {{0, 4, 4}};
        const auto hr = hitsOf(&rm, 120, 4, 4, int64_t(f1) + 5 * 24000, 128);
        bool onBeat = hr.size() >= 8, shrinks = true;
        for (std::size_t k = 0; k < hr.size(); ++k) {
            const double q = rm.quarterAt(double(hr[k].f)), q1 = rm.quarterAt(double(hr[k].f + 1));
            onBeat = onBeat && q <= double(k) + 1e-6 && q1 >= double(k) - 1e-6 && hr[k].accent == (k % 4 == 0);
            if (k >= 2 && k <= 4) shrinks = shrinks && hr[k].f - hr[k - 1].f < hr[k - 1].f - hr[k - 2].f;
        }
        check(onBeat, "EB-TM6: through a 60 to 120 BPM ramp every hit is on its quarter note (within a frame), accents on beat 1");
        check(shrinks && hr[6].f - hr[5].f == 24000, "EB-TM6: ramp beats come closer together, and steady 120 spacing returns after it");
        bool blockSame = true;
        for (const int block : {64, 37}) blockSame = blockSame && hitsOf(&rm, 120, 4, 4, int64_t(f1) + 5 * 24000, block) == hr;
        check(blockSame, "EB-TM6: ramp hits are the same frames at any block size");
    }

    // TM7: count-off = N bars of the tempo and signature at the record start.
    {
        int bpb = 0;
        check(beatFrames(0, nullptr, 120, 4, 4, kRate, bpb) == 24000 && bpb == 4, "EB-TM7: at 120 BPM in 4/4 a beat is 24000 frames, 4 to a bar");
        check(beatFrames(0, nullptr, 120, 6, 8, kRate, bpb) == 12000 && bpb == 6, "EB-TM7: in 6/8 a beat is an eighth, 6 to a bar");
        const double bar68 = beatFrames(0, nullptr, 120, 6, 8, kRate, bpb) * bpb;
        TempoMap steady68 = steady(120);
        steady68.sigs = {{0, 6, 8}};
        check(bar68 * 2 == 144000 && std::fabs(steady68.quarterAt(bar68 * 2) - 6) < 1e-9,
              "EB-TM7: N bars of beatFrames * beatsPerBar is N * 3 quarters in 6/8");
        TempoMap m;
        m.rate = kRate;
        m.segs = {{0, 0, 8, 120, 120}, {192000, 8, INFINITY, 60, 60}};
        m.sigs = {{0, 4, 4}, {8, 6, 8}};
        const double early = beatFrames(0, &m, 100, 4, 4, kRate, bpb) * bpb;
        check(early == 96000 && bpb == 4, "EB-TM7: with a map, a record start in the first bars counts 4/4 at 120 BPM (96000 frames a bar)");
        const double late = beatFrames(200000, &m, 100, 4, 4, kRate, bpb) * bpb;
        check(late == 144000 && bpb == 6, "EB-TM7: a record start after the step counts the bar of 6/8 at 60 BPM (144000 frames)");
        TempoMap rm;
        rm.rate = kRate;
        rm.segs = {{0, 0, 4, 60, 120}, {4.0 * std::log(2.0) * kRate, 4, INFINITY, 120, 120}};
        rm.sigs = {{0, 4, 4}};
        check(beatFrames(0, &rm, 100, 4, 4, kRate, bpb) == 48000 && beatFrames(200000, &rm, 100, 4, 4, kRate, bpb) == 24000,
              "EB-TM7: a beat is as long as the tempo map's tempo at the record start (60 BPM in the ramp's start, 120 after it)");
    }
}

// A bridged track with no clips (an instrument's track) and a fake bridge that returns blocks unchanged.
struct Event3 { int64_t at; uint8_t status, d1, d2; };
struct Rig {
    Snapshot snap;
    std::unique_ptr<BridgeLink> link = std::make_unique<BridgeLink>();
    BridgeStreams streams{link.get()};
    Player player;
    Transport t;
    BridgeTempo tempo;
    int32_t seen = 0, epoch = 0;
    std::vector<Event3> heard;           // events in the order the instrument got them, at stream positions
    std::vector<BridgeSendSlot> slots;   // copies of every block the bridge took
    std::vector<int> slotOf;             // heard[i] came from slots[slotOf[i]]
    // The instrument: what it holds. A new epoch that is not soft starts the chain fresh (nothing held).
    std::vector<int> held = std::vector<int>(128, 0);
    bool doubleOn = false;
    int32_t lastEpoch = -1;
    Rig() {
        snap.tracks.resize(1);
        snap.tracks[0].link = 0;
        link->on = 1;
        link->horizon = 14400;
    }
    void bridge() {  // the worker: takes every unread block of the current epoch, returns it
        int32_t r = link->sendR.load();
        const int32_t w = link->sendW.load();
        for (; r < w; ++r) {
            const BridgeSendSlot& s = link->send[uint32_t(r) % kBridgeSlots];
            if (s.epoch != link->epoch.load()) continue;
            slots.push_back(s);
            if (s.epoch != lastEpoch && !(s.flags & 4)) std::fill(held.begin(), held.end(), 0);
            lastEpoch = s.epoch;
            for (int e = 0; e < s.events; ++e) {
                const NoteEvent& ne = s.event[e];
                if (ne.status == 0x90 && ne.data2 > 0) doubleOn = doubleOn || held[ne.data1 & 127]++ > 0;
                else if ((ne.status & 0xF0) == 0x80 || ne.status == 0x90) held[ne.data1 & 127] = 0;
                heard.push_back({s.pos + s.event[e].frame, s.event[e].status, s.event[e].data1, s.event[e].data2});
                slotOf.push_back(int(slots.size()) - 1);
            }
            for (int i = 0; i < s.frames; ++i) {
                link->retLeft[uint32_t(s.pos + i) % kBridgeRet] = s.left[i];
                link->retRight[uint32_t(s.pos + i) % kBridgeRet] = s.right[i];
            }
            int64_t cur = link->ret.load();
            if (int32_t(cur >> 32) == s.epoch) link->ret.compare_exchange_strong(cur, (int64_t(s.epoch) << 32) | uint32_t(s.pos + s.frames));
        }
        link->sendR.store(r);
    }
    // One quantum: the bridge answers, then the engine prepares, plays and advances.
    bool quantum(bool restart, int frames = 128) {
        const float* ext[1];
        float l[128], r[128], peaks[1], master;
        bridge();
        if (!RT(streams.prepare(snap, t, restart, frames, tempo, ext, 1))) {
            bridge();
            return false;
        }
        RT(player.process(snap, t, l, r, frames, peaks, master, ext));
        streams.advance(frames);
        return true;
    }
    void play(int quanta, bool first) {
        for (int q = 0; q < quanta; ++q) quantum(first && q == 0);
    }
};

// ---------------------------------------------------------------- TM8, TM9
void clickAndSlotTests() {
    // TM8: the click is made only by ClickVoice, which adds into the buffer it is given; the player's mix, takes
    // and meters never call it. At this level: the player's output has no click, and the voice only adds.
    {
        Snapshot snap;
        snap.tracks.resize(1);
        snap.prepare();
        Player p;
        Transport t;
        t.playing = true;
        float l[128], r[128], pk[1], master = -1;
        RT(p.process(snap, t, l, r, 128, pk, master));
        bool silent = true;
        for (int i = 0; i < 128; ++i) silent = silent && l[i] == 0 && r[i] == 0;
        check(silent && master == 0 && pk[0] == 0, "EB-TM8: the player's output and meters have no click in them (the click is added after, to the output only)");
        float ol[64], orr[64];
        for (int i = 0; i < 64; ++i) ol[i] = orr[i] = 0.25f;
        ClickVoice v;
        const ClickHit h{0, false};
        RT(v.add(ol, orr, 64, &h, 1, 0.5f, ClickVoice::kBeep, kRate));
        bool adds = true;
        for (int i = 8; i < 64; ++i) adds = adds && ol[i] != 0.25f;
        check(adds && ol[0] != 0, "EB-TM8: the voice adds into the buffer it is handed (what is in it stays under the tick)");
    }
    // (That the engine routes the click to the output alone, not to exports, takes or the loudness meter, is
    // NativeEngine's wiring and is not reachable from the core library: nothing more to check at this level.)

    // TM9: each send block's tempo, beat, bar and signature from the map at its first frame.
    {
        Rig rig;
        TempoMap m;
        m.rate = kRate;
        const double fe = 4.0 * std::log(2.0) * kRate;
        m.segs = {{0, 0, 4, 60, 120}, {fe, 4, 12, 120, 120}, {fe + 8 * 24000.0, 12, INFINITY, 90, 90}};
        m.sigs = {{0, 4, 4}, {4, 3, 4}, {10, 6, 8}};
        rig.snap.prepare();
        rig.tempo.map = &m;
        rig.tempo.bpm = 100;
        rig.t.playing = true;
        rig.t.position = 0;
        rig.play(3000, true);
        bool good = !rig.slots.empty(), flags = true, bars = true, tempos = true, beats = true;
        for (const BridgeSendSlot& s : rig.slots) {
            const double q = m.quarterAt(s.timeline);
            double bs = 0;
            int n = 0, d = 0;
            m.barAt(q, n, d, bs);
            flags = flags && (s.flags & kBridgeHasBeat);
            beats = beats && std::fabs(s.beat - q) < 1e-9;
            tempos = tempos && std::fabs(s.bpm - m.bpmAt(q)) < 1e-9;
            bars = bars && std::fabs(s.bar - bs) < 1e-9 && s.sigNum == n && s.sigDen == d;
        }
        check(good && flags && beats, "EB-TM9: every send block says it has the tempo map's beat and carries it (quarters from the song's start)");
        check(tempos && bars, "EB-TM9: and the tempo, the bar start and the signature at its first frame, through a ramp, a step and signature changes");
        bool crossed = false;
        for (const BridgeSendSlot& s : rig.slots) crossed = crossed || (s.sigNum == 6 && s.sigDen == 8 && s.bpm == 90);
        check(crossed && rig.slots.front().timeline < 0, "EB-TM9: the run reached 6/8 at 90 BPM (and the pre-roll's blocks before frame 0 are mapped too)");

        Rig plain;  // no map: the steady tempo and signature of BridgeTempo, and no beat flag
        plain.snap.prepare();
        plain.tempo.bpm = 100;
        plain.tempo.sigNum = 7;
        plain.tempo.sigDen = 8;
        plain.t.playing = true;
        plain.play(200, true);
        bool steadyOk = !plain.slots.empty();
        for (const BridgeSendSlot& s : plain.slots)
            steadyOk = steadyOk && s.bpm == 100 && s.sigNum == 7 && s.sigDen == 8 && !(s.flags & kBridgeHasBeat) && s.beat == 0 && s.bar == 0;
        check(steadyOk, "EB-TM9: with no map a block carries the steady tempo and signature and no beat flag");
    }
}

// ---------------------------------------------------------------- M
struct Ev {
    int64_t at;
    uint8_t status, d1, d2;
    bool operator==(const Ev& o) const { return at == o.at && status == o.status && d1 == o.d1 && d2 == o.d2; }
    bool operator<(const Ev& o) const { return std::tie(at, status, d1, d2) < std::tie(o.at, o.status, o.d1, o.d2); }
};
std::vector<Ev> eventsOf(const Snapshot& s, int track, int64_t from, int64_t total, int block, bool chaseFirst = false) {
    std::vector<Ev> all;
    for (int64_t pos = from; pos < from + total; pos += block) {
        const int n = int(std::min<int64_t>(block, from + total - pos));
        NoteEvent e[2048];
        const int k = RT(noteEvents(s, track, pos, n, e, 2048, chaseFirst && pos == from));
        for (int i = 0; i < k; ++i) all.push_back({pos + e[i].frame, e[i].status, e[i].data1, e[i].data2});
    }
    return all;
}
NotePlay note(int track, int64_t start, int64_t len, int pitch, int vel = 100, bool out = true) {
    NotePlay n;
    n.track = track;
    n.start = start;
    n.length = len;
    n.pitch = uint8_t(pitch);
    n.velocity = uint8_t(vel);
    n.out = out;
    return n;
}
CtrlPlay ctrl(int track, int64_t frame, int status, int d1, int d2) {
    CtrlPlay c;
    c.track = track;
    c.frame = frame;
    c.status = uint8_t(status);
    c.data1 = uint8_t(d1);
    c.data2 = uint8_t(d2);
    return c;
}
int rank(uint8_t st) { return (st & 0xF0) == 0x80 ? 0 : (st & 0xF0) == 0x90 ? 2 : 1; }

void midiTests() {
    // M1: sample-accurate, the same at any block size.
    {
        Snapshot s;
        uint32_t x = 12345;
        auto rnd = [&](uint32_t m) { x = x * 1664525u + 1013904223u; return (x >> 8) % m; };
        std::vector<Ev> want;
        for (int i = 0; i < 80; ++i) {
            const int64_t st = rnd(200000), len = 1 + rnd(5000);
            const int p = 36 + int(rnd(48));
            s.notes.push_back(note(0, st, len, p, 1 + int(rnd(127))));
            want.push_back({st, 0x90, uint8_t(p), s.notes.back().velocity});
            want.push_back({st + len, 0x80, uint8_t(p), 0});
        }
        s.notes.push_back(note(1, 500, 500, 70));         // another track
        s.notes.push_back(note(0, 600, 500, 71, 100, false));  // not for the instrument (the test tone)
        s.prepare();
        std::sort(want.begin(), want.end());
        auto a = eventsOf(s, 0, 0, 210000, 128);
        auto sorted = a;
        std::sort(sorted.begin(), sorted.end());
        check(sorted == want, "EB-M1: every note's on is at its start frame and its off at its end frame (other tracks and tone notes left out)");
        check(eventsOf(s, 0, 0, 210000, 64) == a && eventsOf(s, 0, 0, 210000, 37) == a && eventsOf(s, 0, 0, 210000, 1000) == a &&
                  eventsOf(s, 0, 0, 210000, 1) == a,
              "EB-M1: the same events at the same frames, in the same order, at 128, 64, 37, 1000 and 1-frame blocks");
        bool inBlock = true;
        for (int64_t pos = 0; pos < 20000; pos += 37) {
            NoteEvent e[64];
            const int k = noteEvents(s, 0, pos, 37, e, 64);
            for (int i = 0; i < k; ++i) inBlock = inBlock && e[i].frame >= 0 && e[i].frame < 37;
        }
        check(inBlock, "EB-M1: an event's frame is within its block");
    }
    // M2: at one frame offs, then controllers, then ons.
    {
        Snapshot s;
        s.notes = {note(0, 0, 1000, 60), note(0, 500, 500, 62), note(0, 1000, 500, 60, 90), note(0, 1000, 200, 64, 80)};
        s.ctrls = {ctrl(0, 1000, 0xB0, 1, 77), ctrl(0, 1000, 0xE0, 5, 99), ctrl(0, 300, 0xB0, 1, 10)};
        s.prepare();
        bool ok = true, split = true;
        const auto whole = eventsOf(s, 0, 0, 2000, 2000);
        std::vector<Ev> at1000;
        for (const Ev& e : whole)
            if (e.at == 1000) at1000.push_back(e);
        for (std::size_t i = 1; i < at1000.size(); ++i) ok = ok && rank(at1000[i - 1].status) <= rank(at1000[i].status);
        check(at1000.size() == 6 && ok && rank(at1000.front().status) == 0 && rank(at1000.back().status) == 2,
              "EB-M2: at one frame the note offs come first, then the controllers, then the note ons");
        int offs60 = 0, ons60 = 0;
        for (const Ev& e : at1000) offs60 += e.status == 0x80 && e.d1 == 60, ons60 += e.status == 0x90 && e.d1 == 60;
        check(offs60 == 1 && ons60 == 1, "EB-M2: a repeated note gets its off and its on on the same frame, off first (it retriggers)");
        for (const int block : {1000, 128, 37, 7})
            for (int64_t from : {0, 900, 1000}) {
                std::vector<Ev> got;
                for (const Ev& e : eventsOf(s, 0, from, 1100, block))
                    if (e.at == 1000) got.push_back(e);
                split = split && got == at1000;
            }
        check(split, "EB-M2: the same order when the frame is a block's first, middle or last frame");
    }
    // M3: chase.
    {
        Snapshot s;
        s.notes = {note(0, 0, 100000, 60, 70), note(0, 1000, 500, 62), note(0, 5000, 400, 64, 55), note(0, 4000, 1100, 66, 50),
                   note(0, 4500, 400, 67, 40), note(0, 20000, 100, 68)};
        s.ctrls = {ctrl(0, 0, 0xB0, 7, 10), ctrl(0, 3000, 0xB0, 7, 20), ctrl(0, 8000, 0xB0, 7, 30), ctrl(0, 9000, 0xE0, 1, 64),
                   ctrl(0, 3500, 0xB0, 11, 50)};
        s.prepare();
        std::vector<Ev> got = eventsOf(s, 0, 5000, 128, 128, true);
        auto has = [&](uint8_t st, int d1, int d2, int64_t at) {
            for (const Ev& e : got)
                if (e.status == st && e.d1 == d1 && (d2 < 0 || e.d2 == d2) && e.at == at) return true;
            return false;
        };
        check(has(0x90, 60, 70, 5000), "EB-M3: a long note that started before the locate gets its note on at the play frame");
        check(has(0x90, 64, 55, 5000), "EB-M3: a note that starts at the play frame is on once, with its own velocity");
        int on64 = 0;
        for (const Ev& e : got) on64 += e.status == 0x90 && e.d1 == 64;
        check(on64 == 1, "EB-M3: and not chased a second time");
        check(has(0x90, 66, 50, 5000) && !has(0x90, 67, -1, 5000) && !has(0x90, 62, -1, 5000) && !has(0x90, 68, -1, 5000),
              "EB-M3: notes sounding there are chased, notes already ended or not yet started are not");
        check(has(0xB0, 7, 20, 5000) && has(0xB0, 11, 50, 5000), "EB-M3: each controller's value at the play frame (its last change before it) comes with the chase");
        check(!has(0xB0, 7, 10, 5000) && !has(0xB0, 7, 30, 5000), "EB-M3: older and later values of that controller are not sent");
        check(has(0xE0, 1, 64, 5000), "EB-M3: a controller with no change before the play frame sends its first value");
        bool order = true;
        for (std::size_t i = 1; i < got.size(); ++i) order = order && (got[i - 1].at < got[i].at || rank(got[i - 1].status) <= rank(got[i].status));
        check(order, "EB-M3: chase events obey the same order (controllers before the note ons)");
        const auto plain = eventsOf(s, 0, 5000, 128, 128, false);
        bool noChase = true;
        for (const Ev& e : plain) noChase = noChase && !(e.d1 == 60 || (e.status == 0xB0 && e.d1 == 7));
        check(noChase, "EB-M3: no chase while playing on (only a play or a locate chases)");
        uint64_t bits[2];
        RT(soundingPitches(s, 0, 5000, bits));
        auto bit = [&](int p) { return bits[p >> 6] >> (p & 63) & 1; };
        check(bit(60) && bit(66) && !bit(64) && !bit(62) && !bit(67) && !bit(68), "EB-M4: soundingPitches is what a note on already sent and no off has (start before, end at or after)");
    }
    // M4: nothing hangs. A fixed-seed run of plays, stops, locates, loop changes and edits; the instrument's held notes
    // are counted from what the bridge got.
    {
        Rig rig;
        uint32_t x = 7;
        auto rnd = [&](uint32_t m) { x = x * 1664525u + 1013904223u; return (x >> 8) % m; };
        for (int i = 0; i < 60; ++i) rig.snap.notes.push_back(note(0, rnd(150000), 200 + rnd(40000), 36 + i, 90));  // one pitch each: overlapping same-pitch notes would legitimately retrigger
        rig.snap.prepare();
        auto step = [&](bool restart) { rig.quantum(restart); };
        // The slots of a quantum were already recorded by bridge(); events are consumed in order after it.
        rig.t.playing = true;
        rig.t.position = 0;
        for (int round = 0; round < 60; ++round) {
            switch (rnd(5)) {
                case 0: rig.t.position = rnd(160000); step(true); break;                        // locate or play
                case 1: rig.t.loop = true; rig.t.loopStart = rnd(60000); rig.t.loopEnd = rig.t.loopStart + 2000 + rnd(30000); break;
                case 2: rig.t.loop = false; break;
                case 3:
                    if (!rig.snap.notes.empty()) {  // an edit takes a note away
                        rig.snap.notes.erase(rig.snap.notes.begin() + rnd(uint32_t(rig.snap.notes.size())));
                        rig.snap.prepare();
                    }
                    break;
                default: break;
            }
            for (int q = 0; q < 20 + int(rnd(60)); ++q) step(false);
        }
        int onsSeen = 0;
        for (const Event3& e : rig.heard) onsSeen += e.status == 0x90;
        check(onsSeen > 100, "EB-M4: (the random run played plenty of notes)");
        check(!rig.doubleOn, "EB-M4: through random locates, loops and edits no note is switched on again while the instrument holds it");
        rig.snap.notes.clear();  // the song has no notes any more: whatever is held must be let go
        rig.snap.prepare();
        for (int q = 0; q < 60; ++q) step(false);
        int stuck = 0;
        for (const int h : rig.held) stuck += h > 0;
        check(stuck == 0, "EB-M4: once an edit has taken every note away, every note on has had its note off");
        // And a plain run to the end of the music, no edits: every on has its off.
        Rig run;
        for (int i = 0; i < 40; ++i) run.snap.notes.push_back(note(0, i * 3000, 500 + rnd(9000), 40 + i));
        run.snap.prepare();
        run.t.playing = true;
        run.play(1600, true);
        std::vector<int> h2(128, 0);
        int ons = 0;
        for (const Event3& e : run.heard) {
            if (e.status == 0x90 && e.d2 > 0) h2[e.d1]++, ++ons;
            else if ((e.status & 0xF0) == 0x80) h2[e.d1] = 0;
        }
        int left = 0;
        for (const int h : h2) left += h > 0;
        check(ons == 40 && left == 0, "EB-M4: a play through the whole song gives every note on its note off");
    }
    // M5: fitEvents.
    {
        auto on = [](int f, int p) { return NoteEvent{f, 0x90, uint8_t(p), 100, 0}; };
        auto off = [](int f, int p) { return NoteEvent{f, 0x80, uint8_t(p), 0, 0}; };
        auto cc = [](int f, int n, int v) { return NoteEvent{f, 0xB0, uint8_t(n), uint8_t(v), 0}; };
        std::vector<NoteEvent> in = {cc(0, 1, 1), on(1, 60), cc(2, 1, 2), off(3, 50), on(4, 61), cc(5, 2, 9), off(6, 51), on(7, 62), cc(8, 1, 3), off(9, 52), on(10, 63)};
        NoteEvent out[64];
        int dropped = -1;
        int n = fitEvents(in.data(), int(in.size()), out, 64, dropped);
        check(n == 11 && dropped == 0, "EB-M5: everything is kept when it fits");
        n = fitEvents(in.data(), int(in.size()), out, 5, dropped);
        bool offsFirst = n == 5 && dropped == 6;
        int offsKept = 0;
        for (int i = 0; i < n; ++i) offsKept += (out[i].status & 0xF0) == 0x80;
        check(offsFirst && offsKept == 3, "EB-M5: with room for 5 of 11, all 3 note offs are kept, then ons; the rest is counted as dropped");
        bool ordered = true, onsFirstOnes = true;
        for (int i = 1; i < n; ++i) ordered = ordered && out[i - 1].frame < out[i].frame;
        for (int i = 0; i < n; ++i) onsFirstOnes = onsFirstOnes && (out[i].status & 0xF0) != 0xB0;
        check(ordered && onsFirstOnes, "EB-M5: what is kept stays in time order, and ons come before controllers");
        n = fitEvents(in.data(), int(in.size()), out, 9, dropped);
        int ctrls = 0, ons = 0;
        for (int i = 0; i < n; ++i) ctrls += (out[i].status & 0xF0) == 0xB0, ons += (out[i].status & 0xF0) == 0x90;
        bool latest = false;
        for (int i = 0; i < n; ++i) latest = latest || (out[i].status == 0xB0 && out[i].data1 == 1 && out[i].data2 == 3);
        check(n == 9 && ons == 4 && ctrls == 2 && latest && dropped == 2, "EB-M5: controllers are thinned to each one's latest value (CC 1 keeps 3, CC 2 keeps 9)");
        n = fitEvents(in.data(), int(in.size()), out, 6, dropped, 4);
        offsKept = 0;
        ons = 0;
        for (int i = 0; i < n; ++i) offsKept += (out[i].status & 0xF0) == 0x80, ons += (out[i].status & 0xF0) == 0x90;
        check(offsKept == 3 && ons == 0 && n == 3 && dropped == 8, "EB-M5: the reserve is kept for later note offs only (room 6, reserve 4: 3 offs, no ons)");
        // The stream counts what it drops: a dense controller lane at 1 per frame fills the blocks.
        Rig rig;
        for (int64_t f = 0; f < 40000; ++f) rig.snap.ctrls.push_back(ctrl(0, f, 0xB0, 1 + int(f % 5), int(f % 128)));
        rig.snap.notes = {note(0, 3000, 500, 60)};
        rig.snap.prepare();
        rig.t.playing = true;
        rig.play(300, true);
        int ons2 = 0, offs2 = 0, most = 0;
        for (const Event3& e : rig.heard) ons2 += e.status == 0x90, offs2 += (e.status & 0xF0) == 0x80;
        for (const BridgeSendSlot& sl : rig.slots) most = std::max(most, sl.events);
        check(rig.link->eventDrops > 0 && most <= kBridgeEvents && ons2 >= 1 && offs2 >= 1,
              "EB-M5: a block never carries more than its room, the left-out controllers are counted, the note keeps its on and off");
    }
    // M6: loop wrap.
    {
        Rig rig;
        rig.snap.notes = {note(0, 19500, 1000, 60), note(0, 10000, 300, 64)};
        rig.snap.prepare();
        rig.t.playing = true;
        rig.t.position = 15000;
        rig.t.loop = true;
        rig.t.loopStart = 10000;
        rig.t.loopEnd = 20000;
        rig.play(300, true);
        const int64_t wrap = BridgeStreams::kPreroll + 5000;  // stream frame where the timeline goes from 20000 back to 10000
        int offAt = -1, onAt = -1, offs = 0;
        for (std::size_t i = 0; i < rig.heard.size(); ++i) {
            const Event3& e = rig.heard[i];
            if (e.at != wrap) continue;
            if (e.status == 0x80 && e.d1 == 60) offAt = int(i), ++offs;
            if (e.status == 0x90 && e.d1 == 64) onAt = int(i);
        }
        check(offs == 1, "EB-M6: the note held across the loop's end gets its note off on the wrap frame");
        check(onAt >= 0 && rig.slotOf[std::size_t(onAt)] == rig.slotOf[std::size_t(std::max(offAt, 0))],
              "EB-M6: the note at the loop start plays on that same frame, in the same block");
        check(offAt >= 0 && offAt < onAt, "EB-M6: and the held note's off comes before the loop start's on");
        int wraps = 0, offsHeld = 0;
        for (const Event3& e : rig.heard) {
            const int64_t m = (e.at - BridgeStreams::kPreroll - 5000) % 10000;
            if (e.status == 0x80 && e.d1 == 60 && e.at > wrap && m == 0) ++wraps;
            offsHeld += e.status == 0x80 && e.d1 == 60;
        }
        check(wraps >= 2 && offsHeld >= wraps,
              "EB-M6: every later wrap lets go of the note on the wrap frame again");
    }
}

}  // namespace

int main() {
    tempoTests();
    clickAndSlotTests();
    midiTests();
    check(rt::allocs == 0, "EB-TM5: the audio-thread calls (clickHits, ClickVoice::add, noteEvents, prepare, process) never allocate");
    std::printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
