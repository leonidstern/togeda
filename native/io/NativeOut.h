// Where the native engine (NativeEngine.h) plays: the Mac's default output, or the output picked in Togeda's Audio
// menu (setDevice), through Apple's output unit (it converts the engine's 48 kHz to the
// device's rate when the device can't run at the engine's); on Linux PipeWire, JACK or ALSA (io/LinuxAudio.h, the
// Audio menu's Sound System; TOGEDA_OUT_DEVICE for ALSA); or, for tests and computers without a sound card, a clock that pulls the engine in real
// time into nowhere (DAW_BRIDGE_NATIVE_OUT=null). TOGEDA_OUT_WAV=<file> also keeps what any of them played.
#pragma once

#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include <vector>

namespace bridge {

class NativeOut {
public:
    // render(l, r, frames, host): the engine's next frames, called on the
    // audio thread; host is the host clock (mach ticks on a Mac, as
    // HardwareHub's) when the first of them goes out.
    using Render = std::function<void(float* l, float* r, int frames, uint64_t host)>;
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
    // Output Device (Leo 2026-12-02, recs 1 of the Audio menu audit): the device with this Core Audio UID, or ""
    // to follow the output picked in System Settings. Asked before start() or while it runs (the output fades out,
    // moves and fades back in). A picked device that is gone plays the system's output until it comes back.
    // False when neither the device nor the system's output would start (a later pick tries again).
    virtual bool setDevice(const std::string& uid) { (void)uid; return true; }
    struct Device {
        std::string uid, name;
    };
    struct Info {
        int buffer = 0;        // frames per cycle now
        int min = 0, max = 0;  // what the device allows
        double rate = 0;       // the device's rate (Core Audio converts the engine's to it when they differ)
        double deviceMs = 0;   // the device's own latency past the buffer: its latency, safety offset and stream's
        std::string device;    // its name
        std::vector<Device> devices;  // the outputs this computer has now
        std::string uid;              // the device playing
        std::string picked;           // setDevice's UID ("" follows the system's output)
        int channels = 2;             // the playing device's output channels (pairs = channels / 2)
        int cuePair = 0;              // the pair Cue Out plays on now (1 = outputs 3/4, ...), 0 when none
        bool wireless = false;        // Bluetooth or AirPlay: its rate and buffer size are macOS's (DevicePick.h `output`)
        // Linux (io/LinuxAudio.h): the sound systems this computer runs, each with the id that picks its default
        // ("pw:", "jack:", "alsa:") and its name, and the one playing now. Empty on a Mac.
        std::vector<Device> systems;
        std::string system;
    };
    // Cue Out (Leo 2026-12-04, G1 of the cue options): a second pair of the same device for the cue bus. setCue
    // (before start) gives the function that hands out the cue pair for the frames render just made (on the audio
    // thread, right after render); setCuePair picks the pair (1 = outputs 3/4, 0 = off), before start() or while it
    // runs (the output may open again, fading). False when the device has no such pair (the cue then stays off).
    using Cue = std::function<void(float* l, float* r, int frames)>;
    virtual void setCue(Cue cue) { (void)cue; }
    virtual bool setCuePair(int pair) { return pair == 0; }
    virtual Info info() const = 0;
    // Cycles the output ran out of time on since start (Core Audio's processor
    // overloads; the null clock's renders longer than a cycle).
    virtual long overloads() const = 0;
    // Bumped when info() changes by itself (another output picked in System Settings).
    virtual int infoVersion() const = 0;
    // Host clock ticks per second (render's host).
    virtual double hostRate() const = 0;
    // The output went away or came back, or the computer sleeps or woke (native-device-test's seam). While Lost
    // or asleep render isn't called: the engine waits where it was. Called on any thread, at most one at a time;
    // an output that can't tell never calls it.
    enum class Event { Lost, Back, Sleep, Wake };
    using Events = std::function<void(Event)>;
    virtual void setEvents(Events events) { (void)events; }
    // Tests: the null clock takes its host times from `clock` (when the
    // cycle's first frame goes out) and plays what it renders into `speaker`,
    // the loop gear standing in for an interface that is also the output.
    using Speaker = std::function<void(const float* l, const float* r, int frames, uint64_t host)>;
    virtual void setTestSpeaker(std::function<uint64_t()> clock, Speaker speaker) { (void)clock, (void)speaker; }
    // The system output when there is one (Mac, Linux with a sound card), else the real-time null clock, fed at
    // `rate` (the engine's).
    // The Mac's asks the device to run at it (Ableton's way: the interface follows the engine's rate).
    static std::unique_ptr<NativeOut> make(bool null, int rate = 48000);
};

}  // namespace bridge
