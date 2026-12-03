// The engine's performance budgets (docs/specs/engine-behavior.md section B, EB-B1 to B8): CPU per block, plug-in
// lanes, export speed, MIDI, latency and allocations. One JSON line per measure on stdout for the nightly perf.json.
//
//   engine_bench [--quick] [--check]
//
// --quick: small sizes and few blocks (CI smoke, a few seconds). --check: exit 1 when a budget is missed (else
// always 0). Audio-thread calls run inside RT(...) (rt_alloc.h), so their allocations are counted (EB-B8).
#include "daw/bridge.h"
#include "daw/export.h"
#include "rt_alloc.h"

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

namespace {

using Clock = std::chrono::steady_clock;
bool quick = false;
int misses = 0;
long long totalAllocs = 0;

void emit(const char* id, const std::string& fields, bool ok) {
    std::printf("{\"bench\":\"%s\",%s,\"ok\":%s}\n", id, fields.c_str(), ok ? "true" : "false");
    std::fflush(stdout);
    if (!ok) ++misses;
}

std::string num(const char* key, double v) {
    char b[96];
    std::snprintf(b, sizeof b, "\"%s\":%.1f", key, v);
    return b;
}
std::string inum(const char* key, long long v) {
    char b[96];
    std::snprintf(b, sizeof b, "\"%s\":%lld", key, v);
    return b;
}

struct Stats {
    double mean = 0, p99 = 0, max = 0;
};
Stats stats(std::vector<double>& us) {
    std::sort(us.begin(), us.end());
    double sum = 0;
    for (double v : us) sum += v;
    return {sum / double(us.size()), us[std::min(us.size() - 1, us.size() * 99 / 100)], us.back()};
}

// Stereo sources: two 20 s planar noise files and one mono.
struct Sources {
    std::vector<float> a, b, m;
    static constexpr int64_t kFrames = 48000 * 20;
    Sources() : a(2 * kFrames), b(2 * kFrames), m(kFrames) {
        uint32_t x = 7;
        auto rnd = [&] { x ^= x << 13, x ^= x >> 17, x ^= x << 5; return float(int32_t(x)) / 2147483648.0f * 0.3f; };
        for (float& v : a) v = rnd();
        for (float& v : b) v = rnd();
        for (float& v : m) v = rnd();
    }
};

// `tracks` stereo tracks and two returns: 8 clips a track over 20 s with fades (every third a crossfade, every
// fourth a curve), a volume lane every track, pan on every second, sends to both returns, one track in ten with
// Audio To into an earlier track. `link`: every track runs through plug-ins (lane = track index).
daw::Snapshot song(const Sources& src, int tracks, bool link = false) {
    daw::Snapshot s;
    s.sources = {{src.a.data(), Sources::kFrames, 2}, {src.b.data(), Sources::kFrames, 2}, {src.m.data(), Sources::kFrames, 1}};
    uint32_t x = 4242;
    auto rnd = [&] { x ^= x << 13, x ^= x >> 17, x ^= x << 5; return x; };
    const int64_t total = 48000 * 20, per = 8, len = total / per;
    for (int t = 0; t < tracks; ++t) {
        daw::TrackPlay p;
        p.gain = 0.1f + 0.01f * float(t % 9);
        p.pan = t % 2 ? float(t % 7 - 3) * 0.25f : 0.0f;
        p.send[0] = t % 2 ? 0.25f : 0.0f;
        p.send[1] = t % 3 ? 0.15f : 0.0f;
        p.sendPre[1] = t % 4 == 0;
        daw::AutoLane vol;
        for (int64_t f = 0; f <= total; f += 48000) vol.at.push_back(f), vol.v.push_back(0.5f + 0.3f * float(rnd() % 100) / 100.0f);
        p.volLane = int(s.lanes.size());
        s.lanes.push_back(vol);
        if (t % 10 == 9) p.out = t - 5;
        if (link) p.link = t;
        s.tracks.push_back(p);
        for (int k = 0; k < per; ++k) {
            daw::ClipPlay c;
            c.track = t;
            c.start = k * len;
            c.length = len;
            c.source = (t + k) % 3;
            c.offset = int64_t(rnd() % uint32_t(Sources::kFrames - len));
            c.gain = 0.6f + float(rnd() % 40) / 100.0f;
            c.fadeIn = 480;
            c.fadeOut = 960;
            c.order = k;
            if (k % 4 == 1) c.inCurve = 0.5f, c.outCurve = -0.5f;
            if (k % 3 == 0) c.xfadeOut = true, c.length += c.fadeOut;
            if (k % 3 == 1) c.xfadeIn = true;
            s.clips.push_back(c);
        }
    }
    for (int r = 0; r < 2; ++r) {
        daw::TrackPlay p;
        p.ret = r;
        p.gain = 0.5f;
        if (link) p.link = tracks + r;
        s.tracks.push_back(p);
    }
    s.prepare();
    return s;
}

// Times Player::process over `blocks` blocks of `block` frames after `warm` untimed ones.
void playBench(const char* id, int tracks, int block, double budgetUs) {
    static const Sources src;
    const daw::Snapshot s = song(src, tracks);
    daw::Player pl;
    pl.declick = true;  // as the app plays
    daw::Transport t;
    t.playing = true;
    std::vector<float> peaks(s.tracks.size() + 1);
    float master = 0, l[daw::Player::kMaxBlock], r[daw::Player::kMaxBlock];
    const int warm = quick ? 20 : 200, blocks = quick ? 200 : 4000;
    std::vector<double> us;
    us.reserve(std::size_t(blocks));
    rt::allocs = 0;
    for (int i = 0; i < warm + blocks; ++i) {
        const auto t0 = Clock::now();
        RT(pl.process(s, t, l, r, block, peaks.data(), master));
        const auto t1 = Clock::now();
        if (i >= warm) us.push_back(std::chrono::duration<double, std::micro>(t1 - t0).count());
    }
    const Stats st = stats(us);
    totalAllocs += rt::allocs;
    char head[160];
    std::snprintf(head, sizeof head, "\"tracks\":%d,\"block\":%d", tracks + 2, block);
    emit(id, std::string(head) + "," + num("mean_us", st.mean) + "," + num("p99_us", st.p99) + "," + num("budget_us", budgetUs) +
                 "," + inum("allocs", rt::allocs),
         st.p99 < budgetUs);
}

// The worker and the bridge in one, instant: copies each current-epoch send block into the return ring.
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

// Plug-in lanes: `lanes` tracks through the bridge (links on the heap, 0.8 MB each). Times prepare + process +
// advance per block once the streams are cued; the fake bridge runs between blocks, untimed (it is the worker).
void bridgeBench(int lanes, double budgetUs) {
    static const Sources src;
    const daw::Snapshot s = song(src, lanes, true);
    std::unique_ptr<daw::BridgeLink[]> links(new daw::BridgeLink[daw::kBridgeLinks]());
    for (int i = 0; i < daw::kBridgeLinks; ++i) links[std::size_t(i)].on = 1, links[std::size_t(i)].horizon = 14400;
    daw::BridgeStreams streams(links.get());
    daw::Player pl;
    daw::Transport t;
    t.playing = true;
    std::vector<float> peaks(s.tracks.size() + 1);
    std::vector<const float*> ext(s.tracks.size());
    float master = 0, l[128], r[128];
    const daw::BridgeTempo tempo;
    const int warm = quick ? 150 : 400, blocks = quick ? 200 : 3000;
    std::vector<double> us;
    rt::allocs = 0;
    int cued = 0;
    for (int q = 0; q < warm + blocks; ++q) {
        for (int k = 0; k < daw::kBridgeLinks; ++k) fakeBridge(links[std::size_t(k)]);
        const auto t0 = Clock::now();
        const bool ok = RT(streams.prepare(s, t, q == 0, 128, tempo, ext.data(), int(ext.size())));
        if (!ok) {
            ++cued;
            continue;
        }
        RT(pl.process(s, t, l, r, 128, peaks.data(), master, ext.data()));
        streams.advance(128);
        const auto t1 = Clock::now();
        if (q >= warm) us.push_back(std::chrono::duration<double, std::micro>(t1 - t0).count());
    }
    totalAllocs += rt::allocs;
    if (us.empty()) {
        emit("EB-B3", inum("lanes", lanes) + ",\"error\":\"never left the cue\"", false);
        return;
    }
    const Stats st = stats(us);
    emit("EB-B3", inum("lanes", lanes) + ",\"block\":128," + num("mean_us", st.mean) + "," + num("p99_us", st.p99) + "," +
                      num("budget_us", budgetUs) + "," + inum("cue_blocks", cued) + "," + inum("allocs", rt::allocs),
         st.p99 < budgetUs);
}

// Export of a song of `tracks` tracks and `seconds`: real-time factor.
void exportBench(int tracks, int seconds) {
    static const Sources src;
    daw::Snapshot s;
    s.sources = {{src.a.data(), Sources::kFrames, 2}, {src.b.data(), Sources::kFrames, 2}, {src.m.data(), Sources::kFrames, 1}};
    const int64_t total = int64_t(seconds) * 48000, len = 48000 * 10;
    for (int t = 0; t < tracks; ++t) {
        daw::TrackPlay p;
        p.gain = 0.1f;
        p.pan = float(t % 5 - 2) * 0.3f;
        p.send[0] = t % 2 ? 0.2f : 0.0f;
        s.tracks.push_back(p);
        for (int64_t at = 0; at < total; at += len) {
            daw::ClipPlay c;
            c.track = t;
            c.start = at;
            c.length = std::min(len, total - at);
            c.source = t % 3;
            c.offset = int64_t(t) * 1000;
            c.fadeIn = c.fadeOut = 480;
            s.clips.push_back(c);
        }
    }
    daw::TrackPlay r;
    r.ret = 0;
    s.tracks.push_back(r);
    s.prepare();
    daw::Exporter e(daw::exportView(s, -1, daw::StemMode::AsHeard, 1.0f), 2, daw::exportLength(s));
    std::vector<float> l(4096), rr(4096);
    int64_t frames = 0;
    const auto t0 = Clock::now();
    while (int n = e.render(l.data(), rr.data(), 4096)) frames += n;
    const double sec = std::chrono::duration<double>(Clock::now() - t0).count();
    const double rtf = double(frames) / 48000.0 / sec;
    emit("EB-B4", inum("tracks", tracks + 1) + "," + num("song_s", double(frames) / 48000.0) + "," + num("seconds", sec) + "," +
                      num("rtf", rtf) + ",\"budget_rtf\":50.0",
         rtf >= 50.0 && frames == total);
}

// noteEvents for one track of `notes` notes, 128-frame blocks at random places of the track.
void noteBench(int notes) {
    daw::Snapshot s;
    s.tracks.resize(1);
    for (int i = 0; i < notes; ++i) {
        daw::NotePlay n;
        n.track = 0;
        n.start = int64_t(i) * 2400 + (i % 7) * 100;
        n.length = 2000 + (i % 5) * 4000;  // some overlap
        n.pitch = uint8_t(36 + i % 48);
        n.velocity = 100;
        n.out = true;
        s.notes.push_back(n);
    }
    s.prepare();
    const int64_t span = int64_t(notes) * 2400;
    uint32_t x = 99;
    auto rnd = [&] { x ^= x << 13, x ^= x >> 17, x ^= x << 5; return x; };
    daw::NoteEvent ev[256];
    const int blocks = quick ? 3000 : 40000;
    std::vector<double> us, chase;
    long long heard = 0;
    rt::allocs = 0;
    for (int i = 0; i < blocks + 200; ++i) {
        const int64_t pos = int64_t(rnd() % uint32_t(span / 128)) * 128;
        const auto t0 = Clock::now();
        const int n = RT(daw::noteEvents(s, 0, pos, 128, ev, 256));
        const auto t1 = Clock::now();
        heard += n;
        if (i >= 200) us.push_back(std::chrono::duration<double, std::micro>(t1 - t0).count());
    }
    for (int i = 0; i < 2000; ++i) {  // a jump: chase the notes sounding at the new place
        const int64_t pos = int64_t(rnd() % uint32_t(span / 128)) * 128;
        const auto t0 = Clock::now();
        heard += RT(daw::noteEvents(s, 0, pos, 128, ev, 256, true));
        chase.push_back(std::chrono::duration<double, std::micro>(Clock::now() - t0).count());
    }
    totalAllocs += rt::allocs;
    const Stats st = stats(us), sc = stats(chase);
    emit("EB-B5", inum("notes", notes) + ",\"block\":128," + num("mean_us", st.mean) + "," + num("p99_us", st.p99) + "," +
                      num("budget_us", 20.0) + "," + num("chase_p99_us", sc.p99) + "," + inum("events_heard", heard) + "," +
                      inum("allocs", rt::allocs),
         st.p99 < 20.0 && heard > 0);
}

// EB-B6: frames from Play to the first song sample, no plug-ins. A clip of constant 0.5 at frame 0.
void latencyBench() {
    std::vector<float> dc(48000, 0.5f);
    daw::Snapshot s;
    s.sources = {{dc.data(), 48000, 1}};
    s.tracks.resize(1);
    daw::ClipPlay c;
    c.length = 48000;
    c.source = 0;
    s.clips = {c};
    s.prepare();
    long long first[2] = {};
    for (int d = 0; d < 2; ++d) {
        daw::Player pl;
        pl.declick = d == 1;
        daw::Transport t;
        t.playing = true;
        float l[128], r[128], peaks[2], master = 0;
        rt::allocs = 0;
        RT(pl.process(s, t, l, r, 128, peaks, master));
        totalAllocs += rt::allocs;
        int i = 0;
        while (i < 128 && l[i] == 0.0f) ++i;
        first[d] = i;
    }
    emit("EB-B6", inum("frames", first[0]) + "," + inum("frames_declick", first[1]) + ",\"budget_frames\":0", first[0] == 0);
}

// EB-B7: blocks of cue before the first audio plays, with a chain latency of L and a bridge that answers at once.
void cueBench(int latency) {
    static const Sources src;
    const daw::Snapshot s = song(src, 1, true);
    std::unique_ptr<daw::BridgeLink[]> links(new daw::BridgeLink[daw::kBridgeLinks]());
    for (int i = 0; i < 3; ++i) links[std::size_t(i)].on = 1, links[std::size_t(i)].horizon = 14400;  // the track and its two returns
    links[0].latency = latency;
    daw::BridgeStreams streams(links.get());
    daw::Transport t;
    t.playing = true;
    const float* ext[3];
    const daw::BridgeTempo tempo;
    rt::allocs = 0;
    int quanta = 0;
    bool got = false;
    for (int q = 0; q < 400 && !got; ++q) {
        for (int k = 0; k < 3; ++k) fakeBridge(links[std::size_t(k)]);
        if (RT(streams.prepare(s, t, q == 0, 128, tempo, ext, 3))) got = true;
        else ++quanta;
    }
    totalAllocs += rt::allocs;
    const long long frames = (long long)quanta * 128, bound = latency + 2 * 128 + daw::kBridgeBlock;
    emit("EB-B7", inum("latency", latency) + "," + inum("cue_frames", frames) + "," + inum("budget_frames", bound) + "," +
                      inum("cue_max", daw::BridgeStreams::kCueMax) + "," + inum("allocs", rt::allocs),
         got && frames <= bound && frames <= daw::BridgeStreams::kCueMax);
}

}  // namespace

int main(int argc, char** argv) {
    bool check = false;
    for (int i = 1; i < argc; ++i) {
        if (!std::strcmp(argv[i], "--quick")) quick = true;
        if (!std::strcmp(argv[i], "--check")) check = true;
    }
    // Block real time: 128 frames 2,667 us, 64 frames 1,333 us at 48 kHz; the budget is 25% of it. A snapshot holds
    // at most 256 tracks and returns, so "256" is 254 tracks and two returns.
    for (int n : quick ? std::vector<int>{14, 62} : std::vector<int>{14, 62, 254}) playBench("EB-B1", n, 128, 2667.0 * 0.25);
    playBench("EB-B2", quick ? 14 : 62, 64, 1333.0 * 0.25);
    for (int n : quick ? std::vector<int>{4, 16} : std::vector<int>{16, 63}) bridgeBench(n, 2667.0 * 0.25);
    if (quick) exportBench(8, 20);
    else exportBench(64, 180);
    noteBench(quick ? 2000 : 10000);
    latencyBench();
    for (int l : {0, 512, 2048, 4800}) cueBench(l);
    emit("EB-B8", inum("allocs", totalAllocs) + ",\"budget\":0", totalAllocs == 0);
    if (misses) std::fprintf(stderr, "engine_bench: %d budget%s missed\n", misses, misses == 1 ? "" : "s");
    return check && misses ? 1 : 0;
}
