// Round 2 speed benches (optimization rounds, 2026-12-01): the parts player_bench doesn't reach. One part per run,
// so each can go under callgrind on its own; every line ends with a hash of what the part produced, so a change
// can be shown to give the same output.
//
//   round2_bench snap   [tracks] [clips per track]   readSnapshot, a Snapshot copy and prepare() of a big project
//   round2_bench swap   [tracks] [clips per track]   Player::swapped (the audio thread's look at an edit) and the block after
//   round2_bench stems  [tracks] [clips per track] [seconds]   a stem pass per track (exportView + Exporter), with and without prints
//   round2_bench warp   [seconds]                    renderClip: Complex, Complex transposed with formants, Repitch, Beats
//   round2_bench stream [streams] [seconds]          live warp streams: the workers' time and the player reading them
//   round2_bench decode [seconds]                    WAV 16/24 and FLAC, 44.1 and 48 kHz, decoded as the native engine does; peaks; proxy; FLAC encode
//   round2_bench lanes  [links] [seconds]            BridgeStreams::prepare with plug-in lanes (a fake bridge answers), Main's lane too
//   round2_bench longpeaks [hours]                   peaks of a long stereo file (a 2-hour film mix), as the media store makes them
#include <algorithm>
#include "../test-wav.h"
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

#include "daw/bridge.h"
#include "daw/export.h"
#include "daw/media.h"
#include "daw/player.h"
#include "daw/snapshot_io.h"
#include "daw/stream.h"

namespace {

using clk = std::chrono::steady_clock;
double msSince(clk::time_point t0) { return std::chrono::duration<double, std::milli>(clk::now() - t0).count(); }

constexpr uint64_t kSeed = 1469598103934665603ull;
uint64_t hashBytes(uint64_t h, const void* p, size_t n) {
    const auto* b = static_cast<const uint8_t*>(p);
    for (size_t i = 0; i < n; ++i) h = (h ^ b[i]) * 1099511628211ull;
    return h;
}
uint64_t hashF(uint64_t h, const float* p, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        uint32_t u;
        std::memcpy(&u, p + i, 4);
        h = (h ^ u) * 1099511628211ull;
    }
    return h;
}
template <typename T>
uint64_t hashV(uint64_t h, T v) { return hashBytes(h, &v, sizeof v); }

void line(const char* name, double ms, uint64_t hash, const char* note = "") {
    std::printf("%-14s %10.3f ms  hash %016llx  %s\n", name, ms, static_cast<unsigned long long>(hash), note);
}

// Best of `rounds` runs of fn (ms).
template <typename F>
double best(int rounds, F fn) {
    double b = 1e30;
    for (int i = 0; i < rounds; ++i) {
        const auto t0 = clk::now();
        fn();
        b = std::min(b, msSince(t0));
    }
    return b;
}

struct Rnd {
    uint32_t x = 12345;
    uint32_t operator()() { x ^= x << 13, x ^= x >> 17, x ^= x << 5; return x; }
};

// Song-like audio: a bass line, chords, a kick every half second and hats, interleaved.
std::vector<float> music(double seconds, int rate, int channels) {
    const size_t n = size_t(seconds * rate);
    std::vector<float> out(n * size_t(channels));
    Rnd rnd;
    const double tw = 6.283185307179586 / rate;
    for (size_t i = 0; i < n; ++i) {
        const double t = double(i) / rate;
        const int bar = int(t / 2.0) % 4;
        const double root = 55.0 * std::pow(2.0, (bar * 5 % 12) / 12.0);
        const double beat = std::fmod(t, 0.5);
        double v = 0.25 * std::sin(tw * root * double(i)) * std::exp(-3.0 * beat);                       // bass
        v += 0.08 * (std::sin(tw * root * 4 * double(i)) + std::sin(tw * root * 5 * double(i)) + std::sin(tw * root * 6 * double(i)));
        v += 0.5 * std::sin(6.283185307179586 * 50.0 * beat * std::exp(-8.0 * beat) * 3.0) * std::exp(-18.0 * beat);  // kick
        const double hat = std::fmod(t + 0.25, 0.25);
        const double noise = double(int32_t(rnd())) / 2147483648.0;
        const double h = 0.12 * noise * std::exp(-60.0 * hat);
        for (int c = 0; c < channels; ++c) out[i * size_t(channels) + size_t(c)] = float(v + (c ? -h : h) + 0.002 * noise);
    }
    return out;
}

// ---------- ESN1 bytes ----------

struct Bytes {
    std::vector<uint8_t> b;
    template <typename T>
    void put(T v) {
        const auto* p = reinterpret_cast<const uint8_t*>(&v);
        b.insert(b.end(), p, p + sizeof(T));
    }
};
void record(Bytes& out, uint8_t op, const Bytes& f) {
    out.put(op);
    out.put(uint32_t(f.b.size()));
    out.b.insert(out.b.end(), f.b.begin(), f.b.end());
}

// `tracks` tracks with `per` clips each over `seconds` (as player_bench's song), volume and pan lanes on every third
// track (a point every half second), a gain line on every fifth clip, 200 notes and 200 controller changes a track
// on every tenth track, two returns. `nudge`: clip `nudge` is 64 frames longer (an edit).
std::vector<uint8_t> esn(int tracks, int per, double seconds, int nudge = -1, bool links = false) {
    Bytes s;
    s.b = {'E', 'S', 'N', '1'};
    s.put(uint16_t(1)), s.put(uint16_t(0));
    Bytes f;
    f.put(uint32_t(tracks + 2)), f.put(uint32_t(tracks * per));
    record(s, 1, f);
    const int64_t total = int64_t(seconds * 48000), len = std::max<int64_t>(256, total / per);
    Rnd rnd;
    for (int t = 0; t < tracks + 2; ++t) {
        f = {};
        f.put(uint32_t(t)), f.put(0.05f + 0.01f * float(t % 7)), f.put(float(t % 5 - 2) * 0.3f), f.put(uint8_t(0)), f.put(uint8_t(0));
        f.put(int32_t(links && t % 4 == 0 && t / 4 < daw::kBridgeLinks - 1 ? t / 4 : -1));
        record(s, 2, f);
        if (t >= tracks) {
            f = {};
            f.put(uint32_t(t)), f.put(uint32_t(t - tracks));
            record(s, 4, f);
            continue;
        }
        for (int r = 0; r < 2; ++r)
            if (t % (r + 2)) {
                f = {};
                f.put(uint32_t(t)), f.put(uint32_t(r)), f.put(0.1f * float(r + 1)), f.put(uint8_t(r && t % 4 == 0));
                record(s, 5, f);
            }
        if (t >= 8 && t % 8 < 4) {
            f = {};
            f.put(uint32_t(t)), f.put(int32_t(t / 8 * 8 - 8 + 4));
            record(s, 6, f);
        }
        if (t % 3 == 0)
            for (uint8_t kind = 0; kind < 2; ++kind) {
                f = {};
                f.put(int32_t(t)), f.put(kind), f.put(uint32_t(total / 24000 + 1));
                for (int64_t at = 0; at <= total; at += 24000)
                    f.put(double(at)), f.put(kind ? float(rnd() % 200) / 100.0f - 1.0f : 0.5f + 0.3f * float(rnd() % 100) / 100.0f);
                record(s, 7, f);
            }
    }
    f = {};
    f.put(1.0f);
    record(s, 8, f);
    if (links) {
        f = {};
        f.put(int32_t(daw::kBridgeLinks - 1));
        record(s, 9, f);
    }
    int env = 0;
    for (int t = 0; t < tracks; ++t) {
        for (int k = 0; k < per; ++k) {
            const int64_t start = k * len;
            int64_t length = len + (t * per + k == nudge ? 64 : 0);
            const int32_t fadeIn = int32_t(std::min<int64_t>(len / 4, 480)), fadeOut = int32_t(std::min<int64_t>(len / 4, 960));
            if (k % 4 == 1) length += fadeOut;
            int e = -1;
            if (k % 5 == 0) {
                Bytes g;
                std::vector<std::pair<double, float>> pts;
                for (int64_t at = start; at <= start + length; at += std::max<int64_t>(64, len / 6)) pts.push_back({double(at), float(rnd() % 120) / 10.0f - 9.0f});
                g.put(uint32_t(pts.size()));
                for (auto& p : pts) g.put(p.first), g.put(p.second);
                record(s, 10, g);
                e = env++;
            }
            f = {};
            f.put(int32_t(t)), f.put(double(start)), f.put(double(length)), f.put(int32_t((t + k) % 2)), f.put(double(rnd() % 400000)), f.put(int32_t(-1));
            f.put(0.5f + float(rnd() % 100) / 100.0f), f.put(fadeIn), f.put(fadeOut);
            f.put(k % 7 == 3 ? 2.0f : k % 7 == 0 ? 0.5f : 0.0f), f.put(k % 7 == 3 ? 2.0f : k % 7 == 0 ? -0.5f : 0.0f), f.put(double(k));
            f.put(int32_t(e)), f.put(uint8_t((k % 4 == 2 ? 1 : 0) | (k % 4 == 1 ? 2 : 0))), f.put(int32_t(-1)), f.put(0.0);
            record(s, 11, f);
        }
        if (t % 10 == 5)
            for (int k = 0; k < 200; ++k) {
                f = {};
                f.put(int32_t(t)), f.put(double(k) * double(total) / 200.0), f.put(double(total) / 250.0), f.put(440.0 / 48000.0 * (1 + k % 5)), f.put(0.1f);
                f.put(uint8_t(48 + k % 24)), f.put(uint8_t(100)), f.put(uint8_t(links ? 1 : 0));
                record(s, 12, f);
                f = {};
                f.put(int32_t(t)), f.put(double(k) * double(total) / 200.0), f.put(uint8_t(0xB0)), f.put(uint8_t(1)), f.put(uint8_t(k % 128));
                record(s, 13, f);
            }
    }
    return s.b;
}

uint64_t hashSnap(const daw::Snapshot& s) {
    uint64_t h = kSeed;
    for (const auto& c : s.clips) {
        h = hashV(h, c.track), h = hashV(h, c.start), h = hashV(h, c.length), h = hashV(h, c.source), h = hashV(h, c.offset);
        h = hashV(h, c.gain), h = hashV(h, c.fadeIn), h = hashV(h, c.fadeOut), h = hashV(h, c.order), h = hashV(h, c.env);
        h = hashV(h, c.inCurve), h = hashV(h, c.outCurve), h = hashV(h, uint8_t(c.inShape)), h = hashV(h, uint8_t(c.xfadeIn * 2 + c.xfadeOut));
    }
    for (const auto& t : s.tracks) h = hashV(h, t.gain), h = hashV(h, t.pan), h = hashV(h, t.out), h = hashV(h, t.volLane), h = hashV(h, t.link), h = hashV(h, t.ret);
    for (const auto& l : s.lanes) h = hashBytes(h, l.at.data(), l.at.size() * 8), h = hashF(h, l.v.data(), l.v.size());
    for (const auto& e : s.envs) h = hashBytes(h, e.at.data(), e.at.size() * 8), h = hashF(h, e.db.data(), e.db.size());
    for (const auto& n : s.notes) h = hashV(h, n.track), h = hashV(h, n.start), h = hashV(h, n.length), h = hashV(h, n.pitch);
    for (const auto& c : s.ctrls) h = hashV(h, c.track), h = hashV(h, c.frame), h = hashV(h, c.data2);
    h = hashBytes(h, s.clipFirst.data(), s.clipFirst.size() * 4), h = hashBytes(h, s.clipByStart.data(), s.clipByStart.size() * 4);
    h = hashBytes(h, s.clipEndMax.data(), s.clipEndMax.size() * 8), h = hashBytes(h, s.noteEndMax.data(), s.noteEndMax.size() * 8);
    for (int o : s.order) h = hashV(h, o);
    return h;
}

std::vector<float> gMono, gStereo;  // 10 s of noise, as player_bench
void noise() {
    gMono.resize(480000), gStereo.resize(2 * 480000);
    uint32_t x = 99;
    for (float& v : gMono) { x ^= x << 13, x ^= x >> 17, x ^= x << 5; v = float(int32_t(x)) / 2147483648.0f * 0.5f; }
    for (float& v : gStereo) { x ^= x << 13, x ^= x >> 17, x ^= x << 5; v = float(int32_t(x)) / 2147483648.0f * 0.5f; }
}
void sources(daw::Snapshot& s) {
    s.sources.clear();
    s.sources.push_back({gMono.data(), int64_t(gMono.size()), 1});
    s.sources.push_back({gStereo.data(), int64_t(gStereo.size() / 2), 2});
}

// ---------- snap ----------

int snap(int tracks, int per) {
    const auto bytes = esn(tracks, per, 300.0);
    std::printf("%d tracks, %d clips, %zu bytes\n", tracks, tracks * per, bytes.size());
    daw::Snapshot keep;
    const double parse = best(20, [&] {
        daw::Snapshot s;
        daw::readSnapshot(bytes.data(), bytes.size(), s);
        keep = std::move(s);
    });
    line("parse", parse, hashSnap(keep));
    daw::Snapshot copy;
    const double cp = best(20, [&] { copy = daw::Snapshot(); copy = keep; });
    line("copy", cp, hashSnap(copy));
    daw::Snapshot prepared;
    double prep = 1e30;
    for (int i = 0; i < 20; ++i) {
        daw::Snapshot s = keep;
        const auto t0 = clk::now();
        s.prepare();
        prep = std::min(prep, msSince(t0));
        prepared = std::move(s);
    }
    line("prepare", prep, hashSnap(prepared));
    const double freeMs = best(20, [&] { daw::Snapshot s = keep; s.prepare(); const auto t0 = clk::now(); s = daw::Snapshot(); (void)t0; });
    line("copy+prep+free", freeMs, 0);
    // The export's view of one track (a stem pass makes one each).
    daw::Snapshot v;
    const double view = best(20, [&] { v = daw::exportView(keep, 3, daw::StemMode::ForMixing, 1.0f); });
    line("exportView", view, hashSnap(v));
    return 0;
}

// ---------- swap ----------

int swap(int tracks, int per) {
    noise();
    const double seconds = 300.0;
    const auto bytes = esn(tracks, per, seconds);
    daw::Snapshot a, b, c;
    daw::readSnapshot(bytes.data(), bytes.size(), a);
    daw::readSnapshot(bytes.data(), bytes.size(), b);
    // An edit under the playhead: the clip of the last track playing at the middle is 64 frames longer.
    const auto edited = esn(tracks, per, seconds, (tracks - 1) * per + per / 2);
    daw::readSnapshot(edited.data(), edited.size(), c);
    for (daw::Snapshot* s : {&a, &b, &c}) sources(*s), s->prepare();
    auto player = std::make_unique<daw::Player>();
    player->declick = true;
    daw::Transport t;
    t.playing = true;
    t.position = int64_t(seconds * 48000 / 2);
    std::vector<float> peaks(a.tracks.size() + 1);
    float l[128], r[128], master = 0;
    uint64_t h = kSeed;
    std::vector<double> plain, same, changed, after;
    for (int round = 0; round < 400; ++round) {
        auto t0 = clk::now();
        player->process(a, t, l, r, 128, peaks.data(), master);
        plain.push_back(msSince(t0) * 1000);
        h = hashF(hashF(h, l, 128), r, 128);
        // The same song again (an edit elsewhere: nothing under the playhead changed).
        t0 = clk::now();
        player->swapped(a, b);
        same.push_back(msSince(t0) * 1000);
        player->process(b, t, l, r, 128, peaks.data(), master);
        player->swapped(nullptr);
        h = hashF(hashF(h, l, 128), r, 128);
        // An edit under the playhead: the next block crossfades from the old song.
        t0 = clk::now();
        player->swapped(b, c);
        changed.push_back(msSince(t0) * 1000);
        t0 = clk::now();
        player->process(c, t, l, r, 128, peaks.data(), master);
        after.push_back(msSince(t0) * 1000);
        player->swapped(nullptr);
        h = hashF(hashF(h, l, 128), r, 128);
        player->swapped(c, a);
        player->process(a, t, l, r, 128, peaks.data(), master);
        player->swapped(nullptr);
        h = hashF(hashF(h, l, 128), r, 128);
    }
    const auto med = [](std::vector<double>& v) { std::sort(v.begin(), v.end()); return v[v.size() / 2]; };
    std::printf("%d tracks, %d clips; us per call, medians\n", tracks, tracks * per);
    std::printf("block           %8.1f us\n", med(plain));
    std::printf("swapped same    %8.1f us   (audio thread, per edit)\n", med(same));
    std::printf("swapped changed %8.1f us\n", med(changed));
    std::printf("block after     %8.1f us   (renders both songs)\n", med(after));
    std::printf("hash %016llx\n", static_cast<unsigned long long>(h));
    return 0;
}

// ---------- stems ----------

int stems(int tracks, int per, double seconds) {
    noise();
    const auto bytes = esn(tracks, per, seconds);
    daw::Snapshot raw;
    daw::readSnapshot(bytes.data(), bytes.size(), raw);
    sources(raw);
    const int64_t total = int64_t(seconds * 48000);
    std::printf("%d tracks, %d clips, %.0f s\n", tracks, tracks * per, seconds);
    std::vector<float> l(8192), r(8192);
    for (int withPrints = 0; withPrints < 2; ++withPrints) {
        // Prints: every fourth track printed (as its plug-ins' output): noise.
        daw::Prints prints;
        std::vector<float> printed;
        if (withPrints) {
            printed.resize(size_t(total) * 2);
            for (size_t i = 0; i < printed.size(); ++i) printed[i] = gStereo[i % gStereo.size()] * 0.1f;
            prints.at = 0, prints.frames = int(total);
            prints.tracks.assign(raw.tracks.size(), nullptr);
            for (size_t t = 0; t < raw.tracks.size(); t += 4) prints.tracks[t] = printed.data();
        }
        uint64_t h = kSeed;
        double view = 0, render = 0;
        for (int t = 0; t < tracks; ++t) {
            auto t0 = clk::now();
            daw::Snapshot v = daw::exportView(raw, t, daw::StemMode::ForMixing, 1.0f);
            view += msSince(t0);
            daw::Exporter ex(std::move(v), 2, total, 0, false);
            t0 = clk::now();
            for (int n; (n = ex.render(l.data(), r.data(), 8192, withPrints ? &prints : nullptr)) > 0;) h = hashF(hashF(h, l.data(), size_t(n)), r.data(), size_t(n));
            render += msSince(t0);
        }
        line(withPrints ? "stems+prints" : "stems", render, h, "(render, all passes, incl. hashing)");
        line(withPrints ? " views+prints" : " views", view, 0, "(exportView, all passes)");
    }
    {  // the mix once, for scale
        daw::Exporter ex(daw::exportView(raw, -1, daw::StemMode::AsHeard, 1.0f), 2, total, 0, true);
        uint64_t h = kSeed;
        const auto t0 = clk::now();
        for (int n; (n = ex.render(l.data(), r.data(), 8192)) > 0;) h = hashF(hashF(h, l.data(), size_t(n)), r.data(), size_t(n));
        line("mix", msSince(t0), h, "(one pass over every track)");
    }
    return 0;
}

// ---------- warp ----------

int warp(double seconds) {
    using namespace daw::media;
    const auto src = music(seconds, 48000, 2);
    const size_t n = src.size() / 2;
    // 100 BPM audio in a 120 BPM project with a marker a third in.
    const double len = double(n) / 1.2;
    const std::vector<WarpPoint> map = {{0, 0}, {len * 0.3, double(n) * 0.33}, {len, double(n)}};
    std::printf("%.0f s stereo, to %.1f s\n", seconds, len / 48000);
    struct Case { const char* name; WarpSettings s; };
    const Case cases[] = {{"complex", {WarpMode::Complex, 0, false}}, {"complex+3 fmt", {WarpMode::Complex, 3, true}},
                          {"repitch", {WarpMode::Repitch, 0, false}}, {"beats", {WarpMode::Beats, 0, false}}, {"beats+3", {WarpMode::Beats, 3, false}}};
    for (const Case& c : cases) {
        std::vector<float> out;
        const double ms = best(3, [&] { out = renderClip(src.data(), n, 2, 48000, map, c.s); });
        char note[64];
        std::snprintf(note, sizeof note, "%.1fx real time", double(out.size() / 2) / 48.0 / ms);
        line(c.name, ms, hashF(kSeed, out.data(), out.size()), note);
    }
    {
        std::vector<uint32_t> on;
        const double ms = best(3, [&] { on = findOnsets(src.data(), n, 2, 48000); });
        line("findOnsets", ms, hashBytes(kSeed, on.data(), on.size() * 4));
    }
    return 0;
}

// ---------- stream ----------

int stream(int streams, double seconds) {
    streams = std::clamp(streams, 1, daw::WarpStreams::kSlots);
    const auto inter = music(seconds * 1.3, 48000, 2);
    const size_t n = inter.size() / 2;
    std::vector<float> planar(inter.size());
    for (size_t i = 0; i < n; ++i) planar[i] = inter[2 * i], planar[n + i] = inter[2 * i + 1];
    const int64_t total = int64_t(seconds * 48000);
    daw::WarpStreams ws;
    daw::Snapshot s;
    s.sources.push_back({planar.data(), int64_t(n), 2});
    for (int k = 0; k < streams; ++k) {
        auto plan = std::make_unique<daw::StreamPlan>();
        plan->src = s.sources[0];
        plan->map = {0.0, 0.0, double(total), double(total) * 1.2};
        plan->core = uint64_t(k + 1);
        plan->transpose = k % 4 == 3 ? 2.0f : 0.0f;
        plan->formants = k % 8 == 7;
        plan->spans.push_back({0, total, 0});
        ws.set(k, std::move(plan));
        daw::TrackPlay tp;
        tp.gain = 1.0f / float(streams);
        s.tracks.push_back(tp);
        daw::ClipPlay c;
        c.track = k, c.start = 0, c.length = total, c.source = 0, c.stream = k, c.streamAt = 0;
        s.clips.push_back(c);
    }
    s.prepare();
    s.streams = &ws;
    auto player = std::make_unique<daw::Player>();
    daw::Transport t;
    t.playing = true;
    std::vector<float> peaks(s.tracks.size() + 1);
    float l[128], r[128], master = 0;
    uint64_t h = kSeed;
    double work = 0, play = 0;
    int steps = 0;
    std::vector<double> blocks;
    while (t.position < total) {
        ws.transport(t.position, true);
        auto t0 = clk::now();
        while (ws.work(0, 1) == 2) ++steps;
        work += msSince(t0);
        t0 = clk::now();
        player->process(s, t, l, r, 128, peaks.data(), master);
        const double d = msSince(t0);
        play += d, blocks.push_back(d * 1000);
        h = hashF(hashF(h, l, 128), r, 128);
    }
    std::sort(blocks.begin(), blocks.end());
    char note[96];
    std::snprintf(note, sizeof note, "%d streams, %.0f s: %.2f%% of one core per stream", streams, seconds, work / (seconds * 10.0) / streams);
    line("stream work", work, h, note);
    std::snprintf(note, sizeof note, "player reading them: median block %.1f us", blocks[blocks.size() / 2]);
    line("stream play", play, h, note);
    return 0;
}

// ---------- decode ----------

std::vector<uint8_t> wavFile(const std::vector<float>& inter, int rate, int channels, int bits) {
    const size_t n = inter.size();
    const int bytesPer = bits / 8;
    std::vector<uint8_t> body(n * size_t(bytesPer));
    uint8_t* p = body.data();
    for (size_t i = 0; i < n; ++i) {
        const double v = std::clamp(double(inter[i]), -1.0, 1.0);
        if (bits == 16) {
            const int16_t x = int16_t(std::lround(v * 32767.0));
            std::memcpy(p, &x, 2);
        } else {
            const int32_t x = int32_t(std::lround(v * 8388607.0));
            p[0] = uint8_t(x), p[1] = uint8_t(x >> 8), p[2] = uint8_t(x >> 16);
        }
        p += bytesPer;
    }
    return twav::bytes(rate, channels, bits, false, body.data(), body.size());
}

// As NativeEngine::decode: 4096-frame reads appended, resampled to 48 kHz, then planar.
std::vector<float> decodeAsNative(const std::vector<uint8_t>& file, double* decodeMs, double* resampleMs, double* planarMs) {
    using namespace daw::media;
    MemoryReader reader(file.data(), file.size());
    std::string error;
    auto t0 = clk::now();
    auto dec = Decoder::open(reader, error);
    if (!dec) { std::printf("decode failed: %s\n", error.c_str()); return {}; }
    const auto info = dec->info();
    const size_t ch = info.channels;
    std::vector<float> inter;
    inter.reserve(size_t(info.frames) * ch);
    std::vector<float> buf(4096 * ch);
    for (size_t n; (n = dec->read(buf.data(), 4096)) > 0;) inter.insert(inter.end(), buf.begin(), buf.begin() + std::ptrdiff_t(n * ch));
    *decodeMs = msSince(t0);
    t0 = clk::now();
    if (info.rate != 48000) {
        Resampler rs(info.rate, 48000, uint32_t(ch));
        std::vector<float> out;
        rs.process(inter.data(), inter.size() / ch, out);
        rs.flush(out);
        inter.swap(out);
    }
    *resampleMs = msSince(t0);
    t0 = clk::now();
    const size_t frames = inter.size() / ch;
    std::vector<float> planar(inter.size());
    for (size_t i = 0; i < frames; ++i)
        for (size_t c = 0; c < ch; ++c) planar[c * frames + i] = inter[i * ch + c];
    *planarMs = msSince(t0);
    return planar;
}

int decode(double seconds) {
    using namespace daw::media;
    std::printf("%.0f s stereo\n", seconds);
    for (const int rate : {48000, 44100}) {
        const auto src = music(seconds, rate, 2);
        std::vector<std::pair<std::string, std::vector<uint8_t>>> files;
        files.push_back({"wav16", wavFile(src, rate, 2, 16)});
        files.push_back({"wav24", wavFile(src, rate, 2, 24)});
        {
            FlacEncoder enc(uint32_t(rate), 2);
            const auto t0 = clk::now();
            for (size_t i = 0; i < src.size() / 2; i += 4096) enc.add(src.data() + 2 * i, std::min<size_t>(4096, src.size() / 2 - i));
            std::string error;
            auto f = enc.finish(error);
            char name[32];
            std::snprintf(name, sizeof name, "flacenc %d", rate);
            const double encMs = msSince(t0);
            line(name, encMs, hashBytes(kSeed, f.data(), f.size()), "(24-bit FLAC with verify, a take or an imported m4a)");
            files.push_back({"flac24", std::move(f)});
        }
        {  // SHA-256 of the 24-bit file: an import's hash, an export's, a print's key (every input sample)
            Sha256 sha;
            const auto t0 = clk::now();
            for (size_t at = 0; at < files[1].second.size(); at += size_t(4) << 20) sha.update(files[1].second.data() + at, std::min(size_t(4) << 20, files[1].second.size() - at));
            const auto digest = sha.finish();
            const double ms = msSince(t0);
            char label[32], note[64];
            std::snprintf(label, sizeof label, "sha256 %d", rate);
            std::snprintf(note, sizeof note, "%.0f MB/s", double(files[1].second.size()) / 1e3 / ms);
            line(label, ms, hashBytes(kSeed, digest.data(), digest.size()), note);
        }
        for (const auto& [name, file] : files) {
            double d = 0, rs = 0, pl = 0;
            const auto planar = decodeAsNative(file, &d, &rs, &pl);
            char label[32], note[96];
            std::snprintf(label, sizeof label, "%s %d", name.c_str(), rate);
            std::snprintf(note, sizeof note, "decode %.1f  resample %.1f  planar %.1f ms", d, rs, pl);
            line(label, d + rs + pl, hashF(kSeed, planar.data(), planar.size()), note);
        }
        {  // peaks and the Opus proxy, as daw-media derive makes them (4096 frames at a time)
            PeakBuilder pk(2);
            auto t0 = clk::now();
            for (size_t i = 0; i < src.size() / 2; i += 4096) pk.add(src.data() + 2 * i, std::min<size_t>(4096, src.size() / 2 - i));
            const auto peaks = pk.finish(uint32_t(rate));
            char label[32];
            std::snprintf(label, sizeof label, "peaks %d", rate);
            const double peaksMs = msSince(t0);
            line(label, peaksMs, hashBytes(kSeed, peaks.data(), peaks.size()));
            ProxyEncoder px(uint32_t(rate), 2);
            t0 = clk::now();
            for (size_t i = 0; i < src.size() / 2; i += 4096) px.add(src.data() + 2 * i, std::min<size_t>(4096, src.size() / 2 - i));
            const auto proxy = px.finish();
            std::snprintf(label, sizeof label, "proxy %d", rate);
            const double ms = msSince(t0);
            line(label, ms, hashBytes(kSeed, proxy.data(), proxy.size()), "(Opus 160 kbps, complexity 8)");
            uint32_t ch = 0;
            std::vector<float> back;
            t0 = clk::now();
            decodeProxy(proxy.data(), proxy.size(), ch, back);
            std::snprintf(label, sizeof label, "proxydec %d", rate);
            const double decMs = msSince(t0);
            line(label, decMs, hashF(kSeed, back.data(), back.size()));
        }
    }
    return 0;
}

// ---------- lanes ----------

// The worker and the bridge in one (as bridge_test's): every sent block comes back halved at its stream position.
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

int lanes(int tracks, double seconds) {
    noise();
    // Every fourth track through a link (up to 63), Main through the last link; instrument notes on every tenth track.
    const auto bytes = esn(tracks, 50, seconds, -1, true);
    daw::Snapshot s;
    daw::readSnapshot(bytes.data(), bytes.size(), s);
    sources(s);
    s.prepare();
    auto links = std::make_unique<daw::BridgeLink[]>(daw::kBridgeLinks);
    int on = 0;
    for (const auto& tp : s.tracks)
        if (tp.link >= 0) links[tp.link].on = 1, links[tp.link].horizon = 14400, ++on;
    links[daw::kBridgeLinks - 1].on = 1, links[daw::kBridgeLinks - 1].horizon = 14400;
    auto streams = std::make_unique<daw::BridgeStreams>(links.get());
    auto player = std::make_unique<daw::Player>();
    player->declick = true;
    daw::Transport t;
    t.playing = true;
    const int64_t total = int64_t(seconds * 48000);
    std::vector<float> peaks(s.tracks.size() + 1);
    std::vector<const float*> ext(daw::kMaxTracks);
    float l[128], r[128], master = 0;
    uint64_t h = kSeed;
    std::vector<double> prep, proc;
    bool restart = true;
    int held = 0;
    double prepSum = 0, procSum = 0;
    while (t.position < total && held < 100000) {
        auto t0 = clk::now();
        const bool go = streams->prepare(s, t, restart, 128, daw::BridgeTempo{}, ext.data(), daw::kMaxTracks);
        const double p = msSince(t0) * 1000;
        prep.push_back(p), prepSum += p;
        restart = false;
        if (go) {
            t0 = clk::now();
            player->process(s, t, l, r, 128, peaks.data(), master, ext.data(), -1, nullptr, streams->master(), streams->masterPeaks());
            const double d = msSince(t0) * 1000;
            proc.push_back(d), procSum += d;
            streams->advance(128);
            h = hashF(hashF(h, l, 128), r, 128);
            h = hashF(h, peaks.data(), peaks.size());
        } else {
            ++held;
        }
        for (int k = 0; k < daw::kBridgeLinks; ++k) fakeBridge(links[k]);
    }
    std::sort(prep.begin(), prep.end()), std::sort(proc.begin(), proc.end());
    std::printf("%d tracks, %d on links + Main, %.0f s; %d blocks held at the start\n", tracks, on, seconds, held);
    std::printf("prepare median %8.1f us  p99 %8.1f us  max %8.1f us  total %8.1f ms\n", prep[prep.size() / 2], prep[prep.size() * 99 / 100], prep.back(), prepSum / 1000);
    std::printf("process median %8.1f us  p99 %8.1f us  max %8.1f us  total %8.1f ms\n", proc[proc.size() / 2], proc[proc.size() * 99 / 100], proc.back(), procSum / 1000);
    std::printf("hash %016llx\n", static_cast<unsigned long long>(h));
    return 0;
}

// Peaks for long audio (a 2-hour film mix, stereo 48 kHz): what a long file costs before its waveform shows, made as
// daw-media derive and the app's media store make them (4096 frames at a time). One minute of music played over.
int longpeaks(double hours) {
    using namespace daw::media;
    const int rate = 48000;
    const auto src = music(60.0, rate, 2);
    const size_t minute = src.size() / 2, total = size_t(hours * 3600.0 * rate);
    PeakBuilder pk(2);
    const auto t0 = clk::now();
    for (size_t done = 0; done < total;) {
        const size_t at = done % minute, n = std::min<size_t>({4096, minute - at, total - done});
        pk.add(src.data() + 2 * at, n);
        done += n;
    }
    const auto peaks = pk.finish(uint32_t(rate));
    const double ms = msSince(t0);
    char label[32], note[64];
    std::snprintf(label, sizeof label, "peaks %.0f h", hours);
    std::snprintf(note, sizeof note, "(%.1f MB of peaks)", double(peaks.size()) / 1048576.0);
    line(label, ms, hashBytes(kSeed, peaks.data(), peaks.size()), note);
    return 0;
}

}  // namespace

int main(int argc, char** argv) {
    const std::string what = argc > 1 ? argv[1] : "";
    const auto num = [&](int i, double d) { return argc > i ? std::atof(argv[i]) : d; };
    if (what == "snap") return snap(int(num(2, 100)), int(num(3, 50)));
    if (what == "swap") return swap(int(num(2, 100)), int(num(3, 50)));
    if (what == "stems") return stems(int(num(2, 100)), int(num(3, 50)), num(4, 30));
    if (what == "warp") return warp(num(2, 30));
    if (what == "stream") return stream(int(num(2, 8)), num(3, 20));
    if (what == "decode") return decode(num(2, 300));
    if (what == "lanes") return lanes(int(num(2, 100)), num(3, 20));
    if (what == "longpeaks") return longpeaks(num(2, 2));
    std::fprintf(stderr, "round2_bench snap|swap|stems|warp|stream|decode|lanes|longpeaks ...\n");
    return 2;
}
