// Media library tests: hashing, decoding (WAV with BWF, AIFF, FLAC), peaks,
// rate conversion, Opus proxies, FLAC takes and latency calibration.
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <random>
#include <string>
#include <vector>

#include "daw/media.h"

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
        size_t k = size_t(std::floor(t));
        double f = t - std::floor(t);
        float v = 0;
        if (t >= 0 && k + 1 < sig.size()) v = float((1 - f) * sig[k] + f * sig[k + 1]);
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

}  // namespace

int main() {
    testSha256();
    testWavAndBwf();
    testAiff();
    testRejects();
    testFlacRoundTrip();
    testPeaks();
    testResampler();
    testProxy();
    testCalibration();
    testWarp();
    testSpeed();
    if (failures) {
        std::printf("%d failure(s)\n", failures);
        return 1;
    }
    std::printf("media_test passed\n");
    return 0;
}
