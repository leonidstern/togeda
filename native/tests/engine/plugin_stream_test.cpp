// Engine behavior spec (docs/specs/engine-behavior.md), P: plug-in hosting through Bridge streams (EB-P1..P8).
// A fake bridge worker answers the send blocks (a gain, a latency, optionally an echo, or not at all); every
// played quantum is compared with a second player that renders the same song with no plug-ins at all.
// Deterministic: no clocks, no threads, fixed seeds.
#include "daw/bridge.h"
#include "rt_alloc.h"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <memory>
#include <string>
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

constexpr int kQ = 128;

// The bridge worker for one link: reads the sent blocks of the current epoch and writes them back at the same
// stream positions, times `gain`, plus `echo` (a feed-forward delay of that many frames at half level: a plug-in
// with a tail). `lat`: the chain's latency, so the frames reported back lag the frames sent by that much.
struct Worker {
    float gain = 1.0f;
    int lat = 0, echo = 0;
    bool stall = false;  // the bridge doesn't answer at all
    int every = 1;       // and when it does, only on every n-th quantum
    std::vector<float> hist;
    int32_t histEpoch = -1;
};

struct Rig {
    int n;
    std::vector<float> audio, audio2;
    Snapshot snap, dry;
    std::unique_ptr<BridgeLink[]> links;
    std::unique_ptr<BridgeStreams> streams;
    std::vector<Worker> wk;
    Player player, ref;
    Transport t, rt;
    BridgeTempo tempo;
    std::vector<BridgeSendSlot> slots;  // link 0's blocks as the worker took them
    std::vector<float> outL, outR, refL, refR;
    int cues = 0, q = 0;

    explicit Rig(int links_ = 1) : n(links_), links(new BridgeLink[std::size_t(links_)]()), wk(std::size_t(links_)) {
        streams = std::make_unique<BridgeStreams>(links.get());
        uint32_t x = 99;
        for (std::vector<float>* a : {&audio, &audio2}) {
            a->resize(48000 * 4);
            for (float& v : *a) {
                x = x * 1664525u + 1013904223u;
                v = (float(x >> 8) / float(1 << 24) - 0.5f) * 0.9f;
            }
        }
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.sources.push_back({audio2.data(), int64_t(audio2.size()), 1});
    }
    void clip(int track, int source, int64_t start = 0, int64_t len = 48000 * 4) {
        ClipPlay c;
        c.track = track;
        c.start = start;
        c.length = len;
        c.source = source;
        snap.clips.push_back(c);
    }
    void finish() {
        snap.prepare();
        dry = snap;
        for (TrackPlay& tr : dry.tracks) tr.link = -1;
        dry.masterLink = -1;
        dry.prepare();
        for (int k = 0; k < n; ++k) {
            links[k].on = 1;
            links[k].horizon = 14400;
            links[k].latency = wk[std::size_t(k)].lat;
        }
    }
    void work(int k) {
        Worker& w = wk[std::size_t(k)];
        BridgeLink& b = links[k];
        if (w.stall || (w.every > 1 && q % w.every)) return;
        int32_t r = b.sendR.load();
        const int32_t end = b.sendW.load();
        for (; r < end; ++r) {
            const BridgeSendSlot& s = b.send[uint32_t(r) % kBridgeSlots];
            if (s.epoch != b.epoch.load()) continue;
            if (k == 0) slots.push_back(s);
            if (w.echo && s.epoch != w.histEpoch) {
                w.hist.assign(1 << 20, 0.0f);
                w.histEpoch = s.epoch;
            }
            for (int i = 0; i < s.frames; ++i) {
                float l = s.left[i], rr = s.right[i];
                if (w.echo) {
                    w.hist[std::size_t(s.pos + i)] = l;
                    const int back = s.pos + i - w.echo;
                    const float e = back >= 0 ? 0.5f * w.hist[std::size_t(back)] : 0.0f;
                    l += e;
                    rr += e;
                }
                b.retLeft[uint32_t(s.pos + i) % kBridgeRet] = l * w.gain;
                b.retRight[uint32_t(s.pos + i) % kBridgeRet] = rr * w.gain;
            }
            int64_t cur = b.ret.load();
            const int64_t next = (int64_t(s.epoch) << 32) | uint32_t(std::max(0, s.pos + s.frames - w.lat));
            if (int32_t(cur >> 32) == s.epoch && next > cur) b.ret.compare_exchange_strong(cur, next);
        }
        b.sendR.store(r);
    }
    void workAll() {
        for (int k = 0; k < n; ++k) work(k);
    }
    // One quantum of the audio thread. False: the transport is held while the streams cue.
    bool quantum(bool restart) {
        const float* ext[8];
        float l[kQ], r[kQ], pk[8], master;
        ++q;
        workAll();
        if (!RT(streams->prepare(snap, t, restart, kQ, tempo, ext, 8))) {
            ++cues;
            workAll();
            return false;
        }
        RT(player.process(snap, t, l, r, kQ, pk, master, ext, -1, nullptr, streams->master(), streams->masterPeaks()));
        streams->advance(kQ);
        float rl[kQ], rr[kQ];
        ref.process(dry, rt, rl, rr, kQ, pk, master);
        outL.insert(outL.end(), l, l + kQ);
        outR.insert(outR.end(), r, r + kQ);
        refL.insert(refL.end(), rl, rl + kQ);
        refR.insert(refR.end(), rr, rr + kQ);
        return true;
    }
    void start(int64_t pos) {
        t.playing = rt.playing = true;
        t.position = rt.position = pos;
    }
    void sync() {  // the reference follows the transport's loop and position
        rt.loop = t.loop;
        rt.loopStart = t.loopStart;
        rt.loopEnd = t.loopEnd;
    }
    // Runs until `quanta` have been played (held quanta while the streams cue come on top).
    void run(int quanta, bool first = false) {
        for (int i = 0, played = 0; played < quanta && i < 20000; ++i) played += quantum(first && i == 0);
    }
    // Largest difference between the output and `scale` times the reference, from sample `from` on.
    float diff(float scale, std::size_t from = 0, std::size_t to = ~std::size_t(0)) const {
        float d = 0;
        for (std::size_t i = from; i < std::min(outL.size(), to); ++i)
            d = std::max({d, std::fabs(outL[i] - scale * refL[i]), std::fabs(outR[i] - scale * refR[i])});
        return d;
    }
    bool same(std::size_t from = 0, std::size_t to = ~std::size_t(0)) const {
        for (std::size_t i = from; i < std::min(outL.size(), to); ++i)
            if (outL[i] != refL[i] || outR[i] != refR[i]) return false;
        return true;
    }
};

// One bridged track playing a noise clip with a fader and a pan.
void oneTrack(Rig& rig, float gain = 1.0f, float pan = 0.0f) {
    rig.snap.tracks.resize(1);
    rig.snap.tracks[0].link = 0;
    rig.snap.tracks[0].gain = gain;
    rig.snap.tracks[0].pan = pan;
    rig.clip(0, 0);
}

void latencyTests() {
    // P1: processed audio is heard where its dry audio would be, whatever the latency.
    for (const int lat : {0, 1, 64, 1000, 4800, 9600}) {
        Rig rig;
        rig.wk[0].gain = 0.5f;
        rig.wk[0].lat = lat;
        oneTrack(rig, 0.8f, -0.3f);
        rig.finish();
        rig.start(30000);
        rig.run(700, true);
        char msg[160];
        std::snprintf(msg, sizeof msg, "EB-P1: a chain with %d frames of latency is heard at its dry audio's frame (x0.5 of the dry mix, 700 quanta, no dropouts)", lat);
        check(rig.outL.size() == 700 * kQ && rig.diff(0.5f) < 1e-6f && rig.links[0].dropouts == 0 && rig.links[0].warmup == 0, msg);
    }
    // P8: gain 1 and any latency: the mix is bit-identical to no plug-in.
    for (const int lat : {0, 37, 480, 2400, 4800}) {
        Rig rig;
        rig.wk[0].lat = lat;
        oneTrack(rig, 0.7f, 0.4f);
        rig.snap.clips[0].fadeIn = 2000;
        rig.snap.clips[0].fadeOut = 2000;
        rig.snap.clips[0].gain = 0.8f;
        rig.finish();
        rig.start(1000);
        rig.run(800, true);
        char msg[160];
        std::snprintf(msg, sizeof msg, "EB-P8: gain 1 and %d frames of latency leave the mix bit-identical to no plug-in", lat);
        check(rig.outL.size() == 800 * kQ && rig.same() && rig.links[0].dropouts == 0, msg);
    }
    {
        Rig rig;  // a loop whose bounds are not block multiples, the bridge answering every third quantum
        rig.wk[0].lat = 480;
        rig.wk[0].every = 3;
        oneTrack(rig);
        rig.finish();
        rig.start(5000);
        rig.t.loop = true;
        rig.t.loopStart = 3001;
        rig.t.loopEnd = 27333;
        rig.sync();
        rig.run(900, true);
        check(rig.outL.size() >= 800 * kQ && rig.same() && rig.links[0].dropouts == 0, "EB-P8: bit-identical through a loop with odd bounds and a slow worker (every third quantum)");
    }
    {
        Rig rig;  // both channels of a panned track, a track processed twice in a row is just twice the gain: x0.5 x0.5
        rig.wk[0].gain = 0.5f;
        oneTrack(rig, 1.0f, 0.9f);
        rig.finish();
        rig.start(0);
        rig.run(300, true);
        check(rig.diff(0.5f) < 1e-6f, "EB-P1: pan and fader apply after the plug-in at the same frames (both channels aligned)");
    }
}

void cueTests() {
    {  // P2: holds until the first audio is back, then plays from the play frame.
        Rig rig;
        rig.wk[0].gain = 0.5f;
        oneTrack(rig);
        rig.finish();
        rig.start(20000);
        rig.run(200, true);
        check(rig.cues >= 1 && rig.cues < 12, "EB-P2: with a prompt bridge the transport is held a few quanta at play, not longer");
        check(rig.t.position == 20000 + int64_t(rig.outL.size()) && rig.diff(0.5f) < 1e-6f,
              "EB-P2: and then plays from the play frame with the plug-in's audio (no dry quanta, first sample processed)");
        check(rig.links[0].warmup == 0 && rig.links[0].dropouts == 0, "EB-P2: a play that primed counts no warm-up and no dropout");
    }
    {  // The bridge never answers: the hold ends after kCueMax and the track plays dry from the play frame.
        Rig rig;
        rig.wk[0].stall = true;
        oneTrack(rig);
        rig.finish();
        rig.start(20000);
        int held = 0;
        for (int i = 0; i < 400; ++i) {
            if (!rig.quantum(i == 0) && !rig.outL.size()) ++held;
            if (rig.outL.size() == 0 && held > 0 && i == 50) {
                check(rig.t.position == 20000 && rig.links[0].playPos.load() == BridgeStreams::kPreroll,
                      "EB-P2: while held, neither the transport nor the stream's play position moves");
            }
        }
        check(held * kQ <= BridgeStreams::kCueMax && held * kQ > BridgeStreams::kCueMax - 2 * kQ, "EB-P2: the hold lasts kCueMax (300 ms) and no longer");
        check(rig.links[0].warmup == 1 && rig.links[0].dropouts == 0, "EB-P2: giving up counts one warm-up (not a dropout)");
        check(rig.same(), "EB-P2: after giving up the track plays its dry audio from the play frame");
    }
    {  // A slow bridge with a long chain latency still starts inside the limit.
        Rig rig;
        rig.wk[0].gain = 0.5f;
        rig.wk[0].lat = 4800;
        rig.wk[0].every = 8;
        oneTrack(rig);
        rig.finish();
        rig.start(0);
        rig.run(300, true);
        check(rig.cues * kQ <= BridgeStreams::kCueMax && rig.links[0].warmup == 0 && rig.diff(0.5f, 0) < 1e-6f,
              "EB-P2: a chain with 100 ms of latency and a worker that answers every 8th quantum still cues inside kCueMax, processed from the first sample");
    }
}

void dropoutTests() {
    {  // P3: a stalled bridge: dry for the quantum, never silence, one dropout per run.
        Rig rig;
        rig.wk[0].gain = 0.5f;
        oneTrack(rig);
        rig.finish();
        rig.start(10000);
        std::vector<std::size_t> mark;
        auto at = [&](int quantum) { while (rig.q < quantum) rig.quantum(rig.q == 0); mark.push_back(rig.outL.size()); };
        at(300);
        rig.wk[0].stall = true;
        at(600);
        rig.wk[0].stall = false;
        at(800);
        rig.wk[0].stall = true;
        at(1000);
        rig.wk[0].stall = false;
        at(1100);
        check(rig.links[0].dropouts == 2, "EB-P3: two stalls are two dropouts, however many quanta each lasted");
        check(rig.diff(0.5f, 0, mark[0]) < 1e-6f, "EB-P3: before the stall the processed audio plays");
        check(rig.diff(1.0f, mark[0] + 150 * kQ, mark[1]) < 1e-6f && rig.diff(1.0f, mark[2] + 150 * kQ, mark[3]) < 1e-6f, "EB-P3: while the bridge is stalled the track plays its dry audio (x1, not x0.5)");
        bool loud = true;
        for (std::size_t i = 0; i + kQ <= rig.outL.size(); i += kQ) {
            float e = 0;
            for (int k = 0; k < kQ; ++k) e += std::fabs(rig.outL[i + std::size_t(k)]);
            loud = loud && e > 1.0f;
        }
        check(loud, "EB-P3: never a silent quantum, in the stall or at its ends");
        check(rig.diff(0.5f, mark[1] + 100 * kQ * 1, mark[2]) < 1e-6f && rig.diff(0.5f, mark[3] + 80 * kQ, mark[4]) < 1e-6f,
              "EB-P3: when the bridge answers again the processed audio is back, aligned");
        float step = 0;
        for (std::size_t i = 1; i < rig.outL.size(); ++i) step = std::max(step, std::fabs(rig.outL[i] - rig.outL[i - 1]));
        check(step < 1.2f, "EB-P3: the switch between processed and dry has no step beyond the audio's own (eased over the quantum)");
    }
    {  // A late return plays silence: a dry return would double the tracks.
        Rig rig(2);
        rig.wk[0].gain = 0.5f;
        rig.wk[1].gain = 0.5f;
        rig.snap.tracks.resize(2);
        rig.snap.tracks[0].link = 0;
        rig.snap.tracks[0].send[0] = 1.0f;
        rig.snap.tracks[0].sendPre[0] = true;
        rig.snap.tracks[1].ret = 0;
        rig.snap.tracks[1].link = 1;
        rig.clip(0, 0);
        rig.finish();
        rig.start(10000);
        rig.run(300, true);
        const std::size_t ok = rig.outL.size();
        rig.wk[1].stall = true;
        rig.run(500);
        float d = 0, dDry = 0;
        for (std::size_t i = ok; i < rig.outL.size(); ++i) {
            d = std::max(d, std::fabs(rig.outL[i] - 0.5f * rig.audio[std::size_t(10000) + i]));
            dDry = std::max(dDry, std::fabs(rig.outL[i] - 1.5f * rig.audio[std::size_t(10000) + i]));
        }
        check(rig.links[1].dropouts >= 1 && rig.links[0].dropouts == 0, "EB-P3: only the stalled return counts a dropout");
        bool tail = true;
        for (std::size_t i = rig.outL.size() - 100 * kQ; i < rig.outL.size(); ++i)
            tail = tail && std::fabs(rig.outL[i] - 0.5f * rig.audio[std::size_t(10000) + i]) < 1e-6f;
        check(tail && d > 0 && dDry > 0.1f, "EB-P3: a late return plays silence, so the mix is the processed track alone, not track plus a dry return");
    }
}

void prerollTests() {
    {  // P4: an epoch starts kPreroll before the play frame, and a reverb already rings at the first heard sample.
        Rig rig;
        rig.wk[0].echo = 4000;
        oneTrack(rig);
        rig.finish();
        rig.start(40000);
        rig.run(80, true);
        const BridgeSendSlot& s0 = rig.slots.front();
        bool raw = true;
        for (int i = 0; i < kBridgeBlock; ++i) raw = raw && s0.left[i] == rig.audio[std::size_t(40000 - BridgeStreams::kPreroll + i)];
        check(s0.pos == 0 && s0.timeline == 40000 - BridgeStreams::kPreroll && !(s0.flags & 4) && raw && rig.links[0].playPos.load() >= BridgeStreams::kPreroll,
              "EB-P4: a play's stream starts kPreroll (12000 frames) before the play frame, with the dry audio from there");
        bool ring = rig.outL.size() >= 4 * kQ;
        for (int i = 0; i < 600 && ring; ++i)
            ring = std::fabs(rig.outL[std::size_t(i)] - (rig.audio[std::size_t(40000 + i)] + 0.5f * rig.audio[std::size_t(40000 + i - 4000)])) < 1e-6f;
        check(ring, "EB-P4: a 4000-frame echo already has its tail at the first heard sample (the pre-roll fed it)");
    }
    {  // Before the start of the song and across a loop's end.
        Rig rig;
        oneTrack(rig);
        rig.finish();
        rig.start(5000);
        rig.run(4, true);
        check(rig.slots.front().timeline == 5000 - BridgeStreams::kPreroll, "EB-P4: near the song's start the pre-roll reaches before frame 0");
        Rig lp;
        oneTrack(lp);
        lp.finish();
        lp.start(20500);
        lp.t.loop = true;
        lp.t.loopStart = 10000;
        lp.t.loopEnd = 20000;
        lp.sync();
        lp.run(4, true);
        check(lp.slots.front().timeline == 20000 && lp.links[0].playPos.load() >= 500, "EB-P4: a play after the loop's end gets a pre-roll that stops at the loop's end (500 frames here)");
    }
    {  // A locate while playing restarts soft with a block of lead-in (documented in BridgeStreams::start).
        Rig rig;
        oneTrack(rig);
        rig.finish();
        rig.start(30000);
        rig.run(100, true);
        rig.t.position = rig.rt.position = 60000;
        rig.run(2, true);
        const BridgeSendSlot* last = nullptr;
        for (const BridgeSendSlot& s : rig.slots)
            if (s.pos == 0 && s.epoch == rig.links[0].epoch.load()) last = &s;
        check(last && (last->flags & 4) && last->timeline == 60000 - kBridgeBlock,
              "EB-P4: a locate while playing starts a soft stream with a block of lead-in (the plug-ins keep their state)");
    }
}

void loopTests() {  // P5
    for (const bool follow : {true, false}) {
        Rig rig;
        rig.wk[0].gain = 0.5f;
        oneTrack(rig);
        rig.finish();
        rig.start(10000);
        rig.run(100, true);
        const int starts = rig.streams->starts(), epoch = rig.links[0].epoch.load();
        const int64_t p = rig.t.position;
        // Follow: a loop whose end is beyond what was sent. Restart: an end inside what was sent.
        rig.t.loop = true;
        rig.t.loopStart = follow ? p + 30000 : p - 4000;
        rig.t.loopEnd = follow ? p + 50000 : p + 5000;
        rig.sync();
        rig.run(1, false);
        const bool kept = rig.streams->starts() == starts && rig.links[0].epoch.load() == epoch;
        const bool soft = rig.streams->starts() == starts + 1 && rig.links[0].epoch.load() == epoch + 1;
        rig.run(500);
        const std::size_t tailFrom = rig.outL.size() - 150 * kQ;
        check(follow ? kept : soft, follow ? "EB-P5: a loop the stream can follow keeps the stream (no new epoch, no restart)"
                                           : "EB-P5: a loop end inside what was sent restarts the stream (one new epoch)");
        bool flag = true;
        if (!follow) {
            flag = false;
            for (const BridgeSendSlot& s : rig.slots) flag = flag || (s.epoch == epoch + 1 && (s.flags & 4));
        }
        check(flag, "EB-P5: a restart is soft (flag 4), so the chain keeps its plug-ins' state");
        check(rig.diff(0.5f, tailFrom) < 1e-6f && rig.links[0].dropouts <= 1,
              follow ? "EB-P5: after a followed loop change playback is still aligned through the wrap"
                     : "EB-P5: after a restarted stream playback is aligned again through the wrap");
    }
}

// An instrument's track: no clips, notes and controllers for its plug-in.
void eventTests() {  // P6
    Rig rig;
    oneTrack(rig);
    rig.snap.clips.clear();
    NotePlay a, b, c;
    a.track = b.track = c.track = 0;
    a.out = b.out = c.out = true;
    a.start = 20500; a.length = 700; a.pitch = 60; a.velocity = 99; a.inc = 0.01; a.gain = 0.5f;
    b.start = 21200; b.length = 3000; b.pitch = 64; b.velocity = 70; b.inc = 0.02; b.gain = 0.5f;  // off at 24200
    c.start = 22300; c.length = 10; c.pitch = 67; c.velocity = 1; c.inc = 0.03; c.gain = 0.5f;
    rig.snap.notes = {a, b, c};
    CtrlPlay k1, k2;
    k1.track = k2.track = 0;
    k1.frame = 21200; k1.status = 0xB0; k1.data1 = 1; k1.data2 = 5;  // same frame as b's on
    k2.frame = 23333; k2.status = 0xE0; k2.data1 = 3; k2.data2 = 44;
    rig.snap.ctrls = {k1, k2};
    rig.finish();
    rig.start(20000);
    rig.run(120, true);
    struct W { int64_t stream; uint8_t st, d1, d2; };
    std::vector<W> want = {{20000 - BridgeStreams::kPreroll, 0xB0, 1, 5}, {20000 - BridgeStreams::kPreroll, 0xE0, 3, 44}, {20500, 0x90, 60, 99}, {21200, 0x80, 60, 0}, {21200, 0xB0, 1, 5}, {21200, 0x90, 64, 70}, {22300, 0x90, 67, 1},
                           {22310, 0x80, 67, 0}, {23333, 0xE0, 3, 44}, {24200, 0x80, 64, 0}};
    for (W& w : want) w.stream += BridgeStreams::kPreroll - 20000;
    std::vector<W> got;
    bool inBlock = true;
    for (const BridgeSendSlot& s : rig.slots)
        for (int e = 0; e < s.events; ++e) {
            inBlock = inBlock && s.event[e].frame >= 0 && s.event[e].frame < s.frames;
            if (s.epoch == rig.links[0].epoch.load()) got.push_back({s.pos + s.event[e].frame, s.event[e].status, s.event[e].data1, s.event[e].data2});
        }
    bool same = got.size() == want.size();
    for (std::size_t i = 0; same && i < want.size(); ++i) same = got[i].stream == want[i].stream && got[i].st == want[i].st && got[i].d1 == want[i].d1 && got[i].d2 == want[i].d2;
    // The first two are the chase at the stream's start: each controller's first value (nothing earlier), as EB-M3.
    check(same && inBlock, "EB-P6: a send block carries the notes and controllers at their frames (stream frame = timeline - play + pre-roll), offs before controllers before ons");
    bool silent = true;
    for (const BridgeSendSlot& s : rig.slots)
        for (int i = 0; i < s.frames; ++i) silent = silent && s.left[i] == 0 && s.right[i] == 0;
    check(silent, "EB-P6: an instrument's notes are not rendered as the test tone into its send block (the plug-in makes the sound)");
    check(rig.links[0].eventDrops == 0, "EB-P6: nothing was dropped");
}

// A note's events of one epoch on link 0, as timeline frames (stream frame - pre-roll + where the epoch started).
struct Ev { int64_t at; uint8_t st, pitch; };
std::vector<Ev> epochEvents(const Rig& rig, int epoch, int64_t playAt, int pre) {
    std::vector<Ev> got;
    for (const BridgeSendSlot& s : rig.slots)
        if (s.epoch == epoch)
            for (int e = 0; e < s.events; ++e)
                if ((s.event[e].status & 0xF0) == 0x90 || (s.event[e].status & 0xF0) == 0x80)
                    got.push_back({playAt - pre + s.pos + s.event[e].frame, uint8_t(s.event[e].status & 0xF0), s.event[e].data1});
    return got;
}

// Play inside a held note (#894): the instrument gets its note on at the play position, not at the pre-roll's start,
// so a long attack starts where playback does; a note that ends inside the pre-roll still plays there (a reverb's
// warm-up). A locate while playing chases at the new place the same way.
void chaseTests() {
    Rig rig;
    oneTrack(rig);
    rig.snap.clips.clear();
    NotePlay pad, early;
    pad.track = early.track = 0;
    pad.out = early.out = true;
    pad.start = 5000; pad.length = 200000; pad.pitch = 60; pad.velocity = 90;
    early.start = 22000; early.length = 2000; early.pitch = 64; early.velocity = 80;  // inside the pre-roll only
    rig.snap.notes = {pad, early};
    rig.finish();
    rig.start(30000);
    rig.run(150, true);
    std::vector<Ev> got = epochEvents(rig, rig.links[0].epoch.load(), 30000, BridgeStreams::kPreroll);
    int padOns = 0;
    int64_t padAt = -1;
    bool earlyPlays = false;
    for (const Ev& e : got) {
        if (e.st == 0x90 && e.pitch == 60) padOns++, padAt = e.at;
        if (e.st == 0x90 && e.pitch == 64 && e.at == 22000) earlyPlays = true;
    }
    check(padOns == 1 && padAt == 30000, "#894: Play inside a held note: its one note on comes at the play position, not in the pre-roll");
    check(earlyPlays, "#894: a note that ends inside the pre-roll still plays there");
    // A locate while playing into the same note: let go, then struck again at the new place (not a block earlier).
    rig.t.position = rig.rt.position = 100000;
    rig.run(40, true);
    const int epoch = rig.links[0].epoch.load();
    got = epochEvents(rig, epoch, 100000, kBridgeBlock);
    padOns = 0, padAt = -1;
    for (const Ev& e : got)
        if (e.st == 0x90 && e.pitch == 60) padOns++, padAt = e.at;
    check(padOns == 1 && padAt == 100000, "#894: a locate while playing strikes the held note again at the new place");
}

// A note deleted while it sounds, then put back (#895, Undo): it gets its note off, then a note on again right away,
// though its start is long past; the other note holds on throughout.
void restoreTests() {
    Rig rig;
    oneTrack(rig);
    rig.snap.clips.clear();
    NotePlay a, b;
    a.track = b.track = 0;
    a.out = b.out = true;
    a.start = b.start = 0; a.length = b.length = 400000;
    a.pitch = 60; b.pitch = 64; a.velocity = b.velocity = 90;
    rig.snap.notes = {a, b};
    rig.finish();
    rig.start(20000);
    rig.run(100, true);
    rig.snap.notes = {a};
    rig.snap.prepare();
    rig.run(100);
    rig.snap.notes = {a, b};
    rig.snap.prepare();
    rig.run(100);
    const std::vector<Ev> got = epochEvents(rig, rig.links[0].epoch.load(), 20000, BridgeStreams::kPreroll);
    std::string seq60, seq64;
    for (const Ev& e : got) (e.pitch == 60 ? seq60 : seq64) += e.st == 0x90 ? "on " : "off ";
    check(seq64 == "on off on ", "#895: a note deleted while it sounds lets go, and put back (Undo) sounds again at once");
    check(seq60 == "on ", "#895: the other note holds on throughout");
}

void routingTests() {  // P7
    {  // Three plug-in levels along a route: 0 plays into 1 plays into 2 plays to Main.
        Rig rig(3);
        for (int k = 0; k < 3; ++k) {
            rig.wk[std::size_t(k)].gain = 0.5f;
            rig.wk[std::size_t(k)].every = 4;
            rig.wk[std::size_t(k)].lat = 100 * k;
        }
        rig.snap.tracks.resize(3);
        for (int k = 0; k < 3; ++k) {
            rig.snap.tracks[std::size_t(k)].link = k;
            rig.snap.tracks[std::size_t(k)].out = k < 2 ? k + 1 : -1;
        }
        rig.clip(0, 0);
        rig.finish();
        rig.start(20000);
        rig.run(900, true);
        check(rig.cues > 0 && rig.cues * kQ <= BridgeStreams::kCueMax + 3 * kQ, "EB-P7: a three-level chain cues, then plays");
        check(rig.diff(0.125f, 0) < 1e-6f && rig.links[0].dropouts == 0 && rig.links[1].dropouts == 0 && rig.links[2].dropouts == 0,
              "EB-P7: each level hears the processed audio of the level before: x0.5 three times, aligned, no dropouts");
    }
    {  // Main's plug-in hears every processed track (and the plain ones).
        Rig rig(2);
        rig.wk[0].gain = 0.5f;
        rig.wk[1].gain = 0.5f;
        rig.snap.tracks.resize(2);
        rig.snap.tracks[0].link = 0;
        rig.snap.masterLink = 1;
        rig.clip(0, 0);
        rig.clip(1, 1);
        rig.finish();
        rig.start(20000);
        rig.run(700, true);
        float d = 0;
        for (std::size_t i = 0; i < rig.outL.size(); ++i)
            d = std::max(d, std::fabs(rig.outL[i] - 0.5f * (0.5f * rig.audio[20000 + i] + rig.audio2[20000 + i])));
        check(rig.cues > 0 && d < 1e-5f && rig.links[0].dropouts == 0 && rig.links[1].dropouts == 0,
              "EB-P7: Main's plug-in hears the processed track plus the plain one: 0.5 * (0.5 a + b), aligned");
    }
}

}  // namespace

int main() {
    latencyTests();
    cueTests();
    dropoutTests();
    prerollTests();
    loopTests();
    eventTests();
    chaseTests();
    restoreTests();
    routingTests();
    check(rt::allocs == 0, "EB-P1: the audio-thread calls (BridgeStreams::prepare, Player::process, advance) never allocate");
    std::printf("%d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
