// The audio interface for hardware plug-ins (plugin_host/Hardware.h) on a Mac: one
// Core Audio IOProc on the device, which hands over what the inputs recorded
// and takes what the outputs play in the same cycle. The device runs at
// the engine's rate (set here when it allows it; AudioDuplex::setRate).
#include <CoreAudio/CoreAudio.h>
#include <mach/mach_time.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <cstdio>
#include <mutex>
#include <vector>

#include "DevicePick.h"
#include "Hardware.h"
#include "daw/rt.h"

namespace bridge {

namespace {

constexpr AudioObjectPropertyElement kElement = 0;  // the main element (ElementMain from macOS 12)

std::string khz(Float64 rate) {  // "48 kHz", "44.1 kHz"
    char buf[16];
    std::snprintf(buf, sizeof buf, "%g kHz", rate / 1000.0);
    return buf;
}

std::string cfString(CFStringRef s) {
    if (!s) return {};
    char buf[512];
    if (!CFStringGetCString(s, buf, sizeof buf, kCFStringEncodingUTF8)) return {};
    return buf;
}

std::string stringProp(AudioObjectID id, AudioObjectPropertySelector sel) {
    AudioObjectPropertyAddress a{sel, kAudioObjectPropertyScopeGlobal, kElement};
    CFStringRef s = nullptr;
    UInt32 size = sizeof s;
    if (AudioObjectGetPropertyData(id, &a, 0, nullptr, &size, &s) != noErr || !s) return {};
    std::string out = cfString(s);
    CFRelease(s);
    return out;
}

int channels(AudioObjectID id, bool input) {
    AudioObjectPropertyAddress a{kAudioDevicePropertyStreamConfiguration,
                                 input ? kAudioObjectPropertyScopeInput : kAudioObjectPropertyScopeOutput,
                                 kElement};
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(id, &a, 0, nullptr, &size) != noErr || size == 0) return 0;
    std::vector<uint8_t> buf(size);
    auto* list = reinterpret_cast<AudioBufferList*>(buf.data());
    if (AudioObjectGetPropertyData(id, &a, 0, nullptr, &size, list) != noErr) return 0;
    int n = 0;
    for (UInt32 i = 0; i < list->mNumberBuffers; ++i) n += int(list->mBuffers[i].mNumberChannels);
    return n;
}

std::vector<AudioObjectID> allDevices() {
    AudioObjectPropertyAddress a{kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal, kElement};
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &a, 0, nullptr, &size) != noErr) return {};
    std::vector<AudioObjectID> ids(size / sizeof(AudioObjectID));
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, nullptr, &size, ids.data()) != noErr) return {};
    return ids;
}

// Bluetooth and AirPlay: a headset shows as a device with inputs and outputs, and opening its microphone drops its
// sound to call quality, so the Hardware Interface never lists or opens one (2026-12-10, as the microphone, rec 20).
bool wirelessDevice(AudioObjectID id) {
    AudioObjectPropertyAddress ta{kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, kElement};
    UInt32 t = 0, ts = sizeof t;
    if (AudioObjectGetPropertyData(id, &ta, 0, nullptr, &ts, &t) != noErr) return false;
    return t == kAudioDeviceTransportTypeBluetooth || t == kAudioDeviceTransportTypeBluetoothLE || t == kAudioDeviceTransportTypeAirPlay;
}

class CoreAudioDuplex final : public AudioDuplex {
public:
    CoreAudioDuplex() {
        mach_timebase_info_data_t tb;
        mach_timebase_info(&tb);
        hostRate_ = 1e9 * double(tb.denom) / double(tb.numer);
    }
    ~CoreAudioDuplex() override { stop(); }

    std::vector<Device> devices() override {
        std::vector<Device> out;
        for (AudioObjectID id : allDevices()) {
            Device d;
            d.ins = channels(id, true);
            d.outs = channels(id, false);
            if (d.ins == 0 || d.outs == 0 || wirelessDevice(id)) continue;
            d.id = stringProp(id, kAudioDevicePropertyDeviceUID);
            d.name = stringProp(id, kAudioObjectPropertyName);
            if (!d.id.empty()) out.push_back(std::move(d));
        }
        return out;
    }

    bool start(const std::string& want, Cycle cycle, std::string& error) override {
        stop();
        AudioObjectID dev = 0;
        Info info;
        for (AudioObjectID id : allDevices()) {
            const int ins = channels(id, true), outs = channels(id, false);
            if (ins == 0 || outs == 0 || wirelessDevice(id)) continue;
            const std::string uid = stringProp(id, kAudioDevicePropertyDeviceUID);
            if (!want.empty() && uid != want) continue;
            dev = id;
            info = {uid, stringProp(id, kAudioObjectPropertyName), ins, outs, 0};
            break;
        }
        if (!dev) {
            error = want.empty() ? "No audio interface with inputs and outputs is connected."
                                 : "The audio interface picked isn't connected.";
            return false;
        }
        // The engine's rate.
        AudioObjectPropertyAddress rateAddr{kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal,
                                            kElement};
        Float64 rate = 0;
        UInt32 size = sizeof rate;
        AudioObjectGetPropertyData(dev, &rateAddr, 0, nullptr, &size, &rate);
        const Float64 target = Float64(rate_.load(std::memory_order_relaxed));
        if (rate != target) {
            Float64 to = target;
            AudioObjectSetPropertyData(dev, &rateAddr, 0, nullptr, sizeof to, &to);
            for (int i = 0; i < 50 && rate != target; ++i) {
                usleep(10000);
                size = sizeof rate;
                AudioObjectGetPropertyData(dev, &rateAddr, 0, nullptr, &size, &rate);
            }
            if (rate != target) {
                error = info.name + " doesn't run at " + khz(target) + ". Set it to " + khz(target) + " in Audio MIDI Setup.";
                return false;
            }
        }
        AudioObjectPropertyAddress bufAddr{kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeGlobal,
                                           kElement};
        UInt32 frames = 0;
        size = sizeof frames;
        AudioObjectGetPropertyData(dev, &bufAddr, 0, nullptr, &size, &frames);
        info.buffer = int(frames ? frames : 512);
        {
            std::lock_guard<std::mutex> l(mutex_);
            info_ = info;
            cycle_ = std::move(cycle);
            ins_.assign(size_t(info.ins), std::vector<float>(8192));
            outs_.assign(size_t(info.outs), std::vector<float>(8192));
            inPtr_.resize(size_t(info.ins));
            outPtr_.resize(size_t(info.outs));
            for (size_t c = 0; c < ins_.size(); ++c) inPtr_[c] = ins_[c].data();
            for (size_t c = 0; c < outs_.size(); ++c) outPtr_[c] = outs_[c].data();
        }
        if (AudioDeviceCreateIOProcID(dev, &CoreAudioDuplex::io, this, &proc_) != noErr || !proc_) {
            error = "Couldn't open " + info.name + ".";
            return false;
        }
        dev_ = dev;
        if (AudioDeviceStart(dev, proc_) != noErr) {
            AudioDeviceDestroyIOProcID(dev, proc_);
            proc_ = nullptr;
            dev_ = 0;
            error = info.name + " didn't start. Another app may be using it exclusively.";
            return false;
        }
        return true;
    }

    void stop() override {
        if (!proc_) return;
        AudioDeviceStop(dev_, proc_);
        AudioDeviceDestroyIOProcID(dev_, proc_);
        proc_ = nullptr;
        dev_ = 0;
    }

    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return info_;
    }
    double hostRate() const override { return hostRate_; }

private:
    // Core Audio's I/O callback (the SDK's AudioDeviceIOProc is marked nonblocking): the real-time checks see it too.
    static OSStatus io(AudioObjectID, const AudioTimeStamp*, const AudioBufferList* in, const AudioTimeStamp*,
                       AudioBufferList* out, const AudioTimeStamp* outTime, void* self) DAW_NONBLOCKING {
        static_cast<CoreAudioDuplex*>(self)->run(in, out, outTime);
        return noErr;
    }

    // Device buffers are interleaved per stream; the hub wants planar channels.
    void run(const AudioBufferList* in, AudioBufferList* out, const AudioTimeStamp* outTime) DAW_NONBLOCKING {
        if (!out || out->mNumberBuffers == 0 || out->mBuffers[0].mNumberChannels == 0) return;
        const int frames = int(out->mBuffers[0].mDataByteSize / (sizeof(float) * out->mBuffers[0].mNumberChannels));
        if (frames <= 0 || frames > 8192) return;
        size_t c = 0;
        if (in)
            for (UInt32 b = 0; b < in->mNumberBuffers; ++b) {
                const auto& buf = in->mBuffers[b];
                const auto* src = static_cast<const float*>(buf.mData);
                const UInt32 nc = buf.mNumberChannels;
                for (UInt32 k = 0; k < nc && c < ins_.size(); ++k, ++c)
                    for (int i = 0; i < frames; ++i) ins_[c][size_t(i)] = src ? src[size_t(i) * nc + k] : 0.0f;
            }
        for (; c < ins_.size(); ++c) std::fill(ins_[c].begin(), ins_[c].begin() + frames, 0.0f);
        DAW_RT_UNSEEN_BEGIN  // HardwareHub::cycle through a std::function, and the host clock; RealtimeSanitizer checks both
        cycle_(inPtr_.data(), int(inPtr_.size()), outPtr_.data(), int(outPtr_.size()), frames,
               outTime && (outTime->mFlags & kAudioTimeStampHostTimeValid) ? outTime->mHostTime : mach_absolute_time());
        DAW_RT_UNSEEN_END
        c = 0;
        for (UInt32 b = 0; b < out->mNumberBuffers; ++b) {
            auto& buf = out->mBuffers[b];
            auto* dst = static_cast<float*>(buf.mData);
            const UInt32 nc = buf.mNumberChannels;
            if (!dst) {  // a disabled stream still holds its channels' places
                c += nc;
                continue;
            }
            for (UInt32 k = 0; k < nc; ++k, ++c)
                for (int i = 0; i < frames; ++i) dst[size_t(i) * nc + k] = c < outs_.size() ? outs_[c][size_t(i)] : 0.0f;
        }
    }

    double hostRate_ = 1e9;
    mutable std::mutex mutex_;
    Info info_;
    Cycle cycle_;
    std::vector<std::vector<float>> ins_, outs_;
    std::vector<const float*> inPtr_;
    std::vector<float*> outPtr_;
    AudioObjectID dev_ = 0;
    AudioDeviceIOProcID proc_ = nullptr;
};

// The microphone (rec 18): the default input device, inputs only, at 48 kHz. Each cycle hands over what it
// recorded with the host time of its first frame (the input's own time stamp).
class CoreAudioMic final : public AudioDuplex {
public:
    CoreAudioMic() {
        mach_timebase_info_data_t tb;
        mach_timebase_info(&tb);
        hostRate_ = 1e9 * double(tb.denom) / double(tb.numer);
    }
    ~CoreAudioMic() override { stop(); }

    // The Mac's default input, unless it is Bluetooth (rec 20: a headset's microphone drops its sound to call
    // quality while open): then the first input that isn't. 0 when every input is Bluetooth.
    static AudioObjectID defaultInput() {
        AudioObjectPropertyAddress a{kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeGlobal, kElement};
        AudioObjectID def = 0;
        UInt32 size = sizeof def;
        if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, nullptr, &size, &def) != noErr) def = 0;
        std::vector<std::pair<AudioObjectID, bridge::device_pick::Dev>> ins;
        for (AudioObjectID id : allDevices()) {
            if (channels(id, true) == 0) continue;
            AudioObjectPropertyAddress ta{kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal, kElement};
            UInt32 transport = 0, ts = sizeof transport;
            AudioObjectGetPropertyData(id, &ta, 0, nullptr, &ts, &transport);
            ins.push_back({id, {stringProp(id, kAudioDevicePropertyDeviceUID), stringProp(id, kAudioObjectPropertyName),
                                transport == kAudioDeviceTransportTypeBluetooth || transport == kAudioDeviceTransportTypeBluetoothLE}});
        }
        std::vector<bridge::device_pick::Dev> devs;
        for (const auto& p : ins) devs.push_back(p.second);
        const std::string uid = bridge::device_pick::input(devs, def ? stringProp(def, kAudioDevicePropertyDeviceUID) : std::string());
        for (const auto& p : ins)
            if (!uid.empty() && p.second.uid == uid) return p.first;
        return 0;
    }

    std::vector<Device> devices() override {
        const AudioObjectID id = defaultInput();
        const int ins = id ? channels(id, true) : 0;
        if (!ins) return {};
        return {{stringProp(id, kAudioDevicePropertyDeviceUID), stringProp(id, kAudioObjectPropertyName), ins, 0}};
    }

    bool start(const std::string&, Cycle cycle, std::string& error) override {
        stop();
        const AudioObjectID dev = defaultInput();
        const int ins = dev ? channels(dev, true) : 0;
        if (!dev || !ins) {
            error = "No microphone is connected. Togeda doesn't open a Bluetooth microphone: it would turn the headset's sound down to call quality.";
            return false;
        }
        Info info{stringProp(dev, kAudioDevicePropertyDeviceUID), stringProp(dev, kAudioObjectPropertyName), ins, 0, 0};
        AudioObjectPropertyAddress rateAddr{kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal, kElement};
        Float64 rate = 0;
        UInt32 size = sizeof rate;
        AudioObjectGetPropertyData(dev, &rateAddr, 0, nullptr, &size, &rate);
        const Float64 target = Float64(rate_.load(std::memory_order_relaxed));
        if (rate != target) {
            Float64 to = target;
            AudioObjectSetPropertyData(dev, &rateAddr, 0, nullptr, sizeof to, &to);
            for (int i = 0; i < 50 && rate != target; ++i) {
                usleep(10000);
                size = sizeof rate;
                AudioObjectGetPropertyData(dev, &rateAddr, 0, nullptr, &size, &rate);
            }
            if (rate != target) {
                error = info.name + " doesn't run at " + khz(target) + ". Set it to " + khz(target) + " in Audio MIDI Setup.";
                return false;
            }
        }
        AudioObjectPropertyAddress bufAddr{kAudioDevicePropertyBufferFrameSize, kAudioObjectPropertyScopeGlobal, kElement};
        UInt32 frames = 0;
        size = sizeof frames;
        AudioObjectGetPropertyData(dev, &bufAddr, 0, nullptr, &size, &frames);
        info.buffer = int(frames ? frames : 512);
        {
            std::lock_guard<std::mutex> l(mutex_);
            info_ = info;
            cycle_ = std::move(cycle);
            ins_.assign(size_t(ins), std::vector<float>(8192));
            inPtr_.resize(size_t(ins));
            for (size_t c = 0; c < ins_.size(); ++c) inPtr_[c] = ins_[c].data();
        }
        if (AudioDeviceCreateIOProcID(dev, &CoreAudioMic::io, this, &proc_) != noErr || !proc_) {
            error = "Couldn't open " + info.name + ".";
            return false;
        }
        dev_ = dev;
        if (AudioDeviceStart(dev, proc_) != noErr) {
            AudioDeviceDestroyIOProcID(dev, proc_);
            proc_ = nullptr;
            dev_ = 0;
            error = info.name + " didn't start. Check Togeda's access in System Settings › Privacy & Security › Microphone.";
            return false;
        }
        return true;
    }

    void stop() override {
        if (!proc_) return;
        AudioDeviceStop(dev_, proc_);
        AudioDeviceDestroyIOProcID(dev_, proc_);
        proc_ = nullptr;
        dev_ = 0;
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return info_;
    }
    double hostRate() const override { return hostRate_; }

private:
    static OSStatus io(AudioObjectID, const AudioTimeStamp*, const AudioBufferList* in, const AudioTimeStamp* inTime, AudioBufferList*,
                       const AudioTimeStamp*, void* self) DAW_NONBLOCKING {
        static_cast<CoreAudioMic*>(self)->run(in, inTime);
        return noErr;
    }
    void run(const AudioBufferList* in, const AudioTimeStamp* inTime) DAW_NONBLOCKING {
        if (!in || in->mNumberBuffers == 0 || in->mBuffers[0].mNumberChannels == 0) return;
        const int frames = int(in->mBuffers[0].mDataByteSize / (sizeof(float) * in->mBuffers[0].mNumberChannels));
        if (frames <= 0 || frames > 8192) return;
        size_t c = 0;
        for (UInt32 b = 0; b < in->mNumberBuffers; ++b) {
            const auto& buf = in->mBuffers[b];
            const auto* src = static_cast<const float*>(buf.mData);
            const UInt32 nc = buf.mNumberChannels;
            for (UInt32 k = 0; k < nc && c < ins_.size(); ++k, ++c)
                for (int i = 0; i < frames; ++i) ins_[c][size_t(i)] = src ? src[size_t(i) * nc + k] : 0.0f;
        }
        for (; c < ins_.size(); ++c) std::fill(ins_[c].begin(), ins_[c].begin() + frames, 0.0f);
        DAW_RT_UNSEEN_BEGIN  // HardwareHub::cycle through a std::function, and the host clock; RealtimeSanitizer checks both
        cycle_(inPtr_.data(), int(inPtr_.size()), nullptr, 0, frames,
               inTime && (inTime->mFlags & kAudioTimeStampHostTimeValid) ? inTime->mHostTime : mach_absolute_time());
        DAW_RT_UNSEEN_END
    }

    double hostRate_ = 1e9;
    mutable std::mutex mutex_;
    Info info_;
    Cycle cycle_;
    std::vector<std::vector<float>> ins_;
    std::vector<const float*> inPtr_;
    AudioObjectID dev_ = 0;
    AudioDeviceIOProcID proc_ = nullptr;
};

}  // namespace

std::unique_ptr<AudioDuplex> makeSystemDuplex() { return std::make_unique<CoreAudioDuplex>(); }
std::unique_ptr<AudioDuplex> makeSystemMic() { return std::make_unique<CoreAudioMic>(); }

}  // namespace bridge
