#include "daw/export.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <cstdio>
#include <cstring>
#include <vector>

namespace {

int failures = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::fprintf(stderr, "FAIL: %s\n", what);
        ++failures;
    }
}

bool near(double a, double b, double eps = 1e-6) { return std::fabs(a - b) < eps; }

struct Pass {
    std::vector<float> l, r;
    int channels = 0;
};

Pass run(const daw::Snapshot& s, int track, daw::StemMode mode, float master = 1.0f) {
    const int ch = track < 0 || mode == daw::StemMode::AsHeard ? 2 : daw::trackChannels(s, track);
    daw::Exporter e(daw::exportView(s, track, mode, master), ch, daw::exportLength(s));
    Pass p;
    p.channels = e.channels();
    float l[1000], r[1000];
    while (int n = e.render(l, r, 1000)) {
        p.l.insert(p.l.end(), l, l + n);
        if (ch == 2) p.r.insert(p.r.end(), r, r + n);
    }
    return p;
}

daw::ClipPlay clip(int track, int64_t start, int64_t length, int source, int channel = -1) {
    daw::ClipPlay c;
    c.track = track;
    c.start = start;
    c.length = length;
    c.source = source;
    c.channel = channel;
    return c;
}

std::vector<float> sine(double hz, double amp, int rate, double seconds, double phase = 0) {
    std::vector<float> v(std::size_t(seconds * rate));
    for (std::size_t i = 0; i < v.size(); ++i)
        v[i] = float(amp * std::sin(2 * 3.14159265358979323846 * hz * double(i) / rate + phase));
    return v;
}

double meter(const std::vector<float>& l, const std::vector<float>& r, int rate, double* tp = nullptr,
             double* lra = nullptr) {
    daw::LoudnessMeter m(rate);
    m.add(l.data(), r.data(), int(l.size()));
    if (tp) *tp = m.truePeakDb();
    if (lra) *lra = m.range();
    return m.integrated();
}

}  // namespace

int main() {
    // Sources: a mono ramp and a stereo pair.
    std::vector<float> mono(4000), stereo(2 * 3000);
    for (int i = 0; i < 4000; ++i) mono[std::size_t(i)] = 0.5f * float(i % 100) / 100.0f;
    for (int i = 0; i < 3000; ++i) {
        stereo[std::size_t(i)] = 0.25f;
        stereo[std::size_t(3000 + i)] = -0.125f;
    }
    daw::Snapshot s;
    s.sources = {{mono.data(), 4000, 1}, {stereo.data(), 3000, 2}};
    s.tracks.resize(4);
    s.tracks[0] = {0.5f, 1.0f, false, false};   // mono, fader -6 dB, hard right
    s.tracks[1] = {1.0f, -0.5f, false, true};   // stereo, soloed locally
    s.tracks[2] = {1.0f, 0.0f, true, false};    // muted, plays one channel of the pair
    s.tracks[3] = {1.0f, 0.0f, false, false};   // empty
    s.clips = {clip(0, 1000, 2000, 0), clip(1, 0, 3000, 1, -1), clip(2, 500, 5000, 1, 1)};

    // Length and channel count.
    check(daw::exportLength(s) == 5500, "length is bar 1 to the last clip end");
    check(daw::trackChannels(s, 0) == 1, "mono clips give a mono stem");
    check(daw::trackChannels(s, 1) == 2, "stereo clips give a stereo stem");
    check(daw::trackChannels(s, 2) == 1, "a picked channel gives a mono stem");
    check(daw::trackChannels(s, 3) == 1, "an empty track is mono");
    {  // An instrument's notes and a track through plug-ins are stereo (a kit's stem kept only its left side).
        daw::Snapshot k = s;
        daw::NotePlay n;
        n.track = 3;
        n.length = 100;
        k.notes = {n};
        check(daw::trackChannels(k, 3) == 1, "test-tone notes stay mono");
        k.notes[0].out = true;
        check(daw::trackChannels(k, 3) == 2, "an instrument's notes give a stereo stem");
        k.notes.clear();
        k.tracks[0].link = 2;
        check(daw::trackChannels(k, 0) == 2, "a track through plug-ins gives a stereo stem");
    }

    // For mixing: pre-fader, pre-pan, mute ignored, digital zero where no clip plays.
    const Pass m0 = run(s, 0, daw::StemMode::ForMixing);
    check(m0.channels == 1 && m0.l.size() == 5500, "mono stem: one channel, full length");
    bool exact = true;
    for (int i = 0; i < 5500; ++i) {
        const float want = i >= 1000 && i < 3000 ? mono[std::size_t(i - 1000)] : 0.0f;
        exact = exact && m0.l[std::size_t(i)] == want;
    }
    check(exact, "for-mixing stem is the clip audio exactly, zero elsewhere");
    {  // A VCA is a fader too: for mixing leaves it out, as heard keeps it.
        daw::Snapshot v = s;
        v.tracks[0].vca = 0.5f;
        const Pass vm = run(v, 0, daw::StemMode::ForMixing);
        check(vm.l[1050] == mono[50], "for-mixing stem leaves the VCA out");
        const Pass vh = run(v, 0, daw::StemMode::AsHeard, 0.5f);
        check(near(vh.r[1050], mono[50] * 0.125), "as-heard stem has the VCA");
    }
    const Pass m2 = run(s, 2, daw::StemMode::ForMixing);
    check(m2.l.size() == 5500 && m2.l[600] == -0.125f && m2.l[400] == 0.0f, "muted track still exports its stem");

    // As heard: fader, pan and master gain; always stereo; solo and mute ignored.
    const Pass h0 = run(s, 0, daw::StemMode::AsHeard, 0.5f);
    check(h0.channels == 2 && h0.l.size() == 5500 && h0.r.size() == 5500, "as-heard stem is stereo, full length");
    check(near(h0.l[1050], 0.0) && near(h0.r[1050], mono[50] * 0.25), "as-heard stem has fader, pan, master");

    // The mix ignores solo, respects mute, and equals the sum of as-heard stems of unmuted tracks.
    const Pass mix = run(s, -1, daw::StemMode::AsHeard, 0.5f);
    const Pass h1 = run(s, 1, daw::StemMode::AsHeard, 0.5f);
    double worst = 0;
    for (std::size_t i = 0; i < 5500; ++i) {
        worst = std::max(worst, double(std::fabs(mix.l[i] - h0.l[i] - h1.l[i])));
        worst = std::max(worst, double(std::fabs(mix.r[i] - h0.r[i] - h1.r[i])));
    }
    check(mix.l.size() == 5500 && worst < 1e-6, "as-heard stems of unmuted tracks sum to the mix");
    check(mix.l[4000] == 0.0f, "the mix leaves the muted track out");

    // A range (the loop or a selection): frames start..end of the same mix.
    {
        daw::Exporter e(daw::exportView(s, -1, daw::StemMode::AsHeard, 0.5f), 2, 3000, 1000);
        std::vector<float> l, r;
        float bl[700], br[700];
        while (int n = e.render(bl, br, 700)) { l.insert(l.end(), bl, bl + n); r.insert(r.end(), br, br + n); }
        bool same = l.size() == 2000;
        for (std::size_t i = 0; same && i < l.size(); ++i) same = near(l[i], mix.l[i + 1000]) && near(r[i], mix.r[i + 1000]);
        check(same, "a range renders the mix's frames from start to end");
    }

    {
        // Printed plug-ins: a printed track plays its print instead of its
        // clips, in the mix and its stems; Main's print replaces the mix
        // before the Main fader, in the mix only.
        std::vector<float> p1(2 * 5500), pm(2 * 5500);
        for (std::size_t i = 0; i < 5500; ++i) {
            p1[i] = 0.1f;            // left
            p1[5500 + i] = -0.2f;    // right
            pm[i] = pm[5500 + i] = 0.3f;
        }
        daw::Prints pr;
        pr.at = 0;
        pr.frames = 5500;
        pr.tracks = {nullptr, p1.data()};
        auto pass = [&](int track, daw::StemMode mode, const daw::Prints& p) {
            daw::Exporter e(daw::exportView(s, track, mode, 0.5f), 2, 5500, 0, track < 0);
            std::vector<float> l, r;
            float bl[1000], br[1000];
            while (int n = e.render(bl, br, 1000, &p)) { l.insert(l.end(), bl, bl + n); r.insert(r.end(), br, br + n); }
            return std::make_pair(l, r);
        };
        const auto st = pass(1, daw::StemMode::ForMixing, pr);
        check(near(st.first[4000], 0.1) && near(st.second[4000], -0.2), "a printed track's stem is its print");
        const auto mx = pass(-1, daw::StemMode::AsHeard, pr);
        // Track 1 at -0.5 pan (left full, right half), master 0.5; track 0 as before.
        check(near(mx.first[100], 0.5 * 0.1) && near(mx.second[100], 0.5 * 0.5 * -0.2), "the mix plays the print");
        check(near(mx.first[1050], 0.5 * 0.1) && near(mx.second[1050], 0.5 * (0.5 * -0.2 + 0.5 * mono[50])),
              "unprinted tracks still play their clips");
        pr.master = pm.data();
        const auto mm = pass(-1, daw::StemMode::AsHeard, pr);
        check(near(mm.first[2000], 0.5 * 0.3) && near(mm.second[2000], 0.5 * 0.3), "Main's print replaces the mix before the fader");
        const auto hs = pass(1, daw::StemMode::AsHeard, pr);
        check(near(hs.first[100], 0.5 * 0.1), "stems leave Main's plug-ins out");

        // What a chain gets: a track's own clips, and the mix before the fader with prints in it.
        daw::Snapshot v = daw::exportView(s, -1, daw::StemMode::AsHeard, 1.0f);
        daw::RouteBuffers rb;
        std::vector<float> il(300), ir(300);
        daw::printInput(v, 0, 1000, il.data(), ir.data(), 300, &pr, rb);
        check(near(il[50], mono[50]) && near(ir[50], mono[50]), "printInput: a track's clips, before its fader");
        daw::printInput(v, -1, 1000, il.data(), ir.data(), 300, &pr, rb);
        check(near(il[50], 0.1) && near(ir[50], 0.5 * -0.2 + 0.5 * mono[50]), "printInput -1: the mix with the prints, before Main");
    }

    {
        // Returns (ENG-24): in the mix, as their own stems, and the as-heard
        // stems of tracks and returns sum to the mix.
        daw::Snapshot r = s;
        r.tracks[0].send[0] = 0.5f;        // post send to A
        r.tracks[1].send[0] = 1.0f;        // pre send to A
        r.tracks[1].sendPre[0] = true;
        r.tracks[2].send[1] = 1.0f;        // muted track: sends nothing
        daw::TrackPlay a, b;
        a.ret = 0;
        a.gain = 0.5f;
        a.pan = -0.5f;
        b.ret = 1;
        r.tracks.push_back(a);             // track 4: return A
        r.tracks.push_back(b);             // track 5: return B
        check(daw::trackChannels(r, 4) == 2, "a return's stem is stereo");
        const Pass rmix = run(r, -1, daw::StemMode::AsHeard, 0.5f);
        const Pass ra = run(r, 4, daw::StemMode::AsHeard, 0.5f);
        const Pass rb = run(r, 5, daw::StemMode::AsHeard, 0.5f);
        const Pass t0 = run(r, 0, daw::StemMode::AsHeard, 0.5f);
        const Pass t1 = run(r, 1, daw::StemMode::AsHeard, 0.5f);
        double worst = 0;
        for (std::size_t i = 0; i < 5500; ++i) {
            worst = std::max(worst, double(std::fabs(rmix.l[i] - t0.l[i] - t1.l[i] - ra.l[i] - rb.l[i])));
            worst = std::max(worst, double(std::fabs(rmix.r[i] - t0.r[i] - t1.r[i] - ra.r[i] - rb.r[i])));
        }
        check(worst < 1e-6, "as-heard stems of tracks and returns sum to the mix");
        check(t0.l == h0.l && t0.r == h0.r, "a track's stem leaves its sends out");
        bool silent = true;
        for (float x : rb.l) silent = silent && x == 0.0f;
        check(silent, "a muted track sends nothing to its return's stem");
        // Return A for mixing: its input at unity. At 1500 track 0 (mono ramp,
        // fader 0.5, hard right) sends 0.5 post; track 1 sends its pair pre.
        const Pass fa = run(r, 4, daw::StemMode::ForMixing);
        check(fa.channels == 2 && near(fa.l[1500], 0.25) && near(fa.r[1500], 0.5 * 0.5 * mono[500] - 0.125),
              "for-mixing return stem: the sends at unity");
        check(near(ra.l[1500], 0.5 * 0.5 * 0.25) && near(ra.r[1500], 0.25 * 0.5 * fa.r[1500]),
              "as-heard return stem: its fader, pan and the master");
    }

    // WAV headers and samples.
    uint8_t hdr[daw::kWavHeaderMax];
    check(daw::wavHeader(hdr, 2, 48000, daw::SampleFormat::Int24, 10) == 44, "24-bit header is 44 bytes");
    check(hdr[20] == 1 && hdr[22] == 2 && hdr[34] == 24 && hdr[40] == 60 && hdr[4] == 96, "24-bit header fields");
    check(daw::wavHeader(hdr, 1, 44100, daw::SampleFormat::Float32, 7) == 58, "float header is 58 bytes");
    check(hdr[20] == 3 && hdr[34] == 32 && hdr[46] == 7 && hdr[54] == 28, "float header fields");
    check(daw::wavHeader(hdr, 1, 48000, daw::SampleFormat::Int24, 3) == 44 && hdr[40] == 9 && hdr[4] == 46,
          "odd data size: RIFF size counts the pad byte");

    const float L[3] = {0.5f, 1.5f, -1.0f}, R[3] = {0.0f, -0.25f, 0.0f};
    uint8_t buf[24];
    daw::EncodeStats st;
    check(daw::encode(L, R, 2, 3, daw::SampleFormat::Int24, 1.0f, buf, st) == 18, "24-bit stereo: 6 bytes a frame");
    check(buf[0] == 0 && buf[1] == 0 && buf[2] == 0x40, "0.5 is 0x400000");
    check(buf[6] == 0xff && buf[7] == 0xff && buf[8] == 0x7f, "1.5 clamps to full scale");
    check(buf[12] == 0 && buf[13] == 0 && buf[14] == 0x80, "-1.0 is -2^23, no clip");
    check(st.overs == 1 && near(st.peak, 1.5), "one over, peak 1.5 reported");
    daw::EncodeStats sf;
    daw::encode(L, R, 1, 3, daw::SampleFormat::Float32, 0.5f, buf, sf);
    float back;
    std::memcpy(&back, buf + 4, 4);
    check(back == 0.75f && sf.overs == 0, "float keeps the value, gain applied");

    {  // encode (runs, NEON for 24-bit) gives the bytes, peak and overs one sample at a time gave, every format.
        auto plain = [](const float* l, const float* r, int ch, int frames, daw::SampleFormat fmt, float gain,
                        std::vector<uint8_t>& o, daw::EncodeStats& st) {
            for (int i = 0; i < frames; ++i)
                for (int c = 0; c < ch; ++c) {
                    float v = (c == 0 ? l[i] : r[i]) * gain;
                    if (std::isnan(v)) v = 0.0f;
                    st.peak = std::max(st.peak, std::fabs(v));
                    if (fmt == daw::SampleFormat::Float32) {
                        if (std::fabs(v) > 1.0f) ++st.overs;
                        uint8_t b[4];
                        std::memcpy(b, &v, 4);
                        o.insert(o.end(), b, b + 4);
                        continue;
                    }
                    if (fmt == daw::SampleFormat::Int16) {
                        auto uni = [&] {
                            uint32_t& x = st.noise;
                            x ^= x << 13, x ^= x >> 17, x ^= x << 5;
                            return double(x) / 4294967296.0 - 0.5;
                        };
                        double q = std::nearbyint(double(v) * 32768.0 + uni() + uni());
                        if (q > 32767.0) q = 32767.0, ++st.overs;
                        if (q < -32768.0) q = -32768.0, ++st.overs;
                        const int32_t x = int32_t(q);
                        o.push_back(uint8_t(x)), o.push_back(uint8_t(x >> 8));
                        continue;
                    }
                    double q = std::nearbyint(double(v) * 8388608.0);
                    if (q > 8388607.0) q = 8388607.0, ++st.overs;
                    if (q < -8388608.0) q = -8388608.0, ++st.overs;
                    const int32_t x = int32_t(q);
                    o.push_back(uint8_t(x)), o.push_back(uint8_t(x >> 8)), o.push_back(uint8_t(x >> 16));
                }
        };
        const int n = 1000;
        std::vector<float> l(n), r(n);
        uint32_t x = 12345;
        for (int i = 0; i < n; ++i) {
            x ^= x << 13, x ^= x >> 17, x ^= x << 5;
            const float u = float(int32_t(x)) / 2147483648.0f;
            l[i] = i % 97 == 3 ? NAN : i % 50 == 7 ? 1e30f : i % 31 == 2 ? (float(i) + 0.5f) / 8388608.0f : 1.4f * u;
            r[i] = i % 89 == 1 ? -INFINITY : i % 43 == 5 ? -(float(i) + 0.5f) / 8388608.0f : -1.1f * u;
        }
        for (auto fmt : {daw::SampleFormat::Int24, daw::SampleFormat::Int16, daw::SampleFormat::Float32})
            for (int ch : {1, 2})
            for (float gain : {1.0f, 0.9f}) {  // 1: the halfway values tie
                std::vector<uint8_t> want, got(std::size_t(n) * 8);
                daw::EncodeStats a, b;
                plain(l.data(), r.data(), ch, n, fmt, gain, want, a);
                got.resize(daw::encode(l.data(), ch == 2 ? r.data() : nullptr, ch, n, fmt, gain, got.data(), b));
                check(got == want && a.peak == b.peak && a.overs == b.overs && a.noise == b.noise,
                      "encode: same bytes, peak and overs as one sample at a time");
            }
    }

    // Loudness (EBU Tech 3341 / 3342 cases).
    for (int rate : {48000, 44100}) {
        const std::vector<float> a = sine(1000, std::pow(10.0, -23.0 / 20.0), rate, 20);
        double tp = 0;
        const double lufs = meter(a, a, rate, &tp);
        char what[96];
        std::snprintf(what, sizeof what, "1 kHz stereo at -23 dBFS reads -23.0 LUFS at %d Hz (got %.2f)", rate, lufs);
        check(near(lufs, -23.0, 0.1), what);
        check(near(tp, -23.0, 0.2), "true peak of a 1 kHz sine is its peak");
    }
    {
        std::vector<float> a = sine(1000, std::pow(10.0, -20.0 / 20.0), 48000, 20);
        const std::vector<float> b = sine(1000, std::pow(10.0, -30.0 / 20.0), 48000, 20);
        a.insert(a.end(), b.begin(), b.end());
        double lra = 0;
        meter(a, a, 48000, nullptr, &lra);
        char what[64];
        std::snprintf(what, sizeof what, "LRA of -20 then -30 dBFS is 10 LU (got %.2f)", lra);
        check(near(lra, 10.0, 1.0), what);
    }
    {
        // A 12 kHz sine sampled 45 degrees off its peaks: samples at -3 dB, true peak 0 dBTP.
        const std::vector<float> a = sine(12000, 1.0, 48000, 1, 3.14159265358979323846 / 4);
        daw::LoudnessMeter m(48000);
        m.add(a.data(), a.data(), int(a.size()));
        char what[80];
        std::snprintf(what, sizeof what, "true peak finds inter-sample peaks (got %.2f dBTP, sample %.2f)",
                      m.truePeakDb(), m.samplePeakDb());
        check(near(m.samplePeakDb(), -3.01, 0.05) && near(m.truePeakDb(), 0.0, 0.5), what);
    }
    {  // Two full-scale samples at the very end: the midpoint between them is over full scale and the filter still holds it.
        std::vector<float> a(4800, 0.0f);
        a[a.size() - 2] = a[a.size() - 1] = 1.0f;
        daw::LoudnessMeter m(48000);
        m.add(a.data(), a.data(), int(a.size()));
        char what[80];
        std::snprintf(what, sizeof what, "true peak counts the filter's tail (got %.2f dBTP)", m.truePeakDb());
        check(m.truePeakDb() > 0.3 && near(m.samplePeakDb(), 0.0, 1e-6), what);
        const double once = m.truePeakDb();
        check(m.truePeakDb() == once, "reading the true peak changes nothing");
    }
    {
        const std::vector<float> z(48000, 0.0f);
        check(std::isinf(meter(z, z, 48000)), "silence reads -inf LUFS");
    }
    {  // Live loudness (Main while playing) matches the export meter, in 128-frame blocks.
        std::vector<float> a = sine(1000, 0.1, 48000, 6);
        const std::vector<float> loud = sine(1000, 0.5, 48000, 4);
        a.insert(a.end(), loud.begin(), loud.end());
        daw::LiveLoudness live(48000);
        for (std::size_t i = 0; i + 128 <= a.size(); i += 128) live.add(&a[i], &a[i], 128);
        const double whole = meter(a, a, 48000);
        char what[120];
        std::snprintf(what, sizeof what, "live integrated matches the export meter (%.2f vs %.2f LUFS)", live.integrated(), whole);
        check(near(live.integrated(), whole, 0.1), what);
        const std::vector<float> last(loud.end() - 48000 * 3, loud.end());
        const double st = meter(last, last, 48000);
        std::snprintf(what, sizeof what, "live short-term is the last 3 s (%.2f vs %.2f LUFS)", live.shortTerm(), st);
        check(near(live.shortTerm(), st, 0.1), what);
        live.reset();
        check(std::isinf(live.integrated()) && std::isinf(live.truePeakDb()) && std::isfinite(live.shortTerm()),
              "live reset starts integrated and true peak again, short-term goes on");
        live.clear();
        check(std::isinf(live.shortTerm()), "live clear starts everything again");
    }

    {  // Audio To: track 0 plays into bus 1 (with a clip of its own), the bus and track 2 reach the master.
        auto a = sine(440, 0.25, 48000, 0.5);
        daw::Snapshot s;
        s.sources.push_back({a.data(), int64_t(a.size()), 1});
        s.tracks.resize(3);
        s.tracks[0].out = 1;
        s.tracks[0].gain = 0.5f;
        s.tracks[1].gain = 0.5f;
        for (int t = 0; t < 3; ++t) s.clips.push_back(clip(t, 0, int64_t(a.size()), 0));
        const Pass mix = run(s, -1, daw::StemMode::AsHeard);
        const Pass bus = run(s, 1, daw::StemMode::AsHeard);
        const Pass other = run(s, 2, daw::StemMode::AsHeard);
        bool sums = true;
        for (std::size_t i = 0; i < mix.l.size(); ++i)
            if (!near(mix.l[i], bus.l[i] + other.l[i], 1e-6)) sums = false;
        check(sums, "as heard: the bus stem holds its source, and the stems sum to the mix");
        check(near(bus.l[100], 0.5 * (0.5 + 1.0) * a[100], 1e-6), "as heard bus stem: source and bus clips, bus fader");
        const Pass src = run(s, 0, daw::StemMode::ForMixing);
        const Pass busRaw = run(s, 1, daw::StemMode::ForMixing);
        check(near(src.l[100], a[100], 1e-6) && near(busRaw.l[100], a[100], 1e-6),
              "for mixing: each track's own clips at unity, routes ignored");
        // Routing levels: the source and track 2 first, the bus after its source; a bus of the bus one later.
        daw::Snapshot deeper = s;
        deeper.tracks.resize(4);
        deeper.tracks[1].out = 3;
        check(daw::printLevels(daw::exportView(s, -1, daw::StemMode::AsHeard, 1.0f)) == std::vector<int>{0, 1, 0},
              "print levels: a bus prints after the track playing into it");
        check(daw::printLevels(daw::exportView(deeper, -1, daw::StemMode::AsHeard, 1.0f)) == std::vector<int>{0, 1, 0, 2},
              "print levels: 1 + the deepest feeder's level");
    }

    // 48 to 44.1 kHz: length, no delay, flat in the pass band, quiet above 22.05 kHz.
    {
        check(daw::Resampler::outFrames(48000, 48000, 44100) == 44100 && daw::Resampler::outFrames(1, 48000, 44100) == 1 &&
                  daw::Resampler::outFrames(161, 48000, 44100) == 148,
              "resampler: out frames are ceil(in * 147 / 160)");
        auto resample = [](const std::vector<float>& in, int chunk) {
            daw::Resampler rs(48000, 44100, 1);
            std::vector<float> out, tmp(std::size_t(rs.maxOut(chunk)) + 200), dummy(tmp.size());
            for (std::size_t at = 0; at < in.size(); at += std::size_t(chunk)) {
                const int n = int(std::min<std::size_t>(std::size_t(chunk), in.size() - at));
                const int got = rs.process(in.data() + at, nullptr, n, tmp.data(), dummy.data(), int(tmp.size()));
                out.insert(out.end(), tmp.begin(), tmp.begin() + got);
            }
            const int got = rs.flush(tmp.data(), dummy.data(), int(tmp.size()));
            out.insert(out.end(), tmp.begin(), tmp.begin() + got);
            return out;
        };
        const double pi = 3.14159265358979323846;
        auto sine = [&](double hz, int frames) {
            std::vector<float> v(static_cast<std::size_t>(frames));
            for (int i = 0; i < frames; ++i) v[std::size_t(i)] = float(0.5 * std::sin(2 * pi * hz * i / 48000.0));
            return v;
        };
        for (double hz : {1000.0, 15000.0, 19500.0}) {
            const std::vector<float> out = resample(sine(hz, 48000), 4096);
            double err = 0;
            for (int n = 200; n < 44100 - 200; ++n)
                err = std::max(err, std::fabs(out[std::size_t(n)] - 0.5 * std::sin(2 * pi * hz * n / 44100.0)));
            char what[96];
            std::snprintf(what, sizeof what, "resampler: %.0f Hz comes out in time and level (error %.1e)", hz, err);
            check(out.size() == 44100 && err < 2e-3, what);
        }
        {
            const std::vector<float> out = resample(sine(23000.0, 48000), 4096);
            double sum = 0;
            for (int n = 200; n < 44100 - 200; ++n) sum += double(out[std::size_t(n)]) * out[std::size_t(n)];
            const double db = 10 * std::log10(sum / (44100 - 400) / 0.125);  // vs the input's power
            char what[96];
            std::snprintf(what, sizeof what, "resampler: 23 kHz (above 22.05) is filtered out (%.0f dB)", db);
            check(db < -70, what);
        }
        {
            const std::vector<float> in = sine(440.0, 20000);
            const std::vector<float> a = resample(in, 20000), b = resample(in, 333);
            bool same = a.size() == b.size();
            for (std::size_t i = 0; same && i < a.size(); ++i) same = a[i] == b[i];
            check(same, "resampler: the same output in one chunk or many");
        }
    }

    // 16-bit: triangular dither of +-1 LSB, no offset, clamped at full scale.
    {
        std::vector<float> zero(10000, 0.0f), quarter(10000, 0.25f), loud(4, 1.5f);
        std::vector<uint8_t> out(20000);
        daw::EncodeStats st;
        daw::encode(zero.data(), nullptr, 1, 10000, daw::SampleFormat::Int16, 1.0f, out.data(), st);
        auto at = [&](int i) { return int16_t(uint16_t(out[std::size_t(2 * i)]) | uint16_t(out[std::size_t(2 * i + 1)]) << 8); };
        bool small = true, varies = false;
        double sum = 0;
        for (int i = 0; i < 10000; ++i) {
            small = small && std::abs(at(i)) <= 1;
            varies = varies || at(i) != 0;
            sum += at(i);
        }
        check(small && varies && std::fabs(sum / 10000) < 0.05, "16-bit: silence dithers within +-1 LSB around 0");
        daw::encode(quarter.data(), nullptr, 1, 10000, daw::SampleFormat::Int16, 1.0f, out.data(), st);
        sum = 0;
        for (int i = 0; i < 10000; ++i) sum += at(i);
        check(std::fabs(sum / 10000 - 8192) < 0.05, "16-bit: a level keeps its value on average");
        daw::EncodeStats loudSt;
        daw::encode(loud.data(), nullptr, 1, 4, daw::SampleFormat::Int16, 1.0f, out.data(), loudSt);
        check(at(0) == 32767 && loudSt.overs == 4, "16-bit: overs clamp at full scale and are counted");
        uint8_t hdr[daw::kWavHeaderMax];
        const int len = daw::wavHeader(hdr, 2, 44100, daw::SampleFormat::Int16, 100);
        check(len == 44 && hdr[34] == 16 && hdr[32] == 4 && hdr[24] == 0x44 && hdr[25] == 0xAC, "16-bit WAV header: 44.1 kHz, 16 bits, 4-byte frames");
    }

    if (failures) return 1;
    std::printf("export_test: all checks passed\n");
    return 0;
}
