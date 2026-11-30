// Hits and tones apart (Leo 2026-11-30, "recs" 4 on the Demucs page): harmonic-percussive separation as plain
// DSP (Fitzgerald's median filters, 2010), no model. In a spectrogram a hit is a vertical line (every frequency
// at once) and a held note a horizontal one; a median across frequency keeps the first, a median across time the
// second, and soft masks from the two split the audio into a percussive and a tonal layer that add up to it.
//
// findHits looks for hits in the percussive layer, where a pad or a bass under the drums no longer hides them,
// and also takes a soft hit that rises well over the quietest of the 27 ms before it (a ghost note on the ring of
// the hit before, which the loudest of that window hides: the slice check of 2026-11-30 missed 14 soft hats in a
// hats loop that way). Where each attack starts is still read on the audio itself, so timing stays sample-sharp.

#include <algorithm>
#include <cmath>
#include <complex>
#include <vector>

#include "daw/media.h"

namespace daw::media {
namespace {
constexpr double kPi = 3.14159265358979323846;  // MSVC has no M_PI without _USE_MATH_DEFINES

void fftInPlace(std::vector<std::complex<float>>& a, bool inverse) {
    const size_t n = a.size();
    for (size_t i = 1, j = 0; i < n; ++i) {
        size_t bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) std::swap(a[i], a[j]);
    }
    for (size_t len = 2; len <= n; len <<= 1) {
        const double ang = 2 * kPi / double(len) * (inverse ? 1 : -1);
        const std::complex<float> wl(float(std::cos(ang)), float(std::sin(ang)));
        for (size_t i = 0; i < n; i += len) {
            std::complex<float> w(1, 0);
            for (size_t k = 0; k < len / 2; ++k) {
                const auto u = a[i + k], v = a[i + k + len / 2] * w;
                a[i + k] = u + v;
                a[i + k + len / 2] = u - v;
                w *= wl;
            }
        }
    }
}

float median(std::vector<float>& v) {
    const size_t m = v.size() / 2;
    std::nth_element(v.begin(), v.begin() + std::ptrdiff_t(m), v.end());
    return v[m];
}

}  // namespace

void splitLayers(const float* src, size_t frames, uint32_t channels, uint32_t rate, std::vector<float>* perc,
                 std::vector<float>* tonal) {
    if (perc) perc->assign(frames, 0.f);
    if (tonal) tonal->assign(frames, 0.f);
    if (channels == 0 || rate == 0 || frames == 0) return;
    // A 21 ms window, a quarter of it a hop; 17 frames (about 90 ms) across time, 17 bins (about 800 Hz) across frequency.
    size_t n = 256;
    while (n < size_t(rate) * 21 / 1000) n <<= 1;
    const size_t hop = n / 4, bins = n / 2 + 1, span = 8;
    std::vector<float> win(n);
    for (size_t i = 0; i < n; ++i) win[i] = float(0.5 - 0.5 * std::cos(2 * kPi * double(i) / double(n)));
    // Frames from -n + hop so the first samples are covered by full overlap.
    const int64_t first = -int64_t(n) + int64_t(hop);
    const size_t count = size_t((int64_t(frames) - first + int64_t(hop) - 1) / int64_t(hop));
    auto mono = [&](int64_t f) -> float {
        if (f < 0 || f >= int64_t(frames)) return 0.f;
        float v = 0;
        for (uint32_t c = 0; c < channels; ++c) v += src[size_t(f) * channels + c];
        return v / float(channels);
    };
    // A ring of 2 * span + 1 frames: each frame's spectrum and magnitudes; frame t is masked once t + span is in.
    const size_t ring = 2 * span + 1;
    std::vector<std::vector<std::complex<float>>> spec(ring, std::vector<std::complex<float>>(n));
    std::vector<std::vector<float>> mag(ring, std::vector<float>(bins, 0.f));
    std::vector<float> norm(frames, 0.f), col, row;
    col.reserve(ring);
    row.reserve(2 * span + 1);
    std::vector<std::complex<float>> buf(n);
    auto analyse = [&](size_t t) {
        auto& s = spec[t % ring];
        const int64_t at = first + int64_t(t * hop);
        for (size_t i = 0; i < n; ++i) s[i] = {mono(at + int64_t(i)) * win[i], 0.f};
        fftInPlace(s, false);
        for (size_t k = 0; k < bins; ++k) mag[t % ring][k] = std::abs(s[k]);
    };
    auto out = [&](size_t t) {
        const auto& m = mag[t % ring];
        const auto& s = spec[t % ring];
        std::vector<std::complex<float>> p(n), h(n);
        for (size_t k = 0; k < bins; ++k) {
            col.clear();
            for (size_t d = 0; d < ring; ++d) {
                const int64_t u = int64_t(t) + int64_t(d) - int64_t(span);
                col.push_back(u < 0 || u >= int64_t(count) ? 0.f : mag[size_t(u) % ring][k]);
            }
            row.clear();
            for (int64_t j = int64_t(k) - int64_t(span); j <= int64_t(k + span); ++j) row.push_back(j < 0 || j >= int64_t(bins) ? 0.f : m[size_t(j)]);
            const float H = median(col), P = median(row), hh = H * H, pp = P * P, sum = hh + pp;
            const float mp = sum > 1e-20f ? pp / sum : 0.5f;
            p[k] = s[k] * mp;
            h[k] = s[k] * (1.f - mp);
            if (k > 0 && k < n / 2) { p[n - k] = std::conj(p[k]); h[n - k] = std::conj(h[k]); }
        }
        const int64_t at = first + int64_t(t * hop);
        auto add = [&](std::vector<std::complex<float>>& x, std::vector<float>* dst) {
            if (!dst) return;
            fftInPlace(x, true);
            for (size_t i = 0; i < n; ++i) {
                const int64_t f = at + int64_t(i);
                if (f >= 0 && f < int64_t(frames)) (*dst)[size_t(f)] += x[i].real() / float(n) * win[i];
            }
        };
        add(p, perc);
        add(h, tonal);
        for (size_t i = 0; i < n; ++i) {
            const int64_t f = at + int64_t(i);
            if (f >= 0 && f < int64_t(frames)) norm[size_t(f)] += win[i] * win[i];
        }
    };
    for (size_t t = 0; t < count + span; ++t) {
        if (t < count) analyse(t);
        if (t >= span) out(t - span);
    }
    for (size_t i = 0; i < frames; ++i) {
        const float k = norm[i] > 1e-6f ? 1.f / norm[i] : 0.f;
        if (perc) (*perc)[i] *= k;
        if (tonal) (*tonal)[i] *= k;
    }
}

std::vector<uint32_t> findHits(const float* src, size_t frames, uint32_t channels, uint32_t rate) {
    if (channels == 0 || rate == 0 || frames < 8) return {};
    const size_t hop = std::max<size_t>(16, size_t(rate) * 128 / 48000);
    const size_t hops = frames / hop;
    if (hops < 4) return {};
    std::vector<float> perc;
    splitLayers(src, frames, channels, rate, &perc, nullptr);
    auto mono = [&](size_t f) {
        float v = 0;
        for (uint32_t c = 0; c < channels; ++c) v += src[f * channels + c];
        return v / float(channels);
    };
    // As findOnsets: loudness per hop and of its first difference, here of the percussive layer.
    std::vector<double> level(hops), bright(hops), whole(hops);
    float prev = 0;
    for (size_t h = 0; h < hops; ++h) {
        double e = 0, d = 0, w = 0;
        for (size_t i = h * hop; i < (h + 1) * hop; ++i) {
            const float v = perc[i], x = mono(i);
            e += double(v) * v;
            d += double(v - prev) * (v - prev);
            w += double(x) * x;
            prev = v;
        }
        level[h] = 10 * std::log10(e / double(hop) + 1e-12);
        bright[h] = 10 * std::log10(d / double(hop) + 1e-12);
        whole[h] = 10 * std::log10(w / double(hop) + 1e-12);
    }
    const double loudest = *std::max_element(whole.begin(), whole.end()), loudestHit = *std::max_element(level.begin(), level.end());
    std::vector<double> rise(hops, 0), overLow(hops, 0), sharp(hops, 0);
    const size_t back = 10;
    for (size_t h = 0; h < hops; ++h) {
        double was = -120, wasBright = -120, low = 1e9;
        for (size_t j = h > back ? h - back : 0; j < h; ++j) {
            was = std::max(was, level[j]);
            wasBright = std::max(wasBright, bright[j]);
            low = std::min(low, level[j]);
        }
        if (h == 0) low = -120;
        // A soft hit on the ring of the one before: still over the loudest of the window and 12 dB over its quietest
        // counts as a rise of 6.
        const double soft = level[h] - was >= 1.5 && level[h] - low >= 12 ? 9 : 0;
        rise[h] = std::max({0.0, level[h] - was, bright[h] - wasBright, soft});
        overLow[h] = level[h] - low;
        sharp[h] = bright[h] - wasBright;
    }
    // findOnsets' hits on the audio stay as they are; the percussive layer only adds the ones it missed.
    const std::vector<uint32_t> base = findOnsets(src, frames, channels, rate);
    std::vector<uint32_t> out;
    const int64_t gap = int64_t(0.03 * rate);
    const size_t blk = std::max<size_t>(4, hop / 8);
    for (size_t h = 0; h < hops; ++h) {
        const double loud = std::max(whole[h], h + 1 < hops ? whole[h + 1] : -120.0);
        // Loud enough as findOnsets, and the hit a real part of the sound there: the percussive layer of a held note
        // (what leaks of it) wobbles too, far under the note and far under the loudest hit.
        const double hitLoud = std::max(level[h], h + 1 < hops ? level[h + 1] : -120.0);
        if (rise[h] < 9 || overLow[h] < 12 || sharp[h] < 6 || loud < loudest - 45 || loud < -60 || hitLoud < loud - 24 || hitLoud < loudestHit - 30) continue;
        bool peak = true;
        for (size_t j = h > 3 ? h - 3 : 0; j <= std::min(hops - 1, h + 3) && peak; ++j)
            if (j != h && (rise[j] > rise[h] || (rise[j] == rise[h] && j < h))) peak = false;
        if (!peak) continue;
        // The attack's start, on the percussive layer near the peak (the audio itself can hold a pad's swell), then
        // minus 1 ms as findOnsets.
        const size_t a = (h >= 3 ? h - 3 : 0) * hop, b = std::min(frames, (h + 2) * hop);
        std::vector<double> e;
        for (size_t i = a; i + blk <= b; i += blk) {
            double s = 0;
            for (size_t j = i; j < i + blk; ++j) s += double(perc[j]) * perc[j];
            e.push_back(s);
        }
        if (e.empty()) continue;
        const double top = *std::max_element(e.begin(), e.end());
        size_t firstBlk = 0;
        while (firstBlk < e.size() && e[firstBlk] < top / 4) ++firstBlk;
        const int64_t at = std::max<int64_t>(0, int64_t(a + firstBlk * blk) - int64_t(rate / 1000));
        if (!out.empty() && at - int64_t(out.back()) < gap) continue;
        out.push_back(uint32_t(at));
    }
    std::vector<uint32_t> all = base;
    for (uint32_t f : out) {
        const auto it = std::lower_bound(base.begin(), base.end(), f);
        const bool near = (it != base.end() && int64_t(*it) - int64_t(f) < gap) || (it != base.begin() && int64_t(f) - int64_t(*(it - 1)) < gap);
        if (!near) all.push_back(f);
    }
    std::sort(all.begin(), all.end());
    return all;
}

}  // namespace daw::media
