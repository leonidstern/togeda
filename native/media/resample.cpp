// Sample-rate conversion: Kaiser-windowed sinc, polyphase table, no delay
// (output frame k sits at input time k * from / to), so a converted clip
// lines up with its source to the frame (ENG-128).
#include <cmath>
#include <numeric>

#include "daw/media.h"
#include "daw/simd.h"

namespace daw::media {

namespace {

constexpr double kPi = 3.14159265358979323846;
constexpr int kZeroCrossings = 16;  // per side, at the output's band edge
constexpr double kBeta = 8.0;
constexpr uint64_t kMaxPhases = 4096;

double besselI0(double x) {
    double sum = 1, term = 1;
    for (int k = 1; k < 30; ++k) {
        term *= (x / (2 * k)) * (x / (2 * k));
        sum += term;
    }
    return sum;
}

}  // namespace

Resampler::Resampler(uint32_t from, uint32_t to, uint32_t channels)
    : from_(from), to_(to), channels_(channels) {
    uint64_t g = std::gcd(uint64_t(from), uint64_t(to));
    L_ = to / g;
    M_ = from / g;
    fc_ = std::min(1.0, double(to) / from) * 0.95;
    W_ = int(std::ceil(kZeroCrossings / fc_));
    if (from_ != to_ && L_ <= kMaxPhases) {
        table_.resize(L_ * 2 * W_);
        for (uint64_t p = 0; p < L_; ++p) {
            float* row = &table_[p * 2 * W_];
            double sum = 0;
            for (int j = 0; j < 2 * W_; ++j) sum += row[j] = tap(p, j);
            for (int j = 0; j < 2 * W_; ++j) row[j] = float(row[j] / sum);
        }
    }
}

// Weight of input frame ip - W + 1 + j for an output at ip + phase / L.
float Resampler::tap(uint64_t phase, int j) const {
    double d = double(phase) / L_ + W_ - 1 - j;
    double x = d / W_;
    if (x <= -1 || x >= 1) return 0;
    double s = d == 0 ? 1 : std::sin(kPi * fc_ * d) / (kPi * fc_ * d);
    return float(fc_ * s * besselI0(kBeta * std::sqrt(1 - x * x)) / besselI0(kBeta));
}

uint64_t Resampler::outputFrames(uint64_t in, uint32_t from, uint32_t to) {
    if (from == to) return in;
    uint64_t g = std::gcd(uint64_t(from), uint64_t(to));
    uint64_t L = to / g, M = from / g;
    return (in * L + M - 1) / M;
}

void Resampler::process(const float* in, size_t frames, std::vector<float>& out) {
    if (from_ == to_) {
        out.insert(out.end(), in, in + frames * channels_);
        return;
    }
    buf_.insert(buf_.end(), in, in + frames * channels_);
    inTotal_ += frames;
    run(out, false);
}

void Resampler::flush(std::vector<float>& out) {
    if (from_ != to_) run(out, true);
}

void Resampler::run(std::vector<float>& out, bool final) {
    const uint64_t total = outputFrames(inTotal_, from_, to_);
    const int64_t bufEnd = bufStart_ + int64_t(buf_.size() / channels_);
    std::vector<float> scratch(2 * W_);
    // Interior fast path: four outputs at once, each its own sum in the same
    // tap order as below (so the bits match), with no per-tap bounds checks.
    // Returns when any of the four needs an edge, which the loop below handles.
    const auto four = [&] {
        const int T = 2 * W_;
        const uint32_t ch = channels_;
        if (table_.empty() || ch > 8) return;
        for (;;) {
            const float* tp[4];
            const float* in[4];
            for (int q = 0; q < 4; ++q) {
                const uint64_t k = k_ + uint64_t(q);
                if (k >= total) return;
                const int64_t ip = int64_t(k * M_ / L_);
                const int64_t first = ip - W_ + 1;
                if (ip + W_ >= bufEnd || first < bufStart_) return;
                tp[q] = &table_[(k * M_ % L_) * T];
                in[q] = &buf_[size_t(first - bufStart_) * ch];
            }
            if (ch == 2) {
#if DAW_SIMD_NEON
                // The same eight sums as below, two outputs (left and right each) a vector: each lane multiplies
                // then adds in the same tap order, never fused (this file builds with -ffp-contract=off), so the
                // bits match the plain loop.
                float32x4_t lo = vdupq_n_f32(0), hi = vdupq_n_f32(0);
                for (int j = 0; j < T; ++j) {
                    const float32x4_t t01 = vcombine_f32(vdup_n_f32(tp[0][j]), vdup_n_f32(tp[1][j]));
                    const float32x4_t t23 = vcombine_f32(vdup_n_f32(tp[2][j]), vdup_n_f32(tp[3][j]));
                    const float32x4_t x01 = vcombine_f32(vld1_f32(in[0] + 2 * j), vld1_f32(in[1] + 2 * j));
                    const float32x4_t x23 = vcombine_f32(vld1_f32(in[2] + 2 * j), vld1_f32(in[3] + 2 * j));
                    lo = vaddq_f32(lo, vmulq_f32(t01, x01));
                    hi = vaddq_f32(hi, vmulq_f32(t23, x23));
                }
                float r[8];
                vst1q_f32(r, lo);
                vst1q_f32(r + 4, hi);
                out.insert(out.end(), r, r + 8);
#else
                float a0 = 0, a1 = 0, a2 = 0, a3 = 0, a4 = 0, a5 = 0, a6 = 0, a7 = 0;
                for (int j = 0; j < T; ++j) {
                    a0 += tp[0][j] * in[0][2 * j], a1 += tp[0][j] * in[0][2 * j + 1];
                    a2 += tp[1][j] * in[1][2 * j], a3 += tp[1][j] * in[1][2 * j + 1];
                    a4 += tp[2][j] * in[2][2 * j], a5 += tp[2][j] * in[2][2 * j + 1];
                    a6 += tp[3][j] * in[3][2 * j], a7 += tp[3][j] * in[3][2 * j + 1];
                }
                const float r[8] = {a0, a1, a2, a3, a4, a5, a6, a7};
                out.insert(out.end(), r, r + 8);
#endif
            } else {
                float acc[4 * 8] = {};
                for (int j = 0; j < T; ++j)
                    for (int q = 0; q < 4; ++q) {
                        const float t = tp[q][j];
                        const float* x = in[q] + size_t(j) * ch;
                        for (uint32_t c = 0; c < ch; ++c) acc[q * ch + c] += t * x[c];
                    }
                out.insert(out.end(), acc, acc + 4 * ch);
            }
            k_ += 4;
        }
    };
    for (; k_ < total || !final; ++k_) {
        four();
        if (final && k_ >= total) break;
        const int64_t ip = int64_t(k_ * M_ / L_);
        const uint64_t phase = k_ * M_ % L_;
        if (!final && ip + W_ >= bufEnd) break;
        const float* taps = table_.empty() ? nullptr : &table_[phase * 2 * W_];
        if (!taps) {
            double sum = 0;
            for (int j = 0; j < 2 * W_; ++j) sum += scratch[j] = tap(phase, j);
            for (int j = 0; j < 2 * W_; ++j) scratch[j] = float(scratch[j] / sum);
            taps = scratch.data();
        }
        const int64_t first = ip - W_ + 1;
        for (uint32_t c = 0; c < channels_; ++c) {
            float acc = 0;
            for (int j = 0; j < 2 * W_; ++j) {
                int64_t i = first + j;
                if (i < bufStart_ || i >= bufEnd) continue;  // before start or after end: zero
                acc += taps[j] * buf_[size_t(i - bufStart_) * channels_ + c];
            }
            out.push_back(acc);
        }
    }
    // Keep only what the next output still needs.
    const int64_t keep = int64_t(k_ * M_ / L_) - W_ + 1;
    if (keep > bufStart_) {
        size_t drop = size_t(std::min(keep, bufEnd) - bufStart_);
        buf_.erase(buf_.begin(), buf_.begin() + drop * channels_);
        bufStart_ += int64_t(drop);
    }
}

}  // namespace daw::media
