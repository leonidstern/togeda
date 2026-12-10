// Live warp streams (daw/stream.h): a click track at 100 BPM stretched to
// 120 BPM plays on the beat from a stream, starts kLead ahead of the playhead
// with a fade from the fallback, starts over after a jump, and hands back to
// the render after a jump once that is ready.
#include "daw/stream.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>  // std::llabs (Homebrew's Clang and libc++ don't bring it with <cmath>)
#include <vector>

namespace {

int failures = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}

constexpr int kRate = 48000;

// Plays `frames` from `from`; before each block the worker renders until it
// has enough (as the browser's workers do ahead of the audio thread).
std::vector<float> play(daw::Snapshot s, daw::WarpStreams& ws, int64_t from, int frames) {
    s.prepare();
    s.streams = &ws;
    daw::Player p;
    daw::Transport t;
    t.playing = true;
    t.position = from;
    std::vector<float> out;
    std::vector<float> peaks(s.tracks.size() + 1);
    float l[128], r[128], master = 0;
    for (int done = 0; done < frames; done += 128) {
        ws.transport(t.position, true);
        while (ws.work(0, 1) == 2) {}
        p.process(s, t, l, r, 128, peaks.data(), master);
        out.insert(out.end(), l, l + 128);
    }
    out.resize(std::size_t(frames));
    return out;
}

// Frames where a click starts: above 0.2, none in the 1000 frames before.
std::vector<int64_t> clicks(const std::vector<float>& x, int64_t offset = 0) {
    std::vector<int64_t> at;
    int64_t last = -100000;
    for (std::size_t i = 0; i < x.size(); ++i)
        if (std::fabs(x[i]) > 0.2f) {
            if (int64_t(i) - last > 1000) at.push_back(int64_t(i) + offset);
            last = int64_t(i);
        }
    return at;
}

}  // namespace

int main() {
    // 16 beats at 100 BPM, a 5 ms 1 kHz click on each, stereo planar.
    const int64_t perBeat = kRate * 60 / 100, n = 16 * perBeat;
    std::vector<float> audio(std::size_t(2 * n), 0.0f);
    for (int b = 0; b < 16; ++b)
        for (int i = 0; i < 240; ++i) {
            const float v = 0.8f * std::sin(6.2831853f * 1000.0f * float(i) / kRate) * (1.0f - float(i) / 240);
            audio[std::size_t(b * perBeat + i)] = audio[std::size_t(n + b * perBeat + i)] = v;
        }
    // At 120 BPM: render frame = source frame * 100 / 120.
    const int64_t renderLen = n * 100 / 120, beat120 = kRate / 2;
    auto plan = [&](bool ready, uint64_t core = 7) {
        auto p = std::make_unique<daw::StreamPlan>();
        p->src = {audio.data(), n, 2};
        p->map = {0, 0, double(renderLen), double(n)};
        p->core = core;
        p->spans = {{0, renderLen, 0}};
        p->ready = ready;
        return p;
    };
    daw::Snapshot s;
    s.tracks.push_back({});
    s.clips.push_back({.track = 0, .start = 0, .length = renderLen, .source = -1, .stream = 0});

    {  // From the start: silence for the lead, then every click on the 120 BPM beat.
        daw::WarpStreams ws;
        ws.set(0, plan(false));
        const auto out = play(s, ws, 0, int(6 * beat120));
        const auto at = clicks(out);
        bool onBeat = at.size() == 5;  // beats 1..5 (beat 0 falls in the lead)
        for (std::size_t i = 0; i < at.size(); ++i)
            onBeat = onBeat && std::llabs(at[i] - int64_t(i + 1) * beat120) <= 48;
        check(onBeat, "clicks on the 120 BPM beat, within 1 ms");
        float lead = 0;
        for (int i = 0; i < daw::WarpStreams::kLead; ++i) lead = std::max(lead, std::fabs(out[std::size_t(i)]));
        check(lead == 0.0f, "nothing from the stream before its lead");
        if (!onBeat)
            for (auto a : at) std::fprintf(stderr, "  click at %lld (beat %.3f)\n", (long long)a, double(a) / beat120);
    }
    {  // A jump starts the stream over at the new place; clicks stay on the beat.
        daw::WarpStreams ws;
        ws.set(0, plan(false));
        (void)play(s, ws, 0, 4096);
        const int64_t from = 7 * beat120 + 1000;
        const auto out = play(s, ws, from, int(3 * beat120));
        const auto at = clicks(out, from);
        bool onBeat = at.size() == 3;
        for (std::size_t i = 0; i < at.size(); ++i)
            onBeat = onBeat && std::llabs(at[i] - int64_t(i + 8) * beat120) <= 48;
        check(onBeat, "after a jump: clicks on the beat");
        check(!ws.done(0), "not handed back while its render is pending");
    }
    {  // A seek back leaves nothing of the old place readable: only frames the worker wrote for the new one.
        daw::WarpStreams ws;
        ws.set(0, plan(false));
        (void)play(s, ws, 10 * beat120, 4096);
        float l[256], r[256];
        int first = 0;
        int64_t fade = 0;
        const int64_t oldAt = 10 * beat120 + 3000;
        check(ws.fetch(0, oldAt, 128, l, r, first, fade) > 0, "the old place is in the ring");
        ws.transport(2 * beat120, true);
        while (ws.work(0, 1) == 2 && ws.fetch(0, 2 * beat120, 128, l, r, first, fade) == 0) {}
        check(ws.fetch(0, oldAt, 128, l, r, first, fade) == 0, "after a seek back the old frames are gone");
        const int got = ws.fetch(0, 2 * beat120 + daw::WarpStreams::kLead, 128, l, r, first, fade);
        check(got > 0 && fade >= 2 * beat120, "and the new place plays from the jump");
    }
    {  // The fallback fades out into the stream over kFade frames.
        std::vector<float> ones(std::size_t(renderLen), 1.0f);
        daw::Snapshot f = s;
        f.sources.push_back({ones.data(), renderLen, 1});
        f.clips[0].source = 0;
        std::vector<float> silent(std::size_t(n), 0.0f);
        daw::WarpStreams ws;
        auto p = plan(false);
        p->src = {silent.data(), n, 1};
        ws.set(0, std::move(p));
        const auto out = play(f, ws, 0, 4096);
        const int k = daw::WarpStreams::kLead, fade = daw::WarpStreams::kFade;
        bool down = true;
        for (int i = k + 1; i < k + fade; ++i) down = down && out[std::size_t(i)] <= out[std::size_t(i - 1)];
        check(out[std::size_t(k - 1)] == 1.0f && out[std::size_t(k)] == 1.0f, "the fallback plays until the stream starts");
        check(down && out[std::size_t(k + fade / 2)] > 0.4f && out[std::size_t(k + fade / 2)] < 0.6f, "fades over kFade");
        check(out[std::size_t(k + fade)] == 0.0f && out[4000] == 0.0f, "then the stream alone");
    }
    {  // Ready: plays on while continuous, hands back at the next jump.
        daw::WarpStreams ws;
        ws.set(0, plan(false));
        (void)play(s, ws, 0, 8192);
        ws.set(0, plan(true));  // same core: the render is ready
        auto out = play(s, ws, 8192, 4096);
        check(!ws.done(0) && out.size() == 4096, "continues after the render is ready");
        (void)play(s, ws, 5 * beat120, 1024);
        check(ws.done(0), "hands back at a jump");
        float any = 0;
        for (float v : play(s, ws, 5 * beat120, 4096)) any = std::max(any, std::fabs(v));
        check(any == 0.0f, "then the stream is silent (the render plays)");
    }
    {  // Stopped with the render ready: handed back at once.
        daw::WarpStreams ws;
        ws.set(0, plan(true));
        ws.transport(0, false);
        ws.work(0, 1);
        check(ws.done(0), "stopped and ready: done");
    }

    if (failures) return 1;
    std::printf("stream_test passed\n");
    return 0;
}
