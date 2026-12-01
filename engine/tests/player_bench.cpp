// Player speed (optimization rounds, 2026-12-01): a big song through Player::process and an offline bounce
// through Exporter, timed per 128-frame block, with a hash of every sample so a change can be shown to give
// the same output.
//
//   player_bench [tracks] [clips per track] [seconds]
//
// Lines: "play" (declick on, as the app plays) and "bounce" (Exporter), each with the median and 99th percentile
// block time in microseconds, the total, and the samples' hash; then Main's live loudness ("live", per block on
// the audio thread), the export's meter ("meter"), the 48 to 44.1 kHz converter ("resamp") and the WAV encoders
// ("enc24", "enc16", "enc32"), each over 60 s of noise with a hash of what they give.
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <vector>

#include "daw/export.h"
#include "daw/player.h"

namespace {

uint64_t hashOf(uint64_t h, const float* p, int n) {
    for (int i = 0; i < n; ++i) {
        uint32_t u;
        std::memcpy(&u, p + i, 4);
        h = (h ^ u) * 1099511628211ull;
    }
    return h;
}

// `tracks` audio tracks (some playing into a track of the group before, sends to two returns, every third with
// volume and pan automation), each with `per` clips end to end over `seconds`: fades on all, every fourth a
// crossfade into the next, every fifth a gain line, every seventh a curved fade.
daw::Snapshot song(int tracks, int per, double seconds, const std::vector<float>& mono, const std::vector<float>& stereo) {
    daw::Snapshot s;
    s.sources.push_back({mono.data(), int64_t(mono.size()), 1});
    s.sources.push_back({stereo.data(), int64_t(stereo.size() / 2), 2});
    const int64_t total = int64_t(seconds * 48000), len = std::max<int64_t>(256, total / per);
    uint32_t x = 12345;
    auto rnd = [&] { x ^= x << 13, x ^= x >> 17, x ^= x << 5; return x; };
    for (int t = 0; t < tracks; ++t) {
        daw::TrackPlay tp;
        tp.gain = 0.05f + 0.01f * float(t % 7);
        tp.pan = float(t % 5 - 2) * 0.3f;
        tp.send[0] = t % 2 ? 0.2f : 0.0f;
        tp.send[1] = t % 3 ? 0.1f : 0.0f;
        tp.sendPre[1] = t % 4 == 0;
        if (t % 3 == 0) {
            daw::AutoLane vol, pan;
            for (int64_t f = 0; f <= total; f += 24000) {
                vol.at.push_back(f), vol.v.push_back(0.5f + 0.3f * float(rnd() % 100) / 100.0f);
                pan.at.push_back(f), pan.v.push_back(float(rnd() % 200) / 100.0f - 1.0f);
            }
            tp.volLane = int(s.lanes.size()), s.lanes.push_back(vol);
            tp.panLane = int(s.lanes.size()), s.lanes.push_back(pan);
        }
        if (t >= 8 && t % 8 < 4) tp.out = t / 8 * 8 - 8 + 4;
        s.tracks.push_back(tp);
        for (int k = 0; k < per; ++k) {
            daw::ClipPlay c;
            c.track = t;
            c.start = k * len;
            c.length = len;
            c.source = (t + k) % 2;
            c.offset = int64_t(rnd() % 400000);
            c.gain = 0.5f + float(rnd() % 100) / 100.0f;
            c.fadeIn = int32_t(std::min<int64_t>(len / 4, 480));
            c.fadeOut = int32_t(std::min<int64_t>(len / 4, 960));
            c.order = k;
            if (k % 7 == 0) c.inCurve = 0.5f, c.outCurve = -0.5f;
            if (k % 7 == 3) c.inShape = c.outShape = daw::FadeShape::EqualPower;
            if (k % 4 == 1) {  // a crossfade into the next: this one runs on under the next one's fade in
                c.length += c.fadeOut;
                c.xfadeOut = true;
            }
            if (k % 4 == 2) c.xfadeIn = true;
            if (k % 5 == 0) {
                daw::GainEnv e;
                for (int64_t f = c.start; f <= c.start + c.length; f += std::max<int64_t>(64, len / 6))
                    e.at.push_back(f), e.db.push_back(float(rnd() % 120) / 10.0f - 9.0f);
                c.env = int(s.envs.size());
                s.envs.push_back(e);
            }
            s.clips.push_back(c);
        }
    }
    for (int r = 0; r < 2; ++r) {
        daw::TrackPlay tp;
        tp.ret = r;
        tp.gain = 0.5f;
        s.tracks.push_back(tp);
    }
    return s;
}

uint64_t hashOf(uint64_t h, double v) {
    uint64_t u;
    std::memcpy(&u, &v, 8);
    return (h ^ u) * 1099511628211ull;
}

void report(const char* name, std::vector<double>& us, double total, uint64_t hash) {
    std::sort(us.begin(), us.end());
    std::printf("%-7s median %8.1f us  p99 %8.1f us  max %8.1f us  total %8.1f ms  hash %016llx\n", name,
                us[us.size() / 2], us[us.size() * 99 / 100], us.back(), total / 1000.0, static_cast<unsigned long long>(hash));
}

}  // namespace

int main(int argc, char** argv) {
    const int tracks = argc > 1 ? std::atoi(argv[1]) : 100;
    const int per = argc > 2 ? std::atoi(argv[2]) : 50;
    const double seconds = argc > 3 ? std::atof(argv[3]) : 30.0;
    std::vector<float> mono(480000), stereo(2 * 480000);
    uint32_t x = 99;
    for (float& v : mono) { x ^= x << 13, x ^= x >> 17, x ^= x << 5; v = float(int32_t(x)) / 2147483648.0f * 0.5f; }
    for (float& v : stereo) { x ^= x << 13, x ^= x >> 17, x ^= x << 5; v = float(int32_t(x)) / 2147483648.0f * 0.5f; }
    using clock = std::chrono::steady_clock;
    const auto usSince = [](clock::time_point t0) { return std::chrono::duration<double, std::micro>(clock::now() - t0).count(); };
    const int64_t total = int64_t(seconds * 48000);

    daw::Snapshot s = song(tracks, per, seconds, mono, stereo);
    const auto p0 = clock::now();
    s.prepare();
    std::printf("%d tracks, %d clips, %.0f s; prepare %.2f ms\n", tracks, tracks * per, seconds, usSince(p0) / 1000.0);
    {
        auto player = std::make_unique<daw::Player>();
        player->declick = true;
        daw::Transport t;
        t.playing = true;
        std::vector<float> peaks(s.tracks.size() + 1);
        std::vector<double> us;
        float l[128], r[128], master = 0;
        uint64_t h = 1469598103934665603ull;
        double sum = 0;
        while (t.position < total) {
            const auto t0 = clock::now();
            player->process(s, t, l, r, 128, peaks.data(), master);
            const double d = usSince(t0);
            us.push_back(d), sum += d;
            h = hashOf(hashOf(h, l, 128), r, 128);
            h = hashOf(h, peaks.data(), int(peaks.size()));
        }
        report("play", us, sum, h);
    }
    {
        daw::Exporter ex(daw::exportView(s, -1, daw::StemMode::AsHeard, 1.0f), 2, total);
        std::vector<float> l(4096), r(4096);
        std::vector<double> us;
        uint64_t h = 1469598103934665603ull;
        double sum = 0;
        for (;;) {
            const auto t0 = clock::now();
            const int n = ex.render(l.data(), r.data(), 4096);
            const double d = usSince(t0);
            if (n <= 0) break;
            us.push_back(d / 32.0), sum += d;
            h = hashOf(hashOf(h, l.data(), n), r.data(), n);
        }
        report("bounce", us, sum, h);
    }
    const float* nl = mono.data();
    const float* nr = stereo.data() + 480000;
    const int noise = 480000;  // 10 s, six times over
    {
        daw::LiveLoudness live(48000);
        std::vector<double> us;
        uint64_t h = 1469598103934665603ull;
        double sum = 0;
        for (int round = 0; round < 6; ++round)
            for (int i = 0; i + 128 <= noise; i += 128) {
                const auto t0 = clock::now();
                live.add(nl + i, nr + i, 128);
                const double d = usSince(t0);
                us.push_back(d), sum += d;
                h = hashOf(hashOf(hashOf(hashOf(h, live.momentary()), live.shortTerm()), live.integrated()), live.truePeakDb());
            }
        report("live", us, sum, h);
    }
    {
        daw::LoudnessMeter m(48000);
        std::vector<double> us;
        double sum = 0;
        for (int round = 0; round < 6; ++round)
            for (int i = 0; i + 4096 <= noise; i += 4096) {
                const auto t0 = clock::now();
                m.add(nl + i, nr + i, 4096);
                const double d = usSince(t0);
                us.push_back(d / 32.0), sum += d;
            }
        report("meter", us, sum, hashOf(hashOf(hashOf(hashOf(1469598103934665603ull, m.integrated()), m.range()), m.truePeakDb()), m.samplePeakDb()));
    }
    {
        daw::Resampler rs(48000, 44100, 2);
        std::vector<float> ol(std::size_t(rs.maxOut(4096))), orr(ol.size());
        std::vector<double> us;
        uint64_t h = 1469598103934665603ull;
        double sum = 0;
        for (int round = 0; round < 6; ++round)
            for (int i = 0; i + 4096 <= noise; i += 4096) {
                const auto t0 = clock::now();
                const int n = rs.process(nl + i, nr + i, 4096, ol.data(), orr.data(), int(ol.size()));
                const double d = usSince(t0);
                us.push_back(d / 32.0), sum += d;
                h = hashOf(hashOf(h, ol.data(), n), orr.data(), n);
            }
        report("resamp", us, sum, h);
    }
    for (const daw::SampleFormat fmt : {daw::SampleFormat::Int24, daw::SampleFormat::Int16, daw::SampleFormat::Float32}) {
        std::vector<uint8_t> out(4096 * 2 * 4);
        std::vector<double> us;
        daw::EncodeStats stats;
        uint64_t h = 1469598103934665603ull;
        double sum = 0;
        for (int round = 0; round < 6; ++round)
            for (int i = 0; i + 4096 <= noise; i += 4096) {
                const auto t0 = clock::now();
                const std::size_t n = daw::encode(nl + i, nr + i, 2, 4096, fmt, round == 5 ? 2.5f : 0.9f, out.data(), stats);
                const double d = usSince(t0);
                us.push_back(d / 32.0), sum += d;
                for (std::size_t k = 0; k < n; ++k) h = (h ^ out[k]) * 1099511628211ull;
            }
        h = hashOf(h, double(stats.peak)) ^ uint64_t(stats.overs);
        report(fmt == daw::SampleFormat::Int24 ? "enc24" : fmt == daw::SampleFormat::Int16 ? "enc16" : "enc32", us, sum, h);
    }
    return 0;
}
