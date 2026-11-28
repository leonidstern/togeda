// Beats of a whole song, for Auto-Warp (warping step 4): an onset strength
// envelope (spectral flux of log magnitudes), the tempo from its
// autocorrelation weighted towards 120 BPM, beats by dynamic programming
// (Ellis 2007, "Beat Tracking by Dynamic Programming"), so a band that drifts
// is followed beat by beat, each beat moved onto its transient (findOnsets),
// and the downbeat as the beat in the bar with the most low-end onset (kick
// and bass). Our own code: the usual libraries are GPL or AGPL.
#include <algorithm>
#include <cmath>
#include <complex>
#include <numeric>

#include "daw/media.h"

namespace daw::media {

namespace {

constexpr size_t kN = 2048;  // FFT size
constexpr size_t kHop = 512;

// In-place radix-2 FFT.
void fft(std::vector<std::complex<float>>& a) {
    const size_t n = a.size();
    for (size_t i = 1, j = 0; i < n; ++i) {
        size_t bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) std::swap(a[i], a[j]);
    }
    for (size_t len = 2; len <= n; len <<= 1) {
        const double ang = -2 * 3.14159265358979323846 / double(len);
        const std::complex<float> wl(float(std::cos(ang)), float(std::sin(ang)));
        for (size_t i = 0; i < n; i += len) {
            std::complex<float> w(1);
            for (size_t j = 0; j < len / 2; ++j) {
                const auto u = a[i + j], v = a[i + j + len / 2] * w;
                a[i + j] = u + v;
                a[i + j + len / 2] = u - v;
                w *= wl;
            }
        }
    }
}

ParallelFor& parallel() {
    static ParallelFor f = [](size_t n, const std::function<void(size_t)>& fn) { for (size_t i = 0; i < n; ++i) fn(i); };
    return f;
}

}  // namespace

void setParallelFor(ParallelFor f) {
    if (f) parallel() = std::move(f);
}

BeatGrid findBeats(const float* src, size_t frames, uint32_t channels, uint32_t rate, int perBar) {
    BeatGrid grid;
    if (channels == 0 || rate == 0 || frames < kN * 8 || perBar < 1) return grid;

    // Onset strength per hop: all bins, and the low end (under 150 Hz).
    const size_t hops = (frames - kN) / kHop + 1;
    std::vector<float> flux(hops, 0), low(hops, 0);
    std::vector<float> window(kN);
    for (size_t i = 0; i < kN; ++i) window[i] = float(0.5 - 0.5 * std::cos(2 * 3.14159265358979323846 * double(i) / kN));
    const size_t lowBins = std::max<size_t>(2, size_t(150.0 * kN / rate));
    // In fixed runs of hops, each from the hop before it (its own FFT again), so the runs are independent and
    // every hop's numbers are the same as one pass gives.
    constexpr size_t kRun = 256;
    parallel()((hops + kRun - 1) / kRun, [&](size_t run) {
        const size_t h0 = run * kRun, h1 = std::min(hops, h0 + kRun);
        std::vector<float> prev(kN / 2, 0), mag(kN / 2);
        std::vector<std::complex<float>> buf(kN);
        for (size_t h = h0 > 0 ? h0 - 1 : 0; h < h1; ++h) {
            for (size_t i = 0; i < kN; ++i) {
                float v = 0;
                const size_t f = h * kHop + i;
                for (uint32_t c = 0; c < channels; ++c) v += src[f * channels + c];
                buf[i] = {v / float(channels) * window[i], 0.0f};
            }
            fft(buf);
            float sum = 0, lsum = 0;
            for (size_t k = 1; k < kN / 2; ++k) {
                const float a = std::abs(buf[k]);
                mag[k] = std::log1p(100.0f * a);
                sum += std::max(0.0f, mag[k] - prev[k]);
                if (k <= lowBins) lsum += a;  // the low end's level, unsquashed
            }
            if (h >= h0) {
                low[h] = lsum;
                if (h > 0) flux[h] = sum;
            }
            prev.swap(mag);
            mag.resize(kN / 2);
        }
    });
    // Minus its local mean (about 0.17 s each way), never negative, unit spread.
    std::vector<float> env(hops, 0);
    {
        const size_t w = 16;
        std::vector<double> cum(hops + 1, 0);
        for (size_t h = 0; h < hops; ++h) cum[h + 1] = cum[h] + flux[h];
        double sq = 0;
        for (size_t h = 0; h < hops; ++h) {
            const size_t a = h > w ? h - w : 0, b = std::min(hops, h + w + 1);
            env[h] = std::max(0.0f, flux[h] - float((cum[b] - cum[a]) / double(b - a)));
            sq += double(env[h]) * env[h];
        }
        const float sd = float(std::sqrt(sq / double(hops)));
        // A drum hit spreads it by hundreds; a held tone or hiss by about one.
        if (!(sd > 10)) return grid;
        for (float& v : env) v /= sd;
    }

    // Tempo: the autocorrelation over 50-220 BPM, weighted by a log-normal
    // around 120 BPM (an octave wide), so half and double tempos lose.
    const double hopsPerSec = double(rate) / kHop;
    const size_t lagMin = size_t(std::floor(hopsPerSec * 60 / 220)), lagMax = size_t(std::ceil(hopsPerSec * 60 / 50));
    if (hops < lagMax * 4) return grid;
    std::vector<double> ac(lagMax + 2, 0);
    for (size_t lag = lagMin; lag <= lagMax + 1; ++lag) {
        double s = 0;
        for (size_t h = lag; h < hops; ++h) s += double(env[h]) * env[h - lag];
        ac[lag] = s / double(hops - lag);
    }
    const double lag120 = hopsPerSec * 60 / 120;
    size_t best = lagMin;
    double bestScore = -1;
    for (size_t lag = lagMin + 1; lag <= lagMax; ++lag) {
        const double o = std::log2(double(lag) / lag120);
        const double score = ac[lag] * std::exp(-0.5 * o * o);
        if (score > bestScore) { bestScore = score; best = lag; }
    }
    double period = double(best);
    {
        const double a = ac[best - 1], b = ac[best], c = ac[best + 1], d = a - 2 * b + c;
        if (d < 0) period += 0.5 * (a - c) / d;
    }

    // Beats: score(t) = env(t) + the best of score(t - d) less a penalty for
    // d straying from the period (log ratio squared).
    constexpr double kTight = 100;
    std::vector<double> score(hops, 0);
    std::vector<int64_t> back(hops, -1);
    const int64_t dMin = int64_t(std::round(period / 2)), dMax = int64_t(std::round(period * 2));
    for (int64_t t = 0; t < int64_t(hops); ++t) {
        double top = 0;
        int64_t from = -1;
        for (int64_t d = dMin; d <= dMax && t - d >= 0; ++d) {
            const double l = std::log(double(d) / period);
            const double s = score[size_t(t - d)] - kTight * l * l;
            if (from < 0 || s > top) { top = s; from = t - d; }
        }
        score[size_t(t)] = env[size_t(t)] + (from >= 0 ? std::max(0.0, top) : 0.0);
        back[size_t(t)] = from >= 0 && top > 0 ? from : -1;
    }
    // The last beat: the best score within a period of the end.
    int64_t t = int64_t(hops) - 1;
    for (int64_t i = int64_t(hops) - 1; i >= std::max<int64_t>(0, int64_t(hops) - int64_t(period)); --i)
        if (score[size_t(i)] > score[size_t(t)]) t = i;
    std::vector<int64_t> beats;
    for (; t >= 0; t = back[size_t(t)]) beats.push_back(t);
    std::reverse(beats.begin(), beats.end());

    // Only where there is music: from a period before the first strong onset
    // to a period after the last.
    const float strong = *std::max_element(env.begin(), env.end()) * 0.1f;
    int64_t first = 0, last = int64_t(hops) - 1;
    while (first < last && env[size_t(first)] < strong) ++first;
    while (last > first && env[size_t(last)] < strong) --last;
    std::erase_if(beats, [&](int64_t b) { return double(b) < double(first) - period / 2 || double(b) > double(last) + period / 2; });
    if (beats.size() < size_t(2 * perBar)) return grid;

    // Confidence: the envelope on the beats against everywhere.
    double on = 0;
    for (int64_t b : beats) {
        float m = 0;
        for (int64_t j = std::max<int64_t>(0, b - 1); j <= std::min<int64_t>(int64_t(hops) - 1, b + 1); ++j) m = std::max(m, env[size_t(j)]);
        on += m;
    }
    const double all = std::accumulate(env.begin() + first, env.begin() + last + 1, 0.0) / double(last - first + 1);
    grid.confidence = all > 0 ? on / double(beats.size()) / all : 0;

    // Onto the transients: each beat to the nearest onset within 30 ms; the
    // ones without one keep their place, shifted by the median offset of
    // those that had one (the envelope's frames sit a little after attacks).
    const std::vector<uint32_t> onsets = findOnsets(src, frames, channels, rate);
    const double near = 0.03 * rate;
    auto hopFrame = [&](int64_t h) { return double(h) * kHop + kN / 2 - kHop / 2.0; };
    std::vector<double> at(beats.size());
    std::vector<bool> snapped(beats.size(), false);
    std::vector<double> offsets;
    for (size_t i = 0; i < beats.size(); ++i) {
        const double f = hopFrame(beats[i]);
        at[i] = f;
        auto it = std::lower_bound(onsets.begin(), onsets.end(), uint32_t(std::max(0.0, f - near)));
        double bestD = near;
        for (; it != onsets.end() && double(*it) <= f + near; ++it)
            if (std::abs(double(*it) - f) <= bestD) { bestD = std::abs(double(*it) - f); at[i] = *it; snapped[i] = true; }
        if (snapped[i]) offsets.push_back(at[i] - f);
    }
    if (!offsets.empty()) {
        std::nth_element(offsets.begin(), offsets.begin() + ptrdiff_t(offsets.size() / 2), offsets.end());
        const double shift = offsets[offsets.size() / 2];
        for (size_t i = 0; i < at.size(); ++i)
            if (!snapped[i]) at[i] += shift;
    }
    for (size_t i = 0; i < at.size(); ++i) {
        const double f = std::clamp(at[i], 0.0, double(frames - 1));
        if (!grid.beats.empty() && f <= grid.beats.back()) continue;
        grid.beats.push_back(uint32_t(std::llround(f)));
    }
    if (grid.beats.size() < size_t(2 * perBar)) return BeatGrid{};

    // Tempo from the beats themselves: the median spacing.
    std::vector<double> gaps;
    for (size_t i = 1; i < grid.beats.size(); ++i) gaps.push_back(double(grid.beats[i] - grid.beats[i - 1]));
    std::nth_element(gaps.begin(), gaps.begin() + ptrdiff_t(gaps.size() / 2), gaps.end());
    grid.bpm = 60.0 * rate / gaps[gaps.size() / 2];

    // Downbeat: the beat of the bar with the most low end over the half beat
    // after it (a kick with the bass note that starts the bar outweighs a
    // kick alone). Near ties, within 15% (kick on 1 and 3, no bass): the
    // one whose bars line up best with where the music starts, as songs and
    // loops usually start on a downbeat.
    std::vector<double> phase(size_t(perBar), 0);
    for (size_t i = 0; i < grid.beats.size(); ++i) {
        const int64_t h = int64_t(std::llround((double(grid.beats[i]) - (kN / 2 - kHop / 2.0)) / kHop));
        double m = 0;
        for (int64_t j = std::max<int64_t>(0, h); j < std::min<int64_t>(int64_t(hops), h + int64_t(period / 2) + 1); ++j) m += low[size_t(j)];
        phase[i % size_t(perBar)] += m;
    }
    const double top = *std::max_element(phase.begin(), phase.end());
    const double bar = perBar * 60.0 * rate / grid.bpm, start = double(first) * kHop;
    double nearest = INFINITY;
    for (size_t p = 0; p < phase.size() && p < grid.beats.size(); ++p) {
        if (phase[p] < 0.85 * top) continue;
        const double d = std::fmod(std::max(0.0, double(grid.beats[p]) - start), bar);
        const double off = std::min(d, bar - d);
        if (off < nearest) { nearest = off; grid.downbeat = uint32_t(p); }
    }
    return grid;
}

}  // namespace daw::media
