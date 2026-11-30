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
#include <cstdio>
#include <cstdlib>
#include <numeric>
#include <string>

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
    std::vector<float> flux(hops, 0), low(hops, 0), body(hops, 0), crack(hops, 0);
    std::vector<float> window(kN);
    for (size_t i = 0; i < kN; ++i) window[i] = float(0.5 - 0.5 * std::cos(2 * 3.14159265358979323846 * double(i) / kN));
    const size_t lowBins = std::max<size_t>(2, size_t(150.0 * kN / rate));
    // A snare's body (150 Hz to 1 kHz) and its crack (1.5 to 5 kHz), unsquashed like the low end.
    const size_t bodyTop = size_t(1000.0 * kN / rate), crackLo = size_t(1500.0 * kN / rate), crackTop = std::min(kN / 2 - 1, size_t(5000.0 * kN / rate));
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
            float sum = 0, lsum = 0, bsum = 0, csum = 0;
            for (size_t k = 1; k < kN / 2; ++k) {
                const float a = std::abs(buf[k]);
                mag[k] = std::log1p(100.0f * a);
                sum += std::max(0.0f, mag[k] - prev[k]);
                if (k <= lowBins) lsum += a;  // the low end's level, unsquashed
                else if (k <= bodyTop) bsum += a;
                else if (k >= crackLo && k <= crackTop) csum += a;
            }
            if (h >= h0) {
                low[h] = lsum, body[h] = bsum, crack[h] = csum;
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

    // Tempo per stretch (Leo 2026-11-29, tempo recs 1 and 4): a long jam doesn't hold one tempo, and a part that
    // repeats every 3 or 5 sixteenths fools the plain autocorrelation (a jam read 108.8 for 136, a house loop 102 for
    // 128). In windows of 12 s every 4 s, each lag of 50-220 BPM is scored by the window's autocorrelation, a
    // log-normal around 120 BPM (an octave wide, so half and double tempos lose). Then the low end's hits (kicks,
    // bass notes) vote, only between that pick, its double (with about a kick a beat) and its slips (2/3, 3/4, 4/5
    // and back): they gather on the sixteenths of the right tempo and spread at a slip, where most fall between; a
    // slip must gather 2.5 times better to win. A path through the windows (Viterbi) follows the tempo as it drifts
    // or changes, paying for each jump, so a stretch holds its tempo unless the playing clearly moves.
    // TOGEDA_TEMPO_DEBUG=1 prints each window's tempo, =2 also each window's votes (native builds).
    const double hopsPerSec = double(rate) / kHop;
    // Lags of 50-220 BPM; a short file (a loop of a bar or two) only up to a third of its length, so a 1.7 s loop
    // at 138 still has its beat (it had none under 4.8 s).
    const size_t lagMin = size_t(std::floor(hopsPerSec * 60 / 220)), lagMax = std::min(size_t(std::ceil(hopsPerSec * 60 / 50)), hops / 3);
    if (lagMax < lagMin * 2) return grid;
    const bool shortFile = double(frames) / rate < 40;
    const double lag120 = hopsPerSec * 60 / 120;
    // The low end's hits: a rise of 6 dB or more from one hop to the next (10.7 ms), the strongest within 43 ms,
    // loud in the low end (within 15 dB of its 95th percentile) and at least half the 90th percentile's rise.
    std::vector<double> hits;
    {
        std::vector<float> db(hops), rise(hops, 0);
        for (size_t h = 0; h < hops; ++h) db[h] = 20.0f * std::log10(low[h] + 1e-6f);
        std::vector<float> lv(db);
        std::sort(lv.begin(), lv.end());
        const float loud = lv[size_t(double(lv.size() - 1) * 0.95)] - 15;
        // Rises from no more than 40 dB under the loud level: a hit out of digital silence otherwise rises 150 dB
        // and one over a fading tail 30, and the 90th percentile's half dropped every other kick of a loop file.
        for (size_t h = 0; h < hops; ++h) db[h] = std::max(db[h], loud - 25);
        for (size_t h = 1; h < hops; ++h) rise[h] = db[h] - db[h - 1];
        std::vector<size_t> peaks;
        for (size_t h = 1; h + 1 < hops; ++h) {
            if (rise[h] < 6) continue;
            float top = db[h];
            for (size_t j = h; j < std::min(hops, h + 4); ++j) top = std::max(top, db[j]);
            if (top < loud) continue;
            bool best = true;
            for (size_t j = h > 4 ? h - 4 : 0; j <= std::min(hops - 1, h + 4) && best; ++j) if (rise[j] > rise[h] || (rise[j] == rise[h] && j < h)) best = false;
            if (best) peaks.push_back(h);
        }
        std::vector<float> rs;
        for (size_t h : peaks) rs.push_back(rise[h]);
        std::sort(rs.begin(), rs.end());
        const float strong = rs.empty() ? 0 : rs[size_t(double(rs.size() - 1) * 0.9)];
        // The hop where the rise is, a little after the hit's start: the same lag at every hit, so the phases agree.
        for (size_t h : peaks) if (rise[h] >= strong / 2) hits.push_back(double(h));
    }
    // Snares and claps: the crack and the body rising together (6 and 3 dB from one hop to the next, within a
    // hop), the crack loud (within 8 dB of its 99.5th percentile: hats are quieter), the strongest within 43 ms, and no kick
    // within 2 hops (a kick's click has a crack too). Hats have the crack's rise without the body's.
    std::vector<double> snares;
    {
        std::vector<float> cdb(hops), bdb(hops);
        for (size_t h = 0; h < hops; ++h) cdb[h] = 20.0f * std::log10(crack[h] + 1e-6f), bdb[h] = 20.0f * std::log10(body[h] + 1e-6f);
        std::vector<float> lv(cdb);
        std::sort(lv.begin(), lv.end());
        const float loud = lv[size_t(double(lv.size() - 1) * 0.995)] - 8;
        // Rises from no more than 40 dB under each band's top (out of digital silence they're meaningless).
        std::vector<float> bv(bdb);
        std::sort(bv.begin(), bv.end());
        const float bodyTopDb = bv[size_t(double(bv.size() - 1) * 0.995)];
        for (size_t h = 0; h < hops; ++h) cdb[h] = std::max(cdb[h], loud + 8 - 40), bdb[h] = std::max(bdb[h], bodyTopDb - 40);
        // Over one hop or two: a hit late in a hop splits its rise between two.
        const auto riseAt = [&](const std::vector<float>& d, size_t h) { return h > 1 ? std::max(d[h] - d[h - 1], d[h] - d[h - 2]) : 0.0f; };
        for (size_t h = 2; h + 2 < hops; ++h) {
            const float cr = riseAt(cdb, h);
            if (cr < 6 || std::max({riseAt(bdb, h - 1), riseAt(bdb, h), riseAt(bdb, h + 1)}) < 3) continue;
            if (std::max({cdb[h], cdb[h + 1], cdb[h + 2]}) < loud) continue;
            bool best = true;
            for (size_t j = h > 4 ? h - 4 : 0; j <= std::min(hops - 1, h + 4) && best; ++j) if (j != h && (riseAt(cdb, j) > cr || (riseAt(cdb, j) == cr && j < h))) best = false;
            if (!best) continue;
            // A kick under it: a low-end hit within 2 hops with more low end than body (a snare's own body leaks
            // into the low end and makes a hit there too).
            const auto k = std::lower_bound(hits.begin(), hits.end(), double(h) - 2.5);
            if (k != hits.end() && *k <= double(h) + 2.5 && low[size_t(*k) + 1 < hops ? size_t(*k) + 1 : size_t(*k)] > body[std::min(hops - 1, h + 1)]) continue;
            snares.push_back(double(h));
        }
    }
    // The envelope a little smoothed for the autocorrelation (a 5-hop triangle): its peaks are a hop or two wide,
    // so a period between whole lags read far lower than its double, which lands nearer a whole lag.
    std::vector<float> soft(hops, 0);
    for (size_t h = 0; h < hops; ++h) {
        float v = 3 * env[h];
        if (h >= 1) v += 2 * env[h - 1];
        if (h >= 2) v += env[h - 2];
        if (h + 1 < hops) v += 2 * env[h + 1];
        if (h + 2 < hops) v += env[h + 2];
        soft[h] = v / 9;
    }
    const size_t W = std::min(hops, size_t(12 * hopsPerSec)), S = size_t(4 * hopsPerSec);
    const size_t nW = hops <= W ? 1 : (hops - W) / S + 1, nL = lagMax - lagMin + 1;
    std::vector<double> local(nW * nL, 0), refined(nW * nL, 0);
    // The lag the low end's hits settled in each window (a rule fired, or kept the pick against a slip), or none.
    std::vector<size_t> settled(nW, SIZE_MAX);
    // TOGEDA_TEMPO_DEBUG=2: each window's pick, its hits and every slip's vote, printed in order after.
    const char* dbgEnv = std::getenv("TOGEDA_TEMPO_DEBUG");
    const bool dbg = dbgEnv && dbgEnv[0] == '2';
    std::vector<std::string> dbgLines(dbg ? nW : 0);
    parallel()(nW, [&](size_t w) {
        const size_t a = w + 1 == nW && nW > 1 ? hops - W : w * S, e = std::min(hops, a + W);
        std::vector<double> ac(lagMax + 2, 0);
        double top = 0;
        for (size_t lag = lagMin; lag <= lagMax + 1 && lag < e - a; ++lag) {
            double sum = 0;
            for (size_t h = a + lag; h < e; ++h) sum += double(soft[h]) * soft[h - lag];
            ac[lag] = sum / double(e - a - lag);
            top = std::max(top, ac[lag]);
        }
        const auto h0 = std::lower_bound(hits.begin(), hits.end(), double(a)), h1 = std::lower_bound(hits.begin(), hits.end(), double(e));
        const size_t nh = size_t(h1 - h0);
        double* base = &local[w * nL];
        for (size_t lag = lagMin; lag <= lagMax; ++lag) {
            const double o = std::log2(double(lag) / lag120);
            // The autocorrelation's peak height when the peak is at this lag (between whole lags it shows lower on
            // both sides; a peak at 82.7 hops read 1.0 at 83 but its half, 41.4, only 0.46 at 41).
            double acv = ac[lag];
            if (lag > lagMin && ac[lag] >= ac[lag - 1] && ac[lag] >= ac[lag + 1]) {
                const double l = ac[lag - 1], c = ac[lag], r = ac[lag + 1], d = l - 2 * c + r;
                if (d < 0) acv = c - (l - r) * (l - r) / (8 * d);
            }
            base[lag - lagMin] = (top > 0 ? std::max(0.0, acv) / top : 0) * std::exp(-0.5 * o * o);
            // Between lags: the peak's top by a parabola through its neighbours.
            double p = double(lag);
            const double l = ac[lag - 1 >= lagMin ? lag - 1 : lag], c = ac[lag], r = ac[lag + 1], d = l - 2 * c + r;
            if (d < 0 && lag > lagMin) p += std::clamp(0.5 * (l - r) / d, -0.5, 0.5);
            refined[w * nL + lag - lagMin] = p;
        }
        if (nh < (shortFile ? 4u : 8u)) return;
        // The low end's vote, only between the autocorrelation's pick and its slips (2/3, 3/4, 4/5 and back): the
        // hits gather on the sixteenths of the right tempo and spread at a slip, where most fall between. Octaves
        // stay the autocorrelation's and the prior's: a finer grid always gathers at least as well.
        const auto gather = [&](double per) {
            double cx = 0, cy = 0;
            for (auto it = h0; it != h1; ++it) { const double ph = 2 * 3.14159265358979323846 * *it / per; cx += std::cos(ph), cy += std::sin(ph); }
            return std::hypot(cx, cy) / double(nh);
        };
        // At the best period within half a lag (a whole lag off drifts a sixteenth over a window).
        const auto vote = [&](double lag) {
            double together = 0;
            for (int q = -10; q <= 10; ++q) together = std::max(together, gather((lag + q * 0.05) / 4));
            return (0.15 + together) * (0.15 + together);
        };
        // The best lag of the base score within 3% of a lag.
        const auto peakNear = [&](double lag) {
            const size_t lo = size_t(std::max(double(lagMin), std::floor(lag * 0.97))), hi = size_t(std::min(double(lagMax), std::ceil(lag * 1.03)));
            size_t best = lo;
            for (size_t l = lo; l <= hi; ++l) if (base[l - lagMin] > base[best - lagMin]) best = l;
            return best;
        };
        const double top0 = *std::max_element(base, base + nL);
        size_t pick = size_t(std::max_element(base, base + nL) - base) + lagMin;
        // Half the tempo: kicks on every beat fall half the time on the slow beat's off-beat, so their phases in
        // the slow beat cancel (a jam read 68 for 136) and agree at the double. Only with about a hit a beat at
        // the double: a hip-hop kick (1, the and of 2) agrees at the double too, with far fewer hits.
        if (const double half = refined[w * nL + pick - lagMin] / 2; half >= double(lagMin)) {
            const size_t c = peakNear(half);
            const double perBeat = double(nh) * double(c) / double(e - a), gc = gather(refined[w * nL + c - lagMin]), gp = gather(refined[w * nL + pick - lagMin]);
            if (base[c - lagMin] >= 0.2 * top0 && perBeat >= 0.6 && gc >= 0.5 && gp < 0.5 * gc) pick = c, settled[w] = c - lagMin;
            // A backbeat says it too: at half the tempo the snares on 2 and 4 land on the slow beat's off-beats,
            // half a beat from the kicks, where a backbeat never is (drum and bass read 87 for 174).
            else if (base[c - lagMin] >= 0.2 * top0) {
                const auto s0 = std::lower_bound(snares.begin(), snares.end(), double(a)), s1 = std::lower_bound(snares.begin(), snares.end(), double(e));
                if (s1 - s0 >= 4) {
                    const double per = refined[w * nL + pick - lagMin], tau = 2 * 3.14159265358979323846;
                    double kx = 0, ky = 0, sx = 0, sy = 0;
                    for (auto it = h0; it != h1; ++it) kx += std::cos(tau * *it / per), ky += std::sin(tau * *it / per);
                    for (auto it = s0; it != s1; ++it) sx += std::cos(tau * *it / per), sy += std::sin(tau * *it / per);
                    const double sl = std::hypot(sx, sy) / double(s1 - s0), kl = std::hypot(kx, ky) / double(nh);
                    double d = std::abs(std::atan2(sy, sx) - std::atan2(ky, kx));
                    if (d > tau / 2) d = tau - d;
                    // About a snare a slow beat, each away from the kicks: a backbeat (every other beat) at the double.
                    const double snPerBeat = double(s1 - s0) * per / double(e - a);
                    if ((sl >= 0.5 && kl >= 0.3 && d > 0.6 * tau / 2) || (sl >= 0.6 && snPerBeat > 0.7 && snPerBeat < 1.3 && d > 0.4 * tau / 2)) pick = c, settled[w] = c - lagMin;
                }
            }
        }
        const double pv = vote(refined[w * nL + pick - lagMin]), pb = base[pick - lagMin];
        char line[256];
        if (dbg) {
            const size_t ns = size_t(std::lower_bound(snares.begin(), snares.end(), double(e)) - std::lower_bound(snares.begin(), snares.end(), double(a)));
            std::snprintf(line, sizeof line, "%7.1f s  ac %.1f  pick %.1f  vote %.2f  kicks %zu  snares %zu |", double(a) / hopsPerSec, 60 * hopsPerSec / double(std::max_element(base, base + nL) - base + lagMin), 60 * hopsPerSec / double(pick), pv, nh, ns);
            dbgLines[w] = line;
        }
        size_t win = pick;
        double winScore = pv, others = 0;
        for (const double r : {2.0 / 3, 3.0 / 4, 4.0 / 5, 5.0 / 4, 4.0 / 3, 3.0 / 2}) {
            const double want = double(pick) * r;
            if (want < double(lagMin) || want > double(lagMax)) continue;
            const size_t c = peakNear(want);
            if (base[c - lagMin] < 0.2 * pb) continue;  // no beat there at all
            double v = vote(refined[w * nL + c - lagMin]);
            // The slips swing and shuffles look like: at 2/3 of the lag the faster tempo's sixteenths hold the
            // beat's triplets, at 4/3 the slower tempo's sixteenths are them. Hits the beat's triplets gather as
            // well stay its swing.
            if (r < 0.7 || std::abs(r - 4.0 / 3) < 0.01) {
                double trip = 0;
                for (int q = -10; q <= 10; ++q) trip = std::max(trip, gather((refined[w * nL + pick - lagMin] + q * 0.05) / 3));
                // Both readings hold the hits then (a shuffle at 100 is straight sixteenths at 75, a hip-hop kick at
                // 96 triplets at 128). The snares settle it, on the beat at the right tempo; without them, or when
                // they fit both, the one nearer 120 BPM wins, as the prior would have it.
                const auto prior = [&](double lag) { const double o = std::log2(lag / lag120); return std::exp(-0.5 * o * o); };
                bool keep = prior(double(c)) <= prior(double(pick));
                if (const auto s0 = std::lower_bound(snares.begin(), snares.end(), double(a)), s1 = std::lower_bound(snares.begin(), snares.end(), double(e)); s1 - s0 >= 4) {
                    const auto onBeat = [&](double per) {
                        double x = 0, y = 0;
                        for (auto it = s0; it != s1; ++it) x += std::cos(2 * 3.14159265358979323846 * *it / per), y += std::sin(2 * 3.14159265358979323846 * *it / per);
                        return std::hypot(x, y) / double(s1 - s0);
                    };
                    const double oc = onBeat(refined[w * nL + c - lagMin]), op = onBeat(refined[w * nL + pick - lagMin]);
                    if (std::abs(oc - op) >= 0.15) keep = oc < op;
                }
                if ((0.15 + trip) * (0.15 + trip) > 0.6 * v && keep) v = 0, settled[w] = pick - lagMin;
            }
            if (dbg) { std::snprintf(line, sizeof line, " %.1f(%.2f, %.2f)", 60 * hopsPerSec / double(c), base[c - lagMin] / pb, v); dbgLines[w] += line; }
            if (v > 2.5 * pv && v > winScore) win = c, winScore = v;
            others = std::max(others, v);
        }
        // The pick's hits gather twice as well as at any slip: confirmed.
        if (win == pick && others > 0 && pv >= 2 * others && settled[w] == SIZE_MAX) settled[w] = pick - lagMin;
        if (dbg) { std::snprintf(line, sizeof line, " -> %.1f", 60 * hopsPerSec / double(win)); dbgLines[w] += line; }
        if (win != pick) settled[w] = win - lagMin;
        if (win != size_t(std::max_element(base, base + nL) - base) + lagMin) base[win - lagMin] = std::max(base[win - lagMin], 2 * top0);
    });
    // The path: log scores, minus a jump's cost (squared log2 change, times 40: 136 to 110 costs 3.6, a 2% drift 0.02).
    std::vector<double> pathScore(nL), next(nL);
    std::vector<uint32_t> prevOf(nW * nL, 0);
    for (size_t l = 0; l < nL; ++l) pathScore[l] = std::log(local[l] + 1e-6);
    for (size_t w = 1; w < nW; ++w) {
        for (size_t l = 0; l < nL; ++l) {
            double top = -1e300;
            uint32_t arg = 0;
            const double ll = std::log2(double(l + lagMin));
            for (size_t k = 0; k < nL; ++k) {
                const double j = ll - std::log2(double(k + lagMin)), v = pathScore[k] - 40 * j * j;
                if (v > top) top = v, arg = uint32_t(k);
            }
            next[l] = top + std::log(local[w * nL + l] + 1e-6);
            prevOf[w * nL + l] = arg;
        }
        pathScore.swap(next);
    }
    std::vector<double> windowPeriod(nW), windowSure(nW, 0), windowRival(nW, 0);
    std::vector<size_t> pathLag(nW, 0);
    {
        size_t l = size_t(std::max_element(pathScore.begin(), pathScore.end()) - pathScore.begin());
        for (size_t w = nW; w-- > 0;) {
            windowPeriod[w] = refined[w * nL + l];
            // How sure: the path's lag against the best other one more than 4% away (its octaves count too:
            // half or double is the commonest doubt).
            const double win = local[w * nL + l];
            size_t rival = l;
            double second = 0;
            for (size_t k = 0; k < nL; ++k)
                if (std::abs(std::log2(double(k + lagMin) / double(l + lagMin))) > 0.06 && local[w * nL + k] > second) second = local[w * nL + k], rival = k;
            windowSure[w] = win > 0 ? std::clamp(1 - second / win, 0.0, 1.0) : 0;
            // The hits settled it: as sure as a clear margin.
            if (settled[w] == l) windowSure[w] = std::max(windowSure[w], 0.5);
            windowRival[w] = refined[w * nL + rival];
            pathLag[w] = l;
            if (w) l = prevOf[w * nL + l];
        }
    }
    // A stretch at a slip of the take's own tempo (4/5, 2/3, 3/4 and back) while that tempo still fits it well is
    // the hits thinning out, not the playing moving: a jam read 108.8 for its last minutes at 136, its snares
    // sparse and 136 still fitting 0.6 of 108.8. A real change leaves the old tempo far behind there.
    if (nW >= 8) {
        size_t mainLag = 0, mainCount = 0;
        for (size_t w = 0; w < nW; ++w) {
            size_t n = 0;
            for (size_t k = 0; k < nW; ++k) n += std::abs(std::log2(double(pathLag[k] + lagMin) / double(pathLag[w] + lagMin))) < 0.03;
            if (n > mainCount) mainCount = n, mainLag = pathLag[w];
        }
        if (mainCount * 5 >= nW * 3)
            for (size_t w0 = 0; w0 < nW;) {
                size_t w1 = w0 + 1;
                while (w1 < nW && std::abs(std::log2(double(pathLag[w1] + lagMin) / double(pathLag[w1 - 1] + lagMin))) < 0.03) ++w1;
                std::vector<size_t> run(pathLag.begin() + long(w0), pathLag.begin() + long(w1));
                std::nth_element(run.begin(), run.begin() + long(run.size() / 2), run.end());
                const double r = double(run[run.size() / 2] + lagMin) / double(mainLag + lagMin);
                bool slip = false;
                for (const double q : {2.0 / 3, 3.0 / 4, 4.0 / 5, 5.0 / 4, 4.0 / 3, 3.0 / 2}) slip |= std::abs(std::log2(r / q)) < 0.03;
                if (slip) {
                    double fit = 0;
                    std::vector<size_t> at(w1 - w0);
                    for (size_t w = w0; w < w1; ++w) {
                        size_t best = mainLag;
                        for (size_t k = 0; k < nL; ++k)
                            if (std::abs(std::log2(double(k + lagMin) / double(mainLag + lagMin))) < 0.03 && local[w * nL + k] > local[w * nL + best]) best = k;
                        at[w - w0] = best;
                        fit += local[w * nL + best] / std::max(local[w * nL + pathLag[w]], 1e-9);
                    }
                    fit /= double(w1 - w0);
                    if (dbg) std::fprintf(stderr, "slip stretch %zu-%zu at %.1f: the take's %.1f fits %.2f\n", w0, w1 - 1, 60 * hopsPerSec / double(run[run.size() / 2] + lagMin), 60 * hopsPerSec / double(mainLag + lagMin), fit);
                    if (fit >= 0.4)
                        for (size_t w = w0; w < w1; ++w) windowPeriod[w] = refined[w * nL + at[w - w0]], windowSure[w] = std::min(windowSure[w], 0.3), windowRival[w] = refined[w * nL + pathLag[w]], pathLag[w] = at[w - w0];
                }
                w0 = w1;
            }
    }
    // One or two windows off between two that agree are the switch between readings, not the playing (live_jam
    // read 132.4, 111.4 for 8 s between 136 and 136): they take their neighbours' tempo.
    for (size_t w = 1; w + 1 < nW; ++w)
        for (size_t n = 1; n <= 2 && w + n < nW; ++n) {
            const double before = windowPeriod[w - 1], after = windowPeriod[w + n];
            if (std::abs(std::log(after / before)) >= std::log(1.02)) continue;
            bool off = false;
            for (size_t k = w; k < w + n; ++k) off |= std::abs(std::log(windowPeriod[k] / before)) >= std::log(1.02);
            if (!off) continue;
            for (size_t k = w; k < w + n; ++k) windowPeriod[k] = before + (after - before) * double(k - w + 1) / double(n + 1);
            break;
        }
    // A loop file (under 40 s) is almost always a whole number of bars long: a tempo within 1.5% of the one
    // found that makes it 1, 2, 3, 4, 6, 8, 12 or 16 bars is taken exactly (bars of perBar beats).
    double wholeBars = 0;
    if (const double secs = double(frames) / rate; shortFile) {
        std::vector<double> ps(windowPeriod);
        std::sort(ps.begin(), ps.end());
        const double found = 60 * hopsPerSec / ps[ps.size() / 2];
        double bestOff = std::log(1.015);
        for (const int bars : {1, 2, 3, 4, 6, 8, 12, 16}) {
            const double b = 60.0 * perBar * bars / secs, off = std::abs(std::log(b / found));
            if (off < bestOff) bestOff = off, wholeBars = b;
        }
        if (wholeBars > 0) for (double& p : windowPeriod) p = 60 * hopsPerSec / wholeBars;
    }
    for (const auto& l : dbgLines) std::fprintf(stderr, "%s\n", l.c_str());
    if (std::getenv("TOGEDA_TEMPO_DEBUG")) {
        std::fprintf(stderr, "windows:");
        for (size_t w = 0; w < nW; ++w) std::fprintf(stderr, " %.1f", 60 * hopsPerSec / windowPeriod[w]);
        std::fprintf(stderr, "\n");
    }
    // Each hop's period: from the windows' centres, in a straight line between them.
    std::vector<double> periodAt(hops);
    {
        const auto centre = [&](size_t w) { const size_t a = w + 1 == nW && nW > 1 ? hops - W : w * S; return double(a) + double(std::min(hops, a + W) - a) / 2; };
        size_t w = 0;
        for (size_t h = 0; h < hops; ++h) {
            while (w + 1 < nW && centre(w + 1) <= double(h)) ++w;
            if (w + 1 >= nW || double(h) <= centre(0)) { periodAt[h] = windowPeriod[double(h) <= centre(0) ? 0 : w]; continue; }
            const double c0 = centre(w), c1 = centre(w + 1), x = (double(h) - c0) / (c1 - c0);
            periodAt[h] = windowPeriod[w] * (1 - x) + windowPeriod[w + 1] * x;
        }
    }
    std::vector<double> sortedP(windowPeriod);
    std::sort(sortedP.begin(), sortedP.end());
    const double period = sortedP[sortedP.size() / 2];

    // Beats: score(t) = env(t) + the best of score(t - d) less a penalty for
    // d straying from the period there (log ratio squared).
    constexpr double kTight = 100;
    std::vector<double> score(hops, 0);
    std::vector<int64_t> back(hops, -1);
    for (int64_t t = 0; t < int64_t(hops); ++t) {
        const double pt = periodAt[size_t(t)];
        const int64_t dMin = int64_t(std::round(pt / 2)), dMax = int64_t(std::round(pt * 2));
        double top = 0;
        int64_t from = -1;
        for (int64_t d = dMin; d <= dMax && t - d >= 0; ++d) {
            const double l = std::log(double(d) / pt);
            const double s = score[size_t(t - d)] - kTight * l * l;
            if (from < 0 || s > top) { top = s; from = t - d; }
        }
        score[size_t(t)] = env[size_t(t)] + (from >= 0 ? std::max(0.0, top) : 0.0);
        back[size_t(t)] = from >= 0 && top > 0 ? from : -1;
    }
    // The last beat: the best score within a period of the end.
    int64_t t = int64_t(hops) - 1;
    for (int64_t i = int64_t(hops) - 1; i >= std::max<int64_t>(0, int64_t(hops) - int64_t(periodAt[hops - 1])); --i)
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
    if (beats.size() < size_t((shortFile ? 1 : 2) * perBar)) return grid;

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
    if (grid.beats.size() < size_t((shortFile ? 1 : 2) * perBar)) return BeatGrid{};

    // Tempo from the beats themselves: the median spacing.
    std::vector<double> gaps;
    for (size_t i = 1; i < grid.beats.size(); ++i) gaps.push_back(double(grid.beats[i] - grid.beats[i - 1]));
    std::nth_element(gaps.begin(), gaps.begin() + ptrdiff_t(gaps.size() / 2), gaps.end());
    grid.bpm = wholeBars > 0 ? wholeBars : 60.0 * rate / gaps[gaps.size() / 2];
    // The stretches: windows within 2% of the stretch's first joined, each from its first window's centre (the
    // first at 0), at the median of its windows' tempos; its sureness the windows' mean, its rival the least sure
    // window's.
    for (size_t w = 0; w < nW;) {
        const double first = 60 * hopsPerSec / windowPeriod[w];
        std::vector<double> bpms;
        TempoStretch st{uint32_t(std::min<double>(double(frames - 1), double(w == 0 ? 0 : (w + 1 == nW && nW > 1 ? hops - W : w * S) + W / 2) * kHop)), 0, 0, 0};
        double least = 2;
        size_t v = w;
        for (; v < nW && std::abs(std::log(60 * hopsPerSec / windowPeriod[v] / first)) < std::log(1.02); ++v) {
            bpms.push_back(60 * hopsPerSec / windowPeriod[v]);
            st.sure += windowSure[v];
            if (windowSure[v] < least) least = windowSure[v], st.rivalBpm = 60 * hopsPerSec / windowRival[v];
        }
        std::sort(bpms.begin(), bpms.end());
        st.bpm = bpms[bpms.size() / 2], st.sure /= double(v - w);
        grid.stretches.push_back(st);
        w = v;
    }
    if (wholeBars > 0) for (auto& st : grid.stretches) st.bpm = wholeBars;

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
