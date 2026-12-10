#include "daw/player.h"
#include "rt_alloc.h"

#include <algorithm>
#include <cstdint>
#include <cmath>
#include <cstdio>
#include <vector>

namespace {

int failures = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}

bool near(float a, float b, float eps = 1e-6f) { return std::fabs(a - b) < eps; }

// Renders `frames` from `from` in 128-frame blocks; returns the left channel.
std::vector<float> render(daw::Snapshot s, int64_t from, int frames, daw::Transport t = {},
                          std::vector<float>* right = nullptr) {
    s.prepare();
    daw::Player p;
    t.playing = true;
    t.position = from;
    std::vector<float> out, outR;
    std::vector<float> peaks(s.tracks.size() + 1);
    float l[128], r[128], master = 0;
    for (int done = 0; done < frames; done += 128) {
        RT(p.process(s, t, l, r, 128, peaks.data(), master));
        out.insert(out.end(), l, l + 128);
        outR.insert(outR.end(), r, r + 128);
    }
    out.resize(std::size_t(frames));
    outR.resize(std::size_t(frames));
    if (right) *right = outR;
    return out;
}

daw::Snapshot oneTrack(const std::vector<float>& audio) {
    daw::Snapshot s;
    s.tracks.push_back({});
    s.sources.push_back({audio.data(), int64_t(audio.size()), 1});
    return s;
}

// The clip render as it was, frame by frame (before 2026-10-29's passes):
// the passes must add up to exactly the same samples.
float refShape(daw::FadeShape s, float curve, float x) {
    if (s == daw::FadeShape::EqualPower) return std::sin(x * 1.57079633f);
    return curve == 0.0f ? x : std::pow(x, std::exp2(-2.0f * curve));
}
void refClips(const daw::Snapshot& s, int t, int64_t pos, int frames, float* tl, float* tr) {
    bool covered[128] = {};
    uint8_t crossed[128] = {};
    std::fill(tl, tl + frames, 0.0f);
    std::fill(tr, tr + frames, 0.0f);
    for (const daw::ClipPlay& c : s.clips) {
        if (c.track != t) continue;
        const int64_t lo = std::max(pos, c.start), hi = std::min(pos + frames, c.start + c.length);
        if (lo >= hi) continue;
        const daw::Source* src = c.source >= 0 && c.source < int(s.sources.size()) ? &s.sources[std::size_t(c.source)] : nullptr;
        const daw::GainEnv* env = c.env >= 0 ? &s.envs[std::size_t(c.env)] : nullptr;
        float eg = 1.0f, er = 1.0f;
        int64_t until = lo;
        for (int64_t f = lo; f < hi; ++f) {
            const int i = int(f - pos);
            float ev = 1.0f;
            if (env) {
                if (f >= until) {
                    const auto it = std::upper_bound(env->at.begin(), env->at.end(), f);
                    until = it == env->at.end() ? hi : std::min(hi, *it);
                    const float d0 = env->dbAt(f);
                    eg = std::exp2(d0 * 0.16609640474f);
                    er = until > f + 1 ? std::exp2((env->dbAt(until) - d0) * 0.16609640474f / float(until - f)) : 1.0f;
                }
                ev = eg;
                eg *= er;
            }
            if (covered[i]) continue;
            const int64_t k = f - c.start;
            if (!((c.xfadeIn && k < c.fadeIn) || (c.xfadeOut && c.length - k <= c.fadeOut)) || ++crossed[i] == 2) covered[i] = true;
            const int64_t sf = c.offset + k;
            float l = 0.0f, r = 0.0f;
            if (src && src->data && sf >= 0 && sf < src->frames) {
                if (c.channel >= 0 && c.channel < src->channels) l = r = src->data[c.channel * src->frames + sf];
                else if (src->channels == 1) l = r = src->data[sf];
                else { l = src->data[sf]; r = src->data[src->frames + sf]; }
            }
            float e = 1.0f;
            if (c.fadeIn > 0 && k < c.fadeIn) e *= refShape(c.inShape, c.inCurve, float(k) / float(c.fadeIn));
            const int64_t rem = c.length - k;
            if (c.fadeOut > 0 && rem <= c.fadeOut) e *= refShape(c.outShape, c.outCurve, float(rem - 1) / float(c.fadeOut));
            float g = c.gain * e;
            if (env) g *= ev;
            tl[i] += l * g;
            tr[i] += r * g;
        }
    }
}

}  // namespace

int main() {
    {  // The audio-path allocation counter (rt_alloc.h) sees a new and its delete.
        static void* volatile kept;
        RT([] { kept = ::operator new(16); ::operator delete(kept); }());
#ifndef RT_ALLOC_UNCOUNTED  // ThreadSanitizer builds count nothing (rt_alloc.h)
        check(rt::allocs == 2, "the allocation check counts");
#endif
        rt::allocs = 0;
    }
    std::vector<float> sine(48000);
    for (std::size_t i = 0; i < sine.size(); ++i) sine[i] = std::sin(0.0571f * float(i));

    {  // Controller lanes (pick 2): a track's controller changes come with its notes, offs, then controllers, then
       // ons at one frame; a jump chases each controller's value (its last change before, else its first).
        auto s = oneTrack(sine);
        s.notes.push_back({.track = 0, .start = 100, .length = 50, .inc = 0.01, .gain = 0.1f, .pitch = 60, .velocity = 90, .out = true});
        s.ctrls.push_back({0, 100, 0xE0, 0, 64});  // pitch bend to the middle, at the note's start
        s.ctrls.push_back({0, 120, 0xB0, 1, 30});  // mod wheel
        s.ctrls.push_back({0, 400, 0xB0, 1, 90});
        s.ctrls.push_back({0, 500, 0xB0, 7, 100});
        s.prepare();
        daw::NoteEvent ev[16];
        int n = daw::noteEvents(s, 0, 0, 200, ev, 16);
        check(n == 4 && ev[0].frame == 100 && ev[0].status == 0xE0 && ev[1].status == 0x90 && ev[2].frame == 120 && ev[2].data2 == 30 &&
                  ev[3].status == 0x80 && ev[3].frame == 150, "controllers come with the notes, a bend ahead of its note on");
        n = daw::noteEvents(s, 0, 450, 10, ev, 16, true);
        bool bend = false, mod = false, vol = false;
        for (int i = 0; i < n; ++i) {
            bend |= ev[i].status == 0xE0 && ev[i].data2 == 64 && ev[i].frame == 0;
            mod |= ev[i].status == 0xB0 && ev[i].data1 == 1 && ev[i].data2 == 90;
            vol |= ev[i].status == 0xB0 && ev[i].data1 == 7 && ev[i].data2 == 100;
        }
        check(n == 3 && bend && mod && vol, "a jump chases every controller (the last before, else the first)");
        check(daw::noteEvents(s, 0, 450, 10, ev, 16) == 0, "without a jump, nothing between changes");
        check(daw::noteEvents(s, 1, 0, 1000, ev, 16, true) == 0, "another track gets none");
        n = daw::noteEvents(s, 0, 130, 10, ev, 16, true);
        bool on = false;
        for (int i = 0; i < n; ++i) on |= ev[i].status == 0x90 && ev[i].data1 == 60 && ev[i].frame == 0;
        check(on, "a jump into a sounding note chases it too (an export starting mid-note plays it)");
        n = daw::noteEvents(s, 0, 150, 10, ev, 16, true);
        on = false;
        for (int i = 0; i < n; ++i) on |= ev[i].status == 0x90;
        check(!on, "but not a note that ends right there (its note off only)");
    }

    {  // A clip plays its source from its offset, at its start, with its gain.
        auto s = oneTrack(sine);
        s.clips.push_back({.track = 0, .start = 1000, .length = 2000, .source = 0, .offset = 300, .gain = 0.5f});
        auto out = render(s, 0, 4096);
        check(out[999] == 0.0f && out[3000] == 0.0f, "silence outside the clip");
        check(near(out[1000], 0.5f * sine[300]) && near(out[2999], 0.5f * sine[2299]), "offset and gain");
    }

    {  // A clip gain line: flat before its first point, straight in dB between points, flat after.
        std::vector<float> dc(48000, 1.0f);
        auto s = oneTrack(dc);
        s.envs.push_back({{1000, 2000}, {0.0f, -20.0f}});
        s.clips.push_back({.track = 0, .start = 0, .length = 4000, .source = 0, .gain = 0.5f, .env = 0});
        auto out = render(s, 0, 4096);
        check(near(out[500], 0.5f, 1e-5f), "gain line: before the first point");
        check(near(out[1500], 0.5f * std::pow(10.0f, -0.5f), 1e-5f), "gain line: halfway is -10 dB");
        check(near(out[3000], 0.05f, 1e-5f), "gain line: after the last point");
        // Two pieces of one clip sharing the line still join without a fade.
        auto s2 = oneTrack(dc);
        s2.envs = s.envs;
        s2.clips.push_back({.track = 0, .start = 0, .length = 1500, .source = 0, .gain = 0.5f, .fadeOut = 64, .env = 0});
        s2.clips.push_back({.track = 0, .start = 1500, .length = 2500, .source = 0, .offset = 1500, .gain = 0.5f, .fadeIn = 64, .env = 0});
        auto out2 = render(s2, 0, 4096);
        check(near(out2[1499], out[1499], 1e-5f) && near(out2[1500], out[1500], 1e-5f), "gain line: seamless pieces");
    }
    {  // Automation (AUT-13, AUT-30): volume in fader position, pan, and the master's volume.
        std::vector<float> dc(48000, 1.0f);
        auto s = oneTrack(dc);
        s.clips.push_back({.track = 0, .start = 0, .length = 48000, .source = 0});
        s.lanes.push_back({{12800, 25600}, {0.8f, 0.0f}});  // 0 dB down to silence
        s.tracks[0].volLane = 0;
        s.tracks[0].gain = 0.1f;  // ignored while the lane plays
        auto out = render(s, 0, 32000);
        check(near(out[6400], 1.0f, 1e-4f), "volume lane: before its first point");
        check(near(out[19200], std::pow(10.0f, -1.5f), 1e-3f), "volume lane: halfway is -30 dB (fader 0.4)");
        check(out[30000] == 0.0f, "volume lane: silent after the last point");
        auto p = oneTrack(dc);
        p.clips.push_back({.track = 0, .start = 0, .length = 48000, .source = 0});
        p.lanes.push_back({{0, 12800}, {-1.0f, 1.0f}});  // hard left to hard right
        p.tracks[0].panLane = 0;
        std::vector<float> right;
        auto left = render(p, 0, 12800, {}, &right);
        check(near(left[128], 1.0f, 1e-4f) && right[0] == 0.0f, "pan lane: starts left");
        check(near(left[6400], 1.0f, 1e-4f) && near(right[6400], 1.0f, 1e-4f), "pan lane: centre halfway");
        check(near(left[12799], 0.0f, 2e-4f), "pan lane: ends right");
        auto m = oneTrack(dc);
        m.clips.push_back({.track = 0, .start = 0, .length = 48000, .source = 0});
        m.lanes.push_back({{0}, {0.0f}});
        m.masterLane = 0;
        m.master = 1.0f;
        check(render(m, 0, 1024)[500] == 0.0f, "master lane: silences the mix");
    }
    {  // VCA: a gain on top of the track's own fader, or its VCA's volume lane.
        std::vector<float> dc(48000, 1.0f);
        auto s = oneTrack(dc);
        s.clips.push_back({.track = 0, .start = 0, .length = 48000, .source = 0});
        s.tracks[0].gain = 0.5f;
        s.tracks[0].vca = 0.5f;
        check(near(render(s, 0, 1024)[500], 0.25f, 1e-5f), "VCA: multiplies the track's fader");
        s.lanes.push_back({{0, 12800}, {0.8f, 0.0f}});  // 0 dB down to silence
        s.tracks[0].vcaLane = 0;
        auto out = render(s, 0, 16000);
        check(near(out[0], 0.5f, 1e-4f), "VCA lane: used instead of the VCA fader");
        check(out[14000] == 0.0f, "VCA lane: silences the track after its last point");
    }
    {  // PUX-66: a split clip plays sample-identical to the original, even with edge fades.
        auto whole = oneTrack(sine);
        whole.clips.push_back({.track = 0, .start = 0, .length = 20000, .source = 0, .fadeIn = 192, .fadeOut = 192});
        auto split = oneTrack(sine);
        split.clips.push_back({.track = 0, .start = 0, .length = 7777, .source = 0, .fadeIn = 192, .fadeOut = 192});
        split.clips.push_back({.track = 0, .start = 7777, .length = 12223, .source = 0, .offset = 7777, .fadeIn = 192, .fadeOut = 192});
        auto a = render(whole, 0, 20480), b = render(split, 0, 20480);
        bool same = true;
        for (std::size_t i = 0; i < a.size(); ++i) same = same && a[i] == b[i];
        check(same, "split plays sample-identical");
        check(a[0] == 0.0f && near(a[19999], 0.0f), "edge fades reach zero");
    }
    {  // A bent fade (Live's diamond): gain = x^(4^-curve); 0 is straight, equal power ignores it.
        std::vector<float> ones(1000, 1.0f);
        daw::Snapshot s;
        s.tracks.push_back({});
        s.sources.push_back({ones.data(), 1000, 1});
        s.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 0, .fadeIn = 400, .inCurve = 1.0f});
        auto out = render(s, 0, 1024);
        check(near(out[100], std::pow(0.25f, 0.25f), 1e-5f), "fast-start fade in");
        s.clips[0].inCurve = -1.0f;
        out = render(s, 0, 1024);
        check(near(out[200], std::pow(0.5f, 4.0f), 1e-5f), "slow-start fade in");
        s.clips[0].inCurve = 0.0f;
        out = render(s, 0, 1024);
        check(near(out[200], 0.5f), "straight fade in");
    }
    {  // CD-28: where clips overlap, the higher order plays.
        std::vector<float> ones(1000, 1.0f), twos(1000, 2.0f);
        daw::Snapshot s;
        s.tracks.push_back({});
        s.sources = {{ones.data(), 1000, 1}, {twos.data(), 1000, 1}};
        s.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 1, .order = 5});
        s.clips.push_back({.track = 0, .start = 200, .length = 400, .source = 0, .order = 2});
        auto out = render(s, 0, 1024);
        check(out[100] == 2.0f && out[300] == 2.0f, "newer clip on top");
        s.clips[1].order = 9;
        out = render(s, 0, 1024);
        check(out[100] == 2.0f && out[300] == 1.0f && out[700] == 2.0f, "re-ordered overlap");
    }
    {  // Crossfades: over the crossfade edges both clips play, equal power.
        std::vector<float> ones(2000, 1.0f), twos(2000, 2.0f);
        daw::Snapshot s;
        s.tracks.push_back({});
        s.sources = {{ones.data(), 2000, 1}, {twos.data(), 2000, 1}};
        // A to 600 under B from 400: the crossfade is 400..600.
        s.clips.push_back({.track = 0, .start = 0, .length = 600, .source = 0, .fadeOut = 200,
                           .outShape = daw::FadeShape::EqualPower, .order = 1, .xfadeOut = true});
        s.clips.push_back({.track = 0, .start = 400, .length = 600, .source = 1, .offset = 400, .fadeIn = 200,
                           .inShape = daw::FadeShape::EqualPower, .order = 2, .xfadeIn = true});
        auto out = render(s, 0, 1024);
        const float x = 100.0f / 200.0f;
        check(out[300] == 1.0f && out[700] == 2.0f, "outside the crossfade one clip plays");
        check(near(out[500], 2.0f * std::sin(x * 1.5707963f) + std::sin((1.0f - x) * 1.5707963f), 1e-2f) &&
                  out[500] > 1.9f,
              "inside it both play");
        {  // A take under both (CD-28: lower order) stays hidden through the crossfade.
            std::vector<float> quarter(2000, 0.25f);
            daw::Snapshot u = s;
            u.sources = {{ones.data(), 2000, 1}, {twos.data(), 2000, 1}, {quarter.data(), 2000, 1}};
            u.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 2, .order = 0});
            auto under = render(u, 0, 1024);
            check(near(under[500], out[500], 1e-6f) && under[300] == 1.0f, "a clip under a crossfade is not heard through it");
        }
        s.clips[0].order = 3;  // whichever is on top
        auto again = render(s, 0, 1024);
        check(near(again[500], out[500], 1e-6f), "the order does not matter");
        s.clips[1].xfadeIn = false;
        s.clips[0].xfadeOut = false;
        s.clips[0].order = 1;
        out = render(s, 0, 1024);
        check(near(out[500], 2.0f * std::sin(x * 1.5707963f), 1e-3f), "without it the top clip hides the other");
    }
    {  // Mute, solo, pan (balance: unity in the centre).
        std::vector<float> ones(1000, 1.0f);
        daw::Snapshot s;
        s.tracks.resize(2);
        s.sources.push_back({ones.data(), 1000, 1});
        s.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 0});
        s.clips.push_back({.track = 1, .start = 0, .length = 1000, .source = 0});
        std::vector<float> right;
        check(render(s, 0, 128)[0] == 2.0f, "two tracks sum");
        s.tracks[1].mute = true;
        check(render(s, 0, 128)[0] == 1.0f, "mute");
        s.tracks[1].mute = false;
        s.tracks[1].solo = true;
        s.tracks[1].pan = -0.5f;
        auto left = render(s, 0, 128, {}, &right);
        check(left[0] == 1.0f && near(right[0], 0.5f), "solo and pan");
    }
    {  // Stereo sources and a picked channel (CD-11 `ch`).
        std::vector<float> st(2000);
        for (int i = 0; i < 1000; ++i) { st[std::size_t(i)] = 0.25f; st[std::size_t(1000 + i)] = 0.75f; }
        daw::Snapshot s;
        s.tracks.push_back({});
        s.sources.push_back({st.data(), 1000, 2});
        s.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 0});
        std::vector<float> right;
        auto left = render(s, 0, 128, {}, &right);
        check(left[5] == 0.25f && right[5] == 0.75f, "stereo source");
        s.clips[0].channel = 1;
        left = render(s, 0, 128, {}, &right);
        check(left[5] == 0.75f && right[5] == 0.75f, "channel 1 to both sides");
    }
    {  // Loop: wraps exactly at the loop end; playing after it does not wrap.
        std::vector<float> ramp(10000);
        for (std::size_t i = 0; i < ramp.size(); ++i) ramp[i] = float(i);
        auto s = oneTrack(ramp);
        s.clips.push_back({.track = 0, .start = 0, .length = 10000, .source = 0});
        daw::Transport t;
        t.loop = true;
        t.loopStart = 1000;
        t.loopEnd = 1300;
        auto out = render(s, 1200, 512, t);
        check(out[99] == 1299.0f && out[100] == 1000.0f && out[400] == 1000.0f, "loop wraps");
        out = render(s, 5000, 256, t);
        check(out[255] == 5255.0f, "no wrap after the loop end");
    }
    {  // A clip without audio (ENG-116) is silent and hides what is under it.
        auto s = oneTrack(sine);
        s.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 0, .order = 1});
        s.clips.push_back({.track = 0, .start = 0, .length = 500, .source = -1, .order = 2});
        auto out = render(s, 0, 1024);
        check(out[200] == 0.0f && near(out[700], sine[700]), "missing media is silent");
    }
    {  // Stopped: silence and zero meters.
        auto s = oneTrack(sine);
        s.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 0});
        s.prepare();
        daw::Player p;
        daw::Transport t;
        float l[128], r[128], peaks[1] = {1.0f}, master = 1.0f;
        RT(p.process(s, t, l, r, 128, peaks, master));
        check(l[10] == 0.0f && peaks[0] == 0.0f && master == 0.0f && t.position == 0, "stopped");
    }

    // ---------- Sends and returns (ENG-24, PUX-228) ----------
    // Track 0 plays the sine; track 1 is return A.
    auto withReturn = [&](float send, bool pre) {
        auto s = oneTrack(sine);
        s.clips.push_back({.track = 0, .start = 0, .length = 4096, .source = 0});
        daw::TrackPlay ret;
        ret.ret = 0;
        s.tracks.push_back(ret);
        s.tracks[0].send[0] = send;
        s.tracks[0].sendPre[0] = pre;
        return s;
    };
    {  // PUX-228 AC: a 0 dB send to an empty return, track at 0 dB, raises the master by 6 dB.
        auto out = render(withReturn(1.0f, false), 0, 1024);
        check(near(out[100], 2.0f * sine[100], 1e-5f), "0 dB post send to an empty return doubles the level");
        auto dry = render(withReturn(0.0f, false), 0, 1024);
        check(near(dry[100], sine[100]), "a send at -inf adds nothing");
    }
    {  // Post-fader sends follow the fader and pan; pre-fader sends don't.
        auto post = withReturn(0.5f, false);
        post.tracks[0].gain = 0.25f;
        post.tracks[0].pan = 1.0f;  // hard right: left side silent
        std::vector<float> postR;
        auto postL = render(post, 0, 1024, {}, &postR);
        check(near(postL[100], 0.0f) && near(postR[100], sine[100] * (0.25f + 0.25f * 0.5f), 1e-5f),
              "post send: after volume and pan");
        auto pre = post;
        pre.tracks[0].sendPre[0] = true;
        std::vector<float> preR;
        auto preL = render(pre, 0, 1024, {}, &preR);
        check(near(preL[100], 0.5f * sine[100], 1e-5f) && near(preR[100], (0.25f + 0.5f) * sine[100], 1e-5f),
              "pre send: before volume and pan");
    }
    {  // The return's own fader, pan and mute; the master volume on the sum.
        auto s = withReturn(1.0f, true);
        s.tracks[1].gain = 0.5f;
        s.master = 0.5f;
        auto out = render(s, 0, 1024);
        check(near(out[100], 0.5f * 1.5f * sine[100], 1e-5f), "return fader, then the master volume");
        s.tracks[1].mute = true;
        out = render(s, 0, 1024);
        check(near(out[100], 0.5f * sine[100], 1e-5f), "a muted return is silent");
        s.tracks[1].mute = false;
        s.tracks[0].mute = true;
        out = render(s, 0, 1024);
        check(out[100] == 0.0f, "a muted track sends nothing, even pre-fader");
    }
    {  // Solo: a soloed track keeps its reverb; a soloed return keeps its sends.
        auto s = withReturn(1.0f, false);
        s.clips.push_back({.track = 2, .start = 0, .length = 4096, .source = 0, .gain = 0.25f});
        s.tracks.push_back({});  // track 2: another sine, sending too
        s.tracks[2].send[0] = 1.0f;
        s.tracks[0].solo = true;
        auto out = render(s, 0, 1024);
        check(near(out[100], 2.0f * sine[100], 1e-5f), "solo track: its return stays, other track and its send go");
        s.tracks[0].solo = false;
        s.tracks[1].solo = true;
        out = render(s, 0, 1024);
        check(near(out[100], 1.25f * sine[100], 1e-5f), "solo return: only the return, fed by every send");
    }
    {  // Bridged return: ext replaces the sum of the sends; renderInput gives its input.
        auto s = withReturn(0.5f, true);
        s.prepare();
        float l[128], r[128];
        daw::RouteBuffers rb;
        daw::Player::renderInput(s, 1, 64, l, r, 128, rb);
        check(near(l[0], 0.5f * sine[64]) && near(r[127], 0.5f * sine[191]), "renderInput: the return's input");
        float wet[256] = {};
        for (int i = 0; i < 128; ++i) wet[i] = wet[128 + i] = 0.125f;
        const float* ext[2] = {nullptr, wet};
        daw::Player p;
        daw::Transport t;
        t.playing = true;
        float peaks[2], master;
        RT(p.process(s, t, l, r, 128, peaks, master, ext));
        check(near(l[5], sine[5] + 0.125f) && near(peaks[1], 0.125f), "a bridged return plays its processed audio");
    }
    {  // Main's plug-ins' input mix ramps a fader move from what it played, as the output does (live edits 2).
        std::vector<float> ones(48000, 1.0f);
        auto s = oneTrack(ones);
        s.clips.push_back({.track = 0, .start = 0, .length = 48000, .source = 0});
        s.prepare();
        float l[128], r[128];
        daw::RouteBuffers rb;
        std::vector<daw::TrackSmooth> sm(daw::kMaxTracks);
        daw::Player::renderMix(s, 0, l, r, 128, rb, nullptr, nullptr, sm.data());
        auto s2 = oneTrack(ones);
        s2.clips.push_back({.track = 0, .start = 0, .length = 48000, .source = 0});
        s2.tracks[0].gain = 0.0f;
        s2.prepare();
        daw::Player::renderMix(s2, 128, l, r, 128, rb, nullptr, nullptr, sm.data());
        float step = 0.0f;
        for (int i = 1; i < 128; ++i) step = std::max(step, std::fabs(l[i] - l[i - 1]));
        check(l[0] > 0.9f && l[127] < l[0] && step < 0.05f, "renderMix with smoothing: a fader move ramps");
        daw::Player::renderMix(s2, 128, l, r, 128, rb);
        check(near(l[0], 0.0f) && near(l[127], 0.0f), "and without it (exports) the move is exact");
    }

    // Audio To. Tracks 0 and 1 play the sine at 1.0 and 0.25; track 2 is a
    // bus with a clip of its own at 0.5.
    auto routed = [&]() {
        daw::Snapshot s;
        s.sources.push_back({sine.data(), int64_t(sine.size()), 1});
        s.tracks.resize(3);
        s.clips.push_back({.track = 0, .start = 0, .length = 4096, .source = 0});
        s.clips.push_back({.track = 1, .start = 0, .length = 4096, .source = 0, .gain = 0.25f});
        s.clips.push_back({.track = 2, .start = 0, .length = 4096, .source = 0, .gain = 0.5f});
        s.tracks[0].out = 2;
        s.tracks[1].out = 2;
        return s;
    };
    {  // Sources play into the bus after their fader and pan; the bus's fader acts on the sum.
        auto s = routed();
        s.tracks[0].gain = 0.5f;
        s.tracks[2].gain = 0.5f;
        auto out = render(s, 0, 1024);
        check(near(out[100], 0.5f * (0.5f + 0.25f + 0.5f) * sine[100], 1e-5f), "a bus sums its sources and its own clips");
        s.tracks[0].pan = -1.0f;  // hard left: right side of the bus loses track 0
        std::vector<float> right;
        out = render(s, 0, 1024, {}, &right);
        check(near(right[100], 0.5f * (0.25f + 0.5f) * sine[100], 1e-5f), "a source's pan comes before the bus");
    }
    {  // Mute on the bus silences its sources; a muted source drops out of the bus.
        auto s = routed();
        s.tracks[2].mute = true;
        auto out = render(s, 0, 1024);
        check(out[100] == 0.0f, "muted bus: all silent");
        s.tracks[2].mute = false;
        s.tracks[0].mute = true;
        out = render(s, 0, 1024);
        check(near(out[100], 0.75f * sine[100], 1e-5f), "muted source: the rest of the bus plays");
    }
    {  // Solo a source: its bus stays on (bus clips too), the other source goes.
        auto s = routed();
        s.tracks[0].solo = true;
        auto out = render(s, 0, 1024);
        check(near(out[100], 1.5f * sine[100], 1e-5f), "solo source: source and bus");
        s.tracks[0].solo = false;
        s.tracks[2].solo = true;  // solo the bus: everything playing into it stays
        out = render(s, 0, 1024);
        check(near(out[100], 1.75f * sine[100], 1e-5f), "solo bus: its sources stay");
        s.tracks.push_back({});  // track 3 to the master: silent while the bus is soloed
        s.clips.push_back({.track = 3, .start = 0, .length = 4096, .source = 0});
        out = render(s, 0, 1024);
        check(near(out[100], 1.75f * sine[100], 1e-5f), "solo bus: an unrelated track goes");
    }
    {  // A soloed return keeps the routes that feed its senders: A into B, B sends to the return.
        daw::Snapshot s;
        s.sources.push_back({sine.data(), int64_t(sine.size()), 1});
        s.tracks.resize(3);  // 0: A plays into B (1); 1: B sends 1.0 to return A; 2: the return
        s.tracks[0].out = 1;
        s.tracks[1].send[0] = 1.0f;
        s.tracks[2].ret = 0;
        s.clips.push_back({.track = 0, .start = 0, .length = 4096, .source = 0, .gain = 0.5f});
        s.clips.push_back({.track = 1, .start = 0, .length = 4096, .source = 0, .gain = 0.25f});
        s.tracks[2].solo = true;
        auto out = render(s, 0, 1024);
        check(near(out[100], 0.75f * sine[100], 1e-5f), "solo return: a route into a sender still feeds it, the dry outputs stay out");
        s.tracks[2].solo = false;
        out = render(s, 0, 1024);
        check(near(out[100], (0.75f + 0.75f) * sine[100], 1e-5f), "no solo: B and its send, both with A");
    }
    {  // A send raised live from zero reaches a return that sits before its sender, and one with nothing else in.
        static daw::LiveControls live;
        daw::Snapshot s;
        s.sources.push_back({sine.data(), int64_t(sine.size()), 1});
        s.tracks.resize(2);  // 0: the return, 1: a track with its send at zero
        s.tracks[0].ret = 0;
        s.clips.push_back({.track = 1, .start = 0, .length = 4096, .source = 0});
        s.seq = 3;
        s.prepare();
        check(s.order.size() == 2 && s.order[0] == 1, "a return renders after every track that could send to it");
        daw::Player p;
        p.declick = true;
        p.live = &live;
        daw::Transport t;
        t.playing = true;
        float l[128], r[128], peaks[3] = {}, master = 0;
        auto heard = [&] {  // 30 blocks from the start (the sends settle), the last block's frame 64
            t.position = 0;
            for (int k = 0; k < 30; ++k) RT(p.process(s, t, l, r, 128, peaks, master));
            return l[64];
        };
        const float dry = heard();
        live.set(1, 2, 1.0f, 3);
        check(near(heard(), 2.0f * dry, 2e-3f), "a live send from zero is heard");
        live.set(1, 2, 0.0f, 3);
        check(near(heard(), dry, 2e-3f), "and fades out again");
    }
    {  // A chain (0 -> 1 -> 2) and a loop (2 -> 0 dropped: track 2 plays to the master).
        auto s = routed();
        s.tracks[0].out = 1;
        s.tracks[1].gain = 0.5f;
        auto out = render(s, 0, 1024);
        check(near(out[100], (0.5f * (1.0f + 0.25f) + 0.5f) * sine[100], 1e-5f), "a chain of routes");
        s.tracks[2].out = 0;
        s.prepare();
        check(s.tracks[2].out == -1 && s.tracks[0].out == 1 && s.tracks[1].out == 2, "a loop: the last route in track order goes");
        out = render(s, 0, 1024);
        check(near(out[100], (0.5f * (1.0f + 0.25f) + 0.5f) * sine[100], 1e-5f), "the loop plays as the chain");
        s.tracks[1].out = 1;
        s.prepare();
        check(s.tracks[1].out == -1, "a route to itself goes");
        check(s.order.size() == 3 && s.order[0] == 0, "render order starts with the source");
    }
    {  // Into a return: the whole track goes through it, alongside the sends.
        auto s = withReturn(0.5f, false);
        s.tracks.push_back({});  // track 2 plays into return A
        s.clips.push_back({.track = 2, .start = 0, .length = 4096, .source = 0, .gain = 0.25f});
        s.tracks[2].out = 1;
        s.tracks[1].gain = 0.5f;
        auto out = render(s, 0, 1024);
        check(near(out[100], (1.0f + 0.5f * (0.5f + 0.25f)) * sine[100], 1e-5f), "Audio To a return");
        s.tracks[1].out = 0;  // returns play only to the master
        s.prepare();
        check(s.tracks[1].out == -1, "a return's route is dropped");
    }
    {  // renderInput: what a bus's plug-ins get; a bridged bus plays ext instead.
        auto s = routed();
        s.tracks[0].gain = 0.5f;
        s.prepare();
        float l[128], r[128];
        daw::RouteBuffers rb;
        daw::Player::renderInput(s, 2, 64, l, r, 128, rb);
        check(near(l[0], (0.5f + 0.25f + 0.5f) * sine[64], 1e-5f), "renderInput: bus clips plus its sources");
        float wet[256] = {};
        for (int i = 0; i < 256; ++i) wet[i] = 0.125f;
        const float* ext[3] = {nullptr, nullptr, wet};
        daw::Player p;
        daw::Transport t;
        t.playing = true;
        float peaks[3], master;
        RT(p.process(s, t, l, r, 128, peaks, master, ext));
        check(near(l[5], 0.125f), "a bridged bus plays its processed audio only");
    }
    {  // The tap (Audio From): a track's output after its fader, even when soloed out.
        auto s = routed();
        s.tracks[1].gain = 2.0f;
        s.tracks[0].solo = true;
        s.prepare();
        daw::Player p;
        daw::Transport t;
        t.playing = true;
        float l[128], r[128], peaks[3], master, tap[256];
        RT(p.process(s, t, l, r, 128, peaks, master, nullptr, 1, tap));
        check(near(tap[10], 0.5f * sine[10], 1e-5f) && near(tap[128 + 10], 0.5f * sine[10], 1e-5f), "tap: post fader");
        s.tracks[1].mute = true;
        s.prepare();
        t.position = 0;
        RT(p.process(s, t, l, r, 128, peaks, master, nullptr, 1, tap));
        check(tap[10] == 0.0f, "tap: a muted track records silence");
        t.position = 0;
        RT(p.process(s, t, l, r, 128, peaks, master, nullptr, 2, tap));
        check(near(tap[10], (1.0f + 0.5f) * sine[10], 1e-5f), "tap on a bus: what it plays");
    }

    // Playback declicks (Ardour comparison 2026-10-29): the shell's player
    // fades at every transport edge and smooths every gain change.
    {
        std::vector<float> dc(96000, 1.0f);
        auto s = oneTrack(dc);
        s.clips.push_back({.track = 0, .start = 0, .length = 96000, .source = 0});
        s.prepare();
        daw::Player p;
        p.declick = true;
        daw::Transport t;
        t.playing = true;
        t.position = 1000;
        float l[128], r[128], peaks[2], master;
        // Largest step between neighbouring samples, across blocks.
        float last = 0.0f, jump = 0.0f;
        auto run = [&](int blocks) {
            for (int b = 0; b < blocks; ++b) {
                RT(p.process(s, t, l, r, 128, peaks, master));
                for (int i = 0; i < 128; ++i) { jump = std::max(jump, std::fabs(l[i] - last)); last = l[i]; }
            }
        };
        run(1);
        check(l[0] < 0.02f && near(l[127], 1.0f, 1e-6f), "play fades in over one block");
        run(3);
        check(jump < 0.02f, "and never steps");
        t.playing = false;
        run(1);
        check(l[0] > 0.98f && l[127] < 0.02f && jump < 0.02f, "Stop fades out instead of cutting");
        run(1);
        check(l[0] == 0.0f && l[127] == 0.0f, "then silence");

        // A locate while playing crossfades old and new places: here from
        // full level into a gap, so the level falls smoothly.
        auto g = oneTrack(dc);
        g.clips.push_back({.track = 0, .start = 0, .length = 20000, .source = 0});
        g.prepare();
        daw::Player q;
        q.declick = true;
        daw::Transport u;
        u.playing = true;
        float l2[128], r2[128];
        for (int b = 0; b < 4; ++b) RT(q.process(g, u, l2, r2, 128, peaks, master));
        u.position = 30000;
        RT(q.process(g, u, l2, r2, 128, peaks, master));
        float step = 0.0f;
        for (int i = 1; i < 128; ++i) step = std::max(step, std::fabs(l2[i] - l2[i - 1]));
        check(l2[0] > 0.98f && l2[127] < 0.02f && step < 0.02f, "a locate crossfades");

        // An edit under the playhead (live edits 7): the clip that sounds is deleted, or its gain drops 6 dB:
        // the song before it fades into the new one over a block instead of stepping.
        {
            auto e0 = oneTrack(dc);
            e0.clips.push_back({.track = 0, .start = 0, .length = 96000, .source = 0});
            e0.prepare();
            auto e1 = oneTrack(dc);
            e1.prepare();
            auto e2 = oneTrack(dc);
            e2.clips.push_back({.track = 0, .start = 0, .length = 96000, .source = 0, .gain = 0.5f});
            e2.prepare();
            for (auto* after : {&e1, &e2}) {
                daw::Player x;
                x.declick = true;
                daw::Transport v;
                v.playing = true;
                float a[128], b[128];
                for (int k = 0; k < 4; ++k) RT(x.process(e0, v, a, b, 128, peaks, master));
                x.swapped(e0, *after);
                RT(x.process(*after, v, a, b, 128, peaks, master));
                x.swapped(nullptr);
                float st = 0.0f;
                for (int i = 1; i < 128; ++i) st = std::max(st, std::fabs(a[i] - a[i - 1]));
                const float end = after == &e1 ? 0.0f : 0.5f;
                check(a[0] > 0.98f && near(a[127], end, 0.01f) && st < 0.02f,
                      after == &e1 ? "deleting the clip under the playhead fades it out" : "clip gain under the playhead ramps");
            }
            // Nothing changed under the playhead: no second mix.
            daw::Player y;
            y.declick = true;
            daw::Transport v;
            v.playing = true;
            float a[128], b[128];
            for (int k = 0; k < 2; ++k) RT(y.process(e0, v, a, b, 128, peaks, master));
            auto e3 = oneTrack(dc);
            e3.clips.push_back({.track = 0, .start = 0, .length = 96000, .source = 0});
            e3.clips.push_back({.track = 0, .start = 90000, .length = 1000, .source = 0});
            e3.prepare();
            y.swapped(e0, e3);
            RT(y.process(e3, v, a, b, 128, peaks, master));
            y.swapped(nullptr);
            check(near(a[0], 1.0f, 1e-6f) && near(a[127], 1.0f, 1e-6f), "an edit elsewhere plays on untouched");
        }

        // A loop wrap from a clip into silence fades out what follows the loop end.
        auto w = oneTrack(dc);
        w.clips.push_back({.track = 0, .start = 0, .length = 1000, .source = 0});
        w.clips.push_back({.track = 0, .start = 2000, .length = 4000, .source = 0});
        w.prepare();
        daw::Player lp;
        lp.declick = true;
        daw::Transport v;
        v.playing = true;
        v.position = 2000;
        v.loop = true;
        v.loopStart = 1100;  // silence at the loop start
        v.loopEnd = 2560;
        float l3[128], r3[128];
        last = 0.0f;
        jump = 0.0f;
        for (int b = 0; b < 8; ++b) {
            RT(lp.process(w, v, l3, r3, 128, peaks, master));
            for (int i = 0; i < 128; ++i) {
                if (b > 0) jump = std::max(jump, std::fabs(l3[i] - last));
                last = l3[i];
            }
        }
        check(jump < 0.02f, "a loop wrap fades instead of cutting");
        {  // A clip that starts on the loop's start: its downbeat plays at full level at every wrap (only a clip cut
           // at the loop's start, sounding across it, fades in).
            auto d = oneTrack(dc);
            d.clips.push_back({.track = 0, .start = 1100, .length = 1460, .source = 0});
            d.prepare();
            daw::Player dp;
            dp.declick = true;
            daw::Transport dv;
            dv.playing = true;
            dv.position = 2000;
            dv.loop = true;
            dv.loopStart = 1100;
            dv.loopEnd = 2560;
            float dl[128], dr[128], first = 0.0f;
            for (int b = 0; b < 5; ++b) {
                RT(dp.process(d, dv, dl, dr, 128, peaks, master));
                if (b == 4) first = dl[560 - 4 * 128];
            }
            check(near(first, 1.0f, 1e-6f), "a loop's downbeat isn't faded in when nothing is cut at the loop's start");
            auto c = oneTrack(dc);
            c.clips.push_back({.track = 0, .start = 0, .length = 2560, .source = 0});
            c.prepare();
            daw::Player cp;
            cp.declick = true;
            dv.position = 2000;
            for (int b = 0; b < 5; ++b) {
                RT(cp.process(c, dv, dl, dr, 128, peaks, master));
                if (b == 4) first = dl[560 - 4 * 128];
            }
            check(first < 0.1f, "a clip cut at the loop's start still fades in there");
        }

        // Cueing plug-ins after a locate holds the transport: hold fades out.
        daw::Player h;
        h.declick = true;
        daw::Transport ht;
        ht.playing = true;
        ht.position = 5000;
        RT(h.process(s, ht, l, r, 128, peaks, master));
        RT(h.process(s, ht, l, r, 128, peaks, master));
        h.hold(s, l, r, 128);
        check(l[0] > 0.98f && l[127] < 0.02f, "a held transport fades out");

        // A fader change between snapshots ramps; mute fades.
        daw::Player m;
        m.declick = true;
        daw::Transport mt;
        mt.playing = true;
        auto a = s;
        for (int b = 0; b < 4; ++b) RT(m.process(a, mt, l, r, 128, peaks, master));
        a.tracks[0].gain = 0.25f;
        RT(m.process(a, mt, l, r, 128, peaks, master));
        step = 0.0f;
        for (int i = 1; i < 128; ++i) step = std::max(step, std::fabs(l[i] - l[i - 1]));
        check(l[0] > 0.99f && l[127] < 0.8f && step < 0.01f, "a fader change ramps");
        for (int b = 0; b < 20; ++b) RT(m.process(a, mt, l, r, 128, peaks, master));
        check(near(l[64], 0.25f, 1e-4f), "and settles on the new value");
        a.tracks[0].mute = true;
        RT(m.process(a, mt, l, r, 128, peaks, master));
        check(l[0] > 0.24f && l[127] > 0.0f && l[127] < 0.2f, "mute fades out");
        RT(m.process(a, mt, l, r, 128, peaks, master));
        RT(m.process(a, mt, l, r, 128, peaks, master));
        check(l[64] == 0.0f, "and then is silent");

        // Live controls: a dragged fader over this snapshot, ignored by a newer one.
        static daw::LiveControls live;
        daw::Player d;
        d.declick = true;
        d.live = &live;
        auto b = s;
        b.seq = 7;
        daw::Transport dt;
        dt.playing = true;
        live.set(0, 0, 0.5f, 7);
        for (int k = 0; k < 30; ++k) RT(d.process(b, dt, l, r, 128, peaks, master));
        check(near(l[64], 0.5f, 1e-4f), "a live fader drag is heard");
        live.set(0, 1, -1.0f, 7);
        for (int k = 0; k < 30; ++k) RT(d.process(b, dt, l, r, 128, peaks, master));
        check(near(l[64], 0.5f, 1e-4f) && near(r[64], 0.0f, 1e-4f), "a live pan keeps the live fader");
        b.seq = 8;  // the commit: the snapshot has the value now
        for (int k = 0; k < 30; ++k) RT(d.process(b, dt, l, r, 128, peaks, master));
        check(near(l[64], 1.0f, 1e-4f) && near(r[64], 1.0f, 1e-4f), "a newer snapshot wins over the drag");
        live.set(-1 + daw::LiveControls::kMaster + 1, 0, 0.5f, 8);
        for (int k = 0; k < 30; ++k) RT(d.process(b, dt, l, r, 128, peaks, master));
        check(near(l[64], 0.5f, 1e-4f), "a live Main fader drag is heard");

        // Export keeps neither: a bounce starts at full level.
        check(near(render(s, 1000, 128)[0], 1.0f), "export doesn't fade in");
    }

    {  // The clip render in passes adds up exactly as frame by frame: overlaps, crossfades, fades, gain lines, channels, edges.
        std::vector<float> st(2 * 9000);
        for (std::size_t i = 0; i < st.size(); ++i) st[i] = std::sin(0.013f * float(i)) * (i % 7 == 0 ? -0.7f : 0.9f);
        uint32_t seed = 12345;
        auto rnd = [&](int n) { seed = seed * 1664525u + 1013904223u; return int((seed >> 8) % uint32_t(n)); };
        bool same = true;
        for (int round = 0; round < 200 && same; ++round) {
            daw::Snapshot s;
            s.tracks.push_back({});
            s.sources.push_back({st.data(), 9000, 2});
            s.sources.push_back({sine.data(), int64_t(sine.size()), 1});
            // Now and then more clips in one block than the index by time hands over (64): every clip is looked at.
            const int clips = round % 20 == 19 ? 70 + rnd(30) : 1 + rnd(6);
            for (int c = 0; c < clips; ++c) {
                daw::ClipPlay p{.track = 0, .start = rnd(600), .length = 1 + rnd(500), .source = rnd(3) - (rnd(9) == 0 ? 1 : 0),
                                .offset = rnd(9300) - 300, .channel = rnd(4) - 1, .gain = 0.25f + float(rnd(100)) / 100.0f};
                p.fadeIn = rnd(3) ? rnd(300) : 0;
                p.fadeOut = rnd(3) ? rnd(300) : 0;
                p.inShape = rnd(2) ? daw::FadeShape::EqualPower : daw::FadeShape::Linear;
                p.outShape = rnd(2) ? daw::FadeShape::EqualPower : daw::FadeShape::Linear;
                p.inCurve = float(rnd(5) - 2) / 2.0f;
                p.outCurve = float(rnd(5) - 2) / 2.0f;
                p.xfadeIn = rnd(3) == 0;
                p.xfadeOut = rnd(3) == 0;
                p.order = rnd(100);
                if (rnd(3) == 0) {
                    daw::GainEnv e;
                    for (int k = 0, at = int(p.start) - 50; k < 1 + rnd(6); ++k) { at += 1 + rnd(200); e.at.push_back(at); e.db.push_back(-float(rnd(24))); }
                    s.envs.push_back(e);
                    p.env = int(s.envs.size()) - 1;
                }
                s.clips.push_back(p);
            }
            s.prepare();
            for (int64_t pos = 0; pos < 1200 && same; pos += 128) {
                float al[128], ar[128], bl[128], br[128];
                daw::Player::renderDry(s, 0, pos, al, ar, 128);
                refClips(s, 0, pos, 128, bl, br);
                for (int i = 0; i < 128; ++i) if (al[i] != bl[i] || ar[i] != br[i]) { same = false; std::fprintf(stderr, "round %d pos %lld frame %d: %g %g vs %g %g\n", round, (long long)pos, i, al[i], ar[i], bl[i], br[i]); break; }
            }
        }
        check(same, "the clip render in passes matches frame by frame exactly");
    }

    {  // A streamed file (pages in a cache) plays exactly what the planar copy plays; a page not in yet is silent and counted.
        const int frames = 3 * daw::kPageFrames + 500;
        std::vector<float> stereo(std::size_t(frames) * 2);  // planar
        for (int i = 0; i < frames; ++i) { stereo[std::size_t(i)] = std::sin(0.031f * float(i)); stereo[std::size_t(frames + i)] = std::cos(0.017f * float(i)); }
        const int pages = (frames + daw::kPageFrames - 1) / daw::kPageFrames;
        std::vector<float> pool(std::size_t(pages + 1) * daw::kPageFrames * daw::kPageChannels);
        std::vector<uint32_t> table(static_cast<std::size_t>(pages), 0u);
        for (int p = 0; p < pages; ++p) {  // page p in slot pages - p (not in order)
            const int slot = pages - p;
            for (int i = 0; i < daw::kPageFrames && p * daw::kPageFrames + i < frames; ++i) {
                const int f = p * daw::kPageFrames + i;
                pool[std::size_t(slot) * daw::kPageFrames * 2 + std::size_t(i) * 2] = stereo[std::size_t(f)];
                pool[std::size_t(slot) * daw::kPageFrames * 2 + std::size_t(i) * 2 + 1] = stereo[std::size_t(frames + f)];
            }
            table[std::size_t(p)] = uint32_t(slot + 1);
        }
        auto run = [&](bool paged, int channel, std::vector<float>* right) {
            daw::Snapshot s;
            s.tracks.push_back({});
            if (paged) s.sources.push_back({nullptr, frames, 2, table.data(), pool.data()});
            else s.sources.push_back({stereo.data(), frames, 2});
            s.clips.push_back({.track = 0, .start = 100, .length = frames - 900, .source = 0, .offset = 700, .channel = channel, .gain = 0.7f});
            return render(s, 0, frames, {}, right);
        };
        std::vector<float> pr, rr;
        check(run(true, -1, &pr) == run(false, -1, &rr) && pr == rr, "streamed: the same samples as in memory, across pages");
        check(run(true, 1, nullptr) == run(false, 1, nullptr), "streamed: one channel picked");
        daw::Player::takeDiskMisses();
        table[1] = 0;  // page 1 not in
        std::vector<float> mr;
        const auto missing = run(true, -1, &mr);
        const uint32_t missed = daw::Player::takeDiskMisses();
        const int64_t p1 = daw::kPageFrames - 700 + 100;  // where page 1 starts on the timeline
        check(missing[std::size_t(p1)] == 0.0f && missing[std::size_t(p1 + daw::kPageFrames - 1)] == 0.0f && missing[std::size_t(p1 - 1)] != 0.0f,
              "streamed: a page not in plays silent");
        check(missed == uint32_t(daw::kPageFrames), "streamed: its frames count as missed");

        // In playback (pageFades) a late page doesn't cut (option 11): the clip
        // fades out before it and in where its audio comes back.
        int64_t marks[2] = {INT64_MIN, INT64_MIN};
        auto play = [&](std::vector<float>& left, int landAt) {  // page 1 lands when playback reaches timeline frame landAt
            daw::Snapshot s;
            s.tracks.push_back({});
            s.sources.push_back({nullptr, frames, 2, table.data(), pool.data(), marks});
            s.clips.push_back({.track = 0, .start = 100, .length = frames - 900, .source = 0, .offset = 700, .gain = 0.7f});
            s.pageFades = true;
            s.prepare();
            daw::Player pl;
            daw::Transport t;
            t.playing = true;
            float l[128], r[128], peaks[1], master = 0;
            left.clear();
            for (int done = 0; done < frames; done += 128) {
                if (landAt >= 0 && t.position >= landAt) table[1] = uint32_t(pages - 1 + 1);
                RT(pl.process(s, t, l, r, 128, peaks, master));
                left.insert(left.end(), l, l + 128);
            }
            left.resize(std::size_t(frames));
        };
        auto biggestStep = [](const std::vector<float>& a, const std::vector<float>& b) {  // a against b (b with every page in)
            float d = 0.0f;
            for (std::size_t i = 1; i < a.size(); ++i) d = std::max(d, std::fabs((a[i] - a[i - 1]) - (b[i] - b[i - 1])));
            return d;
        };
        std::vector<float> all;
        table[1] = uint32_t(pages - 1 + 1);
        play(all, -1);
        check(all == run(false, -1, nullptr), "streamed in playback, every page in: the same samples as in memory");
        daw::Player::takeDiskMisses();
        table[1] = 0;
        const int64_t land = p1 + daw::kPageFrames / 2 + 37;
        std::vector<float> late;
        play(late, int(land));
        check(daw::Player::takeDiskMisses() > 0 && late[std::size_t(p1 + 10)] == 0.0f, "a late page is still silent and counted");
        check(std::fabs(late[std::size_t(p1 - daw::kPageFade - 1)] - all[std::size_t(p1 - daw::kPageFade - 1)]) < 1e-6f &&
                  std::fabs(late[std::size_t(p1 - 1)]) < 0.02f,
              "the clip fades out over the frames before the late page");
        check(biggestStep(late, all) < 0.05f, "no step where it goes silent or where the page lands (fades, not cuts)");
        bool back = true;
        for (std::size_t i = std::size_t(land) + 256; i < std::size_t(p1 + daw::kPageFrames); ++i) if (late[i] != all[i]) back = false;
        check(back, "once in, the page plays its own samples at its own place (no drift)");
        // Played again (a loop), every page in now: no fade left behind.
        std::vector<float> again;
        play(again, -1);
        check(again == all, "played again with every page in: the same samples as in memory");
    }

    {  // MIDI notes play the test tone: inside their frames only, with its fades, the same in any block size.
        daw::Snapshot s;
        s.tracks.push_back({});
        s.notes.push_back({.track = 0, .start = 1000, .length = 4800, .inc = 440.0 / 48000.0, .gain = 0.5f});
        s.notes.push_back({.track = 0, .start = 2000, .length = 960, .inc = 660.0 / 48000.0, .gain = 0.25f});
        auto out = render(s, 0, 8192);
        check(out[999] == 0.0f && out[5800] == 0.0f && out[8000] == 0.0f, "notes: silent outside them");
        float peak = 0.0f;
        for (int i = 1500; i < 1900; ++i) peak = std::max(peak, std::fabs(out[std::size_t(i)]));
        check(peak > 0.4f && peak < 0.7f, "notes: the tone at its velocity's gain");
        check(std::fabs(out[1001]) < 0.01f, "notes: a soft start, no click");
        bool same = true;
        auto later = render(s, 1280, 4096);  // started elsewhere: each frame the same
        for (int i = 0; i < 4096; ++i) if (std::fabs(later[std::size_t(i)] - out[std::size_t(1280 + i)]) > 1e-6f) same = false;
        check(same, "notes: no state, a locate plays the same samples");
        daw::Snapshot other = s;
        other.notes[0].track = 1;
        other.tracks.push_back({.mute = true});
        auto quiet = render(other, 0, 8192);
        check(quiet[1500] == 0.0f && std::fabs(quiet[2500]) > 0.0f, "notes: on their own track, muted with it");
    }

    check(rt::allocs == 0, "the audio path never allocates or frees (Player::process)");
    if (failures == 0) std::puts("player_test: all passed");
    return failures == 0 ? 0 : 1;
}
