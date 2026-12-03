// Bridge streams (daw/bridge.h) against a fake worker + bridge that halves
// every sample: cueing at play, alignment through loops, dry fallback.
#include "daw/bridge.h"
#include "rt_alloc.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <random>
#include <vector>

namespace {

int failures = 0;
void check(bool ok, const char* what) {
    std::fprintf(stderr, "%s: %s\n", ok ? "ok" : "FAIL", what);
    if (!ok) ++failures;
}

// The worker and the bridge in one: takes every sent block of the current
// epoch, scales it (halves by default) and writes it back at the same stream
// position.
// The instrument's events the fake bridge took, at their stream position.
struct Heard { int32_t at; uint8_t status, pitch; };
std::vector<Heard>* gHeard = nullptr;

void fakeBridge(daw::BridgeLink& b, float gain = 0.5f, int most = 1 << 30) {
    int32_t r = b.sendR.load();
    const int32_t w = std::min(b.sendW.load(), r + most);
    for (; r < w; ++r) {
        const daw::BridgeSendSlot& s = b.send[uint32_t(r) % daw::kBridgeSlots];
        if (s.epoch != b.epoch.load()) continue;
        if (gHeard) {
            // A new epoch that isn't soft resets the chain's plug-ins: every note lets go (marker 0xFF).
            static int32_t lastEpoch = -1;
            if (s.epoch != lastEpoch && !(s.flags & 4)) gHeard->push_back({s.pos, 0xFF, 0});
            lastEpoch = s.epoch;
            for (int e = 0; e < s.events; ++e) gHeard->push_back({s.pos + s.event[e].frame, uint8_t(s.event[e].status & 0xF0), s.event[e].data1});
        }
        for (int i = 0; i < s.frames; ++i) {
            const uint32_t at = uint32_t(s.pos + i) % daw::kBridgeRet;
            b.retLeft[at] = s.left[i] * gain;
            b.retRight[at] = s.right[i] * gain;
        }
        int64_t cur = b.ret.load();
        const int64_t next = (int64_t(s.epoch) << 32) | uint32_t(s.pos + s.frames);
        if (int32_t(cur >> 32) == s.epoch) b.ret.compare_exchange_strong(cur, next);
    }
    b.sendR.store(r);
}

struct Rig {
    std::vector<float> audio;
    daw::Snapshot snap;
    std::unique_ptr<daw::BridgeLink> link = std::make_unique<daw::BridgeLink>();
    daw::BridgeStreams streams{link.get()};
    daw::Player player;
    daw::Transport t;
    float peaks[2] = {};
    float master = 0;
    daw::BridgeTempo tempo;

    Rig() {
        audio.resize(48000 * 4);
        for (std::size_t i = 0; i < audio.size(); ++i) audio[i] = std::sin(float(i) * 0.01f) * 0.5f;
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.tracks.push_back({});
        snap.tracks[0].link = 0;
        daw::ClipPlay c;
        c.track = 0;
        c.start = 0;
        c.length = int64_t(audio.size());
        c.source = 0;
        snap.clips.push_back(c);
        snap.prepare();
        link->on = 1;
        link->horizon = 14400;
    }

    // Plays `quanta` blocks; the fake bridge runs every `every` quanta (0: never).
    // Returns the left output and counts cue quanta.
    std::vector<float> play(int quanta, int every, bool restart, int* cue = nullptr, int perCall = 1 << 30) {
        std::vector<float> out;
        const float* ext[1];
        for (int q = 0; q < quanta; ++q) {
            if (every && q % every == 0) fakeBridge(*link, 0.5f, perCall);
            float l[128], r[128];
            if (!RT(streams.prepare(snap, t, restart && q == 0, 128, tempo, ext, 1))) {
                if (cue) ++*cue;
                if (every) fakeBridge(*link, 0.5f, perCall);
                continue;
            }
            RT(player.process(snap, t, l, r, 128, peaks, master, ext));
            streams.advance(128);
            out.insert(out.end(), l, l + 128);
        }
        return out;
    }
};

}  // namespace

// Checks that every note on of `pitch` has its note off before the next on, and returns how many ons.
int pairs(const std::vector<Heard>& h, int pitch, bool& ok, bool& endsHeld) {
    bool held = false;
    int ons = 0;
    for (const Heard& e : h) {
        if (e.status == 0xFF) held = false;  // the chain reset
        if (e.pitch != pitch) continue;
        if (e.status == 0x90) {
            if (held && ok && getenv("BRIDGE_DEBUG")) std::fprintf(stderr, "  pitch %d on again at %d (event %d)\n", pitch, e.at, int(&e - h.data()));
            if (held) ok = false;
            held = true;
            ++ons;
        } else if (e.status == 0x80) held = false;
    }
    endsHeld = held;
    return ons;
}

int main() {
    {  // Instruments (Leo 2026-11-29, live edits): a note sounding where play starts is chased, a note an edit
       // takes away gets its note off, and a note across the loop's end lets go at the wrap.
        std::vector<Heard> heard;
        gHeard = &heard;
        Rig rig;
        rig.snap.notes.push_back({.track = 0, .start = 0, .length = 96000, .pitch = 60, .velocity = 100, .out = true});
        rig.snap.prepare();
        rig.t.playing = true;
        rig.t.position = 48000;  // a second into the two-second note
        rig.play(100, 1, true);
        std::erase_if(heard, [](const Heard& h) { return h.status == 0xFF; });
        check(!heard.empty() && heard.front().status == 0x90 && heard.front().pitch == 60,
              "a note already sounding at play is chased (note on at the stream's start)");
        heard.clear();
        rig.snap.notes.clear();  // the note deleted while it sounds
        rig.snap.prepare();
        rig.play(100, 1, false);
        check(heard.size() == 1 && heard[0].status == 0x80 && heard[0].pitch == 60, "a note an edit takes away gets its note off");

        heard.clear();
        Rig loop;
        loop.snap.notes.push_back({.track = 0, .start = 4000, .length = 20000, .pitch = 62, .velocity = 100, .out = true});
        loop.snap.notes.push_back({.track = 0, .start = 0, .length = 9000, .pitch = 64, .velocity = 100, .out = true});
        loop.snap.prepare();
        loop.t.playing = true;
        loop.t.position = 0;
        loop.t.loop = true;
        loop.t.loopStart = 0;
        loop.t.loopEnd = 9000;
        loop.play(600, 1, true);
        bool ok = true, held62 = false, held64 = false;
        const int on62 = pairs(heard, 62, ok, held62), on64 = pairs(heard, 64, ok, held64);
        check(ok && on62 >= 5 && on64 >= 5, "across the loop's end: each pass lets go before it plays the note again");
        gHeard = nullptr;
    }
    {  // Jumps and loop changes while playing (Leo 2026-11-29, live edits 6 and 9): the stream starts again soft
       // (flag 4, the chain keeps its plug-ins' state), with a one-block pre-roll, without holding the output.
        std::vector<Heard> heard;
        gHeard = &heard;
        Rig rig;
        rig.snap.notes.push_back({.track = 0, .start = 0, .length = 180000, .pitch = 60, .velocity = 100, .out = true});
        rig.snap.prepare();
        rig.t.playing = true;
        rig.t.position = 24000;
        rig.play(100, 1, true);
        auto lastFlags = [&] { return rig.link->send[uint32_t(rig.link->sendW.load() - 1) % daw::kBridgeSlots].flags; };
        check(!(lastFlags() & 4), "a play's stream isn't soft");
        heard.clear();
        int cue = 0;
        rig.t.position = 96000;  // a jump while playing, still inside the note
        const auto out = rig.play(100, 1, true, &cue);
        check(cue == 0 && out.size() == 100 * 128, "a jump while playing (no plug-in on Main) doesn't hold the output");
        check(lastFlags() & 4, "its stream is soft: the plug-ins keep their state");
        check(heard.size() >= 2 && heard[0].status == 0x80 && heard[1].status == 0x90 && heard[1].pitch == 60,
              "the instrument lets go of its notes and the new place's are chased");
        check(rig.link->sendPos.load() > 0 && rig.link->dropouts == 0, "and the stream goes on");
        // A loop change the stream can't follow: the sustained note holds on, not played again.
        heard.clear();
        const int32_t e = rig.link->epoch;
        rig.t.loop = true;
        rig.t.loopStart = rig.t.position - 1000;
        rig.t.loopEnd = rig.t.position + 6000;  // inside what was sent
        rig.play(5, 1, false);
        check(rig.link->epoch == e + 1 && (lastFlags() & 4), "a loop change starts the stream again, soft");
        bool again = false;
        for (const Heard& h : heard) again = again || (h.pitch == 60 && h.at < 1024 + 6000);  // before the first wrap
        check(!again, "a note sounding through the loop change holds on (no note off and on again)");
        gHeard = nullptr;
    }
    {
        Rig rig;
        rig.t.playing = true;
        rig.t.position = 48000;
        int cue = 0;
        const auto out = rig.play(400, 1, true, &cue);
        check(cue >= 1 && cue < 5, "cues briefly at play, then starts");
        bool good = true;
        for (std::size_t i = 0; i < out.size(); ++i)
            if (std::fabs(out[i] - 0.5f * rig.audio[48000 + i]) > 1e-6f) good = false;
        check(good && rig.link->dropouts == 0, "plays the processed audio, aligned, no dropouts");
    }
    {
        // Outboard gear (bridge plugin_host/Hardware.h): a chain that hands back one
        // block at a time, as gear in real time does, asks for a lead (cue).
        // Play waits until that much has come back, then plays without a gap.
        const auto run = [](int lead, int& cue) {
            Rig rig;
            rig.link->cue = lead;
            rig.t.playing = true;
            rig.t.position = 48000;
            const auto out = rig.play(600, 1, true, &cue, 1);
            bool good = true;
            for (std::size_t i = 0; i < out.size(); ++i)
                if (std::fabs(out[i] - 0.5f * rig.audio[48000 + i]) > 1e-6f) good = false;
            return good && rig.link->dropouts == 0;
        };
        int plain = 0, led = 0;
        const bool a = run(0, plain), b = run(8192, led);
        check(a && b && led >= 8192 / daw::kBridgeBlock && led > plain,
              "a chain's lead (outboard gear) holds play until that much is back, then plays aligned");
    }
    {
        // A loop shorter than the horizon: the stream follows the wrap.
        Rig rig;
        rig.t.playing = true;
        rig.t.position = 1000;
        rig.t.loop = true;
        rig.t.loopStart = 0;
        rig.t.loopEnd = 9000;
        const auto out = rig.play(600, 2, true);
        bool good = true;
        int64_t pos = 1000;
        for (std::size_t i = 0; i < out.size(); ++i) {
            if (std::fabs(out[i] - 0.5f * rig.audio[std::size_t(pos)]) > 1e-6f) good = false;
            if (++pos == 9000) pos = 0;
        }
        check(good && rig.link->dropouts == 0, "loops: processed audio follows the loop");
    }
    {
        // The bridge stops answering: dry audio, counted as dropouts.
        Rig rig;
        rig.t.playing = true;
        rig.t.position = 0;
        rig.play(200, 1, true);
        const int64_t start = rig.t.position;
        const auto out = rig.play(400, 0, false);
        check(rig.link->dropouts == 1, "a stalled bridge counts one dropout, however long it lasts");
        check(std::fabs(out.back() - rig.audio[std::size_t(start + 400 * 128 - 1)]) < 1e-6f,
              "and plays the dry clips meanwhile, not silence");
        // Stop, then play again with the bridge answering: the count is for this play.
        rig.t.playing = false;
        rig.play(10, 1, false);
        rig.t.playing = true;
        rig.t.position = 0;
        rig.play(200, 1, true);
        check(rig.link->dropouts == 0, "play starts the count again");
    }
    {
        // Switching to dry when the bridge stalls, and back when it answers
        // again, is smoothed over a quantum (processed is half the dry level
        // here, so a cut would step by up to 0.25).
        Rig rig;
        rig.t.playing = true;
        rig.t.position = 0;
        auto out = rig.play(200, 1, true);
        const auto stalled = rig.play(100, 0, false);
        const auto back = rig.play(300, 1, false);
        out.insert(out.end(), stalled.begin(), stalled.end());
        out.insert(out.end(), back.begin(), back.end());
        float step = 0.0f;
        for (std::size_t i = 1; i < out.size(); ++i) step = std::max(step, std::fabs(out[i] - out[i - 1]));
        check(step < 0.01f, "a late block eases into dry and back, no step");
        check(std::fabs(out.back() - 0.5f * rig.audio[std::size_t(rig.t.position - 1)]) < 1e-6f, "and plays processed again");
    }
    {
        // Latency change: the worker asks for a new epoch; playback continues.
        Rig rig;
        rig.t.playing = true;
        rig.play(100, 1, true);
        const int32_t e = rig.link->epoch;
        rig.link->resetReq = 1;
        rig.play(100, 1, false);
        check(rig.link->epoch == e + 1 && rig.link->resetReq == 0, "reset request starts a new epoch");
    }

    {
        // A sidechain (user devices): a bridged track whose plug-ins hear another track (muted here) gets that
        // track's audio before its plug-ins with each block, at the same moments.
        Rig rig;
        std::vector<float> key(rig.audio.size());
        for (std::size_t i = 0; i < key.size(); ++i) key[i] = std::cos(float(i) * 0.003f) * 0.25f;
        rig.snap.sources.push_back({key.data(), int64_t(key.size()), 1});
        rig.snap.tracks.resize(2);
        rig.snap.tracks[1].mute = true;
        daw::ClipPlay c;
        c.track = 1;
        c.length = int64_t(key.size());
        c.source = 1;
        rig.snap.clips.push_back(c);
        rig.snap.tracks[0].side = 1;
        rig.snap.prepare();
        rig.t.playing = true;
        rig.t.position = 4800;
        int seen = 0;
        bool same = true, own = true;
        const float* ext[2];
        for (int q = 0; q < 200; ++q) {
            float l[128], r[128];
            const int32_t w = rig.link->sendW.load();
            for (int32_t b = rig.link->sendR.load(); b < w; ++b) {
                const daw::BridgeSendSlot& s = rig.link->send[uint32_t(b) % daw::kBridgeSlots];
                if (!s.side) { same = false; continue; }
                ++seen;
                for (int i = 0; i < s.frames; ++i) {
                    const int64_t at = int64_t(s.timeline) + i;  // the pre-roll before the song's start is silent
                    const float want = at < 0 ? 0.0f : key[std::size_t(at)], mine = at < 0 ? 0.0f : rig.audio[std::size_t(at)];
                    if (std::fabs(s.sideLeft[i] - want) > 1e-6f || std::fabs(s.sideRight[i] - want) > 1e-6f) same = false;
                    if (std::fabs(s.left[i] - mine) > 1e-6f) own = false;
                }
            }
            fakeBridge(*rig.link);
            if (RT(rig.streams.prepare(rig.snap, rig.t, q == 0, 128, rig.tempo, ext, 2))) {
                RT(rig.player.process(rig.snap, rig.t, l, r, 128, rig.peaks, rig.master, ext));
                rig.streams.advance(128);
            }
        }
        check(seen > 3 && same, "a track's blocks carry its sidechain: the other track's audio before its plug-ins, muted or not");
        check(own, "and its own audio as before");
        rig.snap.tracks[0].side = -1;
        const int32_t w0 = rig.link->sendW.load();
        for (int q = 0; q < 60; ++q) {
            fakeBridge(*rig.link);
            if (RT(rig.streams.prepare(rig.snap, rig.t, false, 128, rig.tempo, ext, 2))) {
                float l[128], r[128];
                RT(rig.player.process(rig.snap, rig.t, l, r, 128, rig.peaks, rig.master, ext));
                rig.streams.advance(128);
            }
        }
        bool none = rig.link->sendW.load() > w0;
        // (the block already begun keeps what it started with)
        for (int32_t b = w0 + 1; b < rig.link->sendW.load(); ++b) none = none && !rig.link->send[uint32_t(b) % daw::kBridgeSlots].side;
        check(none, "with no sidechain picked, blocks carry none");
    }
    {
        // A return with plug-ins, fed by a bridged track's pre-fader send: the
        // return's input is the track's processed audio, aligned.
        std::vector<float> audio(48000 * 4);
        for (std::size_t i = 0; i < audio.size(); ++i) audio[i] = std::sin(float(i) * 0.01f) * 0.5f;
        daw::Snapshot snap;
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.tracks.resize(3);
        snap.tracks[0].link = 0;         // bridged track: x0.5
        snap.tracks[0].send[0] = 1.0f;
        snap.tracks[0].sendPre[0] = true;
        snap.tracks[0].gain = 0.5f;      // a pre send ignores the fader
        snap.tracks[1].send[0] = 0.5f;   // plain track, post send
        snap.tracks[2].ret = 0;          // return A, bridged: x0.25
        snap.tracks[2].link = 1;
        for (int t = 0; t < 2; ++t) {
            daw::ClipPlay c;
            c.track = t;
            c.length = int64_t(audio.size());
            c.source = 0;
            snap.clips.push_back(c);
        }
        snap.prepare();
        std::unique_ptr<daw::BridgeLink[]> links(new daw::BridgeLink[2]());
        for (int k = 0; k < 2; ++k) {
            links[k].on = 1;
            links[k].horizon = 14400;
        }
        auto streams = std::make_unique<daw::BridgeStreams>(links.get());
        daw::Player player;
        daw::Transport t;
        t.playing = true;
        t.position = 48000;
        auto bridge = [&] {
            fakeBridge(links[0], 0.5f);
            fakeBridge(links[1], 0.25f);
        };
        std::vector<float> out;
        int cue = 0;
        const float* ext[3];
        float peaks[3], master;
        for (int q = 0; q < 600; ++q) {
            if (q % 3 == 0) bridge();  // the worker runs every few quanta
            float l[128], r[128];
            if (!RT(streams->prepare(snap, t, q == 0, 128, {}, ext, 3))) {
                ++cue;
                bridge();
                continue;
            }
            RT(player.process(snap, t, l, r, 128, peaks, master, ext));
            streams->advance(128);
            out.insert(out.end(), l, l + 128);
        }
        bool good = true;
        for (std::size_t i = 0; i < out.size(); ++i) {
            const float x = audio[48000 + i];
            const float want = 0.5f * x * 0.5f              // track 0: processed, fader 0.5
                               + x                          // track 1: dry, unity
                               + 0.25f * (0.5f * x + 0.5f * x);  // return: (pre processed + post dry) x0.25
            if (std::fabs(out[i] - want) > 1e-5f) good = false;
        }
        check(cue >= 1 && cue < 10, "return lane: cues, then starts");
        check(good && links[0].dropouts == 0 && links[1].dropouts == 0,
              "return plugs in after its tracks' plug-ins, aligned, no dropouts");

        // The bridge stops: the track plays dry, the return goes silent.
        out.clear();
        for (int q = 0; q < 400; ++q) {
            float l[128], r[128];
            RT(streams->prepare(snap, t, false, 128, {}, ext, 3));
            RT(player.process(snap, t, l, r, 128, peaks, master, ext));
            streams->advance(128);
            out.insert(out.end(), l, l + 128);
        }
        const float x = audio[std::size_t(t.position - 1)];
        check(links[1].dropouts > 0 && std::fabs(out.back() - (0.5f * x + x)) < 1e-5f,
              "a stalled return is silent while its tracks play dry");
    }

    {
        // Same through a loop shorter than the horizon, bridge every other quantum.
        std::vector<float> audio(48000);
        for (std::size_t i = 0; i < audio.size(); ++i) audio[i] = std::sin(float(i) * 0.013f) * 0.5f;
        daw::Snapshot snap;
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.tracks.resize(2);
        snap.tracks[0].link = 0;
        snap.tracks[0].send[0] = 1.0f;   // post send at unity
        snap.tracks[1].ret = 0;
        snap.tracks[1].link = 1;
        daw::ClipPlay c;
        c.length = int64_t(audio.size());
        c.source = 0;
        snap.clips.push_back(c);
        snap.prepare();
        std::unique_ptr<daw::BridgeLink[]> links(new daw::BridgeLink[2]());
        for (int k = 0; k < 2; ++k) {
            links[k].on = 1;
            links[k].horizon = 14400;
        }
        auto streams = std::make_unique<daw::BridgeStreams>(links.get());
        daw::Player player;
        daw::Transport t;
        t.playing = true;
        t.position = 2000;
        t.loop = true;
        t.loopStart = 1000;
        t.loopEnd = 9000;
        std::vector<float> out;
        const float* ext[2];
        float peaks[2], master;
        for (int q = 0; q < 800; ++q) {
            if (q % 2 == 0) {
                fakeBridge(links[0], 0.5f);
                fakeBridge(links[1], 0.25f);
            }
            float l[128], r[128];
            if (!RT(streams->prepare(snap, t, q == 0, 128, {}, ext, 2))) continue;
            RT(player.process(snap, t, l, r, 128, peaks, master, ext));
            streams->advance(128);
            out.insert(out.end(), l, l + 128);
        }
        bool good = true;
        int64_t pos = 2000;
        for (std::size_t i = 0; i < out.size(); ++i) {
            const float x = 0.5f * audio[std::size_t(pos)];
            if (std::fabs(out[i] - (x + 0.25f * x)) > 1e-5f) good = false;
            if (++pos == 9000) pos = 1000;
        }
        check(good && links[0].dropouts == 0 && links[1].dropouts == 0, "return lane follows the loop");
    }

    {
        // Audio To through three levels of plug-ins: track 0 (x0.5) plays
        // into bus 1 (x0.5), which plays into bus 2 (x0.5) with a plain
        // track 3. Each bus gets its sources' processed audio, aligned.
        std::vector<float> audio(48000 * 4);
        for (std::size_t i = 0; i < audio.size(); ++i) audio[i] = std::sin(float(i) * 0.01f) * 0.5f;
        daw::Snapshot snap;
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.tracks.resize(4);
        for (int k = 0; k < 3; ++k) snap.tracks[std::size_t(k)].link = k;
        snap.tracks[0].out = 1;
        snap.tracks[1].out = 2;
        snap.tracks[3].out = 2;
        for (int t : {0, 3}) {
            daw::ClipPlay c;
            c.track = t;
            c.length = int64_t(audio.size());
            c.source = 0;
            snap.clips.push_back(c);
        }
        snap.prepare();
        std::unique_ptr<daw::BridgeLink[]> links(new daw::BridgeLink[3]());
        for (int k = 0; k < 3; ++k) {
            links[k].on = 1;
            links[k].horizon = 14400;
        }
        auto streams = std::make_unique<daw::BridgeStreams>(links.get());
        daw::Player player;
        daw::Transport t;
        t.playing = true;
        t.position = 48000;
        auto bridge = [&] {
            for (int k = 0; k < 3; ++k) fakeBridge(links[k], 0.5f);
        };
        std::vector<float> out;
        int cue = 0;
        const float* ext[4];
        float peaks[4], master;
        for (int q = 0; q < 600; ++q) {
            if (q % 3 == 0) bridge();
            float l[128], r[128];
            if (!RT(streams->prepare(snap, t, q == 0, 128, {}, ext, 4))) {
                ++cue;
                bridge();
                continue;
            }
            RT(player.process(snap, t, l, r, 128, peaks, master, ext));
            streams->advance(128);
            out.insert(out.end(), l, l + 128);
        }
        bool good = true;
        for (std::size_t i = 0; i < out.size(); ++i) {
            const float x = audio[48000 + i];
            if (std::fabs(out[i] - 0.5f * (0.5f * 0.5f * x + x)) > 1e-5f) good = false;
        }
        check(cue >= 1 && cue < 20, "bus lanes: cue, then start");
        check(good && links[0].dropouts == 0 && links[1].dropouts == 0 && links[2].dropouts == 0,
              "three levels of plug-ins along a route, aligned, no dropouts");
    }
    {
        // The master's plug-ins: a bridged track (x0.5), a dry track and a
        // bridged return all reach the master, which the bridge scales x0.25;
        // the master volume comes after.
        std::vector<float> audio(48000 * 4);
        for (std::size_t i = 0; i < audio.size(); ++i) audio[i] = std::sin(float(i) * 0.011f) * 0.5f;
        daw::Snapshot snap;
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.tracks.resize(3);
        snap.tracks[0].link = 0;
        snap.tracks[0].send[0] = 1.0f;   // post send at unity
        snap.tracks[2].ret = 0;          // return A, bridged x0.5
        snap.tracks[2].link = 2;
        snap.masterLink = 1;
        snap.master = 0.5f;
        for (int t = 0; t < 2; ++t) {
            daw::ClipPlay c;
            c.track = t;
            c.length = int64_t(audio.size());
            c.source = 0;
            snap.clips.push_back(c);
        }
        snap.prepare();
        std::unique_ptr<daw::BridgeLink[]> links(new daw::BridgeLink[3]());
        for (int k = 0; k < 3; ++k) {
            links[k].on = 1;
            links[k].horizon = 14400;
        }
        auto streams = std::make_unique<daw::BridgeStreams>(links.get());
        daw::Player player;
        daw::Transport t;
        t.playing = true;
        t.position = 48000;
        bool masterBridge = true;
        auto bridge = [&] {
            fakeBridge(links[0], 0.5f);
            fakeBridge(links[2], 0.5f);
            if (masterBridge) fakeBridge(links[1], 0.25f);
        };
        std::vector<float> out;
        int cue = 0;
        const float* ext[3];
        float peaks[3], master;
        daw::Player check2;
        int kept = 0;
        bool metersSame = true, outSame = true;
        bool first = true;
        auto run = [&](int quanta) {
            for (int q = 0; q < quanta; ++q) {
                if (q % 3 == 0) bridge();
                float l[128], r[128];
                if (!RT(streams->prepare(snap, t, first && q == 0, 128, {}, ext, 3))) {
                    ++cue;
                    bridge();
                    continue;
                }
                // The meters as a second mix at playback gives them, and as the master lane kept them.
                daw::Transport t2 = t;
                float l2[128], r2[128], full[3], master2;
                RT(check2.process(snap, t2, l2, r2, 128, full, master2, ext, -1, nullptr, streams->master()));
                RT(player.process(snap, t, l, r, 128, peaks, master, ext, -1, nullptr, streams->master(), streams->masterPeaks()));
                if (streams->masterPeaks()) {
                    ++kept;
                    for (int k = 0; k < 3; ++k) if (std::fabs(peaks[k] - full[k]) > 1e-6f) metersSame = false;
                }
                for (int i = 0; i < 128; ++i) if (l[i] != l2[i] || r[i] != r2[i]) outSame = false;
                streams->advance(128);
                out.insert(out.end(), l, l + 128);
            }
        };
        run(600);
        first = false;
        // The mix: track 0 processed (0.5x) and its send through the return
        // (0.5 * 0.5x), track 1 dry (x).
        auto mix = [&](float x) { return 0.5f * x + 0.5f * 0.5f * x + x; };
        bool good = true;
        for (std::size_t i = 0; i < out.size(); ++i)
            if (std::fabs(out[i] - 0.5f * 0.25f * mix(audio[48000 + i])) > 1e-5f) good = false;
        check(cue >= 1 && cue < 20, "master lane: cues, then starts");
        check(good && links[0].dropouts == 0 && links[1].dropouts == 0 && links[2].dropouts == 0,
              "master plug-ins get the whole mix with its plug-ins, aligned, no dropouts");
        check(kept > 500 && metersSame && outSame,
              "with master plug-ins the mix is made once: the meters kept from it match a second mix, the sound is the same");

        // The master's chain stalls: the mix plays without it, never silence.
        masterBridge = false;
        out.clear();
        run(400);
        const float x = audio[std::size_t(t.position - 1)];
        check(links[1].dropouts > 0 && std::fabs(out.back() - 0.5f * mix(x)) < 1e-5f,
              "a stalled master chain plays the mix as it is");
    }
    {
        // Play with a plug-in on Main over 64 tracks (option 10): the cue is
        // spread over quanta by the shared budget, not rendered in the first
        // one, and the mix is then the processed one, aligned.
        constexpr int kTracks = 64;
        std::vector<float> audio(48000 * 4);
        for (std::size_t i = 0; i < audio.size(); ++i) audio[i] = std::sin(float(i) * 0.012f) * 0.01f;
        daw::Snapshot snap;
        snap.sources.push_back({audio.data(), int64_t(audio.size()), 1});
        snap.tracks.resize(kTracks);
        for (int t = 0; t < kTracks; ++t) {
            daw::ClipPlay c;
            c.track = t;
            c.length = int64_t(audio.size());
            c.source = 0;
            snap.clips.push_back(c);
        }
        snap.masterLink = 0;
        snap.prepare();
        std::unique_ptr<daw::BridgeLink> link = std::make_unique<daw::BridgeLink>();
        link->on = 1;
        link->horizon = 14400;
        auto streams = std::make_unique<daw::BridgeStreams>(link.get());
        daw::Player player;
        daw::Transport t;
        auto run = [&](int quanta, bool restartFirst, int& cue, int& maxFrames, double& maxUs, std::vector<float>* out) {
            const float* ext[kTracks];
            float peaks[kTracks], master;
            for (int q = 0; q < quanta; ++q) {
                fakeBridge(*link, 0.25f);
                float l[128], r[128];
                const int32_t before = link->sendPos;
                const auto t0 = std::chrono::steady_clock::now();
                const bool go = RT(streams->prepare(snap, t, restartFirst && q == 0, 128, {}, ext, kTracks));
                maxUs = std::max(maxUs, std::chrono::duration<double, std::micro>(std::chrono::steady_clock::now() - t0).count());
                // At a restart sendPos goes back to 0 first.
                maxFrames = std::max(maxFrames, link->sendPos - (restartFirst && q == 0 ? 0 : before));
                if (!go) {
                    ++cue;
                    continue;
                }
                RT(player.process(snap, t, l, r, 128, peaks, master, ext, -1, nullptr, streams->master(), streams->masterPeaks()));
                streams->advance(128);
                if (out) out->insert(out->end(), l, l + 128);
            }
        };
        t.playing = true;
        t.position = 48000;
        int cue = 0, maxFrames = 0;
        double maxUs = 0;
        std::vector<float> out;
        run(400, true, cue, maxFrames, maxUs, &out);
        // 64 tracks cost 64 track-frames a frame: the budget plus the steady share is 1,024 frames a quantum.
        const int perQuantum = daw::BridgeStreams::kCatchUp / kTracks + 2 * 128;
        std::fprintf(stderr, "  Main lane, %d tracks: cue %d quanta, at most %d frames rendered in a quantum, longest prepare %.0f us\n",
                     kTracks, cue, maxFrames, maxUs);
        check(maxFrames <= perQuantum + daw::kBridgeBlock, "a play with a plug-in on Main renders at most the shared budget per quantum");
        check(cue > 5 && cue * 128 < daw::BridgeStreams::kCueMax, "so the cue takes a few quanta, well inside the cue's limit");
        bool good = !out.empty();
        for (std::size_t i = 0; i < out.size(); ++i)
            if (std::fabs(out[i] - 0.25f * kTracks * audio[48000 + i]) > 1e-4f) good = false;
        check(good && link->dropouts == 0 && link->warmup == 0, "and Main plays processed, aligned, from its first sample");
        // A locate while playing: the same, sooner (the plug-ins keep their state, so the pre-roll is a block).
        const int firstCue = cue;
        t.position = 96000;
        cue = 0;
        maxFrames = 0;
        out.clear();
        run(400, true, cue, maxFrames, maxUs, &out);
        std::fprintf(stderr, "  locate while playing: cue %d quanta (play %d)\n", cue, firstCue);
        check(maxFrames <= perQuantum + daw::kBridgeBlock && cue > 0 && cue < firstCue && link->dropouts == 0,
              "a locate while playing cues the same way, sooner, no dropout");
    }
    {
        // Loop changes while playing (option 10): a toggle or a new end the
        // stream hasn't reached keeps the stream; an end inside what was
        // already sent, or a stream that wrapped at the old end, starts again.
        Rig rig;
        rig.t.playing = true;
        rig.t.position = 48000;
        rig.play(200, 1, true);  // about 0.3 s sent ahead of 1.53 s
        const int32_t e = rig.link->epoch;
        const int starts = rig.streams.starts();
        auto playOn = [&](int quanta) {
            const int64_t from = rig.t.position;
            const auto out = rig.play(quanta, 1, false);
            bool good = true;
            for (std::size_t i = 0; i < out.size(); ++i)
                if (std::fabs(out[i] - 0.5f * rig.audio[std::size_t(from) + i]) > 1e-6f) good = false;
            return good;
        };
        rig.t.loopStart = 0;
        rig.t.loopEnd = 48000 * 3;
        check(playOn(20) && rig.streams.starts() == starts && rig.link->epoch == e, "loop bounds moved while the loop is off: the stream goes on");
        rig.t.loop = true;
        check(playOn(20) && rig.streams.starts() == starts && rig.link->epoch == e, "loop on with its end past what was sent: the stream goes on");
        rig.t.loop = false;
        check(playOn(20) && rig.streams.starts() == starts && rig.link->epoch == e, "loop off before the stream wrapped: the stream goes on");
        rig.t.loop = true;
        rig.t.loopStart = rig.t.position - 1000;
        rig.t.loopEnd = rig.t.position + 6000;  // inside what was sent
        rig.play(5, 1, false);
        check(rig.streams.starts() == starts + 1 && rig.link->epoch == e + 1, "a loop end inside what was sent starts the stream again");
        // The new stream has wrapped at the loop's end, playback not yet: loop off starts it again.
        rig.play(5, 1, false);
        check(rig.t.position < rig.t.loopEnd, "(playback hasn't reached the loop's end)");
        rig.t.loop = false;
        rig.play(5, 1, false);
        check(rig.streams.starts() == starts + 2, "loop off after the stream wrapped at its end starts it again");
        // A loop longer than what is sent ahead: once playback has wrapped
        // too, the stream is one stretch again, and a later end keeps it.
        rig.t.loop = true;
        rig.t.loopStart = rig.t.position - 1000;
        rig.t.loopEnd = rig.t.position + 20000;
        rig.play(200, 1, false);
        const int both = rig.streams.starts();
        check(rig.t.position < rig.t.loopStart + 8000, "(playback went round the loop)");
        rig.t.loopEnd += 48000;
        rig.play(5, 1, false);
        check(rig.streams.starts() == both, "after playback wrapped too, a later end keeps the stream");
        check(rig.link->dropouts == 0, "and no dropouts throughout");
    }
    {  // A dense controller lane with notes (Ableton/Logic: CC density at small buffers): a full block keeps every
       // note off and on, thins the controllers to fit, and counts what it left out.
        std::vector<Heard> heard;
        gHeard = &heard;
        Rig rig;
        for (int64_t f = 0; f < 96000; f += 1)
            rig.snap.ctrls.push_back({.track = 0, .frame = f, .status = 0xB0, .data1 = uint8_t(1 + f % 7), .data2 = uint8_t(f % 128)});
        int want = 0;
        for (int64_t f = 0; f < 90000; f += 200, ++want)
            rig.snap.notes.push_back({.track = 0, .start = f, .length = 150, .pitch = uint8_t(40 + want % 40), .velocity = 90, .out = true});
        rig.snap.prepare();
        rig.t.playing = true;
        rig.t.position = 0;
        rig.play(900, 1, true);
        bool ok = true, endsHeld = false;
        int ons = 0, offs = 0, most = 0;
        for (int p = 40; p < 80; ++p) ons += pairs(heard, p, ok, endsHeld), ok = ok && !endsHeld;
        for (const Heard& h : heard) offs += h.status == 0x80;
        for (uint32_t r = 0; r < daw::kBridgeSlots; ++r) most = std::max(most, rig.link->send[r].events);
        check(ok && ons == want && offs >= want, "a full block keeps every note: each on has its off");
        check(most <= daw::kBridgeEvents && rig.link->eventDrops > 0, "controllers past the block's room are thinned and counted");
        gHeard = nullptr;
    }
    {  // Chase cases: the same pitch back to back is let go, then played again on the same frame; a note trimmed
       // shorter while it sounds (its end now behind the playhead) lets go at once, not at its old end.
        std::vector<Heard> heard;
        gHeard = &heard;
        Rig rig;
        rig.snap.notes.push_back({.track = 0, .start = 0, .length = 30000, .pitch = 60, .velocity = 100, .out = true});
        rig.snap.notes.push_back({.track = 0, .start = 30000, .length = 30000, .pitch = 60, .velocity = 100, .out = true});
        rig.snap.notes.push_back({.track = 0, .start = 0, .length = 90000, .pitch = 64, .velocity = 100, .out = true});
        rig.snap.prepare();
        rig.t.playing = true;
        rig.t.position = 10000;
        rig.play(10, 1, true);
        std::erase_if(heard, [](const Heard& h) { return h.status == 0xFF; });
        heard.clear();
        rig.play(160, 1, false);  // past 30000 (and its pre-roll) in the stream
        int at = -1;
        for (std::size_t i = 0; i + 1 < heard.size(); ++i)
            if (heard[i].pitch == 60 && heard[i].status == 0x80 && heard[i + 1].pitch == 60 && heard[i + 1].status == 0x90 &&
                heard[i].at == heard[i + 1].at)
                at = heard[i].at;
        check(at >= 0, "the same pitch back to back: its note off, then its note on, on the same frame");
        heard.clear();
        const int64_t now = rig.t.position;
        for (auto& n : rig.snap.notes)
            if (n.pitch == 64) n.length = 20000;  // trimmed: it ends before the playhead now
        rig.snap.prepare();
        rig.play(20, 1, false);  // the stream's next blocks (it is ahead of playback by its horizon)
        bool off = false;
        for (const Heard& h : heard) off = off || (h.pitch == 64 && h.status == 0x80);
        check(now > 20000 && off, "a note trimmed shorter while it sounds lets go at once");
        gHeard = nullptr;
    }
    {  // fitEvents: offs first, then ons, then each controller's latest value, in time order.
        const daw::NoteEvent in[] = {{0, 0xB0, 1, 10, 0}, {1, 0x90, 60, 100, 0}, {2, 0xB0, 1, 20, 0}, {3, 0x80, 61, 0, 0},
                                     {4, 0xB0, 7, 30, 0}, {5, 0xB0, 1, 40, 0}};
        daw::NoteEvent out[8];
        int dropped = 0;
        const int n = daw::fitEvents(in, 6, out, 4, dropped);
        check(n == 4 && dropped == 2 && out[0].frame == 1 && out[1].frame == 3 && out[2].frame == 4 && out[3].frame == 5,
              "fitEvents keeps the note on and off and each controller's last value, in order");
        const int m = daw::fitEvents(in, 6, out, 2, dropped, 1);
        check(m == 1 && out[0].status == 0x80, "only note offs take the room kept for later pieces");
    }
    {  // The tempo map reaches the plug-ins: each block's beat, tempo and bar (a step from 120 to 60 BPM at beat 8,
       // 6/8 from beat 8), instead of beats counted from frame 0 at one tempo.
        Rig rig;
        daw::TempoMap map;
        map.rate = 48000;
        map.segs = {{0, 0, 8, 120, 120}, {192000, 8, INFINITY, 60, 60}};
        map.sigs = {{0, 4, 4}, {8, 6, 8}};
        rig.tempo.map = &map;
        check(std::fabs(map.quarterAt(96000) - 4) < 1e-9 && std::fabs(map.quarterAt(192000 + 48000) - 9) < 1e-9,
              "the map's quarters: 120 BPM, then 60 after its step");
        daw::TempoMap ramp;
        ramp.rate = 48000;
        ramp.segs = {{0, 0, 4, 60, 120}, {60.0 * 48000 * std::log(2.0) / 15.0, 4, INFINITY, 120, 120}};
        const double q = ramp.quarterAt(48000), b = ramp.bpmAt(q);
        check(q > 1.0 && q < 1.2 && b > 60 && b < 120, "a ramp speeds the quarters up as it goes");
        rig.t.playing = true;
        rig.t.position = 192000 + 48000;
        rig.play(60, 1, true);
        bool seen = false, good = true;
        for (uint32_t r = 0; r < daw::kBridgeSlots; ++r) {
            const daw::BridgeSendSlot& sl = rig.link->send[r];
            if (sl.epoch != rig.link->epoch || sl.timeline < 192000) continue;
            seen = true;
            const double wantQ = 8 + (sl.timeline - 192000) / 48000.0;
            const double bar = 8 + std::floor((wantQ - 8) / 3.0 + 1e-9) * 3.0;
            good = good && (sl.flags & daw::kBridgeHasBeat) && std::fabs(sl.beat - wantQ) < 1e-9 && sl.bpm == 60 &&
                   sl.sigNum == 6 && sl.sigDen == 8 && std::fabs(sl.bar - bar) < 1e-9;
        }
        check(seen && good, "each block carries the map's beat, tempo, signature and bar");
    }
    {  // Stuck notes (Logic's release notes): random plays, stops, jumps, loop changes and edits while notes sound;
       // every note on gets its note off before the next on of its pitch, and once the notes are gone nothing
       // is held.
        std::vector<Heard> heard;
        gHeard = &heard;
        Rig rig;
        std::mt19937 rnd(7);
        auto notes = [&] {
            rig.snap.notes.clear();
            for (int p = 60; p < 68; ++p)  // one pitch's notes one after another, some back to back (Logic: same
                for (int64_t at = int64_t(rnd() % 20000); at < 150000;) {  // pitch back to back cut off)
                    const int64_t len = int64_t(50 + rnd() % 30000);
                    rig.snap.notes.push_back({.track = 0, .start = at, .length = len, .pitch = uint8_t(p), .velocity = 90, .out = true});
                    at += len + (rnd() % 3 == 0 ? 0 : int64_t(rnd() % 20000));
                }
            rig.snap.prepare();
        };
        notes();
        rig.t.playing = true;
        rig.t.position = 0;
        rig.play(20, 1, true);
        for (int step = 0; step < 300; ++step) {
            switch (rnd() % 6) {
                case 0: rig.t.position = int64_t(rnd() % 150000); rig.play(1 + rnd() % 30, 1, true); break;  // a jump
                case 1:
                    rig.t.loop = !rig.t.loop;
                    rig.t.loopStart = int64_t(rnd() % 100000);
                    rig.t.loopEnd = rig.t.loopStart + 2000 + int64_t(rnd() % 40000);
                    rig.play(1 + rnd() % 30, 1, false);
                    break;
                case 2: notes(); rig.play(1 + rnd() % 30, 1, false); break;  // an edit while playing
                case 3:  // stop, then play again somewhere
                    rig.t.playing = false;
                    rig.play(3, 1, false);
                    rig.t.playing = true;
                    rig.t.position = int64_t(rnd() % 150000);
                    rig.play(1 + rnd() % 30, 1, true);
                    break;
                default: rig.play(1 + rnd() % 60, 1, false); break;
            }
        }
        rig.snap.notes.clear();
        rig.snap.prepare();
        rig.play(40, 1, false);
        bool ok = true, endsHeld = false, anyHeld = false;
        int ons = 0;
        for (int p = 60; p < 68; ++p) {
            ons += pairs(heard, p, ok, endsHeld);
            anyHeld = anyHeld || endsHeld;
        }
        check(ons > 50 && ok, "random transport and edits: no note on before its last note off");
        check(!anyHeld, "and with the notes deleted nothing is held");
        gHeard = nullptr;
    }
    check(rt::allocs == 0, "the audio path never allocates or frees (prepare and process)");
    return failures ? 1 : 0;
}
