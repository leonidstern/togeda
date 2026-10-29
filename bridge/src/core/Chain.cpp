#include "Chain.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstring>

#include "Realtime.h"
#include "Util.h"

namespace bridge {

namespace {
constexpr double kBypassFadeSeconds = 0.01;  // on/off crossfade, short enough to feel instant
constexpr float kSilence = 1e-6f;            // -120 dBFS: below this a block counts as silent

float peak(const float* a, const float* b, int n) {
    float p = 0;
    for (int i = 0; i < n; ++i) p = std::max(p, std::max(std::fabs(a[i]), std::fabs(b[i])));
    return p;
}

}  // namespace

std::atomic<bool> Chain::sleepSilent{true};

Slot::~Slot() {
    if (plugin) plugin->closeEditor();
}

namespace {
// The page sends at most 300 ms ahead of what it plays (plus the chain's
// latency), so a block that waited longer than this in the queue comes back
// too late to be heard. When the plug-ins fall behind real time (the computer
// is overloaded), such blocks are dropped instead of processed, so the chain
// catches up once the load eases rather than staying seconds behind.
constexpr double kStaleMs = 1000;
}  // namespace

Chain::Chain(int stream, double rate, Sender send, bool live)
    : stream_(stream), rate_(rate), send_(std::move(send)), live_(live) {
    thread_ = std::thread([this] { run(); });
}

Chain::~Chain() {
    {
        std::lock_guard<std::mutex> lock(queueMutex_);
        quit_ = true;
    }
    cv_.notify_all();
    thread_.join();
}

void Chain::setSlots(SlotList slots) {
    SlotList old;
    {
        std::lock_guard<std::mutex> lock(slotsMutex_);
        old.swap(slots_);
        slots_ = std::move(slots);
    }
    refreshLatency();
    // `old` is released here, on the main thread, after the swap: a plug-in
    // the chain no longer uses is never destroyed mid-block.
}

Chain::SlotList Chain::slots() const {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    return slots_;
}

int Chain::refreshLatency() {
    std::lock_guard<std::mutex> lock(slotsMutex_);
    int total = 0;
    for (auto& s : slots_) {
        const int l = std::max(0, s->plugin->latency());
        if (l != s->latency || s->delay[0].size() != size_t(l) + 1) {
            s->latency = l;
            for (auto& d : s->delay) d.assign(size_t(l) + 1, 0.0f);
            s->delayPos = 0;
        }
        total += l;
    }
    latency_ = total;
    return total;
}

void Chain::push(std::vector<uint8_t> block) {
    {
        std::lock_guard<std::mutex> lock(queueMutex_);
        queue_.push_back({nowMs(), std::move(block)});
    }
    cv_.notify_one();
}

size_t Chain::backlog() const {
    std::lock_guard<std::mutex> lock(queueMutex_);
    return queue_.size();
}

Chain::Stats Chain::takeStats() {
    Stats st;
    const double busy = busyMs_.exchange(0), audio = audioMs_.exchange(0);
    st.load = audio > 0 ? busy / audio : 0;
    st.resets = resets_.exchange(0);
    st.late = late_.exchange(0);
    for (auto& s : slots()) {
        const double b = s->busyMs.exchange(0);
        st.slots.push_back({s->key, audio > 0 ? b / audio : 0, s->asleep.load(std::memory_order_relaxed)});
    }
    return st;
}

std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> Chain::takeLevels() {
    std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> out;
    for (auto& s : slots()) {
        const uint32_t w = s->levelsW.load(std::memory_order_acquire);
        uint32_t r = s->levelsR.load(std::memory_order_relaxed);
        if (r == w) continue;
        if (s->metered.load(std::memory_order_relaxed)) {
            std::vector<Slot::Level> ls;
            ls.reserve(w - r);
            for (; r != w; ++r) ls.push_back(s->levels[r % s->levels.size()]);
            out.emplace_back(s, std::move(ls));
        }
        s->levelsR.store(w, std::memory_order_release);  // levels from before a meter was turned off are dropped
    }
    return out;
}

void Chain::run() {
    RealtimeThread rt(rate_);
    for (;;) {
        std::vector<uint8_t> block;
        {
            std::unique_lock<std::mutex> lock(queueMutex_);
            cv_.wait(lock, [this] { return quit_ || !queue_.empty(); });
            if (quit_) return;
            const double stale = kStaleMs + epochLatency_ * 1000.0 / rate_;
            int late = 0;
            if (live_)
                for (const double now = nowMs(); queue_.size() > 1 && now - queue_.front().at > stale; ++late) queue_.pop_front();
            if (late) late_ += late;  // the next block starts a new epoch: its position doesn't follow on
            block = std::move(queue_.front().block);
            queue_.pop_front();
        }
        int32_t frames = 1024;
        if (block.size() >= sizeof(BlockHeader)) std::memcpy(&frames, block.data() + offsetof(BlockHeader, frames), sizeof frames);
        rt.begin(frames > 0 && frames <= kMaxFrames ? frames : 1024);
        process(block);
        rt.end();
    }
}

void Chain::process(std::vector<uint8_t>& block) {
    if (block.size() < sizeof(BlockHeader)) return;
    BlockHeader h;
    std::memcpy(&h, block.data(), sizeof h);
    if (h.type != kAudioIn || h.channels != 2 || h.frames <= 0 || h.frames > kMaxFrames ||
        block.size() != sizeof h + size_t(h.frames) * 2 * sizeof(float))
        return;
    // The plug-ins' CPU time, not wall time: waiting for the slot lock or
    // being preempted by other apps isn't the plug-ins' load.
    const double t0 = threadCpuMs();
    lastBlock_.store(nowMs(), std::memory_order_relaxed);
    // Samples are 4-byte aligned in the vector's heap buffer: 64-byte header.
    float* left = reinterpret_cast<float*>(block.data() + sizeof h);
    float* right = left + h.frames;

    BlockTime time;
    time.sample = h.timeline;
    time.bpm = h.bpm > 0 ? h.bpm : 120;
    time.sigNum = h.sigNum > 0 ? h.sigNum : 4;
    time.sigDen = h.sigDen > 0 ? h.sigDen : 4;
    time.playing = (h.flags & kPlaying) != 0;
    time.looping = (h.flags & kLooping) != 0;
    time.rate = rate_;

    int latency = 0;
    {
        std::lock_guard<std::mutex> lock(slotsMutex_);
        if (h.epoch != epoch_ || h.pos != nextIn_) {
            // New epoch (seek, play, edit, latency change): flush every plug-in
            // and line output up with this position again.
            epoch_ = h.epoch;
            base_ = h.pos;
            nextIn_ = h.pos;
            epochLatency_ = latency_;
            ++resets_;
            for (auto& s : slots_) {
                s->plugin->reset();
                for (auto& d : s->delay) std::fill(d.begin(), d.end(), 0.0f);
                s->delayPos = 0;
                s->mix = -1;
                s->quiet = 0;
                if (Spectrum* an = s->analyser.load(std::memory_order_acquire)) an->reset();
            }
        }
        float* ch[2] = {left, right};
        const float step = float(1.0 / (rate_ * kBypassFadeSeconds));
        const bool sleepy = sleepSilent.load(std::memory_order_relaxed);
        int upTo = 0;  // latency of the slots so far, this one included
        for (auto& s : slots_) {
            upTo += s->latency;
            const float target = s->bypass ? 0.0f : 1.0f;
            if (s->mix < 0) s->mix = target;
            // The dry signal, delayed by the slot's latency so it lines up with the
            // processed one. Kept running so either side of a fade is ready.
            for (int c = 0; c < 2; ++c) {
                auto& dry = s->dry[c];
                if (dry.size() < size_t(h.frames)) dry.resize(size_t(kMaxFrames));
                if (s->latency == 0) {
                    std::memcpy(dry.data(), ch[c], size_t(h.frames) * sizeof(float));
                    continue;
                }
                const size_t n = s->delay[c].size();
                size_t w = s->delayPos;
                for (int i = 0; i < h.frames; ++i) {
                    dry[size_t(i)] = s->delay[c][(w + 1) % n];  // written `latency` frames ago
                    s->delay[c][w] = ch[c][i];
                    w = (w + 1) % n;
                }
            }
            if (s->latency > 0) s->delayPos = (s->delayPos + size_t(h.frames)) % s->delay[0].size();

            float gr = NAN;
            if (s->mix == 0 && target == 0) {  // off
                for (int c = 0; c < 2; ++c) std::memcpy(ch[c], s->dry[c].data(), size_t(h.frames) * sizeof(float));
            } else {
                // Only a fully-on slot sleeps; a fade on or off always runs.
                const bool silentIn = sleepy && s->mix == 1 && target == 1 && peak(left, right, h.frames) < kSilence;
                if (silentIn && s->quiet >= int(rate_) + s->latency) {
                    for (int c = 0; c < 2; ++c) std::memset(ch[c], 0, size_t(h.frames) * sizeof(float));
                    s->asleep.store(true, std::memory_order_relaxed);
                } else {
                    s->asleep.store(false, std::memory_order_relaxed);
                    const double p0 = threadCpuMs();
                    s->plugin->process(left, right, h.frames, time);
                    s->busyMs = s->busyMs + (threadCpuMs() - p0);
                    // A tail (reverb, delay) keeps it awake until it has died away.
                    s->quiet = silentIn && peak(left, right, h.frames) < kSilence ? s->quiet + h.frames : 0;
                }
                if (float raw; s->metered.load(std::memory_order_relaxed) && s->plugin->meter(raw)) gr = raw;
                if (s->mix != 1 || target != 1) {  // fading on or off
                    float m = s->mix;
                    for (int i = 0; i < h.frames; ++i) {
                        m = target > m ? std::min(target, m + step) : std::max(target, m - step);
                        for (int c = 0; c < 2; ++c) ch[c][i] = s->dry[c][size_t(i)] + (ch[c][i] - s->dry[c][size_t(i)]) * m;
                    }
                    s->mix = m;
                }
            }
            if (s->metered.load(std::memory_order_relaxed)) {
                // After the fade, so a switched-off device reads in = out. Its
                // dry copy is already delayed to line up with what comes out.
                Slot::Level l;
                l.epoch = h.epoch;
                l.pos = h.pos - upTo;
                l.frames = h.frames;
                l.in = peak(s->dry[0].data(), s->dry[1].data(), h.frames);
                l.out = peak(left, right, h.frames);
                l.gr = gr;
                l.corr = NAN;
                if (s->stereoOn.load(std::memory_order_relaxed)) {
                    double lr = 0, ll = 0, rr = 0;
                    for (int n = 0; n < h.frames; n++) { lr += left[n] * right[n]; ll += left[n] * left[n]; rr += right[n] * right[n]; }
                    if (ll > 1e-9 && rr > 1e-9) l.corr = static_cast<float>(lr / std::sqrt(ll * rr));
                }
                Spectrum* an = s->spectrumOn.load(std::memory_order_relaxed) ? s->analyser.load(std::memory_order_acquire) : nullptr;
                if (an) {
                    an->feed(s->dry[0].data(), s->dry[1].data(), left, right, h.frames, l.bandsIn, l.bandsOut);
                    l.spectrum = true;
                }
                const uint32_t w = s->levelsW.load(std::memory_order_relaxed);
                if (w - s->levelsR.load(std::memory_order_acquire) < s->levels.size()) {
                    s->levels[w % s->levels.size()] = l;
                    s->levelsW.store(w + 1, std::memory_order_release);
                }
            }
        }
        latency = epochLatency_;
    }
    nextIn_ += h.frames;

    // Output frame i belongs to stream position pos + i - latency. Frames
    // before the epoch's start are the chain filling up: dropped.
    const int32_t outStart = h.pos - latency;
    const int skip = std::max(0, base_ - outStart);
    busyMs_ = busyMs_ + (threadCpuMs() - t0);
    audioMs_ = audioMs_ + h.frames * 1000.0 / rate_;
    if (skip >= h.frames) return;
    const int n = h.frames - skip;
    std::vector<uint8_t> out(sizeof h + size_t(n) * 2 * sizeof(float));
    BlockHeader o = h;
    o.type = kAudioOut;
    o.pos = outStart + skip;
    o.frames = n;
    std::memcpy(out.data(), &o, sizeof o);
    std::memcpy(out.data() + sizeof o, left + skip, size_t(n) * sizeof(float));
    std::memcpy(out.data() + sizeof o + size_t(n) * sizeof(float), right + skip, size_t(n) * sizeof(float));
    send_(std::move(out));
}

}  // namespace bridge
