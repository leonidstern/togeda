// One-click latency calibration (ENG-77): play three log sweeps out, record
// them back in, cross-correlate each with the sweep. The round trip is the
// median lag; three lags that disagree by more than 2 ms are "unreliable",
// a weak or missing correlation peak is "no signal". Never a guess.
#include <algorithm>
#include <cmath>
#include <complex>

#include "daw/media.h"

namespace daw::media {

namespace {

constexpr double kPi = 3.14159265358979323846;
constexpr double kGap = 0.5, kSweep = 2.0, kTail = 1.0;  // seconds
constexpr double kMaxLag = 0.5;
constexpr double kMaxSpreadMs = 2.0;   // acoustic bound in ENG-77; a cable does far better
constexpr double kMinPeakRatio = 8.0;  // peak over the correlation's RMS

using cd = std::complex<double>;

void fft(std::vector<cd>& a, bool inverse) {
    const size_t n = a.size();
    for (size_t i = 1, j = 0; i < n; ++i) {
        size_t bit = n >> 1;
        for (; j & bit; bit >>= 1) j ^= bit;
        j ^= bit;
        if (i < j) std::swap(a[i], a[j]);
    }
    for (size_t len = 2; len <= n; len <<= 1) {
        double ang = 2 * kPi / double(len) * (inverse ? 1 : -1);
        cd wl(std::cos(ang), std::sin(ang));
        for (size_t i = 0; i < n; i += len) {
            cd w(1);
            for (size_t j = 0; j < len / 2; ++j) {
                cd u = a[i + j], v = a[i + j + len / 2] * w;
                a[i + j] = u + v;
                a[i + j + len / 2] = u - v;
                w *= wl;
            }
        }
    }
    if (inverse)
        for (auto& x : a) x /= double(n);
}

std::vector<float> sweep(uint32_t rate) {
    const size_t n = size_t(kSweep * rate);
    const double f1 = 50, f2 = std::min(16000.0, 0.45 * rate);
    const double k = std::log(f2 / f1);
    const size_t fade = size_t(0.02 * rate);
    std::vector<float> s(n);
    for (size_t i = 0; i < n; ++i) {
        double t = double(i) / rate;
        double phase = 2 * kPi * f1 * kSweep / k * (std::exp(t / kSweep * k) - 1);
        double g = 0.5;
        if (i < fade) g *= 0.5 - 0.5 * std::cos(kPi * double(i) / fade);
        if (n - i <= fade) g *= 0.5 - 0.5 * std::cos(kPi * double(n - i) / fade);
        s[i] = float(g * std::sin(phase));
    }
    return s;
}

}  // namespace

std::vector<float> calibrationSignal(uint32_t rate) {
    const auto s = sweep(rate);
    const size_t gap = size_t(kGap * rate);
    std::vector<float> out;
    for (int i = 0; i < 3; ++i) {
        out.insert(out.end(), gap, 0.0f);
        out.insert(out.end(), s.begin(), s.end());
    }
    out.insert(out.end(), size_t(kTail * rate), 0.0f);
    return out;
}

Calibration calibrate(const float* rec, size_t frames, uint32_t rate) {
    Calibration result;
    const auto s = sweep(rate);
    const size_t gap = size_t(kGap * rate), maxLag = size_t(kMaxLag * rate);
    const size_t window = s.size() + maxLag;
    size_t n = 1;
    while (n < window + s.size()) n <<= 1;

    std::vector<cd> S(n);
    for (size_t i = 0; i < s.size(); ++i) S[i] = s[i];
    fft(S, false);

    for (int b = 0; b < 3; ++b) {
        const size_t start = size_t(b) * (gap + s.size()) + gap;
        std::vector<cd> X(n);
        for (size_t i = 0; i < window && start + i < frames; ++i) X[i] = rec[start + i];
        fft(X, false);
        for (size_t i = 0; i < n; ++i) X[i] *= std::conj(S[i]);
        fft(X, true);  // X[lag] = sum rec[start + lag + i] * s[i]

        size_t best = 0;
        double peak = 0, energy = 0;
        for (size_t lag = 0; lag <= maxLag; ++lag) {
            double v = std::abs(X[lag].real());
            energy += v * v;
            if (v > peak) {
                peak = v;
                best = lag;
            }
        }
        const double rms = std::sqrt(energy / double(maxLag + 1));
        if (peak <= 0 || peak < kMinPeakRatio * rms) return result;  // NoSignal
        // Parabolic interpolation around the peak for a sub-frame lag.
        double lag = double(best);
        if (best > 0 && best < maxLag) {
            double a = X[best - 1].real(), c = X[best].real(), d = X[best + 1].real();
            double denom = a - 2 * c + d;
            if (denom != 0) lag += 0.5 * (a - d) / denom;
        }
        result.lags[b] = lag;
    }
    double sorted[3] = {result.lags[0], result.lags[1], result.lags[2]};
    std::sort(sorted, sorted + 3);
    result.latencyFrames = sorted[1];
    result.spreadMs = (sorted[2] - sorted[0]) * 1000.0 / rate;
    result.status = result.spreadMs <= kMaxSpreadMs ? Calibration::Ok : Calibration::Unreliable;
    return result;
}

}  // namespace daw::media
