// Warped clips: time-stretch with Signalsmith Stretch (third_party/signalsmith,
// MIT). Offline and exact in length: the stretcher is primed with seek() so
// its processing time starts at the first source frame, fed `inputLatency`
// frames ahead of the warp map, and its `outputLatency` frames of pre-roll
// are dropped at the end.
#include <algorithm>
#include <cmath>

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

}  // namespace

std::vector<float> renderWarp(const float* src, size_t srcFrames, uint32_t channels, uint32_t rate,
                              const std::vector<WarpPoint>& map) {
    if (map.size() < 2 || channels == 0 || rate == 0) return {};
    for (size_t i = 1; i < map.size(); ++i)
        if (!(map[i].out > map[i - 1].out) || !std::isfinite(map[i].src)) return {};
    const double lengthD = map.back().out - map.front().out;
    if (!(lengthD >= 1) || lengthD > kMaxSeconds * rate) return {};
    const size_t length = size_t(std::llround(lengthD));

    signalsmith::stretch::SignalsmithStretch<float> stretch;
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

}  // namespace daw::media
