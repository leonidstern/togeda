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
    // Which block hears a beat depends only on the beat and the frames, never on where the block starts: the beat
    // at quarter `at` is on frame F, the last frame with quarterOf(F) <= at + kOn (a beat a hair before a frame, from
    // rounding, is on it), and the block [from, from + frames) hears it when q0 <= at + kOn < q1. Each beat's
    // quarter is worked out the same way in every block (canon), so every beat is heard exactly once, on the same
    // frame at any block size (EB-TM5), also across a signature change.
    constexpr double kOn = 1e-7;  // quarters: 2.4e-3 frames at 120 BPM
    auto canon = [&](double near, double& at, int& idx, int& bn, double& beat) {
        int bd = den;
        double bs = 0;
        bn = num;
        barOf(near, map, bn, bd, bs);
        beat = 4.0 / bd;
        const double k = std::round((near - bs) / beat);
        at = bs + k * beat;
        idx = int(k);
    };
    int n = 0;
    double q = q0 - 1e-6;  // a beat on the block's first frame may sit up to kOn before q0
    for (int guard = 0; guard < 65 && n < max; ++guard) {  // 64 beats, and the one a hair before the block
        int bn = num, bd = den;
        double bs = 0;
        barOf(q, map, bn, bd, bs);
        double beat = 4.0 / bd;
        // The next beat at or after q, then the same beat as every block names it: from its own bar (a beat on a bar
        // line is the new bar's first, in the new signature).
        double at = bs + std::ceil((q - bs) / beat) * beat;
        int idx = 0;
        canon(at + kOn, at, idx, bn, beat);
        q = at + beat * 0.5;  // past this beat, before the next
        if (at + kOn < q0) continue;  // an earlier block's
        if (at + kOn >= q1) break;    // a later block's
        // Its frame, from the map itself: a tempo step inside the block would put a straight line through it frames
        // off (EB-TM5, engine-behavior.md). About 11 looks a block.
        int lo = 0, hi = frames - 1;
        while (lo < hi) {
            const int mid = (lo + hi + 1) / 2;
            if (quarterOf(double(from + mid), map, bpm, rate) <= at + kOn) lo = mid;
            else hi = mid - 1;
        }
        out[n++] = {lo, ((idx % bn) + bn) % bn == 0};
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
