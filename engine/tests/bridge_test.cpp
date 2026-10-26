// Bridge streams (daw/bridge.h) against a fake worker + bridge that halves
// every sample: cueing at play, alignment through loops, dry fallback.
#include "daw/bridge.h"

#include <cmath>
#include <cstdio>
#include <cstring>
#include <memory>
#include <vector>

namespace {

int failures = 0;
void check(bool ok, const char* what) {
    std::fprintf(stderr, "%s: %s\n", ok ? "ok" : "FAIL", what);
    if (!ok) ++failures;
}

// The worker and the bridge in one: takes every sent block of the current
// epoch, halves it and writes it back at the same stream position.
void fakeBridge(daw::BridgeLink& b) {
    int32_t r = b.sendR.load();
    const int32_t w = b.sendW.load();
    for (; r < w; ++r) {
        const daw::BridgeSendSlot& s = b.send[uint32_t(r) % daw::kBridgeSlots];
        if (s.epoch != b.epoch.load()) continue;
        for (int i = 0; i < s.frames; ++i) {
            const uint32_t at = uint32_t(s.pos + i) % daw::kBridgeRet;
            b.retLeft[at] = s.left[i] * 0.5f;
            b.retRight[at] = s.right[i] * 0.5f;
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
    std::vector<float> play(int quanta, int every, bool restart, int* cue = nullptr) {
        std::vector<float> out;
        const float* ext[1];
        for (int q = 0; q < quanta; ++q) {
            if (every && q % every == 0) fakeBridge(*link);
            float l[128], r[128];
            if (!streams.prepare(snap, t, restart && q == 0, 128, {}, ext, 1)) {
                if (cue) ++*cue;
                if (every) fakeBridge(*link);
                continue;
            }
            player.process(snap, t, l, r, 128, peaks, master, ext);
            streams.advance(128);
            out.insert(out.end(), l, l + 128);
        }
        return out;
    }
};

}  // namespace

int main() {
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
        check(rig.link->dropouts > 0, "a stalled bridge counts dropouts");
        check(std::fabs(out.back() - rig.audio[std::size_t(start + 400 * 128 - 1)]) < 1e-6f,
              "and plays the dry clips meanwhile, not silence");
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
    return failures ? 1 : 0;
}
