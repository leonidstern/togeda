#include "NativeOut.h"

#include <atomic>
#include <chrono>
#include <thread>
#include <vector>

#ifdef __APPLE__
#include <AudioToolbox/AudioToolbox.h>
#endif

#include "NativeEngine.h"

namespace bridge {

namespace {

// Pulls the engine at its rate with no device: tests, Linux CI.
class NullOut : public NativeOut {
public:
    ~NullOut() override { stop(); }
    bool start(Render render, std::string&) override {
        stop();
        run_ = true;
        thread_ = std::thread([this, render = std::move(render)] {
            constexpr int kFrames = 480;  // 10 ms
            std::vector<float> l(kFrames), r(kFrames);
            auto next = std::chrono::steady_clock::now();
            while (run_) {
                render(l.data(), r.data(), kFrames);
                next += std::chrono::milliseconds(10);
                std::this_thread::sleep_until(next);
            }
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
        return true;
    }
    void stop() override {
        if (!unit_) return;
        AudioOutputUnitStop(unit_);
        AudioUnitUninitialize(unit_);
        AudioComponentInstanceDispose(unit_);
        unit_ = nullptr;
    }

private:
    bool fail(const char* why, std::string& error) {
        error = why;
        stop();
        return false;
    }
    static OSStatus callback(void* self, AudioUnitRenderActionFlags*, const AudioTimeStamp*, UInt32, UInt32 frames,
                             AudioBufferList* io) {
        auto* me = static_cast<MacOut*>(self);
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
