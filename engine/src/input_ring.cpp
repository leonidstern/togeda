#include "input_ring.h"

#include <algorithm>
#include <cstring>

#ifdef __EMSCRIPTEN__
#include <emscripten/em_macros.h>
#else
#define EMSCRIPTEN_KEEPALIVE
#endif

namespace daw {

InputRing gInput;
TestSignal gTestSignal;

bool InputRing::begin(int frames, uint64_t frame, uint64_t clock, uint64_t& w) {
    uint32_t s = state_.load(std::memory_order_acquire);
    if (s == kIdle) return false;
    if (s == kArmed) {
        // A new take: only this thread resets the counters, so a capture that
        // was publishing an old take can never overwrite them.
        written_.store(0, std::memory_order_relaxed);
        read_.store(0, std::memory_order_relaxed);
        overflow_.store(0, std::memory_order_relaxed);
        start_.store(frame, std::memory_order_relaxed);
        clock_.store(clock, std::memory_order_relaxed);
        stale_.store(false, std::memory_order_release);
        // A stop() since the load above wins: skip the capture.
        if (!state_.compare_exchange_strong(s, kRecording, std::memory_order_acq_rel, std::memory_order_acquire)) return false;
    }
    w = written_.load(std::memory_order_relaxed);
    const uint64_t capacity = kFrames / uint64_t(std::max(1, channels()));
    if (w + uint64_t(frames) - read_.load(std::memory_order_acquire) > capacity)
        overflow_.store(1, std::memory_order_relaxed);  // reader too slow: ENG_RECORD_OVERFLOW
    return true;
}

void InputRing::capture(const float* in, int channels, int frames, uint64_t frame, uint64_t clock) {
    uint64_t w;
    if (track() >= 0 || !begin(frames, frame, clock, w)) return;
    int c = std::min(channel_.load(std::memory_order_relaxed), channels - 1);
    for (int i = 0; i < frames; ++i)
        data_[(w + i) % kFrames] = c >= 0 ? in[c * frames + i] : 0.0f;  // no input: silence
    written_.store(w + uint64_t(frames), std::memory_order_release);
}

void InputRing::captureTrack(const float* l, const float* r, int frames, uint64_t frame) {
    uint64_t w;
    if (track() < 0 || !begin(frames, frame, frame, w)) return;
    for (int i = 0; i < frames; ++i) {
        data_[(2 * (w + i)) % kFrames] = l[i];
        data_[(2 * (w + i) + 1) % kFrames] = r[i];
    }
    written_.store(w + uint64_t(frames), std::memory_order_release);
}

bool TestSignal::render(float* const* out, int channels, int frames, uint64_t frame) {
    uint32_t s = state_.load(std::memory_order_acquire);
    if (s == 0 || s == 3) return false;
    if (s == 1) {
        start_.store(frame, std::memory_order_relaxed);
        state_.store(2, std::memory_order_release);
    }
    uint32_t p = pos_.load(std::memory_order_relaxed);
    for (int i = 0; i < frames; ++i) {
        float v = p + i < frames_ ? data_[p + i] : 0.0f;
        for (int c = 0; c < channels; ++c) out[c][i] = v;
    }
    p += uint32_t(frames);
    pos_.store(p, std::memory_order_relaxed);
    if (p >= frames_) state_.store(3, std::memory_order_release);
    return true;
}

}  // namespace daw

// Shell API (web/src/media/recorder.ts).
extern "C" {

EMSCRIPTEN_KEEPALIVE void daw_rec_arm(int channel) { daw::gInput.arm(channel); }
// Records track `track`'s output (arrangement engine only): 2 channels, interleaved.
EMSCRIPTEN_KEEPALIVE void daw_rec_arm_track(int track) { daw::gInput.armTrack(track); }
EMSCRIPTEN_KEEPALIVE int daw_rec_channels() { return daw::gInput.channels(); }
EMSCRIPTEN_KEEPALIVE void daw_rec_stop() { daw::gInput.stop(); }
EMSCRIPTEN_KEEPALIVE float* daw_rec_ring() { return daw::gInput.data(); }
EMSCRIPTEN_KEEPALIVE uint32_t daw_rec_ring_frames() { return daw::InputRing::kFrames; }
// Frames written since the take started (doubles hold 2^53, years of audio).
// The ring holds daw_rec_ring_frames() floats: that many frames of one
// channel, or half as many of two, interleaved.
EMSCRIPTEN_KEEPALIVE double daw_rec_written() { return double(daw::gInput.written()); }
EMSCRIPTEN_KEEPALIVE double daw_rec_start_frame() { return double(daw::gInput.startFrame()); }
// The take's start on the test signal's clock (daw_test_signal_start), for calibration.
EMSCRIPTEN_KEEPALIVE double daw_rec_start_clock() { return double(daw::gInput.startClock()); }
EMSCRIPTEN_KEEPALIVE int daw_rec_overflow() { return daw::gInput.overflow(); }
EMSCRIPTEN_KEEPALIVE void daw_rec_read(double frames) { daw::gInput.setRead(uint64_t(frames)); }

// `data` must stay allocated until daw_test_signal_done() returns 1.
EMSCRIPTEN_KEEPALIVE void daw_test_signal(const float* data, uint32_t frames) {
    daw::gTestSignal.play(data, frames);
}
EMSCRIPTEN_KEEPALIVE int daw_test_signal_done() { return daw::gTestSignal.done(); }
EMSCRIPTEN_KEEPALIVE double daw_test_signal_start() {
    return double(daw::gTestSignal.startFrame());
}

}  // extern "C"
