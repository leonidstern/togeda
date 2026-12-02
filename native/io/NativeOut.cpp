#include "NativeOut.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <mutex>
#include <thread>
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

namespace bridge {

namespace {

// Pulls the engine at its rate with no device: tests, Linux CI, Windows CI. It stands in
// for Core Audio's I/O thread as closely as it can: real time, in a work
// interval of its own that it publishes as "the device's" workgroup, so the
// engine's helpers join it as they join a real device's (AudioPriority.h).
class NullOut : public NativeOut {
public:
    explicit NullOut(int rate) : rate_(rate) {}
    ~NullOut() override { stop(); }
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
            std::vector<float> l(kMax), r(kMax);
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
};

#ifdef __APPLE__
// Apple's HAL output unit, fed non-interleaved float at the engine's rate; the device is asked to run at it, and
// Core Audio converts when it can't. It plays to the output picked in the Audio menu while that is connected, else
// the one picked in System Settings, and moves when either changes or the pick comes back (DevicePick.h, rec 20);
// the buffer size asked for and the overload count follow it.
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
        d.componentSubType = kAudioUnitSubType_HALOutput;
        d.componentManufacturer = kAudioUnitManufacturer_Apple;
        AudioComponent c = AudioComponentFindNext(nullptr, &d);
        if (!c || AudioComponentInstanceNew(c, &unit_) != noErr) return fail("no audio output", error);
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            const device_pick::Out ch = choose();
            const AudioDeviceID dev = idOf(ch.uid);
            if (!dev || !point(dev)) return fail("no audio output", error);
            fallback_ = ch.fallback;
        }
        AudioStreamBasicDescription f{};
        f.mSampleRate = rate_;
        f.mFormatID = kAudioFormatLinearPCM;
        f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | kAudioFormatFlagIsNonInterleaved;
        f.mChannelsPerFrame = 2;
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
        AudioObjectAddPropertyListener(kAudioObjectSystemObject, &kDevices, &MacOut::defaultChanged, this);
        lost_ = false, asleep_ = false;
        lastCycle_ = mach_absolute_time();
        keeping_ = true;
        keeper_ = std::thread([this] { keep(); });
        power_ = std::thread([this] { watchPower(); });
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
        AudioObjectRemovePropertyListener(kAudioObjectSystemObject, &kDevices, &MacOut::defaultChanged, this);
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
    Info info() const override {
        std::lock_guard<std::recursive_mutex> l(mutex_);
        Info i = info_;
        i.fallback = fallback_.load();
        return i;
    }
    void setDevice(const std::string& uid) override {
        {
            std::lock_guard<std::recursive_mutex> l(mutex_);
            picked_ = uid;
        }
        poke();  // the keeper moves there (or to the default) on its thread
    }
    std::vector<Device> devices() const override {
        std::vector<Device> out;
        for (const auto& d : outputs()) out.push_back({d.uid, d.name, d.bluetooth});
        return out;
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
    static std::string text(AudioObjectID o, AudioObjectPropertySelector sel) {
        CFStringRef s = nullptr;
        std::string out;
        if (get(o, sel, kAudioObjectPropertyScopeGlobal, s) && s) {
            char buf[512] = {};
            if (CFStringGetCString(s, buf, sizeof buf, kCFStringEncodingUTF8)) out = buf;
            CFRelease(s);
        }
        return out;
    }
    // Every device with an output stream, with its UID, name and whether it is Bluetooth.
    static std::vector<std::pair<AudioDeviceID, device_pick::Dev>> outputList() {
        std::vector<std::pair<AudioDeviceID, device_pick::Dev>> out;
        UInt32 size = 0;
        if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &kDevices, 0, nullptr, &size) != noErr) return out;
        std::vector<AudioDeviceID> ids(size / sizeof(AudioDeviceID));
        if (ids.empty() || AudioObjectGetPropertyData(kAudioObjectSystemObject, &kDevices, 0, nullptr, &size, ids.data()) != noErr) return out;
        for (const AudioDeviceID id : ids) {
            const AudioObjectPropertyAddress sa{kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput, kAudioObjectPropertyElementMain};
            UInt32 ss = 0;
            if (AudioObjectGetPropertyDataSize(id, &sa, 0, nullptr, &ss) != noErr || ss == 0) continue;
            UInt32 transport = 0;
            get(id, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, transport);
            device_pick::Dev d{text(id, kAudioDevicePropertyDeviceUID), text(id, kAudioObjectPropertyName),
                               transport == kAudioDeviceTransportTypeBluetooth || transport == kAudioDeviceTransportTypeBluetoothLE};
            if (!d.uid.empty()) out.emplace_back(id, std::move(d));
        }
        return out;
    }
    static std::vector<device_pick::Dev> outputs() {
        std::vector<device_pick::Dev> v;
        for (auto& p : outputList()) v.push_back(std::move(p.second));
        return v;
    }
    static AudioDeviceID idOf(const std::string& uid) {
        if (uid.empty()) return 0;
        for (const auto& p : outputList())
            if (p.second.uid == uid) return p.first;
        return 0;
    }
    // Under mutex_: where to play now (the pick while it's connected, else the default).
    device_pick::Out choose() const {
        AudioDeviceID def = 0;
        get(kAudioObjectSystemObject, kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, def);
        return device_pick::output(picked_, outputs(), def ? text(def, kAudioDevicePropertyDeviceUID) : std::string());
    }
    // Under mutex_, the unit uninitialized: plays to `dev`.
    bool point(AudioDeviceID dev) {
        return AudioUnitSetProperty(unit_, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &dev, sizeof dev) == noErr;
    }
    // Under mutex_: the device the unit plays to now, the buffer asked for, its numbers, and its overloads.
    void follow() {
        unwatch();
        AudioDeviceID dev = 0;
        UInt32 size = sizeof dev;
        if (AudioUnitGetProperty(unit_, kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, &dev, &size) != noErr) dev = 0;
        device_ = dev;
        // The device at the engine's rate when it can (as Ableton and Pro Tools set the interface); else Core Audio
        // converts. Asked again when another output is picked.
        Float64 now = 0;
        if (dev && get(dev, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, now) && now != Float64(rate_)) {
            const AudioObjectPropertyAddress ra{kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
            const Float64 want = rate_;
            AudioObjectSetPropertyData(dev, &ra, 0, nullptr, sizeof want, &want);
        }
        if (dev) {
            const AudioObjectPropertyAddress over{kAudioDeviceProcessorOverload, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
            AudioObjectAddPropertyListener(dev, &over, &MacOut::overloaded, this);
            AudioObjectAddPropertyListener(dev, &kAlive, &MacOut::aliveChanged, this);
        }
        applyBuffer();
    }
    void unwatch() {
        if (!device_) return;
        const AudioObjectPropertyAddress over{kAudioDeviceProcessorOverload, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
        AudioObjectRemovePropertyListener(device_, &over, &MacOut::overloaded, this);
        AudioObjectRemovePropertyListener(device_, &kAlive, &MacOut::aliveChanged, this);
        device_ = 0;
    }

    // ---- The device going away, another coming, sleep and wake (recs 24) ----
    // The unit plays to one device; when it dies (unplugged) it stops calling, and after sleep a device may not come
    // back on its own. The engine just waits while nothing pulls it; here the
    // output says what happened (setEvents) and gets itself going again: on the new default output, or the same one
    // after wake, restarted when no cycle came for a while.
    static constexpr AudioObjectPropertyAddress kAlive{kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    static constexpr AudioObjectPropertyAddress kDefaultOut{kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
    static constexpr AudioObjectPropertyAddress kDevices{kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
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
        static_cast<MacOut*>(self)->poke();  // the keeper looks: a new default, or a device came or went
        return noErr;
    }
    // The keeper's thread: moves the unit to where it should play (the pick, else the default: a new default, a
    // pick connected again, the device gone), and restarts it when no cycle came for 2 s while it should be running
    // (a device that didn't come back after wake).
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
            device_pick::Out ch;
            AudioDeviceID now_dev = 0;
            {
                std::lock_guard<std::recursive_mutex> g(mutex_);
                ch = choose();
                now_dev = device_;
            }
            const AudioDeviceID want = idOf(ch.uid);
            UInt32 alive = 0;
            const bool there = want != 0 && get(want, kAudioDevicePropertyDeviceIsAlive, kAudioObjectPropertyScopeGlobal, alive) && alive;
            const bool moved = there && want != now_dev;  // the pick (or the default) is another device now
            const bool fell = ch.fallback != fallback_.load();
            if (there && (moved || ((lost_.load() || quiet > 2.0) && quiet > 0.2))) {
                if (restart(want)) {
                    fallback_ = ch.fallback;
                    if (lost_.exchange(false)) tell(Event::Back);  // else Lost stands and the next look tries again
                    else if (moved || fell) version_.fetch_add(1, std::memory_order_relaxed);  // the page shows the new output
                }
            } else if (fell) {
                fallback_ = ch.fallback;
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
    // True when the unit plays again, to `dev`.
    bool restart(AudioDeviceID dev) {
        std::lock_guard<std::recursive_mutex> l(mutex_);
        if (!unit_ || !running_) return false;
        unwatch();
        AudioOutputUnitStop(unit_);
        AudioUnitUninitialize(unit_);
        point(dev);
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
        if (ask && want_ > 0) {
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
            i.device = text(device_, kAudioObjectPropertyName);
            i.uid = text(device_, kAudioDevicePropertyDeviceUID);
        }
        if (i.rate > 0) i.deviceMs = 1000.0 * double(latency + safety + stream) / i.rate;
        info_ = i;
        version_.fetch_add(1, std::memory_order_relaxed);
    }
    static OSStatus overloaded(AudioObjectID, UInt32, const AudioObjectPropertyAddress*, void* self) {
        static_cast<MacOut*>(self)->overloads_.fetch_add(1, std::memory_order_relaxed);
        return noErr;
    }
    // The unit moved to another device (the keeper's restart points it): the buffer size asked for and the overload
    // count follow it.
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
        me->lastCycle_.store(mach_absolute_time(), std::memory_order_relaxed);  // the keeper's watch (recs 24)
        if (io->mNumberBuffers < 2) return noErr;
        auto* l = static_cast<float*>(io->mBuffers[0].mData);
        auto* r = static_cast<float*>(io->mBuffers[1].mData);
        DAW_RT_TRUSTED_BEGIN  // a std::function call into NativeEngine::render, itself checked (DAW_NONBLOCKING)
        me->render_(l, r, int(frames), ts && (ts->mFlags & kAudioTimeStampHostTimeValid) ? ts->mHostTime : mach_absolute_time());
        DAW_RT_TRUSTED_END
        // A buffer size change fades out first and back in after (2.7 ms each way).
        float g = me->gain_.load(std::memory_order_relaxed);
        const float to = me->target_.load(std::memory_order_relaxed);
        if (g != 1.0f || to != 1.0f) {
            const float step = 1.0f / 128.0f;
            for (UInt32 i = 0; i < frames; ++i) {
                g = to > g ? std::min(to, g + step) : std::max(to, g - step);
                l[i] *= g;
                r[i] *= g;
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
    int want_ = 0;  // 0: the device's own until asked
    std::string picked_;              // the Audio menu's Output ("" follows the Mac's default)
    std::atomic<bool> fallback_{false};  // picked_ isn't connected: the default plays
    Info info_;
    std::atomic<int> version_{0};
    std::atomic<long> overloads_{0};
    std::atomic<float> gain_{1.0f}, target_{1.0f};
    std::atomic<bool> running_{false};
    // recs 24
    std::mutex eventsMutex_;
    std::mutex tellMutex_;
    Events events_;
    std::atomic<bool> lost_{false}, asleep_{false}, keeping_{false};
    std::atomic<uint64_t> lastCycle_{0};
    std::mutex keepMutex_;
    std::condition_variable keepCv_;
    bool poked_ = false;
    std::thread keeper_, power_;
    io_connect_t powerRoot_ = 0;
};
#endif

}  // namespace

#ifdef _WIN32
std::unique_ptr<NativeOut> makeWasapiOut();  // NativeOutWasapi.cpp
#endif

std::unique_ptr<NativeOut> NativeOut::make(bool null, int rate) {
    if (rate <= 0) rate = 48000;
#ifdef __APPLE__
    if (!null) return std::make_unique<MacOut>(rate);
#elif defined(_WIN32)
    if (!null) return makeWasapiOut();
#endif
    (void)null;
    return std::make_unique<NullOut>(rate);
}

}  // namespace bridge
