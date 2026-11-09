// Where the native engine (NativeEngine.h) plays: the Mac's default output
// through Apple's output unit (it converts the engine's 48 kHz to the
// device's rate), or, for tests and builds without audio, a clock that pulls
// the engine in real time into nowhere (DAW_BRIDGE_NATIVE_OUT=null).
#pragma once

#include <functional>
#include <memory>
#include <string>

namespace bridge {

class NativeOut {
public:
    // render(l, r, frames): the engine's next frames, called on the audio thread.
    using Render = std::function<void(float* l, float* r, int frames)>;
    virtual ~NativeOut() = default;
    // False with `error` when the output can't start.
    virtual bool start(Render render, std::string& error) = 0;
    virtual void stop() = 0;

    // Buffer Size (Leo 2026-11-09, picks 1-3; Pro Tools' H/W Buffer Size):
    // frames per I/O cycle, in the device's frames. Asked before start() or
    // while it runs (the output fades out, changes and fades back in, so it
    // doesn't click); clamped to what the device allows.
    static constexpr int kDefaultBuffer = 256;
    virtual void setBuffer(int frames) = 0;
    struct Info {
        int buffer = 0;        // frames per cycle now
        int min = 0, max = 0;  // what the device allows
        double rate = 0;       // the device's rate (Core Audio converts the engine's 48 kHz to it)
        double deviceMs = 0;   // the device's own latency past the buffer: its latency, safety offset and stream's
        std::string device;    // its name
    };
    virtual Info info() const = 0;
    // Cycles the output ran out of time on since start (Core Audio's processor
    // overloads; the null clock's renders longer than a cycle).
    virtual long overloads() const = 0;
    // Bumped when info() changes by itself (another output picked in System Settings).
    virtual int infoVersion() const = 0;
    // The system output when there is one (Mac), else the real-time null clock.
    static std::unique_ptr<NativeOut> make(bool null);
};

}  // namespace bridge
