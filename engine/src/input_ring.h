// Recording input (ENG-74, ENG-76, ENG-77). The audio thread copies one
// input channel into a lock-free ring; the shell drains it through shared
// memory every few hundred ms. The same thread plays the calibration sweeps,
// so input and output share one frame clock.
//
// Audio From a track (resampling): armTrack records that track's output
// after its fader, in stereo, interleaved in the same ring.
#pragma once

#include <atomic>
#include <cstdint>

namespace daw {

class InputRing {
public:
    static constexpr uint32_t kFrames = 1u << 18;  // 5.4 s at 48 kHz, ENG-74 asks for 4 s

    // Main thread. Recording starts at the next quantum.
    void arm(int channel) {
        track_.store(-1, std::memory_order_relaxed);
        channels_.store(1, std::memory_order_relaxed);
        start(channel);
    }
    void armTrack(int track) {
        track_.store(track, std::memory_order_relaxed);
        channels_.store(2, std::memory_order_relaxed);
        start(0);
    }
    // The counters are not reset here: the audio thread may still be
    // publishing the last quantum of an earlier take, and would write its old
    // `written` over a new zero. It resets them itself when it sees kArmed
    // (begin()); until then (also after a stop() that came first) written()
    // and overflow() report a fresh take, not the last one's numbers.
    void start(int channel) {
        channel_.store(channel, std::memory_order_relaxed);
        stale_.store(true, std::memory_order_release);
        state_.store(kArmed, std::memory_order_release);
    }
    void stop() { state_.store(kIdle, std::memory_order_release); }

    // Audio thread: `in` holds `channels` planar channels of `frames` frames,
    // the first at timeline frame `frame` and at `clock` on the frame clock
    // the test signal runs on (frames rendered, which moves while stopped).
    // Ignored while recording a track.
    void capture(const float* in, int channels, int frames, uint64_t frame, uint64_t clock);
    void capture(const float* in, int channels, int frames, uint64_t frame) { capture(in, channels, frames, frame, frame); }
    // Audio thread: the armed track's output, when recording a track.
    void captureTrack(const float* l, const float* r, int frames, uint64_t frame);
    int track() const { return track_.load(std::memory_order_relaxed); }
    int channels() const { return channels_.load(std::memory_order_relaxed); }

    // The reader reports how far it has read (frames), so overflow is detected.
    void setRead(uint64_t frames) { read_.store(frames, std::memory_order_release); }

    float* data() { return data_; }
    uint64_t written() const {
        if (stale_.load(std::memory_order_acquire)) return 0;  // the audio thread has not reset it yet
        return written_.load(std::memory_order_acquire);
    }
    uint64_t startFrame() const { return start_.load(std::memory_order_acquire); }
    uint64_t startClock() const { return clock_.load(std::memory_order_acquire); }
    bool overflow() const {
        if (stale_.load(std::memory_order_acquire)) return false;
        return overflow_.load(std::memory_order_relaxed) != 0;
    }
    bool recording() const { return state_.load(std::memory_order_acquire) == kRecording; }

private:
    enum : uint32_t { kIdle, kArmed, kRecording };
    // Starts or skips a quantum; false while idle. w: frames written so far.
    bool begin(int frames, uint64_t frame, uint64_t clock, uint64_t& w);
    std::atomic<uint32_t> state_{kIdle};
    std::atomic<bool> stale_{false};  // armed, counters still those of the take before
    std::atomic<int> channel_{0};
    std::atomic<int> track_{-1};     // recording this track's output, -1 the input
    std::atomic<int> channels_{1};   // 1 (input) or 2 (a track, interleaved)
    std::atomic<uint64_t> written_{0}, read_{0}, start_{0}, clock_{0};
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
