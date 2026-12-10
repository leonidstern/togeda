// Media library tests: hashing, decoding (WAV with BWF, AIFF, FLAC), peaks,
// rate conversion, Opus proxies, FLAC takes, latency calibration and the shared FFT.
#include <algorithm>
#include <cmath>
#include <complex>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <random>
#include <string>
#include <tuple>
#include <vector>

#include "daw/fft.h"
#include "daw/media.h"
#include "daw/median.h"

using namespace daw::media;

namespace {

int failures = 0;

void check(bool ok, const char* what) {
    if (!ok) {
        std::printf("FAIL: %s\n", what);
        ++failures;
    }
}

constexpr double kPi = 3.14159265358979323846;

void le(std::vector<uint8_t>& o, uint64_t v, int n) {
    for (int i = 0; i < n; ++i) o.push_back(uint8_t(v >> (8 * i)));
}
void be(std::vector<uint8_t>& o, uint64_t v, int n) {
    for (int i = n - 1; i >= 0; --i) o.push_back(uint8_t(v >> (8 * i)));
}

// 24-bit PCM WAV, optionally with a bext chunk carrying a time reference.
std::vector<uint8_t> wav24(const std::vector<int32_t>& s, uint32_t ch, uint32_t rate,
                           int64_t timeRef = -1) {
    std::vector<uint8_t> o;
    o.insert(o.end(), {'R', 'I', 'F', 'F', 0, 0, 0, 0, 'W', 'A', 'V', 'E'});
    o.insert(o.end(), {'f', 'm', 't', ' '});
    le(o, 16, 4);
    le(o, 1, 2);
    le(o, ch, 2);
    le(o, rate, 4);
    le(o, rate * ch * 3, 4);
    le(o, ch * 3, 2);
    le(o, 24, 2);
    if (timeRef >= 0) {
        o.insert(o.end(), {'b', 'e', 'x', 't'});
        le(o, 602, 4);
        size_t at = o.size();
        o.resize(at + 602, 0);
        // TimeReferenceLow/High follow Description(256), Originator(32),
        // OriginatorReference(32), OriginationDate(10), OriginationTime(8).
        for (int i = 0; i < 8; ++i) o[at + 338 + i] = uint8_t(uint64_t(timeRef) >> (8 * i));
    }
    o.insert(o.end(), {'d', 'a', 't', 'a'});
    le(o, s.size() * 3, 4);
    for (int32_t v : s) le(o, uint32_t(v), 3);
    uint32_t riff = uint32_t(o.size() - 8);
    for (int i = 0; i < 4; ++i) o[4 + i] = uint8_t(riff >> (8 * i));
    return o;
}

// 16-bit AIFF. The sample rate is an 80-bit extended float.
std::vector<uint8_t> aiff16(const std::vector<int16_t>& s, uint32_t ch, uint32_t rate) {
    std::vector<uint8_t> o;
    o.insert(o.end(), {'F', 'O', 'R', 'M', 0, 0, 0, 0, 'A', 'I', 'F', 'F'});
    o.insert(o.end(), {'C', 'O', 'M', 'M'});
    be(o, 18, 4);
    be(o, ch, 2);
    be(o, s.size() / ch, 4);
    be(o, 16, 2);
    int exp = 0;
    double m = std::frexp(double(rate), &exp);  // rate = m * 2^exp, 0.5 <= m < 1
    be(o, uint64_t(16383 + exp - 1), 2);
    be(o, uint64_t(std::ldexp(m, 64)), 8);
    o.insert(o.end(), {'S', 'S', 'N', 'D'});
    be(o, 8 + s.size() * 2, 4);
    be(o, 0, 4);
    be(o, 0, 4);
    for (int16_t v : s) be(o, uint16_t(v), 2);
    uint32_t form = uint32_t(o.size() - 8);
    for (int i = 0; i < 4; ++i) o[4 + i] = uint8_t(form >> (24 - 8 * i));
    return o;
}

std::vector<float> decodeAll(const std::vector<uint8_t>& file, AudioInfo& info,
                             std::string& error) {
    MemoryReader r(file.data(), file.size());
    auto dec = Decoder::open(r, error);
    if (!dec) return {};
    info = dec->info();
    std::vector<float> out(size_t(info.frames) * info.channels);
    size_t got = dec->read(out.data(), size_t(info.frames));
    out.resize(got * info.channels);
    return out;
}

void testSha256() {
    auto h = [](const std::string& s) {
        Sha256 sha;
        sha.update(s.data(), s.size());
        return Sha256::hex(sha.finish());
    };
    check(h("") == "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "sha empty");
    check(h("abc") == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", "sha abc");
    // One million 'a' in uneven chunks exercises the buffering.
    Sha256 sha;
    std::string chunk(997, 'a');
    size_t left = 1000000;
    while (left) {
        size_t n = std::min(left, chunk.size());
        sha.update(chunk.data(), n);
        left -= n;
    }
    check(Sha256::hex(sha.finish()) ==
              "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
          "sha million a");

    // Odd lengths around the block size, whole and split, bytes (i * 7 + n).
    struct Known { size_t n; const char* hex; };
    const Known known[] = {
        {0, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"},
        {1, "4bf5122f344554c53bde2ebb8cd2b7e3d1600ad631c385a5d7cce23c7785459a"},
        {55, "81afe5b788dc2ce138ff83d9b20164db75a94d75d2b2432eea4a0ef605088c72"},
        {56, "2aba54f0ac632420a2b502431408866e40e1d5e430df4cd822642c78ab2eb9c1"},
        {63, "733d3d4ee79ee67145bf73da13588f6f235d37414fc64b14a2f00f1762792f5e"},
        {64, "79322907b3e9d013d7dc2c2f256674dbf733045cde01df3539271c6f5605feb8"},
        {65, "d85c007c6eb440f085afa2b84f6f2bce4658b240e9f62cb1364bf0485a57e720"},
        {119, "6c87eedf096b345de205b702e5223b73b447a3207791ded3ea007ba15ed6736e"},
        {128, "489d55fea9a73af36b6dd0be7b4117d8e5683386d39544e8a44c99a87f368707"},
        {1000000, "9b94f0c6efa8633610bef496c2c4ab30f57066f3678a49318f778077e998fc51"},
    };
    for (const auto& k : known) {
        std::vector<uint8_t> d(k.n);
        for (size_t i = 0; i < k.n; ++i) d[i] = uint8_t(i * 7 + k.n);
        Sha256 whole;
        whole.update(d.data(), d.size());
        check(Sha256::hex(whole.finish()) == k.hex, "sha length whole");
        for (size_t cut : {size_t(1), size_t(33), size_t(64), size_t(100)}) {
            if (cut > k.n) continue;
            Sha256 split;
            split.update(d.data(), cut);
            split.update(d.data() + cut, k.n - cut);
            check(Sha256::hex(split.finish()) == k.hex, "sha length split");
        }
    }
}

void testWavAndBwf() {
    std::vector<int32_t> s;
    for (int i = 0; i < 4800; ++i) {
        s.push_back(int32_t(std::lround(std::sin(i * 0.05) * 8000000)));
        s.push_back(-s.back());
    }
    auto file = wav24(s, 2, 48000, 96000);
    AudioInfo info;
    std::string err;
    auto pcm = decodeAll(file, info, err);
    check(err.empty() && info.format == Format::Wav, "wav opens");
    check(info.rate == 48000 && info.channels == 2 && info.frames == 4800 && info.bits == 24,
          "wav info");
    check(info.bwfTimeRef == 96000, "bwf time reference (ENG-55)");
    bool exact = pcm.size() == s.size();
    for (size_t i = 0; exact && i < s.size(); ++i) exact = toPcm24(pcm[i]) == s[i];
    check(exact, "wav 24-bit decodes exactly");
}

void testAiff() {
    std::vector<int16_t> s;
    for (int i = 0; i < 4410; ++i) s.push_back(int16_t(i * 7));
    auto file = aiff16(s, 1, 44100);
    AudioInfo info;
    std::string err;
    auto pcm = decodeAll(file, info, err);
    check(info.format == Format::Aiff && info.rate == 44100 && info.frames == 4410, "aiff info");
    check(pcm.size() == s.size() && std::lround(pcm[100] * 32768) == s[100], "aiff samples");
}

// Files Ableton's manual warns about: 32-bit integer WAV decodes; a WAV or AIFF whose header claims more than the
// file holds (a damaged or cut-off copy, an AIFF that says it is over 2 GB) opens or is refused, never crashes, and
// decodes no more than is there.
void testOddFiles() {
    std::vector<uint8_t> o;
    o.insert(o.end(), {'R', 'I', 'F', 'F', 0, 0, 0, 0, 'W', 'A', 'V', 'E', 'f', 'm', 't', ' '});
    le(o, 16, 4);
    le(o, 1, 2);
    le(o, 1, 2);
    le(o, 48000, 4);
    le(o, 48000 * 4, 4);
    le(o, 4, 2);
    le(o, 32, 2);
    o.insert(o.end(), {'d', 'a', 't', 'a'});
    le(o, 4 * 4, 4);
    for (int32_t v : {0, INT32_MAX, INT32_MIN, 1 << 30}) le(o, uint32_t(v), 4);
    uint32_t riff = uint32_t(o.size() - 8);
    for (int i = 0; i < 4; ++i) o[4 + i] = uint8_t(riff >> (8 * i));
    AudioInfo info;
    std::string err;
    auto pcm = decodeAll(o, info, err);
    check(info.frames == 4 && pcm.size() == 4 && std::fabs(pcm[1] - 1.0f) < 1e-6f && std::fabs(pcm[2] + 1.0f) < 1e-6f &&
              std::fabs(pcm[3] - 0.5f) < 1e-6f, "wav 32-bit integer decodes");

    // A WAV whose data chunk says 3 GB, holding 8 bytes.
    std::vector<uint8_t> w = wav24({1, 2}, 1, 48000);
    for (int i = 0; i < 4; ++i) w[w.size() - 6 - 4 + i] = uint8_t(uint32_t(3000000000u) >> (8 * i));
    {
        MemoryReader r(w.data(), w.size());
        std::string e2;
        auto d = Decoder::open(r, e2);
        std::vector<float> buf(4096);
        size_t got = d ? d->read(buf.data(), 4096) : 0;
        check(!d || got <= 2, "a wav that claims more than it holds reads only what is there");
    }
    // An AIFF whose SSND chunk says it is over 2 GB, holding a few frames.
    std::vector<int16_t> s(64, 100);
    std::vector<uint8_t> a = aiff16(s, 1, 44100);
    for (size_t i = 12; i + 8 <= a.size(); ++i)
        if (!std::memcmp(&a[i], "SSND", 4)) {
            const uint32_t big = 0x90000000u;
            for (int k = 0; k < 4; ++k) a[i + 4 + k] = uint8_t(big >> (8 * (3 - k)));
            break;
        }
    {
        MemoryReader r(a.data(), a.size());
        std::string e2;
        auto d = Decoder::open(r, e2);
        std::vector<float> buf(4096);
        size_t got = d ? d->read(buf.data(), 4096) : 0;
        check(!d || got <= 64, "an aiff that claims over 2 GB reads only what is there");
    }
}

void testRejects() {
    std::vector<uint8_t> junk(100, 7);
    MemoryReader r(junk.data(), junk.size());
    std::string err;
    check(!Decoder::open(r, err) && err == "unsupported format", "junk is refused");
}

void testFlacRoundTrip() {
    const uint32_t rate = 48000;
    std::vector<float> take(rate * 2);
    std::mt19937 rng(1);
    std::normal_distribution<float> noise(0, 0.01f);
    for (size_t i = 0; i < take.size(); ++i)
        take[i] = 0.5f * float(std::sin(2 * kPi * 440 * i / rate)) + noise(rng);
    take[10] = 1.5f;  // clips to full scale
    FlacEncoder enc(rate, 1);
    for (size_t i = 0; i < take.size(); i += 4096)
        enc.add(take.data() + i, std::min<size_t>(4096, take.size() - i));
    std::string err;
    auto flac = enc.finish(err);
    check(!flac.empty(), "flac encodes with verify on");
    AudioInfo info;
    auto pcm = decodeAll(flac, info, err);
    check(info.format == Format::Flac && info.bits == 24 && info.frames == take.size(),
          "flac info");
    bool exact = pcm.size() == take.size();
    for (size_t i = 0; exact && i < take.size(); ++i) exact = toPcm24(pcm[i]) == toPcm24(take[i]);
    check(exact, "flac decodes to the 24-bit quantized take (ENG-80)");
}

void testPeaks() {
    // 1 channel, 100,000 frames: a ramp from -1 to 1.
    const size_t n = 100000;
    std::vector<float> s(n);
    for (size_t i = 0; i < n; ++i) s[i] = -1.0f + 2.0f * float(i) / float(n - 1);
    PeakBuilder pb(1);
    pb.add(s.data(), 777);
    pb.add(s.data() + 777, n - 777);
    auto p = pb.finish(48000);
    check(std::memcmp(p.data(), "PKS1", 4) == 0, "peaks magic");
    auto u32 = [&](size_t at) {
        return uint32_t(p[at]) | uint32_t(p[at + 1]) << 8 | uint32_t(p[at + 2]) << 16 |
               uint32_t(p[at + 3]) << 24;
    };
    check(u32(4) == 48000 && u32(8) == 1 && u32(12) == n && u32(20) == 4, "peaks header");
    size_t counts[4], total = 0;
    for (int l = 0; l < 4; ++l) {
        check(u32(24 + l * 8) == kPeakLevels[l], "peaks level size");
        counts[l] = u32(28 + l * 8);
        check(counts[l] == (n + kPeakLevels[l] - 1) / kPeakLevels[l], "peaks count");
        total += counts[l] * 2;
    }
    check(p.size() == 56 + total, "peaks file size");
    // First level-0 peak covers frames 0..63; last level-3 peak reaches +1.
    check(int8_t(p[56]) == -127 && int8_t(p[57]) == std::ceil(s[63] * 127), "peak 0 values");
    check(int8_t(p.back()) == 127, "coarsest level reaches the end");
}

// PeakBuilder (NEON for mono and stereo) gives the same file as the plain loop it replaced, NaNs and odd chunks too.
void testPeaksSameAsPlain() {
    std::mt19937 rng(7);
    std::uniform_real_distribution<float> u(-1.2f, 1.2f);
    for (uint32_t ch : {1u, 2u, 3u}) {
        const size_t n = 50000;
        std::vector<float> s(n * ch);
        for (size_t i = 0; i < s.size(); ++i) s[i] = (i % 997 == 5) ? NAN : (i % 1500 < 3 ? -0.0f : u(rng));
        // The plain loop, as peaks.cpp had it.
        std::vector<float> lo(ch, 1.0f), hi(ch, -1.0f);
        std::vector<int8_t> want;
        uint32_t in = 0;
        auto close = [&] {
            for (uint32_t c = 0; c < ch; ++c) {
                float l = std::isnan(lo[c]) ? 0.0f : lo[c], h = std::isnan(hi[c]) ? 0.0f : hi[c];
                want.push_back(int8_t(std::clamp(std::floor(l * 127.0f), -127.0f, 127.0f)));
                want.push_back(int8_t(std::clamp(std::ceil(h * 127.0f), -127.0f, 127.0f)));
                lo[c] = 1.0f, hi[c] = -1.0f;
            }
            in = 0;
        };
        for (size_t f = 0; f < n; ++f) {
            for (uint32_t c = 0; c < ch; ++c) lo[c] = std::min(lo[c], s[f * ch + c]), hi[c] = std::max(hi[c], s[f * ch + c]);
            if (++in == kPeakLevels[0]) close();
        }
        if (in) close();
        PeakBuilder pb(ch);
        for (size_t at = 0, step = 1; at < n; at += step, step = step * 3 % 701 + 1) pb.add(s.data() + at * ch, std::min(step, n - at));
        const auto p = pb.finish(48000);
        const size_t level0 = 24 + kPeakLevels.size() * 8;
        check(p.size() >= level0 + want.size() && std::memcmp(p.data() + level0, want.data(), want.size()) == 0,
              ch == 1 ? "peaks: mono same as the plain loop" : ch == 2 ? "peaks: stereo same as the plain loop" : "peaks: 3 channels same as the plain loop");
    }
}

double sineError(const std::vector<float>& out, uint32_t rate, double freq, size_t from,
                 size_t to) {
    double err = 0;
    for (size_t i = from; i < to; ++i)
        err = std::max(err, std::abs(out[i] - 0.5 * std::sin(2 * kPi * freq * i / rate)));
    return err;
}

void testResampler() {
    const uint32_t from = 44100, to = 48000;
    std::vector<float> in(from);
    for (size_t i = 0; i < in.size(); ++i) in[i] = float(0.5 * std::sin(2 * kPi * 1000 * i / from));
    Resampler rs(from, to, 1);
    std::vector<float> out;
    for (size_t i = 0; i < in.size(); i += 1000)
        rs.process(in.data() + i, std::min<size_t>(1000, in.size() - i), out);
    rs.flush(out);
    check(out.size() == Resampler::outputFrames(in.size(), from, to) && out.size() == 48000,
          "resampled length");
    // Away from the edges the output is the same sine at the new rate, with no delay.
    double err = sineError(out, to, 1000, 1000, 47000);
    check(err < 1e-3, "44.1 to 48 kHz error below -66 dB, aligned");
    Resampler down(48000, 44100, 1);
    std::vector<float> back;
    down.process(out.data(), out.size(), back);
    down.flush(back);
    check(back.size() == 44100 && sineError(back, 44100, 1000, 1000, 43000) < 2e-3,
          "48 to 44.1 kHz round trip");
}

void testProxy() {
    const uint32_t rate = 44100;
    std::vector<float> st(size_t(rate) * 2 * 2);  // 2 s stereo
    for (size_t i = 0; i < st.size() / 2; ++i) {
        st[i * 2] = float(0.5 * std::sin(2 * kPi * 440 * i / rate));
        st[i * 2 + 1] = float(0.3 * std::sin(2 * kPi * 660 * i / rate));
    }
    ProxyEncoder enc(rate, 2);
    enc.add(st.data(), st.size() / 2);
    auto file = enc.finish();
    check(file.size() > 32 && std::memcmp(file.data(), "OPX1", 4) == 0, "proxy encodes");
    // 160 kbps stereo for 2 s is about 40 KB.
    check(file.size() > 30000 && file.size() < 50000, "proxy bitrate near 160 kbps");
    uint32_t ch = 0;
    std::vector<float> pcm;
    check(decodeProxy(file.data(), file.size(), ch, pcm) && ch == 2, "proxy decodes");
    check(pcm.size() == 2 * Resampler::outputFrames(st.size() / 2, rate, 48000),
          "proxy length at 48 kHz");
    // Aligned with the source: best match of the left channel at lag 0.
    auto corr = [&](int lag) {
        double c = 0;
        for (size_t i = 4800; i < 4800 + 9600; ++i)
            c += pcm[(i + lag) * 2] * 0.5 * std::sin(2 * kPi * 440 * double(i) / 48000);
        return c;
    };
    double best = corr(0);
    bool aligned = true;
    for (int lag = -20; lag <= 20; ++lag)
        if (lag && corr(lag) > best) aligned = false;
    check(aligned, "proxy lines up with the source (ENG-128)");

    // Four channels: one mono stream per channel.
    std::vector<float> quad(48000 * 4);
    for (size_t i = 0; i < 48000; ++i)
        for (int c = 0; c < 4; ++c) quad[i * 4 + c] = float(0.1 * (c + 1) * std::sin(i * 0.03));
    ProxyEncoder q(48000, 4);
    q.add(quad.data(), 48000);
    auto qf = q.finish();
    check(decodeProxy(qf.data(), qf.size(), ch, pcm) && ch == 4 && pcm.size() == quad.size(),
          "4-channel proxy");
    check(std::abs(pcm[24000 * 4 + 3] - quad[24000 * 4 + 3]) < 0.02, "4-channel proxy content");
}

void testCalibration() {
    const uint32_t rate = 48000;
    auto sig = calibrationSignal(rate);
    check(sig.size() == size_t(rate * 8.5), "calibration signal is 8.5 s");
    // Loopback with 12.34 ms of round trip, some gain loss and noise.
    const double delay = 592.3;  // frames
    std::vector<float> rec(sig.size());
    std::mt19937 rng(2);
    std::normal_distribution<float> noise(0, 0.003f);
    for (size_t i = 0; i < rec.size(); ++i) {
        double t = double(i) - delay;
        float v = 0;
        if (t >= 0) {  // a negative double to size_t is undefined (UBSan)
            size_t k = size_t(std::floor(t));
            double f = t - std::floor(t);
            if (k + 1 < sig.size()) v = float((1 - f) * sig[k] + f * sig[k + 1]);
        }
        rec[i] = 0.3f * v + noise(rng);
    }
    auto c = calibrate(rec.data(), rec.size(), rate);
    check(c.status == Calibration::Ok, "loopback calibrates");
    check(std::abs(c.latencyFrames - delay) < 0.5, "calibrated latency within half a frame");
    check(c.spreadMs < 0.1, "three sweeps agree");

    std::vector<float> silence(sig.size());
    for (auto& v : silence) v = noise(rng);
    check(calibrate(silence.data(), silence.size(), rate).status == Calibration::NoSignal,
          "no cable gives no signal");
}


// Warped clips: the right length, the pitch kept, and a hit lands where the
// warp map puts it.
void testWarp() {
    const uint32_t rate = 48000;
    const size_t n = rate * 2;  // 2 s stereo: 440 Hz left, 660 Hz right, a burst at 1.0 s
    std::vector<float> src(n * 2);
    std::mt19937 rng(3);
    std::uniform_real_distribution<float> u(-1, 1);
    for (size_t i = 0; i < n; ++i) {
        src[i * 2] = 0.3f * float(std::sin(2 * kPi * 440 * double(i) / rate));
        src[i * 2 + 1] = 0.3f * float(std::sin(2 * kPi * 660 * double(i) / rate));
    }
    auto addBurst = [&](std::vector<float>& v, size_t at) {
        for (size_t i = 0; i < 480; ++i) v[(at + i) * 2] += 0.6f * u(rng);
    };
    addBurst(src, rate);

    // Upward zero crossings per second on the left channel over [a, b).
    auto hz = [&](const std::vector<float>& v, size_t a, size_t b) {
        int c = 0;
        for (size_t i = a + 1; i < b; ++i) c += v[(i - 1) * 2] < 0 && v[i * 2] >= 0;
        return double(c) * rate / double(b - a);
    };
    // First frame from `from` louder than the sine alone can be: the burst.
    auto onset = [&](const std::vector<float>& v, size_t from) {
        for (size_t i = from; i < v.size() / 2; ++i)
            if (std::abs(v[i * 2]) > 0.45f) return i;
        return size_t(0);
    };

    // 1.25x slower over the whole file.
    auto slow = renderWarp(src.data(), n, 2, rate, {{0, 0}, {n * 1.25, double(n)}});
    check(slow.size() == size_t(n * 1.25) * 2, "warp: output length follows the map");
    check(std::abs(hz(slow, rate / 4, rate) - 440) < 3, "warp: pitch kept when slowed");
    const double hit = double(onset(slow, rate / 2)) / rate;
    check(std::abs(hit - 1.25) < 0.012, "warp: hit at 1.0 s lands at 1.25 s");

    // Two segments: the first second plays 2x faster, the next at normal
    // speed, and the map starts half a second into the file.
    auto two = renderWarp(src.data(), n, 2, rate,
                          {{1000, rate * 0.5}, {1000 + rate * 0.25, rate * 1.0}, {1000 + rate * 1.25, rate * 2.0}});
    check(two.size() == size_t(rate * 1.25) * 2, "warp: two segments, right length");
    const double hit2 = double(onset(two, rate / 10)) / rate;
    check(std::abs(hit2 - 0.25) < 0.012, "warp: hit follows the segment boundary");
    check(std::abs(hz(two, rate / 2, rate) - 440) < 3, "warp: second segment keeps pitch");

    check(renderWarp(src.data(), n, 2, rate, {{0, 0}}).empty(), "warp: one point is refused");
    check(renderWarp(src.data(), n, 2, rate, {{10, 0}, {5, 100}}).empty(), "warp: backwards map is refused");
}

// Straight warp at the project tempo: Complex keeps the pitch, Re-Pitch moves
// it with the speed, both put a hit where the speed says, and renders repeat
// exactly (export must match playback).
void testSpeed() {
    const uint32_t rate = 48000;
    const size_t n = rate * 2;  // 2 s: 440 Hz left, 660 Hz right, a burst at 1.0 s
    std::vector<float> src(n * 2);
    std::mt19937 rng(5);
    std::uniform_real_distribution<float> u(-1, 1);
    for (size_t i = 0; i < n; ++i) {
        src[i * 2] = 0.3f * float(std::sin(2 * kPi * 440 * double(i) / rate));
        src[i * 2 + 1] = 0.3f * float(std::sin(2 * kPi * 660 * double(i) / rate));
    }
    for (size_t i = 0; i < 480; ++i) src[(rate + i) * 2] += 0.6f * u(rng);
    auto hz = [&](const std::vector<float>& v, size_t a, size_t b) {
        int c = 0;
        for (size_t i = a + 1; i < b; ++i) c += v[(i - 1) * 2] < 0 && v[i * 2] >= 0;
        return double(c) * rate / double(b - a);
    };
    auto onset = [&](const std::vector<float>& v, size_t from) {
        for (size_t i = from; i < v.size() / 2; ++i)
            if (std::abs(v[i * 2]) > 0.45f) return i;
        return size_t(0);
    };

    // A 96 BPM loop in a 120 BPM project: 1.25 source frames per output frame.
    auto complex = renderSpeed(src.data(), n, 2, rate, 1.25, WarpMode::Complex);
    check(complex.size() == size_t(std::ceil(n / 1.25)) * 2, "speed: complex length is source / speed");
    check(std::abs(hz(complex, rate / 10, rate / 2) - 440) < 3, "speed: complex keeps the pitch");
    check(std::abs(double(onset(complex, rate / 2)) / rate - 0.8) < 0.012, "speed: complex hit at 1.0 s lands at 0.8 s");
    check(complex == renderSpeed(src.data(), n, 2, rate, 1.25, WarpMode::Complex), "speed: complex renders repeat exactly");

    auto tape = renderSpeed(src.data(), n, 2, rate, 1.25, WarpMode::Repitch);
    check(tape.size() == complex.size(), "speed: re-pitch length is source / speed");
    check(std::abs(hz(tape, rate / 10, rate / 2) - 550) < 3, "speed: re-pitch raises the pitch with the speed");
    check(std::abs(double(onset(tape, rate / 2)) / rate - 0.8) < 0.002, "speed: re-pitch hit lands at 0.8 s");

    // Slower than the source: no aliasing worries, and the hit moves later.
    auto slow = renderSpeed(src.data(), n, 2, rate, 0.8, WarpMode::Repitch);
    check(std::abs(double(onset(slow, rate)) / rate - 1.25) < 0.002, "speed: slow re-pitch hit lands at 1.25 s");

    // At speed 1 re-pitch is the source (the sines; the burst's top octave is filtered).
    auto same = renderSpeed(src.data(), n, 2, rate, 1.0, WarpMode::Repitch);
    float worst = 0;
    for (size_t i = 100 * 2; i < (rate - 100) * 2; ++i) worst = std::max(worst, std::abs(same[i] - src[i]));
    check(same.size() == src.size() && worst < 1e-3f, "speed: re-pitch at speed 1 is the source");

    check(renderSpeed(src.data(), n, 2, rate, 9, WarpMode::Complex).empty(), "speed: over 8x is refused");
    check(renderSpeed(src.data(), n, 2, rate, 0, WarpMode::Repitch).empty(), "speed: zero is refused");
}

// Warp markers, Beats, Transpose and Formants (warping step 2).
void testClip() {
    const uint32_t rate = 48000;
    const size_t n = rate * 2;
    // A drum-like loop: a click every 0.25 s (alternating loud and soft), on
    // a quiet 440 Hz tone, stereo.
    std::vector<float> src(n * 2);
    std::mt19937 rng(9);
    std::uniform_real_distribution<float> u(-1, 1);
    std::vector<size_t> hits;
    // (The tone fades in over 100 ms, so its own start is no transient.)
    for (size_t i = 0; i < n; ++i)
        src[i * 2] = src[i * 2 + 1] = 0.05f * float(std::min(1.0, double(i) / (rate / 10)) * std::sin(2 * kPi * 440 * double(i) / rate));
    for (size_t k = 0; k < 8; ++k) {
        const size_t at = k * rate / 4 + 1000;
        hits.push_back(at);
        for (size_t i = 0; i < 2400 && at + i < n; ++i) {
            const float v = (k % 2 ? 0.4f : 0.8f) * u(rng) * float(std::exp(-double(i) / 400));
            src[(at + i) * 2] += v;
            src[(at + i) * 2 + 1] += v;
        }
    }
    auto loud = [&](const std::vector<float>& v, size_t from, float over) {
        for (size_t i = from; i < v.size() / 2; ++i)
            if (std::abs(v[i * 2]) > over) return i;
        return size_t(0);
    };

    // Transients: every click within 1.5 ms before its start, none extra.
    auto on = findOnsets(src.data(), n, 2, rate);
    bool near = on.size() == hits.size();
    for (size_t k = 0; near && k < hits.size(); ++k) near = on[k] <= hits[k] && hits[k] - on[k] < rate * 15 / 10000;
    check(near, "onsets: each click found just before it starts");
    // A ringing 55 Hz kick every half second: one transient each, none on its waves.
    std::vector<float> kicks(n * 2);
    for (size_t k = 0; k < 4; ++k)
        for (size_t i = 0; i < 24000; ++i) {
            const float v = 0.8f * float(std::sin(2 * kPi * 55 * double(i) / rate) * std::exp(-double(i) / 2500));
            kicks[(k * rate / 2 + i) * 2] = kicks[(k * rate / 2 + i) * 2 + 1] = v;
        }
    auto kon = findOnsets(kicks.data(), n, 2, rate);
    bool one = kon.size() == 4;
    for (size_t k = 0; one && k < 4; ++k) one = std::llabs(int64_t(kon[k]) - int64_t(k * rate / 2)) < int64_t(rate / 500);
    check(one, "onsets: a ringing kick is one transient, within 2 ms of its start");
    // The same kicks, each starting 3 frames before a hop ends (quantize test 2026-10-28: missed).
    std::vector<float> late(n * 2);
    std::vector<size_t> lateAt;
    for (size_t k = 0; k < 4; ++k) {
        const size_t at = (190 * k + 1) * 128 - 3;
        lateAt.push_back(at);
        for (size_t i = 0; i < 24000 && at + i < n; ++i)
            late[(at + i) * 2] = late[(at + i) * 2 + 1] = 0.8f * float(std::sin(2 * kPi * 55 * double(i) / rate) * std::exp(-double(i) / 2500));
    }
    auto lon = findOnsets(late.data(), n, 2, rate);
    bool all = lon.size() == 4;
    for (size_t k = 0; all && k < 4; ++k) all = std::llabs(int64_t(lon[k]) - int64_t(lateAt[k])) < int64_t(rate / 500);
    check(all, "onsets: a kick starting at the end of a hop after silence is found");
    std::vector<float> pad(n * 2);
    for (size_t i = 0; i < n; ++i) pad[i * 2] = pad[i * 2 + 1] = 0.3f * float(std::sin(2 * kPi * 220 * double(i) / rate));
    check(findOnsets(pad.data(), n, 2, rate).size() <= 1, "onsets: a steady tone has no transients after its start");

    // Markers: the first half second plays as it is, the rest twice as fast.
    // The click at source 1.0 s (+1000 frames) lands at 0.5 + 0.25 s (+500).
    const std::vector<WarpPoint> map{{0, 0}, {double(rate / 2), double(rate / 2)}, {double(rate / 2 + (n - rate / 2) / 2), double(n)}};
    const size_t want = rate / 2 + rate / 4 + 500, len = rate / 2 + (n - rate / 2) / 2;
    for (auto [mode, name, tol] : {std::tuple{WarpMode::Complex, "complex", 600}, {WarpMode::Repitch, "re-pitch", 60},
                                   {WarpMode::Beats, "beats", 60}}) {
        auto out = renderClip(src.data(), n, 2, rate, map, {mode});
        const size_t got = loud(out, want - 2000, 0.3f);
        check(out.size() == len * 2, (std::string("markers: ") + name + " length follows the map").c_str());
        check(std::llabs(int64_t(got) - int64_t(want)) < tol, (std::string("markers: ") + name + " hit lands where the markers put it").c_str());
        check(std::llabs(int64_t(loud(out, 0, 0.3f)) - 1000) < tol, (std::string("markers: ") + name + " first half untouched in time").c_str());
    }

    // Beats at the source's own speed is the source, sample for sample.
    auto same = renderClip(src.data(), n, 2, rate, {{0, 0}, {double(n), double(n)}}, {WarpMode::Beats});
    check(same == src, "beats: at speed 1 it is the source");
    // Slower: each click starts on its new place and keeps its sharp attack.
    auto slow = renderClip(src.data(), n, 2, rate, {{0, 0}, {n * 1.5, double(n)}}, {WarpMode::Beats});
    bool sharp = true;
    for (size_t k = 0; k < hits.size(); ++k) {
        const size_t at = size_t(double(on[k]) * 1.5);
        float before = 0, after = 0;
        for (size_t i = at - 200; i < at; ++i) before = std::max(before, std::abs(slow[i * 2]));
        for (size_t i = at + 48; i < at + 248; ++i) after = std::max(after, std::abs(slow[i * 2]));
        sharp = sharp && after > 0.25f && before < 0.1f;
    }
    check(sharp, "beats: slowed down, each click starts on its warped place");
    check(slow == renderClip(src.data(), n, 2, rate, {{0, 0}, {n * 1.5, double(n)}}, {WarpMode::Beats}), "beats: renders repeat exactly");

    // Transpose: a 440 Hz tone up an octave at the same speed (Complex, and Beats by resampling slices).
    auto hz = [&](const std::vector<float>& v, size_t a, size_t b) {
        int c = 0;
        for (size_t i = a + 1; i < b; ++i) c += v[(i - 1) * 2] < 0 && v[i * 2] >= 0;
        return double(c) * rate / double(b - a);
    };
    std::vector<float> tone(n * 2);
    for (size_t i = 0; i < n; ++i) tone[i * 2] = tone[i * 2 + 1] = 0.3f * float(std::sin(2 * kPi * 440 * double(i) / rate));
    const std::vector<WarpPoint> flat{{0, 0}, {double(n), double(n)}};
    auto up = renderClip(tone.data(), n, 2, rate, flat, {WarpMode::Complex, 12});
    check(up.size() == tone.size() && std::abs(hz(up, rate / 4, rate) - 880) < 5, "transpose: complex +12 is an octave up, same length");
    auto upF = renderClip(tone.data(), n, 2, rate, flat, {WarpMode::Complex, 12, true});
    check(std::abs(hz(upF, rate / 4, rate) - 880) < 5 && upF != up, "transpose: formants keep the pitch and change the sound");
    auto down = renderClip(tone.data(), n, 2, rate, flat, {WarpMode::Beats, -12});
    check(down.size() == tone.size() && std::abs(hz(down, rate / 4, rate) - 220) < 3, "transpose: beats -12 is an octave down");

    check(renderClip(src.data(), n, 2, rate, {{0, 0}, {100, 1000}}, {}).empty(), "clip: a segment over 8x is refused");
    check(renderClip(src.data(), n, 2, rate, {{0, 0}, {100, 50}, {90, 60}}, {}).empty(), "clip: a map going back is refused");
    check(renderClip(src.data(), n, 2, rate, flat, {WarpMode::Complex, 60}).empty(), "clip: transpose past 48 is refused");
}

// A drum loop song (kick and a bass note on 1, kick on 3, snare on 2 and 4,
// eighth hats) after 1.3 s of room noise; `drift` moves the tempo from bpm
// to bpm + drift over the song; `pickup` beats come before the first bar.
// Returns interleaved stereo and the bar starts.
std::vector<float> song(double bpm, double drift, int pickup, double seconds, uint32_t rate, std::vector<double>& bars, bool withBass = true, double lead = 1.3) {
    const size_t n = size_t(seconds * rate);
    std::vector<float> o(2 * n, 0.0f);
    std::mt19937 rng(7);
    std::normal_distribution<float> noise(0, 1);
    for (size_t i = 0; i < n; ++i) o[2 * i] = o[2 * i + 1] = 0.002f * noise(rng);
    auto add = [&](double at, auto&& voice, double len) {
        const size_t a = size_t(at * rate);
        for (size_t i = 0; i < size_t(len * rate) && a + i < n; ++i) {
            const float v = voice(double(i) / rate);
            o[2 * (a + i)] += v;
            o[2 * (a + i) + 1] += v;
        }
    };
    float hp = 0, last = 0;
    auto kick = [](double t) { return float(0.8 * std::sin(2 * kPi * (50 * t + 60 * (1 - std::exp(-t * 30)) / 30)) * std::exp(-t * 12)); };
    auto bass = [](double t) { return float(0.3 * std::sin(2 * kPi * 41.2 * t) * std::exp(-t * 3)); };
    auto snare = [&](double t) { return float((0.4 * noise(rng) + 0.3 * std::sin(2 * kPi * 190 * t)) * std::exp(-t * 25)); };
    auto hat = [&](double t) {
        const float x = noise(rng), h = 0.95f * (hp + x - last);
        hp = h;
        last = x;
        return float(0.15 * h * std::exp(-t * 80));
    };
    double t = lead, beat = 4 - pickup % 4;
    const double total = seconds - lead;
    for (; t < seconds - 0.5; ++beat) {
        const int b = int(beat) % 4;
        if (b == 0) {
            bars.push_back(t);
            add(t, kick, 0.4);
            if (withBass) add(t, bass, 1.0);
        }
        if (b == 2) add(t, kick, 0.4);
        if (b == 1 || b == 3) add(t, snare, 0.3);
        const double len = 60 / (bpm + drift * (t - lead) / total);
        add(t, hat, 0.05);
        add(t + len / 2, hat, 0.05);
        t += len;
    }
    return o;
}

void testBeats() {
    const uint32_t rate = 48000;
    for (const double drift : {0.0, 4.0}) {
        std::vector<double> bars;
        const auto s = song(123, drift, drift ? 2 : 0, 60, rate, bars);
        const BeatGrid g = findBeats(s.data(), s.size() / 2, 2, rate);
        const double mid = 123 + drift / 2;
        check(std::abs(g.bpm - mid) < 1.0, drift ? "beats: drifting tempo found" : "beats: tempo found");
        size_t hit = 0;
        for (size_t j = g.downbeat; j < g.beats.size(); j += 4) {
            const double at = double(g.beats[j]) / rate;
            for (double b : bars)
                if (std::abs(b - at) < 0.010) ++hit;
        }
        check(hit >= bars.size() * 95 / 100, drift ? "beats: drifting bars within 10 ms" : "beats: bars within 10 ms");
        check(g.confidence > 2, "beats: confident on drums");
    }
    for (const double lead : {1.3, 0.0}) {  // Drums alone, kick on 1 and 3 alike: bars count from where they start.
        std::vector<double> bars;
        const auto s = song(120, 0, 0, 40, rate, bars, false, lead);
        const BeatGrid g = findBeats(s.data(), s.size() / 2, 2, rate);
        bool onBar = false;
        if (!g.beats.empty())
            for (size_t j = 0; j < 2; ++j) onBar = onBar || std::abs(double(g.beats[g.downbeat]) / rate - bars[j]) < 0.010;
        check(onBar, lead ? "beats: drums alone, bars from where they start" : "beats: drums alone from the first sample, bars from there");
    }
    // Tempo recs 1 and 4 (2026-11-29): a loud part every 5 sixteenths over a quieter kick on every beat reads as a
    // beat at 4/5 of the tempo by the autocorrelation alone (a jam read 108.8 for 136); the kicks vote it back. And a
    // take that changes from 136 to 110 gets beats at each tempo, not one tempo for both.
    {
        const auto made = [&](double secs, auto bpmAt, auto part) {
            std::vector<float> o(size_t(2 * rate * secs), 0.0f);
            const auto add = [&](double at, double amp, double hz, double decay, double len) {
                const size_t f0 = size_t(at * rate);
                for (size_t i = 0; i < size_t(len * rate) && 2 * (f0 + i) + 1 < o.size(); ++i) {
                    const double v = amp * std::sin(2 * kPi * hz * double(i) / rate) * std::exp(-double(i) / (decay * rate));
                    o[2 * (f0 + i)] += float(v), o[2 * (f0 + i) + 1] += float(v);
                }
            };
            size_t k = 0;
            for (double t = 0.25; t < secs - 0.5; t += 60 / bpmAt(t) / 4, ++k) part(k, t, add);
            return o;
        };
        const auto kickAndStab = [](size_t k, double t, auto& add) {
            if (k % 4 == 0) { add(t, 0.35, 50, 0.08, 0.25); add(t, 0.05, 3000, 0.01, 0.03); }
            if (k % 5 == 0) { add(t, 0.2, 440, 0.06, 0.2); add(t, 0.2, 554, 0.06, 0.2); add(t, 0.2, 659, 0.06, 0.2); }
        };
        const auto trap = made(40, [](double) { return 136.0; }, kickAndStab);
        const BeatGrid g = findBeats(trap.data(), trap.size() / 2, 2, rate);
        check(std::abs(g.bpm - 136) < 2, "beats: a part every 5 sixteenths doesn't pull the tempo to 4/5");
        const auto kicks = [](size_t k, double t, auto& add) {
            if (k % 4 == 0) { add(t, 0.6, 50, 0.08, 0.25); add(t, 0.05, 3000, 0.01, 0.03); }
            if (k % 2 == 1) add(t, 0.05, 7000, 0.005, 0.02);
        };
        const auto change = made(90, [](double t) { return t < 45 ? 136.0 : 110.0; }, kicks);
        const BeatGrid c = findBeats(change.data(), change.size() / 2, 2, rate);
        const auto bpmNear = [&](double sec) {
            for (size_t i = 0; i + 4 < c.beats.size(); ++i)
                if (double(c.beats[i]) / rate >= sec) return 60.0 * 4 * rate / double(c.beats[i + 4] - c.beats[i]);
            return 0.0;
        };
        check(std::abs(bpmNear(20) - 136) < 2 && std::abs(bpmNear(70) - 110) < 2, "beats: a tempo change is followed, 136 then 110");
        // Round 2 (2026-11-30): drum and bass (kick on 1 and the and of 2, a snare on 2 and 4) reads at 174, not
        // half; a file of 8 whole bars at 133 reads exactly 133, with one sure stretch.
        const auto dnb = made(30, [](double) { return 174.0; }, [&](size_t k, double t, auto& add) {
            if (k % 16 == 0 || k % 16 == 10) add(t, 0.6, 50, 0.08, 0.25);
            if (k % 8 == 4) { add(t, 0.25, 200, 0.04, 0.15); for (int hz = 1700; hz < 5000; hz += 431) add(t, 0.06, hz, 0.03, 0.12); }
            if (k % 2 == 0) add(t, 0.03, 7000, 0.005, 0.02);
        });
        const BeatGrid d = findBeats(dnb.data(), dnb.size() / 2, 2, rate);
        check(std::abs(d.bpm - 174) < 3, "beats: drum and bass's backbeat keeps it at 174, not 87");
        std::vector<float> loop(size_t(2 * rate * 60.0 / 133 * 32), 0.0f);
        for (size_t k = 0; k < 128; ++k) {
            const size_t f0 = size_t(double(k) * 60.0 / 133 / 4 * rate);
            for (size_t i = 0; i < size_t(0.25 * rate) && 2 * (f0 + i) + 1 < loop.size(); ++i) {
                const double v = (k % 4 == 0 ? 0.6 * std::sin(2 * kPi * 50 * double(i) / rate) * std::exp(-double(i) / (0.08 * rate)) : 0) +
                                 (k % 2 == 1 && i < 960 ? 0.05 * std::sin(2 * kPi * 7000 * double(i) / rate) * std::exp(-double(i) / 240.0) : 0);
                loop[2 * (f0 + i)] += float(v), loop[2 * (f0 + i) + 1] += float(v);
            }
        }
        const BeatGrid lp = findBeats(loop.data(), loop.size() / 2, 2, rate);
        check(std::abs(lp.bpm - 133) < 0.01 && lp.stretches.size() == 1 && lp.stretches[0].sure >= 0.2, "beats: a loop file of 8 whole bars reads exactly 133, sure");
    }
    std::vector<float> hum(size_t(2 * 48000 * 20));
    for (size_t i = 0; i < hum.size() / 2; ++i) hum[2 * i] = hum[2 * i + 1] = 0.3f * float(std::sin(2 * kPi * 220 * double(i) / 48000));
    const BeatGrid h = findBeats(hum.data(), hum.size() / 2, 2, 48000);
    check(h.beats.empty(), "beats: none in a steady tone");
}

// Hits and tones apart (media/hpss.cpp): the two layers add up to the audio; findHits keeps findOnsets' hits
// and adds soft hats on the ring of the loud ones (the slice check of 2026-11-30 missed them).
void testHits() {
    const uint32_t rate = 48000;
    uint32_t seed = 9;
    auto rnd = [&] { seed = seed * 1664525u + 1013904223u; return float(seed) / 4294967296.f * 2.f - 1.f; };
    std::vector<float> x(size_t(rate) * 6, 0.f), truth;
    for (int i = 0; i < 48; ++i) {
        const size_t at = rate / 10 + size_t(i) * rate / 8;
        const float a = i % 2 ? 0.08f : 0.5f;
        const double tau = i % 4 == 3 ? 0.12 : 0.04;
        float p1 = 0, p2 = 0;
        for (size_t k = 0; k < rate / 2 && at + k < x.size(); ++k) {
            const float r = rnd(), d1 = r - p1, d2 = d1 - p2;
            p1 = r; p2 = d1;
            x[at + k] += a * 0.5f * d2 * float(std::exp(-double(k) / rate / tau));
        }
        truth.push_back(float(at));
    }
    // A chord under it all.
    std::vector<float> y = x;
    for (size_t i = 0; i < y.size(); ++i) y[i] += 0.2f * float(std::sin(2 * kPi * 220 * double(i) / rate) + std::sin(2 * kPi * 277.18 * double(i) / rate));
    std::vector<float> p, t;
    splitLayers(y.data(), y.size(), 1, rate, &p, &t);
    double e = 0, r = 0;
    for (size_t i = 0; i < y.size(); ++i) { const double d = p[i] + t[i] - y[i]; e += d * d; r += double(y[i]) * y[i]; }
    check(10 * std::log10(e / r + 1e-30) < -60, "hits: the percussive and tonal layers add up to the audio");
    double pp = 0, tt = 0;
    for (size_t i = 0; i < y.size(); ++i) { pp += double(p[i] - x[i]) * (p[i] - x[i]); tt += double(x[i]) * x[i]; }
    check(10 * std::log10(pp / tt) < -6, "hits: the percussive layer is mostly the hats, not the chord");
    auto found = [&](const std::vector<uint32_t>& on) {
        int n = 0;
        for (float f : truth) for (uint32_t o : on) if (std::abs(double(o) - f) < rate * 0.012) { ++n; break; }
        return n;
    };
    const auto a = findOnsets(x.data(), x.size(), 1, rate), b = findHits(x.data(), x.size(), 1, rate);
    for (uint32_t f : a) check(std::find(b.begin(), b.end(), f) != b.end(), "hits: every transient findOnsets finds stays");
    check(found(b) >= 40 && found(b) > found(a) + 10 && b.size() <= truth.size() + 1, "hits: soft hats on the loud ones' ring are found");
    std::printf("hits: findOnsets %d of %zu, findHits %d of %zu (%zu found)\n", found(a), truth.size(), found(b), truth.size(), b.size());
}

// The one FFT (daw/fft.h) against a direct DFT: forward, inverse (unscaled), float and double, and the
// three call shapes (pointers, two vectors, complex values).
void testFft() {
    std::mt19937 rng(7);
    std::uniform_real_distribution<double> u(-1, 1);
    for (size_t n : {size_t(2), size_t(8), size_t(64), size_t(1024)}) {
        std::vector<double> re(n), im(n);
        for (size_t i = 0; i < n; ++i) re[i] = u(rng), im[i] = u(rng);
        for (bool inverse : {false, true}) {
            std::vector<std::complex<double>> want(n);
            for (size_t k = 0; k < n; ++k)
                for (size_t t = 0; t < n; ++t) {
                    const double a = 2 * kPi * double(k * t % n) / double(n) * (inverse ? 1 : -1);
                    want[k] += std::complex<double>(re[t], im[t]) * std::complex<double>(std::cos(a), std::sin(a));
                }
            auto r = re, i = im;
            fft(r, i, inverse);
            std::vector<std::complex<double>> c(n);
            for (size_t t = 0; t < n; ++t) c[t] = {re[t], im[t]};
            fft(c, inverse);
            std::vector<float> rf(re.begin(), re.end()), imf(im.begin(), im.end());
            fft(rf.data(), imf.data(), n, inverse);
            double errD = 0, errC = 0, errF = 0;
            for (size_t k = 0; k < n; ++k) {
                errD = std::max(errD, std::abs(std::complex<double>(r[k], i[k]) - want[k]));
                errC = std::max(errC, std::abs(c[k] - want[k]));
                errF = std::max(errF, std::abs(std::complex<double>(rf[k], imf[k]) - want[k]));
            }
            check(errD < 1e-9 * double(n) && errC < 1e-9 * double(n), "double fft matches the DFT");
            check(errF < 1e-4 * double(n), "float fft matches the DFT");
        }
    }
}

}  // namespace

// The median network (daw/median.h) gives each window's middle value, as sorting it does: ties, zeros, odd widths.
static void testMedian17() {
    std::mt19937 r(11);
    std::uniform_real_distribution<float> u(0.f, 1.f);
    for (int trial = 0; trial < 300; ++trial) {
        const size_t n = 1 + r() % 41;
        std::vector<std::vector<float>> rows(17, std::vector<float>(n));
        const float* p[17];
        for (int j = 0; j < 17; ++j) {
            for (auto& x : rows[size_t(j)]) x = r() % 4 == 0 ? float(r() % 3) : u(r);
            p[j] = rows[size_t(j)].data();
        }
        std::vector<float> out(n);
        daw::vec::median17(p, n, out.data());
        for (size_t i = 0; i < n; ++i) {
            float v[17];
            for (int j = 0; j < 17; ++j) v[j] = rows[size_t(j)][i];
            std::sort(v, v + 17);
            if (out[i] != v[8]) { std::fprintf(stderr, "median17: window %zu of %zu gave %g, sorted %g\n", i, n, out[i], v[8]); std::exit(1); }
        }
    }
}

int main() {
    testFft();
    testSha256();
    testWavAndBwf();
    testAiff();
    testRejects();
    testOddFiles();
    testFlacRoundTrip();
    testPeaks();
    testPeaksSameAsPlain();
    testMedian17();
    testResampler();
    testProxy();
    testCalibration();
    testWarp();
    testSpeed();
    testClip();
    testBeats();
    testHits();
    if (failures) {
        std::printf("%d failure(s)\n", failures);
        return 1;
    }
    std::printf("media_test passed\n");
    return 0;
}
