// Recording on Linux through ALSA (Hardware.h): the microphone (makeSystemMic, recording a track whose Input is the
// microphone, and its Calibrate) and the audio interface for outboard gear and interface inputs (makeAlsaDuplex; HardwareLinux.cpp picks the system),
// as HardwareMac.cpp does with Core Audio. libasound is opened at run time (io/AlsaLib.h): without it both are null.
//
// Devices are ALSA names (AlsaLib.h pcmDevices): "default" (PipeWire's or PulseAudio's when one runs), a card as
// "plughw:CARD=USB,DEV=0", or a name from the person's own ALSA configuration. The microphone opens the picked
// input ("" picks: TOGEDA_IN_DEVICE, else the system's input, never a Bluetooth one on its own: DevicePick.h); the
// interface opens the picked device for input and output together ("": TOGEDA_HW_DEVICE, else "default").
//
// Both run at the engine's rate (ALSA converts when the device can't), Buffer Size frames a cycle on a thread of
// their own that blocks on the device's clock; host times are steady-clock nanoseconds, as NativeOut's on Linux.
#include <algorithm>
#include <array>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cstdlib>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "AlsaLib.h"
#include "AudioPriority.h"
#include "DevicePick.h"
#include "Hardware.h"
#include "NativeOut.h"
#include "Realtime.h"

namespace bridge {

namespace {

using alsa::Lib;

uint64_t hostNow() {
    return uint64_t(
        std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
}

std::string env(const char* name) {
    const char* v = std::getenv(name);
    return v && *v ? v : "";
}

class AlsaIo final : public AudioDuplex {
public:
    // output: the interface (in and out together), else the microphone (in only).
    AlsaIo(const Lib& a, bool output) : a_(a), output_(output) {}
    ~AlsaIo() override { stop(); }

    std::vector<Device> devices() override {
        std::vector<Device> out;
        const auto ins = alsa::pcmDevices(a_, true);
        if (!output_) {
            for (const auto& d : ins) out.push_back({d.id, d.name, alsa::pcmChannels(a_, d.id, true), 0});
            return out;
        }
        for (const auto& d : alsa::pcmDevices(a_, false))
            if (std::any_of(ins.begin(), ins.end(), [&](const alsa::PcmDevice& i) { return i.id == d.id; }))
                out.push_back({d.id, d.name, alsa::pcmChannels(a_, d.id, true), alsa::pcmChannels(a_, d.id, false)});
        return out;
    }

    bool start(const std::string& picked, Cycle cycle, std::string& error) override {
        stop();
        trip_.store(0, std::memory_order_relaxed);
        std::string id = picked;
        std::string name;
        if (id.empty()) id = env(output_ ? "TOGEDA_HW_DEVICE" : "TOGEDA_IN_DEVICE");
        if (id.empty() && output_) id = "default";
        if (id.empty()) {  // the system's input, unless it's Bluetooth (DevicePick.h)
            std::vector<device_pick::Dev> devs;
            for (const auto& d : alsa::pcmDevices(a_, true)) devs.push_back({d.id, d.name, d.bluetooth});
            id = device_pick::input(devs, "default");
            if (id.empty()) {
                error = "No microphone is connected. Togeda doesn't open a Bluetooth microphone: it would turn the headset's sound down to call quality.";
                return false;
            }
        }
        for (const auto& d : alsa::pcmDevices(a_, true))
            if (d.id == id) name = d.name;
        if (name.empty()) name = id == "default" ? "System Input" : id;
        const int rate = rate_.load(std::memory_order_relaxed);
        const int ins = alsa::pcmChannels(a_, id, true);
        const int outs = output_ ? alsa::pcmChannels(a_, id, false) : 0;
        Pcm in, out;
        if (!openPcm(in, id, true, ins, rate, error, name)) return false;
        if (output_ && !openPcm(out, id, false, outs, rate, error, name)) {
            a_.pcmClose(in.pcm);
            return false;
        }
        if (output_) linked_ = a_.pcmLink(in.pcm, out.pcm) >= 0;  // one clock start (a card's own devices; plug-ins may not)
        {
            std::lock_guard<std::mutex> l(mutex_);
            info_ = {id, name, ins, outs, in.period};
        }
        run_ = true;
        thread_ = std::thread([this, in, out, rate, cycle = std::move(cycle)] { loop(in, out, rate, cycle); });
        return true;
    }

    void stop() override {
        run_ = false;
        if (thread_.joinable()) thread_.join();
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return info_;
    }
    double hostRate() const override { return 1e9; }
    int roundTripHint() const override { return trip_.load(std::memory_order_relaxed); }

private:
    struct Pcm {
        alsa::Pcm* pcm = nullptr;
        int channels = 0, period = 0;
    };

    bool openPcm(Pcm& p, const std::string& id, bool capture, int channels, int rate, std::string& error,
                 const std::string& name) {
        if (int e = a_.pcmOpen(&p.pcm, id.c_str(), capture ? Lib::kCapture : Lib::kPlayback, 0); e < 0) {
            error = e == -EBUSY ? name + " is in use by another app." : "Couldn't open " + name + ": " + a_.strerror(e) + ".";
            p.pcm = nullptr;
            return false;
        }
        const int frames = NativeOut::kDefaultBuffer;
        const unsigned latencyUs = unsigned(4.0 * frames * 1e6 / rate);  // four periods of the Buffer Size
        if (int e = a_.pcmSetParams(p.pcm, Lib::kFloatLE, Lib::kInterleaved, unsigned(channels), unsigned(rate), 1, latencyUs);
            e < 0) {
            error = name + " doesn't run at " + std::to_string(rate) + " Hz with " + std::to_string(channels) + " channels: " +
                    a_.strerror(e) + ".";
            a_.pcmClose(p.pcm);
            p.pcm = nullptr;
            return false;
        }
        unsigned long size = 0, period = 0;
        a_.pcmGetParams(p.pcm, &size, &period);
        p.channels = channels;
        p.period = int(std::clamp<unsigned long>(period ? period : static_cast<unsigned long>(frames), 16, kMaxFrames));
        return true;
    }

    // Reads a cycle (and writes the one before) until stop(); an overrun or underrun starts the streams again.
    void loop(Pcm in, Pcm out, int rate, const Cycle& cycle) {
        RealtimeThread rt(rate);
        const int n = in.period;
        rt.begin(n);
        rt.end();
        audio_priority::setDevice(rt.workgroup(), double(n) / rate);
        std::vector<float> rec(size_t(in.channels) * kMaxFrames), play(size_t(std::max(1, out.channels)) * kMaxFrames);
        std::vector<std::vector<float>> inBufs(size_t(in.channels), std::vector<float>(kMaxFrames));
        std::vector<std::vector<float>> outBufs(size_t(out.channels), std::vector<float>(kMaxFrames));
        std::vector<const float*> inPtr;
        std::vector<float*> outPtr;
        for (auto& b : inBufs) inPtr.push_back(b.data());
        for (auto& b : outBufs) outPtr.push_back(b.data());
        const auto prime = [&] {  // the output two cycles ahead, the input running
            if (out.pcm) {
                std::fill(play.begin(), play.end(), 0.0f);
                for (int i = 0; i < 2; ++i) a_.pcmWritei(out.pcm, play.data(), static_cast<unsigned long>(n));
            }
            if (linked_ || !out.pcm) {
                a_.pcmStart(out.pcm ? out.pcm : in.pcm);
                return;
            }
            a_.pcmStart(out.pcm);  // not linked: both started back to back, not the output when its queue fills
            a_.pcmStart(in.pcm);
        };
        // An overrun or underrun on either side starts both again as they started: the output two cycles ahead and
        // both streams started in the same step, so what goes out at an io frame comes back the same number of frames
        // later as before (Hardware.h, Timing: Ping's Delay stays right). Recovering only the side that ran dry, or
        // letting an unlinked output start when its queue fills, moved the round trip by whole cycles.
        constexpr int kSettle = 8, kSums = 16;
        std::array<int, kSums> sums{};
        int cycles = 0;
        const auto restart = [&] {
            if (out.pcm) a_.pcmDrop(out.pcm), a_.pcmRecover(out.pcm, -EPIPE, 1);
            a_.pcmDrop(in.pcm), a_.pcmRecover(in.pcm, -EPIPE, 1);
            prime();
        };
        prime();
        while (run_) {
            long got = a_.pcmReadi(in.pcm, rec.data(), static_cast<unsigned long>(n));
            if (got < 0) {
                if (a_.pcmRecover(in.pcm, int(got), 1) < 0) {  // unplugged: wait for stop() or for it to come back
                    std::this_thread::sleep_for(std::chrono::milliseconds(50));
                    continue;
                }
                restart();
                continue;
            }
            if (got == 0) continue;
            const int frames = int(got);
            long delay = 0;
            const uint64_t now = hostNow();
            const auto ns = [&](long f) -> uint64_t { return uint64_t(std::max(0L, f)) * 1000000000ull / uint64_t(rate); };
            uint64_t host;
            if (out.pcm) {  // when this cycle's output plays
                if (a_.pcmDelay(out.pcm, &delay) < 0) delay = 0;
                host = now + ns(delay);
                // The round trip in io frames, for the estimate before a Ping: this cycle, what waits to be read and what
                // waits to play (a late wake moves frames from one queue to the other, never the sum). The median of 16
                // cycles once the queues have settled after the start: each queue is read a moment apart, and a
                // plug-in's is partly a guess from the clock.
                long waiting = 0;
                if (++cycles > kSettle && cycles <= kSettle + kSums && a_.pcmDelay(in.pcm, &waiting) >= 0)
                    sums[size_t(cycles - kSettle - 1)] = frames + int(std::max(0L, waiting)) + int(std::max(0L, delay));
                if (cycles == kSettle + kSums) {
                    std::nth_element(sums.begin(), sums.begin() + kSums / 2, sums.end());
                    trip_.store(sums[kSums / 2], std::memory_order_relaxed);
                }
            } else {  // when its first frame was recorded: what's still waiting in the device, then these
                if (a_.pcmDelay(in.pcm, &delay) < 0) delay = 0;
                host = now - std::min(now, ns(delay + frames));
            }
            for (int c = 0; c < in.channels; ++c)
                for (int i = 0; i < frames; ++i) inBufs[size_t(c)][size_t(i)] = rec[size_t(i) * size_t(in.channels) + size_t(c)];
            for (auto& b : outBufs) std::fill(b.begin(), b.begin() + frames, 0.0f);
            rt.begin(frames);
            cycle(inPtr.data(), in.channels, out.pcm ? outPtr.data() : nullptr, out.channels, frames, host);
            rt.end();
            if (!out.pcm) continue;
            for (int i = 0; i < frames; ++i)
                for (int c = 0; c < out.channels; ++c)
                    play[size_t(i) * size_t(out.channels) + size_t(c)] = outBufs[size_t(c)][size_t(i)];
            for (int done = 0; done < frames && run_;) {
                const long w = a_.pcmWritei(out.pcm, play.data() + size_t(done) * size_t(out.channels),
                                            static_cast<unsigned long>(frames - done));
                if (w >= 0) {
                    done += int(w);
                    continue;
                }
                if (a_.pcmRecover(out.pcm, int(w), 1) >= 0) restart();  // the rest of this cycle is lost
                break;
            }
        }
        if (out.pcm) {
            if (linked_) a_.pcmUnlink(out.pcm);
            a_.pcmDrop(out.pcm);
            a_.pcmClose(out.pcm);
        }
        a_.pcmDrop(in.pcm);
        a_.pcmClose(in.pcm);
        audio_priority::clearDevice();
    }

    static constexpr unsigned long kMaxFrames = 8192;
    const Lib& a_;
    const bool output_;
    bool linked_ = false;
    std::atomic<bool> run_{false};
    std::atomic<int> trip_{0};  // roundTripHint, 0 until measured
    std::thread thread_;
    mutable std::mutex mutex_;
    Info info_;
};

}  // namespace

std::unique_ptr<AudioDuplex> makeAlsaDuplex() {
    const Lib* a = alsa::lib();
    return a ? std::make_unique<AlsaIo>(*a, true) : nullptr;
}

std::unique_ptr<AudioDuplex> makeAlsaMic() {
    const Lib* a = alsa::lib();
    return a ? std::make_unique<AlsaIo>(*a, false) : nullptr;
}

}  // namespace bridge
