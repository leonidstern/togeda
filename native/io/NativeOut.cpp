#include "NativeOut.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <mutex>
#include <thread>
#include <cstdio>
#include <cstdlib>
#include <vector>

#ifdef __APPLE__
#include <AudioToolbox/AudioToolbox.h>
#include <AudioToolbox/AudioWorkInterval.h>
#include <IOKit/IOMessage.h>
#include <IOKit/pwr_mgt/IOPMLib.h>
#include <mach/mach_time.h>

#include <condition_variable>
#include <os/workgroup.h>
#endif

#include "AudioPriority.h"
#include "DevicePick.h"
#include "NativeEngine.h"
#include "Realtime.h"
#include "daw/wav.h"

namespace bridge {

namespace {

// Pulls the engine at its rate with no device: tests, Linux CI, Windows CI. It stands in
// for Core Audio's I/O thread as closely as it can: real time, in a work
// interval of its own that it publishes as "the device's" workgroup, so the
// engine's helpers join it as they join a real device's (AudioPriority.h).
class NullOut : public NativeOut {
public:
    // TOGEDA_OUT_CHANNELS=<n>: the channels it says it has (2 unless set), so a test can pick Cue Out on it.
    explicit NullOut(int rate) : rate_(rate) {
        if (const char* c = std::getenv("TOGEDA_OUT_CHANNELS"); c && *c) channels_ = std::clamp(std::atoi(c) / 2 * 2, 2, 32);
    }
    ~NullOut() override { stop(); }
    void setCue(Cue cue) override { cue_ = std::move(cue); }  // before start()
    bool setCuePair(int pair) override {
        const bool ok = pair >= 0 && 2 * pair + 2 <= channels_;
        pair_ = ok ? pair : 0;
        return ok;
    }
    bool start(Render render, std::string&) override {
        stop();
        run_ = true;
        overloads_ = 0;
        thread_ = std::thread([this, render = std::move(render)] {
            RealtimeThread rt(rate_);
            int frames = buffer_.load();
            rt.begin(frames);
            rt.end();
            audio_priority::setDevice(rt.workgroup(), double(frames) / rate_);
            std::vector<float> l(kMax), r(kMax), cl(kMax), cr(kMax);
            auto next = std::chrono::steady_clock::now();
            while (run_) {
                if (const int f = buffer_.load(); f != frames) {
                    frames = f;
                    audio_priority::setDevice(rt.workgroup(), double(frames) / rate_);
                }
                const auto period = std::chrono::nanoseconds(int64_t(1e9 * frames / rate_));
                const auto t0 = std::chrono::steady_clock::now();
                rt.begin(frames);
                const uint64_t host = clock_ ? clock_() : uint64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(t0.time_since_epoch()).count());
                render(l.data(), r.data(), frames, host);
                if (cue_ && pair_.load(std::memory_order_relaxed) > 0) cue_(cl.data(), cr.data(), frames);  // into nowhere, as Main
                if (speaker_) speaker_(l.data(), r.data(), frames, host);
                rt.end();
                if (std::chrono::steady_clock::now() - t0 > period) overloads_.fetch_add(1, std::memory_order_relaxed);
                next += period;
                std::this_thread::sleep_until(next);
            }
            audio_priority::clearDevice();
        });
        return true;
    }
    void stop() override {
        run_ = false;
        if (thread_.joinable()) thread_.join();
    }
    void setBuffer(int frames) override { buffer_ = std::clamp(frames, kMin, kMax); }
    void setTestSpeaker(std::function<uint64_t()> clock, Speaker speaker) override {  // before start()
        clock_ = std::move(clock);
        speaker_ = std::move(speaker);
    }
    Info info() const override {
        Info i;
        i.buffer = buffer_.load();
        i.min = kMin, i.max = kMax;
        i.rate = rate_;
        i.device = "No output (null clock)";
        i.channels = channels_;
        i.cuePair = pair_.load();
        return i;
    }
    long overloads() const override { return overloads_.load(std::memory_order_relaxed); }
    int infoVersion() const override { return 0; }
    double hostRate() const override { return 1e9; }  // steady clock nanoseconds, or the test speaker's (the loop gear's, also 1e9)

private:
    static constexpr int kMin = 32, kMax = 4096;
    const int rate_;
    std::atomic<int> buffer_{480};  // 10 ms until asked
    std::atomic<long> overloads_{0};
    std::atomic<bool> run_{false};
    std::thread thread_;
    std::function<uint64_t()> clock_;
    Speaker speaker_;
    int channels_ = 2;
    Cue cue_;
    std::atomic<int> pair_{0};
};

#ifdef __APPLE__
// The default output unit, fed non-interleaved float at the engine's rate; the device is asked to run at it, and
// Core Audio converts when it can't. It follows the output picked in
// System Settings; the buffer size asked for and the overload count follow
// it there too. With a device picked in Togeda (setDevice) it is the HAL output unit on that device instead, on the
// system's output while that one is gone.
//
// A Bluetooth or AirPlay output keeps its own rate and buffer size, and a wired device gets back the rate it had when
// Togeda quits (DevicePick.h `output`, 2026-12-10).
class MacOut : public NativeOut {
public:
    explicit MacOut(int rate) : rate_(rate) {}
    ~MacOut() override { stop(); }
    bool start(Render render, std::string& error) override {
        stop();
        render_ = std::move(render);
        overloads_ = 0;
        gain_ = 1.0f;
        target_ = 1.0f;
        AudioComponentDescription d{};
        d.componentType = kAudioUnitType_Output;
        hal_ = !pin_.empty();
        d.componentSubType = hal_ ? kAudioUnitSubType_HALOutput : kAudioUnitSubType_DefaultOutput;
        d.componentManufacturer = kAudioUnitManufacturer_Apple;
        AudioComponent c = AudioComponentFindNext(nullptr, &d);
        if (!c || AudioComponentInstanceNew(c, &unit_) != noErr) return fail("no audio output", error);
        if (hal_ && !aim(wanted())) return fail("the output device didn't open", error);
        // Cue Out: the unit takes the device's first 2p+2 channels when the device has that cue pair (the ones
        // between stay silent), else Main's two only.
        const int pair = cueWant_.load();
        const bool cueFits = pair > 0 && cue_ && channelsOf(wanted()) >= 2 * pair + 2;
        cueOn_ = cueFits ? pair : 0;
        AudioStreamBasicDescription f{};
        f.mSampleRate = rate_;
        f.mFormatID = kAudioFormatLinearPCM;
        f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | kAudioFormatFlagIsNonInterleaved;
        f.mChannelsPerFrame = cueFits ? UInt32(2 * pair + 2) : 2;
        f.mFramesPerPacket = 1;
        f.mBitsPerChannel = 32;
        f.mBytesPerFrame = 4;
        f.mBytesPerPacket = 4;
        if (AudioUnitSetProperty(unit_, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &f, sizeof f) != noErr)
            return fail("the output refused float audio at the engine's rate", error);
        AURenderCallbackStruct cb{&MacOut::callback, this};
        if (AudioUnitSetProperty(unit_, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &cb, sizeof cb) != noErr)
            return fail("couldn't attach to the output", error);
        if (AudioUnitInitialize(unit_) != noErr) return fail("the output didn't start", error);
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            follow();  // the device, its buffer size and overloads
        }
        if (AudioOutputUnitStart(unit_) != noErr) return fail("the output didn't start", error);
        running_ = true;
        publishWorkgroup();
        AudioUnitAddPropertyListener(unit_, kAudioOutputUnitProperty_CurrentDevice, &MacOut::deviceChanged, this);
        AudioObjectAddPropertyListener(kAudioObjectSystemObject, &kDefaultOut, &MacOut::defaultChanged, this);
        AudioObjectAddPropertyListener(kAudioObjectSystemObject, &kDevices, &MacOut::devicesChanged, this);
        lost_ = false, asleep_ = false;
        lastCycle_ = mach_absolute_time();
        keeping_ = true;
        keeper_ = std::thread([this] { keep(); });
        power_ = std::thread([this] { watchPower(); });
        failed_ = false;
        return true;
    }
    void stop() override {
        if (!unit_) return;
        {
            std::lock_guard<std::mutex> l(keepMutex_);
            keeping_ = false;
        }
        keepCv_.notify_all();
        if (keeper_.joinable()) keeper_.join();
        if (power_.joinable()) power_.join();  // its run loop looks at keeping_ four times a second
        AudioObjectRemovePropertyListener(kAudioObjectSystemObject, &kDefaultOut, &MacOut::defaultChanged, this);
        AudioObjectRemovePropertyListener(kAudioObjectSystemObject, &kDevices, &MacOut::devicesChanged, this);
        AudioUnitRemovePropertyListenerWithUserData(unit_, kAudioOutputUnitProperty_CurrentDevice, &MacOut::deviceChanged, this);
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            unwatch();
        }
        running_ = false;
        audio_priority::clearDevice();
        AudioOutputUnitStop(unit_);
        AudioUnitUninitialize(unit_);
        AudioComponentInstanceDispose(unit_);
        unit_ = nullptr;
    }
    void setBuffer(int frames) override {
        std::lock_guard<std::recursive_mutex> l(mutex_);
        want_ = frames;
        if (!unit_) return;
        // Out quietly, change, back in: Core Audio may drop a cycle or two while it changes.
        if (running_) {
            target_ = 0.0f;
            for (int i = 0; i < 100 && gain_.load() > 0.0f; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        applyBuffer();
        target_ = 1.0f;
        publishWorkgroup();
    }
    bool setDevice(const std::string& uid) override {
        Render render;
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            if (uid == pin_ && !failed_) return true;
            pin_ = uid;
            if (!running_ && !failed_) return true;  // not started: start() opens it
            render = render_;
            // Out quietly, then the unit opens again on the new device (another unit kind when it starts or stops
            // following the system's output).
            target_ = 0.0f;
            for (int i = 0; running_ && i < 100 && gain_.load() > 0.0f; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        Events events;
        {
            std::lock_guard<std::mutex> l(eventsMutex_);
            events = events_;
        }
        stop();
        std::string error;
        bool ok = start(render, error);
        if (!ok) {  // the device refused: back to the system's output
            pin_.clear();
            ok = start(render, error);
        }
        failed_ = !ok;  // no output at all: the next pick starts it again
        setEvents(events);
        return ok;
    }
    void setCue(Cue cue) override { cue_ = std::move(cue); }  // before start()
    // A new pair opens the unit again with that many channels (out quietly and back in, as setDevice).
    bool setCuePair(int pair) override {
        Render render;
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            if (pair == cueWant_.load() && (pair == 0 || cueOn_.load() == pair)) return true;
            cueWant_ = std::max(0, pair);
            if (!running_) return pair == 0 || channelsOf(wanted()) >= 2 * pair + 2;
            render = render_;
            target_ = 0.0f;
            for (int i = 0; i < 100 && gain_.load() > 0.0f; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        Events events;
        {
            std::lock_guard<std::mutex> l(eventsMutex_);
            events = events_;
        }
        stop();
        std::string error;
        failed_ = !start(render, error);
        setEvents(events);
        return pair == 0 || cueOn_.load() == pair;
    }
    Info info() const override {
        std::lock_guard<std::recursive_mutex> l(mutex_);
        Info i = info_;
        i.cuePair = cueOn_.load();
        return i;
    }
    long overloads() const override { return overloads_.load(std::memory_order_relaxed); }
    int infoVersion() const override { return version_.load(std::memory_order_relaxed); }
    void setEvents(Events events) override {
        std::lock_guard<std::mutex> l(eventsMutex_);
        events_ = std::move(events);
    }
    double hostRate() const override {
        mach_timebase_info_data_t tb{};
        mach_timebase_info(&tb);
        return tb.numer ? 1e9 * double(tb.denom) / double(tb.numer) : 1e9;
    }

private:
    template <typename T>
    static bool get(AudioObjectID o, AudioObjectPropertySelector sel, AudioObjectPropertyScope scope, T& out) {
        const AudioObjectPropertyAddress a{sel, scope, kAudioObjectPropertyElementMain};
        UInt32 size = sizeof(T);
        return AudioObjectGetPropertyData(o, &a, 0, nullptr, &size, &out) == noErr;
    }
    // Under mutex_: the device the unit plays to now, the buffer asked for, its numbers, and its overloads.
    void follow() {
        unwatch();
        AudioDeviceID dev = 0;
        UInt32 size = sizeof dev;
        if (AudioUnitGetProperty(unit_, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &dev, &size) != noErr) dev = 0;
        device_ = dev;
        wireless_ = dev && wireless(dev);
        askRate(dev);
        if (dev) {
            const AudioObjectPropertyAddress over{kAudioDeviceProcessorOverload, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
            AudioObjectAddPropertyListener(dev, &over, &MacOut::overloaded, this);
            AudioObjectAddPropertyListener(dev, &kAlive, &MacOut::aliveChanged, this);
        }
        applyBuffer();
    }
    // The device at the engine's rate when it can (as Ableton and Pro Tools set the interface); else Core Audio
    // converts. Asked once a device: a notice from Core Audio (another Togeda changed the rate, the device moved) never
    // asks again, so two apps can't take turns setting it. A wireless output is never asked (DevicePick.h `output`).
    // The rate it had goes back at Quit (`kept`). Under mutex_.
    void askRate(AudioDeviceID dev) {
        if (dev == rateDev_) return;
        rateDev_ = dev;
        if (!dev || !device_pick::output(wireless(dev)).setRate) return;
        Float64 now = 0;
        if (!get(dev, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, now) || now == Float64(rate_)) return;
        const Float64 want = rate_;
        if (AudioObjectSetPropertyData(dev, &kRate, 0, nullptr, sizeof want, &want) == noErr) kept(dev, now, want);
    }
    static bool wireless(AudioDeviceID dev) {
        UInt32 t = 0;
        return get(dev, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, t) &&
               (t == kAudioDeviceTransportTypeBluetooth || t == kAudioDeviceTransportTypeBluetoothLE || t == kAudioDeviceTransportTypeAirPlay);
    }
    // The rates Togeda changed in this process (each device's first rate before it and the last it set), given back
    // when the process ends: the app quits through exit() (NSApp's terminate) with its output still open. Kept on the
    // heap and never freed, so they outlive every static at exit.
    struct Changed {
        AudioDeviceID dev;
        Float64 was, set;
    };
    static void kept(AudioDeviceID dev, Float64 was, Float64 set) {
        static std::mutex* m = new std::mutex;
        static std::vector<Changed>* all = [] {
            std::atexit([] {
                std::lock_guard<std::mutex> l(*m);
                for (const Changed& c : *all) {
                    Float64 now = 0;
                    if (!get(c.dev, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, now)) continue;
                    const Float64 back = device_pick::rateToGiveBack(c.was, c.set, now);
                    if (back > 0) AudioObjectSetPropertyData(c.dev, &kRate, 0, nullptr, sizeof back, &back);
                }
            });
            return new std::vector<Changed>;
        }();
        std::lock_guard<std::mutex> l(*m);
        for (Changed& c : *all)
            if (c.dev == dev) return void(c.set = set);  // its rate before Togeda stays the first one seen
        all->push_back({dev, was, set});
    }
    void unwatch() {
        if (!device_) return;
        const AudioObjectPropertyAddress over{kAudioDeviceProcessorOverload, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
        AudioObjectRemovePropertyListener(device_, &over, &MacOut::overloaded, this);
        AudioObjectRemovePropertyListener(device_, &kAlive, &MacOut::aliveChanged, this);
        device_ = 0;
    }

    // ---- The device going away, another coming, sleep and wake (recs 24) ----
    // The unit follows the system's default output by itself; when its device dies (unplugged) it stops calling, and
    // after sleep a device may not come back on its own. The engine just waits while nothing pulls it; here the
    // output says what happened (setEvents) and gets itself going again: on the new default output, or the same one
    // after wake, restarted when no cycle came for a while.
    static constexpr AudioObjectPropertyAddress kRate{kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    static constexpr AudioObjectPropertyAddress kAlive{kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    static constexpr AudioObjectPropertyAddress kDefaultOut{kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    static constexpr AudioObjectPropertyAddress kDevices{kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    static OSStatus devicesChanged(AudioObjectID, UInt32, const AudioObjectPropertyAddress*, void* self) {
        auto* me = static_cast<MacOut*>(self);
        me->listChanged_ = true;  // the keeper reads the list again (and moves back to a picked device that came back)
        me->poke();
        return noErr;
    }
    // A device's output channels, all its streams together.
    static int channelsOf(AudioDeviceID id) {
        if (!id) return 0;
        const AudioObjectPropertyAddress cfg{kAudioDevicePropertyStreamConfiguration, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain};
        UInt32 bytes = 0;
        if (AudioObjectGetPropertyDataSize(id, &cfg, 0, nullptr, &bytes) != noErr || bytes < sizeof(AudioBufferList)) return 0;
        std::vector<uint8_t> buf(bytes);
        auto* bl = reinterpret_cast<AudioBufferList*>(buf.data());
        if (AudioObjectGetPropertyData(id, &cfg, 0, nullptr, &bytes, bl) != noErr) return 0;
        UInt32 channels = 0;
        for (UInt32 b = 0; b < bl->mNumberBuffers; ++b) channels += bl->mBuffers[b].mNumberChannels;
        return int(channels);
    }
    // Every device with output channels: its UID and name.
    static std::vector<Device> outputs() {
        std::vector<Device> list;
        UInt32 size = 0;
        if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &kDevices, 0, nullptr, &size) != noErr || !size) return list;
        std::vector<AudioDeviceID> ids(size / sizeof(AudioDeviceID));
        if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &kDevices, 0, nullptr, &size, ids.data()) != noErr) return list;
        for (AudioDeviceID id : ids) {
            if (!channelsOf(id)) continue;
            Device d{text(id, kAudioDevicePropertyDeviceUID), text(id, kAudioObjectPropertyName)};
            if (!d.uid.empty()) list.push_back(std::move(d));
        }
        return list;
    }
    static std::string text(AudioObjectID id, AudioObjectPropertySelector sel) {
        CFStringRef s = nullptr;
        std::string out;
        if (get(id, sel, kAudioObjectPropertyScopeGlobal, s) && s) {
            char buf[256] = {};
            if (CFStringGetCString(s, buf, sizeof buf, kCFStringEncodingUTF8)) out = buf;
            CFRelease(s);
        }
        return out;
    }
    static AudioDeviceID idOf(const std::string& uid) {
        if (uid.empty()) return 0;
        CFStringRef u = CFStringCreateWithCString(nullptr, uid.c_str(), kCFStringEncodingUTF8);
        if (!u) return 0;
        AudioDeviceID id = 0;
        const AudioObjectPropertyAddress a{kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
        UInt32 size = sizeof id;
        if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, sizeof u, &u, &size, &id) != noErr) id = 0;
        CFRelease(u);
        return id;
    }
    static bool alive(AudioDeviceID id) {
        UInt32 yes = 0;
        return id && get(id, kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, yes) && yes;
    }
    // The device to play on: the picked one while it's here, else the system's output.
    AudioDeviceID wanted() const {
        std::string pin;
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            pin = pin_;
        }
        const AudioDeviceID p = idOf(pin);
        if (alive(p)) return p;
        AudioDeviceID def = 0;
        get(kAudioObjectSystemObject, kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, def);
        return def;
    }
    // The HAL unit (uninitialized) onto `dev`.
    bool aim(AudioDeviceID dev) {
        return dev && AudioUnitSetProperty(unit_, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &dev, sizeof dev) == noErr;
    }
    void tell(Event e) {
        Events f;
        {
            std::lock_guard<std::mutex> l(eventsMutex_);
            f = events_;
        }
        std::lock_guard<std::mutex> one(tellMutex_);  // the listener, keep and sleep threads call one at a time
        if (f) f(e);
    }
    void poke() {
        {
            std::lock_guard<std::mutex> l(keepMutex_);
            poked_ = true;
        }
        keepCv_.notify_all();
    }
    static OSStatus aliveChanged(AudioObjectID dev, UInt32, const AudioObjectPropertyAddress*, void* self) {
        auto* me = static_cast<MacOut*>(self);
        UInt32 alive = 1;
        if (get(dev, kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, alive) && alive == 0 && !me->lost_.exchange(true)) {
            me->tell(Event::Lost);
            me->poke();
        }
        return noErr;
    }
    static OSStatus defaultChanged(AudioObjectID, UInt32, const AudioObjectPropertyAddress*, void* self) {
        static_cast<MacOut*>(self)->poke();  // the keeper looks: a new output to play through
        return noErr;
    }
    // The keeper's thread: restarts the unit on the default output when its device went away and another is there,
    // and when no cycle came for 2 s while it should be running (a device that didn't come back after wake).
    void keep() {
        audio_priority::utility();
        std::unique_lock<std::mutex> l(keepMutex_);
        while (keeping_) {
            keepCv_.wait_for(l, std::chrono::milliseconds(250), [&] { return !keeping_ || poked_; });
            if (!keeping_) break;
            poked_ = false;
            if (asleep_.load()) continue;
            l.unlock();
            const uint64_t last = lastCycle_.load(std::memory_order_relaxed);  // first: a cycle after it only makes it newer
            const uint64_t now = mach_absolute_time();
            const double quiet = now > last ? double(now - last) / hostRate() : 0.0;
            const AudioDeviceID want = wanted();
            const bool there = alive(want);
            AudioDeviceID playing = 0;
            {
                std::lock_guard<std::recursive_mutex> g(mutex_);
                playing = device_;
            }
            // The picked device came back or went away: the HAL unit moves (the default unit moves by itself).
            const bool move = hal_ && there && want != playing;
            // A try that came to nothing waits longer each time (DevicePick.h `retryAfter`): every try reconfigures the
            // device for every app on it.
            if (last > lastTry_) fails_ = 0;  // a cycle came since the last try: it worked
            const double since = double(now - std::min(now, lastTry_)) / hostRate();
            if (there && (move || ((lost_.load() || quiet > 2.0) && quiet > 0.2)) && (move || since >= device_pick::retryAfter(fails_))) {
                ++fails_;  // until a cycle comes again
                const bool back = restart();
                lastTry_ = mach_absolute_time();  // after restart(), whose own mark of lastCycle_ isn't a cycle
                if (back && lost_.exchange(false)) tell(Event::Back);  // else Lost stands and a later look tries again
            }
            if (listChanged_.exchange(false)) {
                std::lock_guard<std::recursive_mutex> g(mutex_);
                info_.devices = outputs();
                version_.fetch_add(1, std::memory_order_relaxed);
            }
            relook();
            l.lock();
        }
    }
    // The device's rate as Core Audio has it now: follow() asks for the engine's rate, but the device takes it a
    // moment later, so the numbers read then can still be the old rate's (Mac check 2026-12-02: the Audio menu said
    // 96 kHz and 2.7 ms for 256 after Engine Rate 96 -> 48 while the device ran at 48). Read again until they agree.
    void relook() {
        std::lock_guard<std::recursive_mutex> g(mutex_);
        if (!unit_ || !device_) return;
        Float64 rate = 0;
        if (get(device_, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, rate) && rate > 0 && rate != info_.rate)
            applyBuffer(false);  // a new version: Bridge sends the output's numbers again
    }
    // True when the unit plays again.
    bool restart() {
        std::lock_guard<std::recursive_mutex> l(mutex_);
        if (!unit_ || !running_) return false;
        unwatch();
        AudioOutputUnitStop(unit_);
        AudioUnitUninitialize(unit_);
        if (hal_ && !aim(wanted())) return false;
        if (AudioUnitInitialize(unit_) != noErr) return false;
        follow();
        lastCycle_ = mach_absolute_time();  // a restart has 2 s to bring cycles before the next one
        if (AudioOutputUnitStart(unit_) != noErr) return false;
        publishWorkgroup();
        return true;
    }
    // Sleep and wake (IOKit's system power notices) on a thread with a run loop of its own.
    void watchPower() {
        IONotificationPortRef port = nullptr;
        io_object_t notifier = 0;
        powerRoot_ = IORegisterForSystemPower(this, &port, &MacOut::powerChanged, &notifier);
        if (!powerRoot_) return;
        CFRunLoopAddSource(CFRunLoopGetCurrent(), IONotificationPortGetRunLoopSource(port), kCFRunLoopCommonModes);
        while (keeping_.load()) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, false);
        CFRunLoopRemoveSource(CFRunLoopGetCurrent(), IONotificationPortGetRunLoopSource(port), kCFRunLoopCommonModes);
        IODeregisterForSystemPower(&notifier);
        IOServiceClose(powerRoot_);
        IONotificationPortDestroy(port);
        powerRoot_ = 0;
    }
    static void powerChanged(void* self, io_service_t, natural_t message, void* arg) {
        auto* me = static_cast<MacOut*>(self);
        switch (message) {
            case kIOMessageCanSystemSleep:
                IOAllowPowerChange(me->powerRoot_, long(arg));
                break;
            case kIOMessageSystemWillSleep:
                if (!me->asleep_.exchange(true)) me->tell(Event::Sleep);
                IOAllowPowerChange(me->powerRoot_, long(arg));
                break;
            case kIOMessageSystemHasPoweredOn:
                if (me->asleep_.exchange(false)) {
                    me->lastCycle_ = mach_absolute_time();  // the device gets 2 s to come back before a restart
                    me->tell(Event::Wake);
                    me->poke();
                }
                break;
            default:
                break;
        }
    }
    // Under mutex_: asks for want_ frames (within the device's range) and reads back what the device does.
    // `ask`: ask the device for the buffer wanted first (false: only read the numbers again).
    void applyBuffer(bool ask = true) {
        Info i;
        AudioValueRange range{0, 0};
        if (device_ && get(device_, kAudioDevicePropertyBufferFrameSizeRange, kAudioObjectPropertyScopeGlobal, range)) {
            i.min = int(std::ceil(range.mMinimum));
            i.max = int(range.mMaximum);
        }
        if (ask && want_ > 0 && device_pick::output(wireless_).setBuffer) {
            UInt32 frames = UInt32(i.max >= i.min && i.max > 0 ? std::clamp(want_, i.min, i.max) : want_);
            AudioUnitSetProperty(unit_, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0, &frames, sizeof frames);
        }
        UInt32 frames = 0, size = sizeof frames;
        AudioUnitGetProperty(unit_, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0, &frames, &size);
        i.buffer = int(frames);
        Float64 rate = 0;
        if (device_ && get(device_, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, rate)) i.rate = rate;
        UInt32 latency = 0, safety = 0, stream = 0;
        if (device_) {
            get(device_, kAudioDevicePropertyLatency, kAudioObjectPropertyScopeOutput, latency);
            get(device_, kAudioDevicePropertySafetyOffset, kAudioObjectPropertyScopeOutput, safety);
            AudioStreamID streams[16];
            const AudioObjectPropertyAddress sa{kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain};
            UInt32 ss = sizeof streams;
            if (AudioObjectGetPropertyData(device_, &sa, 0, nullptr, &ss, streams) == noErr && ss >= sizeof(AudioStreamID))
                get(streams[0], kAudioStreamPropertyLatency, kAudioObjectPropertyScopeGlobal, stream);
            CFStringRef name = nullptr;
            if (get(device_, kAudioObjectPropertyName, kAudioObjectPropertyScopeGlobal, name) && name) {
                char buf[256] = {};
                if (CFStringGetCString(name, buf, sizeof buf, kCFStringEncodingUTF8)) i.device = buf;
                CFRelease(name);
            }
        }
        if (i.rate > 0) i.deviceMs = 1000.0 * double(latency + safety + stream) / i.rate;
        if (device_) i.uid = text(device_, kAudioDevicePropertyDeviceUID);
        if (device_) i.channels = std::max(2, channelsOf(device_));
        i.wireless = wireless_;
        i.picked = pin_;
        i.devices = outputs();
        info_ = i;
        version_.fetch_add(1, std::memory_order_relaxed);
    }
    static OSStatus overloaded(AudioObjectID, UInt32, const AudioObjectPropertyAddress*, void* self) {
        static_cast<MacOut*>(self)->overloads_.fetch_add(1, std::memory_order_relaxed);
        return noErr;
    }
    // Another output picked in System Settings: the unit moves there by itself (and says so here); the buffer
    // size asked for and the overload count follow it.
    static void deviceChanged(void* self, AudioUnit, AudioUnitPropertyID, AudioUnitScope, AudioUnitElement) {
        auto* me = static_cast<MacOut*>(self);
        bool moved = false;
        {
            std::lock_guard<std::recursive_mutex> l(me->mutex_);
            if (!me->unit_ || !me->running_) return;
            me->follow();
            me->publishWorkgroup();
            moved = me->device_ != 0;  // read here: the keeper's restart writes it under mutex_
        }
        if (moved && me->lost_.exchange(false)) me->tell(Event::Back);  // it moved to another output by itself
    }
    // The device's I/O workgroup and buffer period, for the engine's helper
    // threads to join (AudioPriority.h). macOS 11+; without it they keep their
    // own time constraint only.
    void publishWorkgroup() {
        UInt32 frames = 512, size = sizeof frames;
        AudioUnitGetProperty(unit_, kAudioDevicePropertyBufferFrameSize, kAudioUnitScope_Global, 0, &frames, &size);
        Float64 rate = 0;
        AudioStreamBasicDescription out{};
        size = sizeof out;
        if (AudioUnitGetProperty(unit_, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 0, &out, &size) == noErr)
            rate = out.mSampleRate;
        const double period = double(frames ? frames : 512) / (rate > 0 ? rate : double(rate_));
        os_workgroup_t wg = nullptr;
        if (__builtin_available(macOS 11.0, *)) {
            size = sizeof wg;
            if (AudioUnitGetProperty(unit_, kAudioOutputUnitProperty_OSWorkgroup, kAudioUnitScope_Global, 0, &wg, &size) != noErr)
                wg = nullptr;
        }
        audio_priority::setDevice(wg, period);
        if (wg) os_release(wg);  // the property hands one over; setDevice keeps its own
    }
    bool fail(const char* why, std::string& error) {
        error = why;
        stop();
        return false;
    }
    static OSStatus callback(void* self, AudioUnitRenderActionFlags*, const AudioTimeStamp* ts, UInt32, UInt32 frames,
                             AudioBufferList* io) DAW_NONBLOCKING {
        auto* me = static_cast<MacOut*>(self);
        DAW_RT_UNSEEN_BEGIN  // the host clock: a read of the shared time page, no call into the kernel
        me->lastCycle_.store(mach_absolute_time(), std::memory_order_relaxed);  // the keeper's watch (recs 24)
        DAW_RT_UNSEEN_END
        if (io->mNumberBuffers < 2) return noErr;
        auto* l = static_cast<float*>(io->mBuffers[0].mData);
        auto* r = static_cast<float*>(io->mBuffers[1].mData);
        DAW_RT_TRUSTED_BEGIN  // a std::function call into NativeEngine::render, itself checked (DAW_NONBLOCKING)
        me->render_(l, r, int(frames), ts && (ts->mFlags & kAudioTimeStampHostTimeValid) ? ts->mHostTime : mach_absolute_time());
        DAW_RT_TRUSTED_END
        // Cue Out: the cue pair on its two channels, silence on the ones between Main's and it.
        const UInt32 pair = UInt32(me->cueOn_.load(std::memory_order_relaxed));
        const UInt32 used = pair && io->mNumberBuffers >= 2 * pair + 2 ? 2 * pair + 2 : 2;
        for (UInt32 b = 2; b + 2 < used; ++b) std::fill_n(static_cast<float*>(io->mBuffers[b].mData), frames, 0.0f);
        if (used > 2) {
            DAW_RT_TRUSTED_BEGIN  // NativeEngine::takeCue, itself checked
            me->cue_(static_cast<float*>(io->mBuffers[used - 2].mData), static_cast<float*>(io->mBuffers[used - 1].mData), int(frames));
            DAW_RT_TRUSTED_END
        }
        // A buffer size change fades out first and back in after (2.7 ms each way).
        float g = me->gain_.load(std::memory_order_relaxed);
        const float to = me->target_.load(std::memory_order_relaxed);
        if (g != 1.0f || to != 1.0f) {
            const float step = 1.0f / 128.0f;
            float* cl = used > 2 ? static_cast<float*>(io->mBuffers[used - 2].mData) : nullptr;
            float* cr = used > 2 ? static_cast<float*>(io->mBuffers[used - 1].mData) : nullptr;
            for (UInt32 i = 0; i < frames; ++i) {
                g = to > g ? std::min(to, g + step) : std::max(to, g - step);
                l[i] *= g;
                r[i] *= g;
                if (cl) cl[i] *= g, cr[i] *= g;
            }
            me->gain_.store(g, std::memory_order_relaxed);
        }
        return noErr;
    }
    const int rate_;
    AudioUnit unit_ = nullptr;
    Render render_;
    mutable std::recursive_mutex mutex_;  // a property change may call back while it's held
    AudioDeviceID device_ = 0;
    std::string pin_;   // setDevice's UID; "" follows the system's output
    bool hal_ = false;  // the unit is the HAL output (a device picked), not the default output
    std::atomic<bool> listChanged_{false};
    int want_ = 0;  // 0: the device's own until asked
    Info info_;
    std::atomic<int> version_{0};
    std::atomic<long> overloads_{0};
    std::atomic<float> gain_{1.0f}, target_{1.0f};
    std::atomic<bool> running_{false};
    bool failed_ = false;  // setDevice left no output running
    Cue cue_;
    std::atomic<int> cueWant_{0}, cueOn_{0};  // setCuePair's pair, and the one the unit plays (0 when it didn't fit)
    // recs 24
    std::mutex eventsMutex_;
    std::mutex tellMutex_;
    Events events_;
    std::atomic<bool> lost_{false}, asleep_{false}, keeping_{false};
    std::atomic<uint64_t> lastCycle_{0};
    uint64_t lastTry_ = 0;  // the keeper's: its last restart, and how many in a row brought no sound
    int fails_ = 0;
    AudioDeviceID rateDev_ = 0;  // under mutex_: the device askRate asked last
    bool wireless_ = false;  // under mutex_: device_ is Bluetooth or AirPlay
    std::mutex keepMutex_;
    std::condition_variable keepCv_;
    bool poked_ = false;
    std::thread keeper_, power_;
    io_connect_t powerRoot_ = 0;
};
#endif

// What an output played, kept as a 32-bit float WAV (TOGEDA_OUT_WAV=<file>; Leo 2026-12-03, sound for tests): any
// output, the null clock's too, so a test on a computer with no sound card can still listen to what the person
// would have heard. Cue Out, when it plays, goes to a second file beside it, "<file minus .wav>-cue.wav" (Leo
// 2026-12-04, G1 of the cue options). The audio thread only copies into rings; a thread of its own writes the files.
// What doesn't fit (the disk stalled for over 2 s) is dropped and counted on stderr at the end.
class CaptureOut : public NativeOut {
public:
    CaptureOut(std::unique_ptr<NativeOut> inner, std::string path, int rate)
        : inner_(std::move(inner)), main_(path, rate), cue_(cuePath(path), rate) {}
    ~CaptureOut() override { stop(); }
    bool start(Render render, std::string& error) override {
        stop();
        if (!main_.open()) {
            error = "can't write " + main_.path;
            return false;
        }
        if (inner_->info().cuePair > 0) cue_.open();
        run_ = true;
        writer_ = std::thread([this] { write(); });
        const bool ok = inner_->start([this, render = std::move(render)](float* l, float* r, int n, uint64_t host) {
            render(l, r, n, host);
            main_.push(l, r, n);
        }, error);
        if (!ok) stop();
        return ok;
    }
    void stop() override {
        inner_->stop();
        if (!run_) return;
        run_ = false;
        if (writer_.joinable()) writer_.join();
        main_.close();
        cue_.close();
    }
    void setCue(Cue cue) override {
        inner_->setCue([this, cue = std::move(cue)](float* l, float* r, int n) {
            cue(l, r, n);
            if (cue_.file) cue_.push(l, r, n);
        });
    }
    bool setCuePair(int pair) override {
        const bool ok = inner_->setCuePair(pair);
        if (ok && pair > 0 && !cue_.file && run_) cue_.open();  // the writer picks it up on its next pass
        return ok;
    }
    void setBuffer(int frames) override { inner_->setBuffer(frames); }
    bool setDevice(const std::string& uid) override { return inner_->setDevice(uid); }
    Info info() const override { return inner_->info(); }
    long overloads() const override { return inner_->overloads(); }
    int infoVersion() const override { return inner_->infoVersion(); }
    double hostRate() const override { return inner_->hostRate(); }
    void setEvents(Events events) override { inner_->setEvents(std::move(events)); }
    void setTestSpeaker(std::function<uint64_t()> clock, Speaker speaker) override {
        inner_->setTestSpeaker(std::move(clock), std::move(speaker));
    }

private:
    static std::string cuePath(const std::string& path) {
        const size_t dot = path.size() >= 4 && path.compare(path.size() - 4, 4, ".wav") == 0 ? path.size() - 4 : path.size();
        return path.substr(0, dot) + "-cue.wav";
    }
    // One file: a 2 s ring of interleaved L R the audio thread fills and the writer empties.
    struct Track {
        Track(std::string p, int rate) : path(std::move(p)), rate(rate), ring(size_t(rate) * 2 * 2) {}
        bool open() {
            std::FILE* f = std::fopen(path.c_str(), "wb");
            if (!f) return false;
            uint8_t h[daw::wav::kStreamHeader];
            daw::wav::streamHeader(h, true, 2, rate, 32, 0);
            std::fwrite(h, 1, sizeof h, f);
            bytes = 0;
            head = tail = 0;
            dropped = 0;
            file = f;  // last: the audio thread and the writer start on it from here
            return true;
        }
        void push(const float* l, const float* r, int n) {
            const size_t size = ring.size(), at = head.load(std::memory_order_relaxed);
            if (size - (at - tail.load(std::memory_order_acquire)) < size_t(2 * n)) {
                dropped.fetch_add(n, std::memory_order_relaxed);
                return;
            }
            for (int i = 0; i < n; ++i) ring[(at + 2 * i) % size] = l[i], ring[(at + 2 * i + 1) % size] = r[i];
            head.store(at + 2 * size_t(n), std::memory_order_release);
        }
        void drain() {
            if (!file) return;
            const size_t size = ring.size(), at = head.load(std::memory_order_acquire);
            for (size_t t = tail.load(std::memory_order_relaxed); t < at;) {
                const size_t n = std::min(at - t, size - t % size);
                std::fwrite(&ring[t % size], sizeof(float), n, file);
                bytes += n * sizeof(float);
                t += n;
                tail.store(t, std::memory_order_release);
            }
        }
        void close() {
            if (!file) return;
            drain();
            uint8_t h[daw::wav::kStreamHeader];
            daw::wav::streamHeader(h, true, 2, rate, 32, bytes);
            std::fseek(file, 0, SEEK_SET);
            std::fwrite(h, 1, sizeof h, file);
            std::fclose(file);
            file = nullptr;
            if (dropped) std::fprintf(stderr, "TOGEDA_OUT_WAV: %ld frames didn't fit in %s and were left out\n", dropped.load(), path.c_str());
        }
        const std::string path;
        const int rate;
        std::vector<float> ring;
        std::atomic<size_t> head{0}, tail{0};
        std::atomic<long> dropped{0};
        std::atomic<std::FILE*> file{nullptr};
        uint64_t bytes = 0;
    };
    void write() {
        for (bool last = false; !last;) {
            last = !run_;  // one more pass after stop, for what came in meanwhile
            main_.drain();
            cue_.drain();
            if (!last) std::this_thread::sleep_for(std::chrono::milliseconds(20));
        }
    }

    std::unique_ptr<NativeOut> inner_;
    Track main_, cue_;
    std::atomic<bool> run_{false};
    std::thread writer_;
};

}  // namespace

#ifdef __linux__
std::unique_ptr<NativeOut> makeAlsaOut(int rate, std::string& why);  // NativeOutAlsa.cpp
#endif

std::unique_ptr<NativeOut> NativeOut::make(bool null, int rate) {
    if (rate <= 0) rate = 48000;
    std::unique_ptr<NativeOut> out;
#ifdef __APPLE__
    if (!null) out = std::make_unique<MacOut>(rate);
#elif defined(__linux__)
    if (!null) {
        std::string why;
        out = makeAlsaOut(rate, why);
        if (!out) std::fprintf(stderr, "No sound output (%s): the null clock pulls the engine\n", why.c_str());
    }
#endif
    (void)null;
    if (!out) out = std::make_unique<NullOut>(rate);
    if (const char* wav = std::getenv("TOGEDA_OUT_WAV"); wav && *wav) out = std::make_unique<CaptureOut>(std::move(out), wav, rate);
    return out;
}

}  // namespace bridge
