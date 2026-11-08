#include "NativeOut.h"

#include <atomic>
#include <chrono>
#include <thread>
#include <vector>

#ifdef __APPLE__
#include <AudioToolbox/AudioToolbox.h>
#include <AudioToolbox/AudioWorkInterval.h>
#include <mach/mach_time.h>
#include <os/workgroup.h>
#endif

#include "AudioPriority.h"
#include "NativeEngine.h"
#include "Realtime.h"

namespace bridge {

namespace {

// Pulls the engine at its rate with no device: tests, Linux CI. It stands in
// for Core Audio's I/O thread as closely as it can: real time, in a work
// interval of its own that it publishes as "the device's" workgroup, so the
// engine's helpers join it as they join a real device's (AudioPriority.h).
class NullOut : public NativeOut {
public:
    ~NullOut() override { stop(); }
    bool start(Render render, std::string&) override {
        stop();
        run_ = true;
        thread_ = std::thread([this, render = std::move(render)] {
            constexpr int kFrames = 480;  // 10 ms
            RealtimeThread rt(NativeEngine::kRate);
            rt.begin(kFrames);
            rt.end();
            audio_priority::setDevice(rt.workgroup(), double(kFrames) / NativeEngine::kRate);
            std::vector<float> l(kFrames), r(kFrames);
            auto next = std::chrono::steady_clock::now();
            while (run_) {
                rt.begin(kFrames);
                audio_priority::beat();
                render(l.data(), r.data(), kFrames);
                rt.end();
                next += std::chrono::milliseconds(10);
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

private:
    std::atomic<bool> run_{false};
    std::thread thread_;
};

#ifdef __APPLE__
// The default output unit, fed non-interleaved 48 kHz float: Core Audio
// converts to whatever the device runs at.
class MacOut : public NativeOut {
public:
    ~MacOut() override { stop(); }
    bool start(Render render, std::string& error) override {
        stop();
        render_ = std::move(render);
        AudioComponentDescription d{};
        d.componentType = kAudioUnitType_Output;
        d.componentSubType = kAudioUnitSubType_DefaultOutput;
        d.componentManufacturer = kAudioUnitManufacturer_Apple;
        AudioComponent c = AudioComponentFindNext(nullptr, &d);
        if (!c || AudioComponentInstanceNew(c, &unit_) != noErr) return fail("no audio output", error);
        AudioStreamBasicDescription f{};
        f.mSampleRate = NativeEngine::kRate;
        f.mFormatID = kAudioFormatLinearPCM;
        f.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | kAudioFormatFlagIsNonInterleaved;
        f.mChannelsPerFrame = 2;
        f.mFramesPerPacket = 1;
        f.mBitsPerChannel = 32;
        f.mBytesPerFrame = 4;
        f.mBytesPerPacket = 4;
        if (AudioUnitSetProperty(unit_, kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 0, &f, sizeof f) != noErr)
            return fail("the output refused 48 kHz float", error);
        AURenderCallbackStruct cb{&MacOut::callback, this};
        if (AudioUnitSetProperty(unit_, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, &cb, sizeof cb) != noErr)
            return fail("couldn't attach to the output", error);
        if (AudioUnitInitialize(unit_) != noErr || AudioOutputUnitStart(unit_) != noErr)
            return fail("the output didn't start", error);
        publishWorkgroup();
        return true;
    }
    void stop() override {
        if (!unit_) return;
        audio_priority::clearDevice();
        AudioOutputUnitStop(unit_);
        AudioUnitUninitialize(unit_);
        AudioComponentInstanceDispose(unit_);
        unit_ = nullptr;
    }

private:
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
        const double period = double(frames ? frames : 512) / (rate > 0 ? rate : NativeEngine::kRate);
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
    static OSStatus callback(void* self, AudioUnitRenderActionFlags*, const AudioTimeStamp*, UInt32, UInt32 frames,
                             AudioBufferList* io) {
        auto* me = static_cast<MacOut*>(self);
        audio_priority::beat();  // the hang watchdog's heartbeat
        if (io->mNumberBuffers < 2) return noErr;
        me->render_(static_cast<float*>(io->mBuffers[0].mData), static_cast<float*>(io->mBuffers[1].mData), int(frames));
        return noErr;
    }
    AudioUnit unit_ = nullptr;
    Render render_;
};
#endif

}  // namespace

std::unique_ptr<NativeOut> NativeOut::make(bool null) {
#ifdef __APPLE__
    if (!null) return std::make_unique<MacOut>();
#endif
    (void)null;
    return std::make_unique<NullOut>();
}

}  // namespace bridge
