// Sample-rate conversion: Kaiser-windowed sinc, polyphase table, no delay
// (output frame k sits at input time k * from / to), so a converted clip
// lines up with its source to the frame (ENG-128).
#include <cmath>
#include <numeric>

#include "daw/media.h"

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
    for (; k_ < total || !final; ++k_) {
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
