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
    // The system output when there is one (Mac), else the real-time null clock.
    static std::unique_ptr<NativeOut> make(bool null);
};

}  // namespace bridge
