#include "Chain.h"

#include <algorithm>
#include <cmath>
#include <cstring>

#include "Util.h"

#if defined(__APPLE__)
#include <pthread/qos.h>
#elif defined(_WIN32)
#include <windows.h>
#endif
#if defined(__x86_64__) || defined(_M_X64)
#include <xmmintrin.h>
#endif

namespace bridge {

namespace {
constexpr double kBypassFadeSeconds = 0.01;  // on/off crossfade, short enough to feel instant

float peak(const float* a, const float* b, int n) {
    float p = 0;
    for (int i = 0; i < n; ++i) p = std::max(p, std::max(std::fabs(a[i]), std::fabs(b[i])));
    return p;
}

/**
 * What DAWs do for their audio threads, on this chain's thread (Leo
 * 2026-10-27: one plug-in showed 44 % of real time). Top priority, so macOS
 * keeps it on a performance core at full clock instead of an efficiency
 * core; and denormals flushed to zero, which many plug-ins count on (their
 * reverb tails and filters slow down many times over without it).
 */
void audioThread() {
#if defined(__APPLE__)
    pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
#elif defined(_WIN32)
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
#endif
#if defined(__x86_64__) || defined(_M_X64)
    _mm_setcsr(_mm_getcsr() | 0x8040);  // FTZ and DAZ
#elif defined(__aarch64__)
    uint64_t fpcr;
    __asm__ __volatile__("mrs %0, fpcr" : "=r"(fpcr));
    __asm__ __volatile__("msr fpcr, %0" : : "r"(fpcr | (uint64_t(1) << 24)));  // FZ
#endif
}
}  // namespace

Slot::~Slot() {
    if (plugin) plugin->closeEditor();
}

Chain::Chain(int stream, double rate, Sender send) : stream_(stream), rate_(rate), send_(std::move(send)) {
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
        queue_.push_back(std::move(block));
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
    for (auto& s : slots()) {
        const double b = s->busyMs.exchange(0);
        st.slots.emplace_back(s->key, audio > 0 ? b / audio : 0);
    }
    return st;
}

std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> Chain::takeLevels() {
    std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> out;
    const SlotList list = slots();
    std::lock_guard<std::mutex> lock(levelsMutex_);
    for (auto& s : list) {
        if (!s->metered.load(std::memory_order_relaxed) || s->levelsR == s->levelsW) continue;
        const uint32_t n = s->levels.size();
        if (s->levelsW - s->levelsR > n) s->levelsR = s->levelsW - n;  // the oldest were overwritten
        std::vector<Slot::Level> ls;
        for (; s->levelsR != s->levelsW; ++s->levelsR) ls.push_back(s->levels[s->levelsR % n]);
        out.emplace_back(s, std::move(ls));
    }
    return out;
}

void Chain::run() {
    audioThread();
    for (;;) {
        std::vector<uint8_t> block;
        {
            std::unique_lock<std::mutex> lock(queueMutex_);
            cv_.wait(lock, [this] { return quit_ || !queue_.empty(); });
            if (quit_) return;
            block = std::move(queue_.front());
            queue_.pop_front();
        }
        process(block);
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
                if (Spectrum* an = s->analyser.load(std::memory_order_acquire)) an->reset();
            }
        }
        float* ch[2] = {left, right};
        const float step = float(1.0 / (rate_ * kBypassFadeSeconds));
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
                const double p0 = threadCpuMs();
                s->plugin->process(left, right, h.frames, time);
                s->busyMs = s->busyMs + (threadCpuMs() - p0);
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
                std::lock_guard<std::mutex> lock(levelsMutex_);
                s->levels[s->levelsW++ % s->levels.size()] = l;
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
