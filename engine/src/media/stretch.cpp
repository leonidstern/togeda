// Warped clips: time-stretch with Signalsmith Stretch (third_party/signalsmith,
// MIT). Offline and exact in length: the stretcher is primed with seek() so
// its processing time starts at the first source frame, fed `inputLatency`
// frames ahead of the warp map, and its `outputLatency` frames of pre-roll
// are dropped at the end. Re-Pitch is a variable-ratio windowed-sinc
// resampler: speed and pitch change together.
#include <algorithm>
#include <cmath>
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

std::vector<float> repitch(const float* src, size_t srcFrames, uint32_t channels, double speed, size_t length) {
    const SincTable k(std::min(1.0, 1.0 / speed) * 0.95);
    const int w = k.width();
    std::vector<float> out(length * channels, 0.0f);
    std::vector<float> taps(size_t(2 * w));
    for (size_t o = 0; o < length; ++o) {
        const double t = double(o) * speed;
        const int64_t first = int64_t(std::floor(t)) - w + 1;
        double sum = 0;
        for (int j = 0; j < 2 * w; ++j) sum += taps[size_t(j)] = k.at(t - double(first + j));
        const float norm = sum > 0 ? float(1 / sum) : 0.0f;  // flat gain at every phase
        for (int j = 0; j < 2 * w; ++j) {
            const int64_t i = first + j;
            if (i < 0 || i >= int64_t(srcFrames)) continue;  // silence outside the file
            const float g = taps[size_t(j)] * norm;
            const float* x = src + size_t(i) * channels;
            for (uint32_t c = 0; c < channels; ++c) out[o * channels + c] += g * x[c];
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
    const size_t length = size_t(std::llround(lengthD));

    // Fixed seed and engine: the same render on every build and every run,
    // so export matches playback and every collaborator hears the same.
    signalsmith::stretch::SignalsmithStretch<float, std::mt19937> stretch(1);
    stretch.presetDefault(int(channels), float(rate));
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

std::vector<float> renderSpeed(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate, double speed,
                               WarpMode mode) {
    if (!(speed >= 0.125 && speed <= 8) || channels == 0 || rate == 0 || srcFrames == 0) return {};
    const double lengthD = std::ceil(double(srcFrames) / speed - 1e-9);
    if (lengthD > kMaxSeconds * rate) return {};
    const size_t length = size_t(lengthD);
    if (mode == WarpMode::Repitch) return repitch(src, srcFrames, channels, speed, length);
    return renderWarp(src, srcFrames, channels, rate, {{0, 0}, {double(length), double(length) * speed}});
}

}  // namespace daw::media
