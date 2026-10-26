#include "daw/player.h"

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
        p.process(s, t, l, r, 128, peaks.data(), master);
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

}  // namespace

int main() {
    std::vector<float> sine(48000);
    for (std::size_t i = 0; i < sine.size(); ++i) sine[i] = std::sin(0.0571f * float(i));

    {  // A clip plays its source from its offset, at its start, with its gain.
        auto s = oneTrack(sine);
        s.clips.push_back({.track = 0, .start = 1000, .length = 2000, .source = 0, .offset = 300, .gain = 0.5f});
        auto out = render(s, 0, 4096);
        check(out[999] == 0.0f && out[3000] == 0.0f, "silence outside the clip");
        check(near(out[1000], 0.5f * sine[300]) && near(out[2999], 0.5f * sine[2299]), "offset and gain");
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
        p.process(s, t, l, r, 128, peaks, master);
        check(l[10] == 0.0f && peaks[0] == 0.0f && master == 0.0f && t.position == 0, "stopped");
    }

    if (failures == 0) std::puts("player_test: all passed");
    return failures == 0 ? 0 : 1;
}
