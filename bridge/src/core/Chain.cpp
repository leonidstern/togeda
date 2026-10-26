#include "Chain.h"

#include <algorithm>
#include <cstring>

#include "Util.h"

namespace bridge {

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

double Chain::takeLoad() {
    const double busy = busyMs_.exchange(0), audio = audioMs_.exchange(0);
    return audio > 0 ? busy / audio : 0;
}

void Chain::run() {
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
    const double t0 = nowMs();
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
            for (auto& s : slots_) {
                s->plugin->reset();
                for (auto& d : s->delay) std::fill(d.begin(), d.end(), 0.0f);
                s->delayPos = 0;
            }
        }
        for (auto& s : slots_) {
            if (!s->bypass) {
                s->plugin->process(left, right, h.frames, time);
                continue;
            }
            if (s->latency == 0) continue;
            const size_t n = s->delay[0].size();
            float* ch[2] = {left, right};
            for (int c = 0; c < 2; ++c) {
                size_t w = s->delayPos;
                for (int i = 0; i < h.frames; ++i) {
                    const float x = ch[c][i];
                    ch[c][i] = s->delay[c][(w + 1) % n];  // written `latency` frames ago
                    s->delay[c][w] = x;
                    w = (w + 1) % n;
                }
            }
            s->delayPos = (s->delayPos + size_t(h.frames)) % n;
        }
        latency = epochLatency_;
    }
    nextIn_ += h.frames;

    // Output frame i belongs to stream position pos + i - latency. Frames
    // before the epoch's start are the chain filling up: dropped.
    const int32_t outStart = h.pos - latency;
    const int skip = std::max(0, base_ - outStart);
    busyMs_ = busyMs_ + (nowMs() - t0);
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
