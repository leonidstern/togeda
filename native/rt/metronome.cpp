#include "daw/metronome.h"

#include <algorithm>
#include <cmath>

namespace daw {

namespace {
// Quarter notes at `frame` and the bar's shape there, from the map or the steady tempo.
double quarterOf(double frame, const TempoMap* map, double bpm, double rate) DAW_NONBLOCKING {
    if (map && !map->empty()) return map->quarterAt(frame);
    return frame * bpm / (60.0 * rate);
}
void barOf(double q, const TempoMap* map, int& num, int& den, double& barStart) DAW_NONBLOCKING {
    if (map && !map->empty() && !map->sigs.empty()) {
        map->barAt(q, num, den, barStart);
        return;
    }
    const double len = 4.0 * num / den;
    barStart = std::floor(q / len + 1e-9) * len;
}
}  // namespace

int clickHits(int64_t from, int frames, const TempoMap* map, double bpm, int num, int den, double rate, ClickHit* out,
              int max) DAW_NONBLOCKING {
    if (frames <= 0 || max <= 0 || !(rate > 0) || !(bpm > 0) || num < 1 || den < 1) return 0;
    const double q0 = quarterOf(double(from), map, bpm, rate);
    const double q1 = quarterOf(double(from + frames), map, bpm, rate);
    if (!(q1 > q0)) return 0;
    int n = 0;
    double q = q0;
    for (int guard = 0; guard < 64 && n < max; ++guard) {
        int bn = num, bd = den;
        double bs = 0;
        barOf(q, map, bn, bd, bs);
        const double beat = 4.0 / bd;
        // The first beat at or after q (a beat a hair before it, from rounding, still counts as on it).
        const double k = std::ceil((q - bs) / beat - 1e-7);
        const double at = bs + k * beat;
        // One tolerance for the search above, this edge and the frame below: a beat within kOn of a frame is on that
        // frame, so a beat a hair before the block's end belongs to the next block, which finds it on its first
        // frame (heard once, the same frame at any block size: EB-TM5).
        const double kOn = 1e-7 * beat;
        if (at >= q1 - kOn) break;
        const int idx = int(std::lround(k));
        // The last frame of the block at or before the beat, from the map itself: a tempo step inside the block
        // would put a straight line through it frames off (EB-TM5, engine-behavior.md). About 11 looks a block.
        int lo = 0, hi = frames - 1;
        while (lo < hi) {
            const int mid = (lo + hi + 1) / 2;
            if (quarterOf(double(from + mid), map, bpm, rate) <= at + kOn) lo = mid;
            else hi = mid - 1;
        }
        const int off = lo;
        out[n++] = {off, ((idx % bn) + bn) % bn == 0};
        q = at + beat * 0.5;  // past this beat, before the next
    }
    return n;
}

double beatFrames(int64_t at, const TempoMap* map, double bpm, int num, int den, double rate, int& beatsPerBar) DAW_NONBLOCKING {
    const double q = quarterOf(double(at), map, bpm, rate);
    int bn = num, bd = den;
    double bs = 0;
    barOf(q, map, bn, bd, bs);
    beatsPerBar = std::max(1, bn);
    const double tempo = map && !map->empty() ? map->bpmAt(q) : bpm;
    return rate * 60.0 / std::max(1.0, tempo) * 4.0 / std::max(1, bd);
}

float ClickVoice::sample(double rate) DAW_NONBLOCKING {
    const double t = (double(age_) + 0.5) / rate;  // mid-frame: the first frame already sounds
    if (t >= kSeconds) {
        age_ = -1;
        return 0.0f;
    }
    constexpr double kTwoPi = 6.283185307179586;
    // A 1 ms rise so the start doesn't pop, then an exponential fall.
    const double rise = std::min(1.0, t / 0.001);
    double v;
    if (sound_ == kWood) {
        const double f = accent_ ? 2200.0 : 1600.0;
        v = (std::sin(kTwoPi * f * t) + 0.4 * std::sin(kTwoPi * f * 2.7 * t)) / 1.4 * std::exp(-t / 0.008);
    } else {
        const double f = accent_ ? 1500.0 : 1000.0;
        v = std::sin(kTwoPi * f * t) * std::exp(-t / 0.015);
    }
    ++age_;
    return float(v * rise * (accent_ ? 1.0 : 0.6));
}

void ClickVoice::add(float* l, float* r, int frames, const ClickHit* hits, int n, float gain, int sound, double rate) DAW_NONBLOCKING {
    int h = 0;
    for (int i = 0; i < frames; ++i) {
        while (h < n && hits[h].offset <= i) {
            if (hits[h].offset == i) {
                age_ = 0;
                accent_ = hits[h].accent;
                sound_ = std::clamp(sound, 0, kSounds - 1);
            }
            ++h;
        }
        if (age_ < 0) continue;
        const float v = gain * sample(rate);
        l[i] += v;
        r[i] += v;
    }
}

}  // namespace daw
