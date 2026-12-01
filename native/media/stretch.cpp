// Warped clips: time-stretch with Signalsmith Stretch (third_party/signalsmith,
// MIT). Offline and exact in length: the stretcher is primed with seek() so
// its processing time starts at the first source frame, fed `inputLatency`
// frames ahead of the warp map, and its `outputLatency` frames of pre-roll
// are dropped at the end. Re-Pitch is a variable-ratio windowed-sinc
// resampler: speed and pitch change together. Beats cuts the source at its
// transients (findOnsets) and plays each slice at its own speed from where
// the map puts it, so drum hits stay sharp.
#include <algorithm>
#include <cmath>
#include <map>
#include <memory>
#include <random>

#include "daw/media.h"
#include "signalsmith-stretch.h"

namespace daw::media {

namespace {

// buffer[channel][index] over interleaved audio, silent outside the file,
// starting at source frame `at`.
struct Source {
    const float* data;
    int64_t frames;
    uint32_t channels;
    int64_t at = 0;
    struct Channel {
        const Source* s;
        uint32_t c;
        float operator[](int64_t i) const {
            const int64_t f = s->at + i;
            return f >= 0 && f < s->frames ? s->data[size_t(f) * s->channels + c] : 0.0f;
        }
    };
    Channel operator[](int c) const { return {this, uint32_t(c)}; }
};

// buffer[channel][index] writing into interleaved output from frame `at`.
struct Sink {
    float* data;
    uint32_t channels;
    size_t at = 0;
    struct Channel {
        const Sink* s;
        uint32_t c;
        float& operator[](size_t i) const { return s->data[(s->at + i) * s->channels + c]; }
    };
    Channel operator[](int c) const { return {this, uint32_t(c)}; }
};

// Source position for an output frame (relative to the map's start); past
// either end it follows the nearest segment's slope.
double srcAt(const std::vector<WarpPoint>& map, double out) {
    const double t = map.front().out + out;
    auto it = std::upper_bound(map.begin() + 1, map.end() - 1, t, [](double v, const WarpPoint& p) { return v < p.out; });
    const WarpPoint& a = *(it - 1);
    const WarpPoint& b = *it;
    return a.src + (t - a.out) * (b.src - a.src) / (b.out - a.out);
}

// The inverse: the output frame (relative to the map's start) that plays
// source frame `src`.
double outAt(const std::vector<WarpPoint>& map, double src) {
    auto it = std::upper_bound(map.begin() + 1, map.end() - 1, src, [](double v, const WarpPoint& p) { return v < p.src; });
    const WarpPoint& a = *(it - 1);
    const WarpPoint& b = *it;
    return a.out + (src - a.src) * (b.out - a.out) / (b.src - a.src) - map.front().out;
}

// Re-Pitch kernel: Kaiser-windowed sinc (as in resample.cpp) with cutoff fc
// (cycles per source frame, times 2), tabulated at kRes points per frame of
// distance and read with linear interpolation, so any speed works without a
// rational phase table.
class SincTable {
public:
    static constexpr int kRes = 512;
    explicit SincTable(double fc) : fc_(fc), w_(int(std::ceil(16 / fc))) {
        table_.resize(size_t(w_) * kRes + 2);
        const double i0b = besselI0(kBeta);
        for (size_t i = 0; i < table_.size(); ++i) {
            const double d = double(i) / kRes, x = d / w_;
            if (x >= 1) { table_[i] = 0; continue; }
            const double s = d == 0 ? 1 : std::sin(kPi * fc * d) / (kPi * fc * d);
            table_[i] = float(fc * s * besselI0(kBeta * std::sqrt(1 - x * x)) / i0b);
        }
    }
    int width() const { return w_; }
    float at(double d) const {
        const double p = std::abs(d) * kRes;
        const size_t i = size_t(p);
        if (i + 1 >= table_.size()) return 0;
        const float f = float(p - double(i));
        return table_[i] + f * (table_[i + 1] - table_[i]);
    }

private:
    static constexpr double kPi = 3.14159265358979323846;
    static constexpr double kBeta = 8.0;
    static double besselI0(double x) {
        double sum = 1, term = 1;
        for (int k = 1; k < 30; ++k) {
            term *= (x / (2 * k)) * (x / (2 * k));
            sum += term;
        }
        return sum;
    }
    double fc_;
    int w_;
    std::vector<float> table_;
};

// Re-Pitch along a map: each segment plays at its own speed, its kernel
// cut off for that speed (tables shared between segments of one speed).
std::vector<float> repitch(const float* src, size_t srcFrames, uint32_t channels, const std::vector<WarpPoint>& map,
                           size_t length) {
    std::map<int64_t, std::unique_ptr<SincTable>> tables;
    std::vector<float> out(length * channels, 0.0f);
    std::vector<float> taps;
    // The table and speed only change where the map's segment does, so they
    // are looked up once per segment, not once per output frame.
    const SincTable* k = nullptr;
    double speed = 0;
    int w = 0;
    size_t seg = 0, tableSeg = size_t(-1);
    for (size_t o = 0; o < length; ++o) {
        const double at = map.front().out + double(o);
        while (seg + 2 < map.size() && at >= map[seg + 1].out) ++seg;
        const WarpPoint& a = map[seg];
        if (seg != tableSeg) {
            const WarpPoint& b = map[seg + 1];
            speed = (b.src - a.src) / (b.out - a.out);
            auto& slot = tables[std::llround(speed * 1e6)];
            if (!slot) slot = std::make_unique<SincTable>(std::min(1.0, 1.0 / speed) * 0.95);
            k = slot.get();
            w = k->width();
            taps.resize(size_t(2 * w));
            tableSeg = seg;
        }
        const double t = a.src + (at - a.out) * speed;
        const int64_t first = int64_t(std::floor(t)) - w + 1;
        double sum = 0;
        for (int j = 0; j < 2 * w; ++j) sum += taps[size_t(j)] = k->at(t - double(first + j));
        const float norm = sum > 0 ? float(1 / sum) : 0.0f;  // flat gain at every phase
        // Taps outside the file are silence, so only the range inside it is
        // summed, in the same order and with the same expression as before;
        // an interior frame simply has the whole range.
        const int j0 = int(std::clamp<int64_t>(-first, 0, 2 * w));
        const int j1 = int(std::clamp<int64_t>(int64_t(srcFrames) - first, j0, 2 * w));
        if (j0 == j1) continue;  // wholly outside the file: silence, and no pointer formed past it
        float* y = &out[o * channels];
        const float* tp = taps.data();
        const float* x = src + size_t(first + j0) * channels;
        for (int j = j0; j < j1; ++j, x += channels) {
            const float g = tp[j] * norm;
            for (uint32_t c = 0; c < channels; ++c) y[c] += g * x[c];
        }
    }
    return out;
}

// Signalsmith Stretch along a map, with pitch and formant settings.
std::vector<float> stretchMap(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                              const std::vector<WarpPoint>& map, double transpose, bool formants) {
    const size_t length = size_t(std::llround(map.back().out - map.front().out));

    // Fixed seed and engine: the same render on every build and every run,
    // so export matches playback and every collaborator hears the same.
    signalsmith::stretch::SignalsmithStretch<float, std::mt19937> stretch(1);
    stretch.presetDefault(int(channels), float(rate));
    if (transpose != 0) stretch.setTransposeSemitones(float(transpose));
    if (formants) stretch.setFormantFactor(1, true);
    const int inLatency = stretch.inputLatency();
    const int outLatency = stretch.outputLatency();

    Source in{src, int64_t(srcFrames), channels};
    in.at = std::llround(map.front().src);
    const double firstRate = (map[1].src - map[0].src) / (map[1].out - map[0].out);
    stretch.seek(in, inLatency, firstRate);
    int64_t inPos = in.at + inLatency;  // next source frame to feed

    std::vector<float> out((length + size_t(outLatency)) * channels, 0.0f);
    Sink sink{out.data(), channels};
    constexpr size_t kBlock = 256;
    for (size_t pos = 0; pos < length;) {
        const size_t end = std::min(length, pos + kBlock);
        const int64_t want = std::llround(srcAt(map, double(end))) + inLatency;
        const int n = int(std::max<int64_t>(0, want - inPos));
        in.at = inPos;
        sink.at = pos;
        stretch.process(in, n, sink, int(end - pos));
        inPos += n;
        pos = end;
    }
    sink.at = length;
    stretch.flush(sink, outLatency);
    out.erase(out.begin(), out.begin() + ptrdiff_t(size_t(outLatency) * channels));
    return out;
}

// Beats: slices from each transient to the next, each played from where the
// map puts its transient, at the source's own speed (transposed by
// resampling, as in Live, so a slice gets shorter or longer). A slice cut
// short by the next one, or ending before it, fades out over 3 ms.
std::vector<float> beats(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                         const std::vector<WarpPoint>& map, double transpose) {
    const size_t length = size_t(std::llround(map.back().out - map.front().out));
    std::vector<uint32_t> starts{0};
    for (uint32_t f : findOnsets(src, srcFrames, channels, rate))
        if (f > starts.back()) starts.push_back(f);
    const double r = std::pow(2.0, transpose / 12);
    std::vector<float> pitched;
    const float* from = src;
    size_t fromFrames = srcFrames;
    if (transpose != 0) {
        fromFrames = size_t(std::ceil(double(srcFrames) / r));
        pitched = repitch(src, srcFrames, channels, {{0, 0}, {double(fromFrames), double(fromFrames) * r}}, fromFrames);
        from = pitched.data();
    }
    const int64_t fade = std::max<int64_t>(1, std::llround(0.003 * rate));
    std::vector<float> out(length * channels, 0.0f);
    for (size_t k = 0; k < starts.size(); ++k) {
        const double s0 = starts[k], s1 = k + 1 < starts.size() ? double(starts[k + 1]) : double(srcFrames);
        const int64_t o0 = std::llround(outAt(map, s0));
        const int64_t o1 = k + 1 < starts.size() ? std::llround(outAt(map, s1)) : int64_t(length);
        const int64_t at = std::llround(s0 / r);
        const int64_t avail = std::llround(s1 / r) - at;
        const int64_t slot = o1 - o0;
        const int64_t n = std::min({slot, avail, int64_t(length) - o0});
        const bool fadeOut = std::llabs(slot - avail) > 1;
        for (int64_t i = std::max<int64_t>(0, -o0); i < n; ++i) {
            const int64_t f = at + i;
            if (f < 0 || f >= int64_t(fromFrames)) continue;
            const float g = fadeOut && i >= n - fade ? float(n - i) / float(fade) : 1.0f;
            for (uint32_t c = 0; c < channels; ++c) out[size_t(o0 + i) * channels + c] = g * from[size_t(f) * channels + c];
        }
    }
    return out;
}

}  // namespace

std::vector<float> renderWarp(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                              const std::vector<WarpPoint>& map) {
    if (map.size() < 2 || channels == 0 || rate == 0) return {};
    for (size_t i = 1; i < map.size(); ++i)
        if (!(map[i].out > map[i - 1].out) || !std::isfinite(map[i].src)) return {};
    const double lengthD = map.back().out - map.front().out;
    if (!(lengthD >= 1) || lengthD > kMaxSeconds * rate) return {};
    return stretchMap(src, srcFrames, channels, rate, map, 0, false);
}

std::vector<float> renderClip(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                              const std::vector<WarpPoint>& map, const WarpSettings& settings) {
    if (map.size() < 2 || channels == 0 || rate == 0 || srcFrames == 0) return {};
    if (!(std::abs(settings.transpose) <= 48)) return {};
    for (size_t i = 1; i < map.size(); ++i) {
        const double dOut = map[i].out - map[i - 1].out, dSrc = map[i].src - map[i - 1].src;
        if (!(dOut > 0) || !(dSrc > 0) || !std::isfinite(dOut) || !std::isfinite(dSrc)) return {};
        if (!(dSrc / dOut >= 0.125 - 1e-9 && dSrc / dOut <= 8 + 1e-9)) return {};
    }
    const double lengthD = map.back().out - map.front().out;
    if (!(lengthD >= 1) || lengthD > kMaxSeconds * rate) return {};
    switch (settings.mode) {
        case WarpMode::Repitch: return repitch(src, srcFrames, channels, map, size_t(std::llround(lengthD)));
        case WarpMode::Beats: return beats(src, srcFrames, channels, rate, map, settings.transpose);
        default: return stretchMap(src, srcFrames, channels, rate, map, settings.transpose, settings.formants);
    }
}

std::vector<float> renderSpeed(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate, double speed,
                               WarpMode mode) {
    if (!(speed >= 0.125 && speed <= 8) || srcFrames == 0) return {};
    const double length = std::ceil(double(srcFrames) / speed - 1e-9);
    return renderClip(src, srcFrames, channels, rate, {{0, 0}, {length, length * speed}}, {mode});
}

std::vector<uint32_t> findOnsets(const float* src, size_t frames, uint32_t channels, uint32_t rate) {
    // Loudness per hop (2.7 ms at 48 kHz) of the mono mix and of its first
    // difference (which favours the clicks of hats and snares over a kick's
    // tail); an onset is a rise of 6 dB in either over the loudest of the
    // 27 ms before (longer than a 40 Hz cycle, so a ringing kick's own waves
    // don't count), at its local peak, loud enough and 30 ms after the last.
    if (channels == 0 || rate == 0 || frames < 8) return {};
    const size_t hop = std::max<size_t>(16, size_t(rate) * 128 / 48000);
    const size_t hops = frames / hop;
    if (hops < 4) return {};
    auto mono = [&](size_t f) {
        float v = 0;
        for (uint32_t c = 0; c < channels; ++c) v += src[f * channels + c];
        return v / float(channels);
    };
    std::vector<double> level(hops), bright(hops);
    float prev = 0;
    for (size_t h = 0; h < hops; ++h) {
        double e = 0, d = 0;
        for (size_t i = h * hop; i < (h + 1) * hop; ++i) {
            const float v = mono(i);
            e += double(v) * v;
            d += double(v - prev) * (v - prev);
            prev = v;
        }
        level[h] = 10 * std::log10(e / double(hop) + 1e-12);
        bright[h] = 10 * std::log10(d / double(hop) + 1e-12);
    }
    const double loudest = *std::max_element(level.begin(), level.end());
    std::vector<double> rise(hops, 0);
    const size_t back = 10;
    for (size_t h = 0; h < hops; ++h) {
        double was = -120, wasBright = -120;  // before the file: silence
        for (size_t j = h > back ? h - back : 0; j < h; ++j) {
            was = std::max(was, level[j]);
            wasBright = std::max(wasBright, bright[j]);
        }
        rise[h] = std::max({0.0, level[h] - was, bright[h] - wasBright});
    }
    std::vector<uint32_t> out;
    const int64_t gap = int64_t(0.03 * rate);
    const size_t blk = std::max<size_t>(4, hop / 8);
    for (size_t h = 0; h < hops; ++h) {
        // How loud the hit is: this hop or the next, for a hit that starts at
        // the very end of a hop after silence (quantize test 2026-10-28: such a
        // kick's rise peaked in a hop too quiet to count, and was missed).
        const double loud = std::max(level[h], h + 1 < hops ? level[h + 1] : -120.0);
        if (rise[h] < 6 || loud < loudest - 45 || loud < -60) continue;
        bool peak = true;
        for (size_t j = h > 3 ? h - 3 : 0; j <= std::min(hops - 1, h + 3) && peak; ++j)
            if (j != h && (rise[j] > rise[h] || (rise[j] == rise[h] && j < h))) peak = false;
        if (!peak) continue;
        // The attack's start: the first short block in the hops around the
        // peak louder than a quarter of the loudest block there, minus 1 ms.
        const size_t a = (h >= 3 ? h - 3 : 0) * hop, b = std::min(frames, (h + 2) * hop);
        std::vector<double> e;
        for (size_t i = a; i + blk <= b; i += blk) {
            double s = 0;
            for (size_t j = i; j < i + blk; ++j) s += double(mono(j)) * mono(j);
            e.push_back(s);
        }
        if (e.empty()) continue;
        const double top = *std::max_element(e.begin(), e.end());
        size_t first = 0;
        while (first < e.size() && e[first] < top / 4) ++first;
        const int64_t at = std::max<int64_t>(0, int64_t(a + first * blk) - int64_t(rate / 1000));
        if (!out.empty() && at - int64_t(out.back()) < gap) continue;
        out.push_back(uint32_t(at));
    }
    return out;
}

}  // namespace daw::media
