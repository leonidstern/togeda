#include "daw/export.h"
#include "daw/simd.h"
#include "daw/wav.h"
#if defined(__aarch64__)
#include <arm_neon.h>
#elif defined(__SSE__)
#include <xmmintrin.h>
#endif

#include <algorithm>
#include <cmath>
#include <cstring>
#include <limits>
#include <numeric>

namespace daw {

int64_t exportLength(const Snapshot& s) {
    int64_t end = 0;
    for (const ClipPlay& c : s.clips) end = std::max(end, c.start + c.length);
    for (const NotePlay& n : s.notes) end = std::max(end, n.start + n.length);
    return end;
}

int trackChannels(const Snapshot& s, int track) {
    if (track < 0 || track >= int(s.tracks.size())) return 1;
    // A return, or a track through plug-ins (their output is stereo), or an instrument's notes (the slice check of
    // 2026-11-30: a kit's stem kept only its left side).
    if (s.tracks[std::size_t(track)].ret >= 0 || s.tracks[std::size_t(track)].link >= 0) return 2;
    for (const NotePlay& n : s.notes)
        if (n.track == track && n.out) return 2;
    for (const ClipPlay& c : s.clips) {
        if (c.track != track || c.channel >= 0) continue;
        if (c.source < 0 || c.source >= int(s.sources.size())) continue;  // missing audio
        if (s.sources[std::size_t(c.source)].channels > 1) return 2;
    }
    return 1;
}

Snapshot exportView(const Snapshot& s, int track, StemMode mode, float masterGain) {
    Snapshot v;
    v.sources = s.sources;
    v.envs = s.envs;
    v.lanes = s.lanes;
    v.tracks = s.tracks;
    for (TrackPlay& t : v.tracks) t.solo = false;  // solo is local (PUX-152)
    v.master = track < 0 || mode == StemMode::AsHeard ? masterGain : 1.0f;
    v.masterLane = track < 0 || mode == StemMode::AsHeard ? s.masterLane : -1;
    if (track < 0) {
        v.clips = s.clips;
        v.notes = s.notes;
        v.ctrls = s.ctrls;
    } else if (s.tracks[std::size_t(track)].ret >= 0) {
        // A return's stem: every send into it (shared mutes kept), through it,
        // alone. Soloing it does exactly that (see daw/player.h).
        v.clips = s.clips;
        v.notes = s.notes;
        v.ctrls = s.ctrls;
        TrackPlay& r = v.tracks[std::size_t(track)];
        r.mute = false;
        r.solo = true;
        if (mode == StemMode::ForMixing) {
            r.gain = 1.0f;
            r.pan = 0.0f;
            r.volLane = r.panLane = -1;
        }
    } else {
        // A track's stem: its own output only. Its sends are in the returns'
        // stems. For mixing: its own clips only. As heard: with every track
        // that plays into it (Audio To), so the stems of the tracks that
        // reach the master sum to the mix.
        v.prepare();  // resolves the routes; no clips yet, so cheap
        std::vector<uint8_t> in(v.tracks.size(), 0);
        in[std::size_t(track)] = 1;
        if (mode == StemMode::AsHeard)
            for (std::size_t u = 0; u < v.tracks.size(); ++u)
                for (int x = v.tracks[u].out, k = 0; x >= 0 && k <= kMaxTracks; x = v.tracks[std::size_t(x)].out, ++k)
                    if (x == track) in[u] = 1;
        for (const ClipPlay& c : s.clips)
            if (c.track >= 0 && std::size_t(c.track) < in.size() && in[std::size_t(c.track)]) v.clips.push_back(c);
        for (const NotePlay& n : s.notes)
            if (n.track >= 0 && std::size_t(n.track) < in.size() && in[std::size_t(n.track)]) v.notes.push_back(n);
        for (const CtrlPlay& c : s.ctrls)
            if (c.track >= 0 && std::size_t(c.track) < in.size() && in[std::size_t(c.track)]) v.ctrls.push_back(c);
        for (std::size_t i = 0; i < v.tracks.size(); ++i) {
            TrackPlay& t = v.tracks[i];
            if (int(i) == track) {
                t.mute = false;
                t.out = -1;
                if (mode == StemMode::ForMixing) {
                    t.gain = 1.0f;
                    t.pan = 0.0f;  // balance law: unity on both sides at centre
                    t.volLane = t.panLane = -1;  // pre-fader: no volume or pan automation (AUT-33)
                    t.vca = 1.0f;  // nor its VCA
                    t.vcaLane = -1;
                }
            } else if (!in[i]) {
                t.mute = true;
            }
        }
    }
    v.prepare();
    return v;
}

// ---------- Loudness ----------

double KBiquad::run(int ch, double x) {
    const double y = b0 * x + z1[ch];
    z1[ch] = b1 * x - a1 * y + z2[ch];
    z2[ch] = b2 * x - a2 * y;
    return y;
}

void kWeighting(int rate, KBiquad& shelf, KBiquad& highpass) {
    // K-weighting for any rate (the BS.1770 48 kHz coefficients, re-derived
    // through the bilinear transform as libebur128 does).
    const double pi = 3.14159265358979323846;
    {
        const double f0 = 1681.974450955533, g = 3.999843853973347, q = 0.7071752369554196;
        const double k = std::tan(pi * f0 / rate);
        const double vh = std::pow(10.0, g / 20.0);
        const double vb = std::pow(vh, 0.4996667741545416);
        const double a0 = 1.0 + k / q + k * k;
        shelf.b0 = (vh + vb * k / q + k * k) / a0;
        shelf.b1 = 2.0 * (k * k - vh) / a0;
        shelf.b2 = (vh - vb * k / q + k * k) / a0;
        shelf.a1 = 2.0 * (k * k - 1.0) / a0;
        shelf.a2 = (1.0 - k / q + k * k) / a0;
    }
    {
        const double f0 = 38.13547087602444, q = 0.5003270373238773;
        const double k = std::tan(pi * f0 / rate);
        const double a0 = 1.0 + k / q + k * k;
        highpass.b0 = 1.0;
        highpass.b1 = -2.0;
        highpass.b2 = 1.0;
        highpass.a1 = 2.0 * (k * k - 1.0) / a0;
        highpass.a2 = (1.0 - k / q + k * k) / a0;
    }
}

std::vector<float> truePeakTaps() {
    // 4x polyphase interpolator, 48-tap Blackman-windowed sinc, each phase
    // normalised to unity gain at DC.
    const double pi = 3.14159265358979323846;
    constexpr int kTaps = kTruePeakTaps, n = 4 * kTaps;
    std::vector<float> taps(n, 0.0f);
    for (int p = 0; p < 4; ++p) {
        double sum = 0;
        for (int k = 0; k < kTaps; ++k) {
            const int i = k * 4 + p;
            const double x = (i - (n - 1) / 2.0) / 4.0;
            const double sinc = x == 0 ? 1.0 : std::sin(pi * x) / (pi * x);
            const double w = 0.42 - 0.5 * std::cos(2 * pi * (i + 0.5) / n) +
                             0.08 * std::cos(4 * pi * (i + 0.5) / n);
            taps[std::size_t(p * kTaps + k)] = float(sinc * w);
            sum += sinc * w;
        }
        for (int k = 0; k < kTaps; ++k) taps[std::size_t(p * kTaps + k)] = float(taps[std::size_t(p * kTaps + k)] / sum);
    }
    return taps;
}

LoudnessMeter::LoudnessMeter(int rate) : step_(std::max(1, rate / 10)) {
    kWeighting(rate, shelf_, highpass_);
    // Taps by tap then phase (taps_[k * 4 + p]), and each channel's history twice over (2 * kTaps),
    // newest first from histPos_, so the window is one straight run of memory (speed rec 4, 2026-11-28:
    // the same sums in the same order, so bit-identical with -ffp-contract=off; 758 → 463 ms per 48M frames).
    const std::vector<float> t = truePeakTaps();
    taps_.assign(std::size_t(4 * kTaps), 0.0f);
    for (int p = 0; p < 4; ++p)
        for (int k = 0; k < kTaps; ++k) taps_[std::size_t(k * 4 + p)] = t[std::size_t(p * kTaps + k)];
    hist_.assign(2 * 2 * kTaps, 0.0f);
    histPos_ = 0;
}

namespace {

// One channel's piece of n frames, shared by both meters: the sample peak sp and true peak tp (taps by tap then
// phase, history twice over, newest first from pos), and the K-weighted squares into out. State lives in locals.
// Forced inline: clang left it a call and the meter slowed from 2.4 to 3.7 us.
#if defined(_MSC_VER)
__forceinline
#else
__attribute__((always_inline)) inline
#endif
void channelPiece(const float* x, int n, float* hc, int& posRef, const float* taps, float& spRef, float& tpRef,
                  KBiquad& shelf, KBiquad& highpass, int ch, double* out) DAW_NONBLOCKING {
    constexpr int kTaps = kTruePeakTaps;
    int pos = posRef;
    float sp = spRef;
#if defined(__aarch64__)
    float32x4_t tp = vdupq_n_f32(tpRef);
#else
    float tp = tpRef;
#endif
    for (int i = 0; i < n; ++i) {
        pos = pos == 0 ? kTaps - 1 : pos - 1;  // the newest sample sits first
        sp = std::max(sp, std::fabs(x[i]));
        float* h = hc + pos;
        h[0] = x[i];
        h[kTaps] = x[i];
#if defined(__aarch64__)
        float32x4_t acc = vdupq_n_f32(0.0f);
        for (int k = 0; k < kTaps; ++k) acc = vaddq_f32(acc, vmulq_f32(vld1q_f32(taps + k * 4), vdupq_n_f32(h[k])));
        tp = vmaxnmq_f32(tp, vabsq_f32(acc));  // a NaN never becomes the peak, as std::max(peak, y) keeps the peak
#else
        float y[4] = {0, 0, 0, 0};
        for (int k = 0; k < kTaps; ++k) {
            const float v = h[k];
            for (int p = 0; p < 4; ++p) y[p] += taps[k * 4 + p] * v;
        }
        for (int p = 0; p < 4; ++p) tp = std::max(tp, std::fabs(y[p]));
#endif
    }
    spRef = sp;
#if defined(__aarch64__)
    tpRef = vmaxnmvq_f32(tp);
#else
    tpRef = tp;
#endif
    posRef = pos;
    // K-weighting: the two biquads, their state in locals.
    double s1 = shelf.z1[ch], s2 = shelf.z2[ch], h1 = highpass.z1[ch], h2 = highpass.z2[ch];
    const double sb0 = shelf.b0, sb1 = shelf.b1, sb2 = shelf.b2, sa1 = shelf.a1, sa2 = shelf.a2;
    const double hb0 = highpass.b0, hb1 = highpass.b1, hb2 = highpass.b2, ha1 = highpass.a1, ha2 = highpass.a2;
    for (int i = 0; i < n; ++i) {
        const double xi = x[i];
        const double y1 = sb0 * xi + s1;
        s1 = sb1 * xi - sa1 * y1 + s2;
        s2 = sb2 * xi - sa2 * y1;
        const double y2 = hb0 * y1 + h1;
        h1 = hb1 * y1 - ha1 * y2 + h2;
        h2 = hb2 * y1 - ha2 * y2;
        out[i] = y2 * y2;
    }
    shelf.z1[ch] = s1, shelf.z2[ch] = s2, highpass.z1[ch] = h1, highpass.z2[ch] = h2;
}

}  // namespace

void LoudnessMeter::add(const float* l, const float* r, int frames) {
    // In pieces of up to kPiece frames: each channel's true peak and K-weighted squares in their own
    // straight loops (state in locals), then the squares summed in the same order as before.
    constexpr int kPiece = 512;
    double sq[2][kPiece];
    float* const hist[2] = {hist_.data(), hist_.data() + 2 * kTaps};
    const float* const in[2] = {l, r};
    for (int done = 0; done < frames; done += kPiece) {
        const int n = std::min(kPiece, frames - done);
        int pos[2] = {histPos_, histPos_};
        for (int ch = 0; ch < 2; ++ch)
            channelPiece(in[ch] + done, n, hist[ch], pos[ch], taps_.data(), samplePeak_, truePeak_, shelf_, highpass_, ch, sq[ch]);
        histPos_ = pos[1];
        double acc = acc_;
        int filled = filled_;
        for (int i = 0; i < n; ++i) {
            acc += sq[0][i];
            acc += sq[1][i];
            if (++filled == step_) {
                sub_.push_back(acc);
                acc = 0;
                filled = 0;
            }
        }
        acc_ = acc;
        filled_ = filled;
    }
}

namespace {

double lufs(double meanSquare) {
    return meanSquare > 0 ? -0.691 + 10.0 * std::log10(meanSquare)
                          : -std::numeric_limits<double>::infinity();
}

// Mean-square energies of windows of `len` 100 ms steps, hopping by one step.
std::vector<double> windows(const std::vector<double>& sub, std::size_t len, int step) {
    std::vector<double> out;
    if (sub.size() < len) return out;
    double sum = 0;
    for (std::size_t i = 0; i < sub.size(); ++i) {
        sum += sub[i];
        if (i >= len) sum -= sub[i - len];
        if (i + 1 >= len) out.push_back(std::max(0.0, sum) / double(len * std::size_t(step)));
    }
    return out;
}

}  // namespace

double LoudnessMeter::integrated() const {
    const std::vector<double> blocks = windows(sub_, 4, step_);  // 400 ms, 75% overlap
    double sum = 0;
    int n = 0;
    for (double e : blocks)
        if (lufs(e) > -70.0) sum += e, ++n;
    if (!n) return -std::numeric_limits<double>::infinity();
    const double gate = lufs(sum / n) - 10.0;
    double gated = 0;
    int m = 0;
    for (double e : blocks)
        if (lufs(e) > -70.0 && lufs(e) > gate) gated += e, ++m;
    return lufs(gated / m);
}

double LoudnessMeter::range() const {
    const std::vector<double> st = windows(sub_, 30, step_);  // 3 s short-term
    double sum = 0;
    int n = 0;
    for (double e : st)
        if (lufs(e) > -70.0) sum += e, ++n;
    if (!n) return 0;
    const double gate = lufs(sum / n) - 20.0;
    std::vector<double> l;
    for (double e : st)
        if (lufs(e) > -70.0 && lufs(e) > gate) l.push_back(lufs(e));
    if (l.size() < 2) return 0;
    std::sort(l.begin(), l.end());
    const auto at = [&](double p) { return l[std::size_t(std::lround(p * double(l.size() - 1)))]; };
    return at(0.95) - at(0.10);
}

double LoudnessMeter::truePeakDb() const {
    // The interpolator delays what it sees: a peak between the last samples
    // is still in its history. Run zeros through a copy of the history until
    // it is out (the zeros are no audio: nothing else counts them).
    float tail = 0;
    {
        // Same layout as add(): taps_[k * 4 + p], each channel's history twice over, newest first from histPos_.
        std::vector<float> hist = hist_;
        for (int ch = 0; ch < 2; ++ch) {
            float* hc = hist.data() + ch * 2 * kTaps;
            int pos = histPos_;
            for (int n = 0; n < kTaps; ++n) {
                pos = pos == 0 ? kTaps - 1 : pos - 1;
                float* h = hc + pos;
                h[0] = 0.0f;
                h[kTaps] = 0.0f;
                for (int p = 0; p < 4; ++p) {
                    float y = 0;
                    for (int k = 0; k < kTaps; ++k) y += taps_[std::size_t(k * 4 + p)] * h[k];
                    tail = std::max(tail, std::fabs(y));
                }
            }
        }
    }
    const float p = std::max({truePeak_, samplePeak_, tail});
    return p > 0 ? 20.0 * std::log10(p) : -std::numeric_limits<double>::infinity();
}

double LoudnessMeter::samplePeakDb() const {
    return samplePeak_ > 0 ? 20.0 * std::log10(samplePeak_)
                           : -std::numeric_limits<double>::infinity();
}

// ---------- Live loudness ----------

LiveLoudness::LiveLoudness(int rate) : step_(std::max(1, rate / 10)) {
    kWeighting(rate, shelf_, highpass_);
    const std::vector<float> t = truePeakTaps();
    taps_.assign(std::size_t(4 * kTruePeakTaps), 0.0f);  // by tap then phase, as LoudnessMeter
    for (int p = 0; p < 4; ++p)
        for (int k = 0; k < kTruePeakTaps; ++k) taps_[std::size_t(k * 4 + p)] = t[std::size_t(p * kTruePeakTaps + k)];
    hist_.assign(2 * 2 * kTruePeakTaps, 0.0f);  // each channel twice over
    clear();
}

void LiveLoudness::clear() DAW_NONBLOCKING {
    std::fill(ring_, ring_ + kSteps, 0.0);
    ringPos_ = ringFilled_ = 0;
    acc_ = 0;
    filled_ = 0;
    momentary_ = shortTerm_ = -std::numeric_limits<double>::infinity();
    reset();
}

void LiveLoudness::reset() DAW_NONBLOCKING {
    std::fill(binEnergy_, binEnergy_ + kBins, 0.0);
    std::fill(binCount_, binCount_ + kBins, 0u);
    integrated_ = -std::numeric_limits<double>::infinity();
    truePeak_ = 0;
}

double LiveLoudness::truePeakDb() const DAW_NONBLOCKING {
    return truePeak_ > 0 ? 20.0 * std::log10(truePeak_) : -std::numeric_limits<double>::infinity();
}

void LiveLoudness::add(const float* l, const float* r, int frames) DAW_NONBLOCKING {
    // Same layout as LoudnessMeter::add; cut at each 100 ms step so step() runs at the same frame as ever.
    constexpr int kPiece = 512;
    double sq[2][kPiece];
    float* const hist[2] = {hist_.data(), hist_.data() + 2 * kTruePeakTaps};
    const float* const in[2] = {l, r};
    for (int done = 0; done < frames;) {
        const int n = std::min({kPiece, frames - done, step_ - filled_});
        int pos[2] = {histPos_, histPos_};
        float sp = 0;  // the sample peak joins the one true peak below
        for (int ch = 0; ch < 2; ++ch)
            channelPiece(in[ch] + done, n, hist[ch], pos[ch], taps_.data(), sp, truePeak_, shelf_, highpass_, ch, sq[ch]);
        truePeak_ = std::max(truePeak_, sp);
        histPos_ = pos[1];
        for (int i = 0; i < n; ++i) {
            acc_ += sq[0][i];
            acc_ += sq[1][i];
        }
        filled_ += n;
        done += n;
        if (filled_ == step_) step();
    }
}

void LiveLoudness::step() DAW_NONBLOCKING {
    ring_[ringPos_] = acc_;
    ringPos_ = (ringPos_ + 1) % kSteps;
    ringFilled_ = std::min(ringFilled_ + 1, kSteps);
    acc_ = 0;
    filled_ = 0;
    auto mean = [&](int n) {
        double sum = 0;
        for (int i = 1; i <= n; ++i) sum += ring_[(ringPos_ - i + kSteps) % kSteps];
        return std::max(0.0, sum) / double(n * step_);
    };
    const double inf = -std::numeric_limits<double>::infinity();
    momentary_ = ringFilled_ >= 4 ? lufs(mean(4)) : inf;
    shortTerm_ = ringFilled_ >= kSteps ? lufs(mean(kSteps)) : ringFilled_ >= 4 ? lufs(mean(ringFilled_)) : inf;
    if (ringFilled_ < 4) return;
    // The 400 ms block that just ended (75% overlap): into the histogram,
    // then the two gates over it.
    const double e = mean(4), le = lufs(e);
    if (!(le > -70.0)) return;
    const int bin = std::clamp(int((le + 70.0) * 10.0), 0, kBins - 1);
    binEnergy_[bin] += e;
    ++binCount_[bin];
    double sum = 0;
    uint64_t n = 0;
    for (int b = 0; b < kBins; ++b) sum += binEnergy_[b], n += binCount_[b];
    const double gate = lufs(sum / double(n)) - 10.0;
    double gated = 0;
    uint64_t m = 0;
    for (int b = std::max(0, int((gate + 70.0) * 10.0)); b < kBins; ++b) gated += binEnergy_[b], m += binCount_[b];
    integrated_ = m ? lufs(gated / double(m)) : inf;
}

// ---------- Rendering ----------

Exporter::Exporter(Snapshot view, int channels, int64_t end, int64_t start, bool master)
    : view_(std::move(view)), channels_(channels == 1 ? 1 : 2), length_(std::max<int64_t>(0, end)),
      master_(master), peaks_(view_.tracks.size() + 1) {
    transport_.playing = true;
    transport_.position = std::clamp<int64_t>(start, 0, length_);
}

namespace {

// Player's ext layout for one block of at most kMaxBlock frames at `pos`:
// left at ext[t], right at ext[t] + kMaxBlock. Fills buf (tracks + 1 blocks,
// the last for the master) and ptrs; returns the master's block or null.
const float* printBlock(const Prints& p, const Snapshot& view, std::size_t tracks, int64_t pos, int frames,
                        std::vector<float>& buf, std::vector<const float*>& ptrs) {
    constexpr int B = Player::kMaxBlock;
    buf.resize((tracks + 1) * 2 * B);
    ptrs.assign(tracks, nullptr);
    const int64_t k = pos - p.at;
    if (k < 0 || k + frames > p.frames) return nullptr;  // outside the window: plays unprinted
    auto copy = [&](const float* src, float* dst) {
        std::copy(src + k, src + k + frames, dst);
        std::copy(src + p.frames + k, src + p.frames + k + frames, dst + B);
    };
    for (std::size_t t = 0; t < tracks && t < p.tracks.size(); ++t) {
        if (!p.tracks[t] || (t < view.tracks.size() && view.tracks[t].mute)) continue;  // a muted track is silent
        float* dst = buf.data() + t * 2 * B;
        copy(p.tracks[t], dst);
        ptrs[t] = dst;
    }
    if (!p.master) return nullptr;
    float* dst = buf.data() + tracks * 2 * B;
    copy(p.master, dst);
    return dst;
}

}  // namespace

int Exporter::render(float* l, float* r, int frames, const Prints* prints) {
    const int n = int(std::min<int64_t>(frames, length_ - transport_.position));
    if (n <= 0) return 0;
    float scratch[Player::kMaxBlock];
    float master = 0;
    std::vector<const float*> ext;
    for (int done = 0; done < n; done += Player::kMaxBlock) {
        const int m = std::min(Player::kMaxBlock, n - done);
        const float* mext = nullptr;
        if (prints) mext = printBlock(*prints, view_, view_.tracks.size(), transport_.position, m, ext_, ext);
        player_.process(view_, transport_, l + done, channels_ == 2 ? r + done : scratch, m,
                        peaks_.data(), master, prints ? ext.data() : nullptr, -1, nullptr,
                        master_ ? mext : nullptr);
    }
    return n;
}

std::vector<int> printLevels(const Snapshot& view) {
    const int n = int(view.tracks.size());
    std::vector<int> level(std::size_t(n), 0);
    for (int i : view.order)
        if (i >= 0 && i < n)
            for (int u = 0; u < n; ++u)
                if (view.feeds(u, i)) level[std::size_t(i)] = std::max(level[std::size_t(i)], level[std::size_t(u)] + 1);
    return level;
}

void printInput(const Snapshot& view, int track, int64_t pos, float* l, float* r, int frames, const Prints* prints,
                RouteBuffers& rb) {
    thread_local std::vector<float> buf;  // reused between calls
    thread_local std::vector<const float*> ext;
    for (int done = 0; done < frames; done += Player::kMaxBlock) {
        const int m = std::min(Player::kMaxBlock, frames - done);
        if (prints) printBlock(*prints, view, view.tracks.size(), pos + done, m, buf, ext);
        const float* const* e = prints ? ext.data() : nullptr;
        if (track < 0) Player::renderMix(view, pos + done, l + done, r + done, m, rb, e);
        else Player::renderInput(view, track, pos + done, l + done, r + done, m, rb, e);
    }
}

void printSide(const Snapshot& view, int track, int64_t pos, float* l, float* r, int frames) {
    const int side = track >= 0 && std::size_t(track) < view.tracks.size() ? view.tracks[std::size_t(track)].side : -1;
    if (side < 0 || side == track || std::size_t(side) >= view.tracks.size()) {
        std::fill(l, l + frames, 0.0f);
        std::fill(r, r + frames, 0.0f);
        return;
    }
    for (int done = 0; done < frames; done += Player::kMaxBlock) {
        const int m = std::min(Player::kMaxBlock, frames - done);
        Player::renderDry(view, side, pos + done, l + done, r + done, m);
    }
}

// ---------- WAV ----------

namespace {

uint8_t* put16(uint8_t* p, uint32_t v) {
    p[0] = uint8_t(v);
    p[1] = uint8_t(v >> 8);
    return p + 2;
}
uint8_t* put32(uint8_t* p, uint32_t v) {
    p = put16(p, v & 0xffff);
    return put16(p, v >> 16);
}
// Zeroth-order modified Bessel function of the first kind (Kaiser window).
double besselI0(double x) {
    double sum = 1, term = 1;
    for (int k = 1; k < 50; ++k) {
        term *= (x / (2 * k)) * (x / (2 * k));
        sum += term;
        if (term < sum * 1e-12) break;
    }
    return sum;
}

uint8_t* tag(uint8_t* p, const char* t) {
    std::memcpy(p, t, 4);
    return p + 4;
}

}  // namespace

int wavHeader(uint8_t* out, int channels, int rate, SampleFormat fmt, int64_t frames) {
    const bool flt = fmt == SampleFormat::Float32;
    const uint64_t bytes = flt ? 4 : fmt == SampleFormat::Int16 ? 2 : 3;
    const uint64_t data = uint64_t(std::max<int64_t>(0, frames)) * uint64_t(channels) * bytes;
    const uint64_t pad = data & 1;  // the caller appends one zero byte
    const uint64_t riff = (flt ? 50 : 36) + data + pad;
    // Past a WAV's 4 GB: RF64 (EBU 3306), the 64-bit sizes in a ds64 chunk after WAVE (deeper recs 11).
    const bool big = riff > wav::kRiffLimit;
    uint8_t* p = out;
    p = tag(p, big ? "RF64" : "RIFF");
    p = put32(p, big ? 0xFFFFFFFFu : uint32_t(riff));
    p = tag(p, "WAVE");
    if (big) p = wav::ds64(p, riff + wav::kDs64, data, uint64_t(frames));
    p = tag(p, "fmt ");
    p = put32(p, flt ? 18 : 16);
    p = put16(p, flt ? 3 : 1);
    p = put16(p, uint32_t(channels));
    p = put32(p, uint32_t(rate));
    p = put32(p, uint32_t(rate) * uint32_t(channels) * uint32_t(bytes));
    p = put16(p, uint32_t(channels) * uint32_t(bytes));
    p = put16(p, uint32_t(bytes) * 8);
    if (flt) {
        p = put16(p, 0);
        p = tag(p, "fact");
        p = put32(p, 4);
        p = put32(p, big ? 0xFFFFFFFFu : uint32_t(frames));
    }
    p = tag(p, "data");
    p = put32(p, big ? 0xFFFFFFFFu : uint32_t(data));
    return int(p - out);
}

// In runs of up to 256 frames: the samples after gain (a NaN as 0), the peak, then each format in a pass of its own,
// so the compiler or NEON (simd.h) does several samples a step. The same bytes and counts as one sample at a time.
std::size_t encode(const float* l, const float* r, int channels, int frames, SampleFormat fmt,
                   float gain, uint8_t* out, EncodeStats& stats) {
    constexpr int kRun = 256;
    float v[2 * kRun];
    int32_t q[2 * kRun];
    uint8_t* p = out;
    for (int at = 0; at < frames; at += kRun) {
        const int n = std::min(kRun, frames - at), m = n * channels;
        if (channels == 1) {
            for (int i = 0; i < n; ++i) v[i] = l[at + i] * gain;
        } else {
            for (int i = 0; i < n; ++i) {
                v[2 * i] = l[at + i] * gain;
                v[2 * i + 1] = r[at + i] * gain;
            }
        }
        for (int k = 0; k < m; ++k) v[k] = std::isnan(v[k]) ? 0.0f : v[k];
        stats.peak = simd::maxAbs(stats.peak, v, std::size_t(m));
        if (fmt == SampleFormat::Float32) {
            for (int k = 0; k < m; ++k) stats.overs += std::fabs(v[k]) > 1.0f;
            std::memcpy(p, v, std::size_t(m) * 4);
            p += m * 4;
        } else if (fmt == SampleFormat::Int16) {
            // TPDF: the sum of two uniform values in [-0.5, 0.5) LSB, one sample after another (the generator runs
            // in order, so this pass stays plain).
            auto uni = [&] {
                uint32_t& x = stats.noise;
                x ^= x << 13, x ^= x >> 17, x ^= x << 5;
                return double(x) / 4294967296.0 - 0.5;
            };
            for (int k = 0; k < m; ++k) {
                double s = std::nearbyint(double(v[k]) * 32768.0 + uni() + uni());
                if (s > 32767.0) s = 32767.0, ++stats.overs;
                if (s < -32768.0) s = -32768.0, ++stats.overs;
                const int32_t x = int32_t(s);
                p[0] = uint8_t(x);
                p[1] = uint8_t(x >> 8);
                p += 2;
            }
        } else {
            stats.overs += simd::toInt24(v, std::size_t(m), q);
            for (int k = 0; k < m; ++k) {
                p[0] = uint8_t(q[k]);
                p[1] = uint8_t(q[k] >> 8);
                p[2] = uint8_t(q[k] >> 16);
                p += 3;
            }
        }
    }
    return std::size_t(p - out);
}

// ---------- Sample-rate conversion ----------

constexpr double kPi = 3.14159265358979323846;

Resampler::Resampler(int inRate, int outRate, int channels) : channels_(channels == 1 ? 1 : 2) {
    const int g = std::gcd(inRate, outRate);
    up_ = outRate / g, down_ = inRate / g;
    // The prototype runs at inRate * up_: cut at 47.6% of the lower rate
    // (21 kHz at 44.1 kHz), Kaiser beta 8.6 (about 85 dB down at Nyquist).
    const double fc = 0.476 * std::min(inRate, outRate) / (double(inRate) * up_);
    const int n = kTaps * up_, c = n / 2;
    const double beta = 8.6, i0b = besselI0(beta);
    taps_.assign(std::size_t(n), 0.0f);
    for (int p = 0; p < up_; ++p)
        for (int k = 0; k < kTaps; ++k) {
            const int j = p + k * up_;
            const double t = j - c, x = 2 * fc * t;
            const double sinc = t == 0 ? 1.0 : std::sin(kPi * x) / (kPi * x);
            const double r = t / c;
            const double w = std::fabs(r) <= 1 ? besselI0(beta * std::sqrt(1 - r * r)) / i0b : 0.0;
            // Gain up_ makes up for the zeros between inputs; reversed so the
            // dot product runs forward through the input.
            taps_[std::size_t(p * kTaps + (kTaps - 1 - k))] = float(2 * fc * up_ * sinc * w);
        }
}

int64_t Resampler::outFrames(int64_t inFrames, int inRate, int outRate) {
    const int64_t g = std::gcd(inRate, outRate), up = outRate / g, down = inRate / g;
    return (inFrames * up + down - 1) / down;
}

int Resampler::maxOut(int frames) const {
    return int((int64_t(frames) * up_ + down_ - 1) / down_) + kTaps + 2;
}

int Resampler::process(const float* l, const float* r, int frames, float* ol, float* or_, int room) {
    for (int ch = 0; ch < channels_; ++ch) {
        const float* src = ch == 0 ? l : r;
        buf_[ch].insert(buf_[ch].end(), src, src + frames);
    }
    inCount_ += frames;
    return produce(ol, or_, room, false);
}

int Resampler::flush(float* ol, float* or_, int room) { return produce(ol, or_, room, true); }

namespace {

// sum of h[k] * v[k] over taps taps as four running sums, lane j taking k = j mod 4, joined (a0 + a1) + (a2 + a3).
// Separate multiply and add (no fused), so every path gives the same bits.
inline float dot4(const float* h, const float* v, int taps) {
#if defined(__aarch64__)
    float32x4_t a = vdupq_n_f32(0.0f);
    for (int k = 0; k < taps; k += 4) a = vaddq_f32(a, vmulq_f32(vld1q_f32(h + k), vld1q_f32(v + k)));
    return (vgetq_lane_f32(a, 0) + vgetq_lane_f32(a, 1)) + (vgetq_lane_f32(a, 2) + vgetq_lane_f32(a, 3));
#elif defined(__SSE__)
    __m128 a = _mm_setzero_ps();
    for (int k = 0; k < taps; k += 4) a = _mm_add_ps(a, _mm_mul_ps(_mm_loadu_ps(h + k), _mm_loadu_ps(v + k)));
    alignas(16) float l[4];
    _mm_store_ps(l, a);
    return (l[0] + l[1]) + (l[2] + l[3]);
#else
    float a0 = 0, a1 = 0, a2 = 0, a3 = 0;
    for (int k = 0; k < taps; k += 4) {
        a0 += h[k] * v[k];
        a1 += h[k + 1] * v[k + 1];
        a2 += h[k + 2] * v[k + 2];
        a3 += h[k + 3] * v[k + 3];
    }
    return (a0 + a1) + (a2 + a3);
#endif
}

}  // namespace

int Resampler::produce(float* ol, float* or_, int room, bool end) {
    // y[n] = sum_k taps[p][k] x[b - K/2 + 1 + k], b = floor(n * down / up),
    // p = n * down mod up; inputs past the end are silence.
    const int64_t total = end ? (inCount_ * up_ + down_ - 1) / down_ : std::numeric_limits<int64_t>::max();
    int out = 0;
    while (out < room && n_ < total) {
        const int64_t b = n_ * down_ / up_, first = b - kTaps / 2 + 1, last = b + kTaps / 2;
        if (!end && last >= inCount_) break;
        const float* h = taps_.data() + std::size_t((n_ * down_) % up_) * kTaps;
        for (int ch = 0; ch < channels_; ++ch) {
            const std::vector<float>& x = buf_[ch];
            float acc;
            if (first >= base_ && last < inCount_) {
                // Four running sums (lane j adds taps k = j mod 4), then (a0 + a1) + (a2 + a3).
                acc = dot4(h, x.data() + (first - base_), kTaps);
            } else {
                acc = 0;
                for (int k = 0; k < kTaps; ++k) {
                    const int64_t i = first + k;
                    if (i < base_ || i >= inCount_) continue;  // before the start or after the end: silence
                    acc += h[k] * x[std::size_t(i - base_)];
                }
            }
            (ch == 0 ? ol : or_)[out] = acc;
        }
        ++out, ++n_;
    }
    // Drop input no later output reads.
    const int64_t keep = n_ * down_ / up_ - kTaps / 2 + 1;
    if (const int64_t drop = keep - base_; drop > 65536) {
        for (int ch = 0; ch < channels_; ++ch) buf_[ch].erase(buf_[ch].begin(), buf_[ch].begin() + drop);
        base_ = keep;
    }
    return out;
}

}  // namespace daw
