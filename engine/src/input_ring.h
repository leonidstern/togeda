// Recording input (ENG-74, ENG-76, ENG-77). The audio thread copies one
// input channel into a lock-free ring; the shell drains it through shared
// memory every few hundred ms. The same thread plays the calibration sweeps,
// so input and output share one frame clock.
#pragma once

#include <atomic>
#include <cstdint>

namespace daw {

class InputRing {
public:
    static constexpr uint32_t kFrames = 1u << 18;  // 5.4 s at 48 kHz, ENG-74 asks for 4 s

    // Main thread. Recording starts at the next quantum.
    void arm(int channel) {
        channel_.store(channel, std::memory_order_relaxed);
        written_.store(0, std::memory_order_relaxed);
        read_.store(0, std::memory_order_relaxed);
        overflow_.store(0, std::memory_order_relaxed);
        state_.store(kArmed, std::memory_order_release);
    }
    void stop() { state_.store(kIdle, std::memory_order_release); }

    // Audio thread: `in` holds `channels` planar channels of `frames` frames,
    // the first at engine frame `frame`.
    void capture(const float* in, int channels, int frames, uint64_t frame);

    // The reader reports how far it has read, so overflow is detected.
    void setRead(uint64_t frames) { read_.store(frames, std::memory_order_release); }

    float* data() { return data_; }
    uint64_t written() const { return written_.load(std::memory_order_acquire); }
    uint64_t startFrame() const { return start_.load(std::memory_order_acquire); }
    bool overflow() const { return overflow_.load(std::memory_order_relaxed) != 0; }
    bool recording() const { return state_.load(std::memory_order_acquire) == kRecording; }

private:
    enum : uint32_t { kIdle, kArmed, kRecording };
    std::atomic<uint32_t> state_{kIdle};
    std::atomic<int> channel_{0};
    std::atomic<uint64_t> written_{0}, read_{0}, start_{0};
    std::atomic<uint32_t> overflow_{0};
    float data_[kFrames] = {};
};

// Plays one mono buffer (the calibration sweeps) on every output channel,
// replacing the mix while it runs.
class TestSignal {
public:
    void play(const float* data, uint32_t frames) {
        data_ = data;
        frames_ = frames;
        pos_.store(0, std::memory_order_relaxed);
        state_.store(1, std::memory_order_release);
    }
    // Audio thread. Returns true if it wrote the output.
    bool render(float* const* out, int channels, int frames, uint64_t frame);
    bool done() const { return state_.load(std::memory_order_acquire) == 3; }
    uint64_t startFrame() const { return start_.load(std::memory_order_acquire); }

private:
    const float* data_ = nullptr;
    uint32_t frames_ = 0;
    std::atomic<uint32_t> state_{0};  // 0 idle, 1 queued, 2 playing, 3 done
    std::atomic<uint32_t> pos_{0};
    std::atomic<uint64_t> start_{0};
};

extern InputRing gInput;
extern TestSignal gTestSignal;

}  // namespace daw
