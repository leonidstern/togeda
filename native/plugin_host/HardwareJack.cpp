// The microphone and the Hardware Interface as JACK programs (Hardware.h, io/JackLib.h: PipeWire's own JACK
// library). A client with in_N (and out_N) ports linked to a device's capture (and playback) ports; JACK hands every
// port's buffer to one process call, so the interface's round trip is fixed. Ids are "jack:<client name>".
#include <algorithm>
#include <atomic>
#include <mutex>
#include <string>
#include <vector>

#include "Hardware.h"
#include "JackLib.h"
#include "LinuxAudio.h"

namespace bridge {

namespace {

using jack::Lib;

class JackIo final : public AudioDuplex {
public:
    JackIo(const Lib& a, bool output) : a_(a), output_(output) {}
    ~JackIo() override { stop(); }

    std::vector<Device> devices() override {
        std::vector<Device> v;
        jack::Client* c = client_ ? client_ : a_.clientOpen("Togeda List", Lib::kNoStartServer, nullptr);
        if (!c) return v;
        for (const auto& d : jack::devices(a_, c)) {
            if (d.capture.empty() || (output_ && d.playback.empty())) continue;
            v.push_back({"jack:" + d.name, d.name, int(d.capture.size()), output_ ? int(d.playback.size()) : 0});
        }
        if (c != client_) a_.clientClose(c);
        return v;
    }

    bool start(const std::string& picked, Cycle cycle, std::string& error) override {
        stop();
        client_ = a_.clientOpen(output_ ? "Togeda Interface" : "Togeda Microphone", Lib::kNoStartServer, nullptr);
        if (!client_) {
            error = "JACK isn't running.";
            return false;
        }
        const int rate = rate_.load(std::memory_order_relaxed);
        if (int(a_.getSampleRate(client_)) != rate) {
            error = "JACK runs at " + std::to_string(a_.getSampleRate(client_)) + " Hz, the engine at " +
                    std::to_string(rate) + ": pick JACK's rate in Engine Rate.";
            close();
            return false;
        }
        const auto ds = jack::devices(a_, client_);
        const jack::Device* d = jack::find(ds, linux_audio::device(picked), true);
        if (!d || (output_ && d->playback.empty())) {
            error = "Couldn't find " + (picked.empty() ? std::string("an interface") : linux_audio::device(picked)) + " in JACK.";
            close();
            return false;
        }
        ins_ = std::min<int>(int(d->capture.size()), kMax);
        outs_ = output_ ? std::min<int>(int(d->playback.size()), kMax) : 0;
        for (int i = 0; i < ins_; ++i)
            in_[i] = a_.portRegister(client_, ("in_" + std::to_string(i + 1)).c_str(), Lib::kAudio, Lib::kIsInput, 0);
        for (int i = 0; i < outs_; ++i)
            out_[i] = a_.portRegister(client_, ("out_" + std::to_string(i + 1)).c_str(), Lib::kAudio, Lib::kIsOutput, 0);
        cycle_ = std::move(cycle);
        a_.setProcessCallback(client_, &JackIo::onProcess, this);
        if (a_.activate(client_) != 0) {
            error = "JACK didn't start " + d->name + ".";
            close();
            return false;
        }
        for (int i = 0; i < ins_; ++i) a_.connect(client_, d->capture[size_t(i)].c_str(), a_.portName(in_[i]));
        for (int i = 0; i < outs_; ++i) a_.connect(client_, a_.portName(out_[i]), d->playback[size_t(i)].c_str());
        std::lock_guard<std::mutex> l(mutex_);
        info_ = {"jack:" + d->name, d->name, ins_, outs_, int(a_.getBufferSize(client_))};
        return true;
    }
    void stop() override {
        if (!client_) return;
        a_.deactivate(client_);
        close();
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return info_;
    }
    double hostRate() const override { return 1e9; }
    // What JACK says its ports wait: the input's capture latency, the output's playback latency and this cycle.
    int roundTripHint() const override { return trip_.load(std::memory_order_relaxed); }

private:
    static constexpr int kMax = 32;

    void close() {
        a_.clientClose(client_);
        client_ = nullptr;
        std::fill(std::begin(in_), std::end(in_), nullptr);
        std::fill(std::begin(out_), std::end(out_), nullptr);
    }

    static int onProcess(uint32_t frames, void* self) {
        auto* o = static_cast<JackIo*>(self);
        const float* in[kMax];
        float* out[kMax];
        for (int i = 0; i < o->ins_; ++i) in[i] = static_cast<const float*>(o->a_.portGetBuffer(o->in_[i], frames));
        for (int i = 0; i < o->outs_; ++i) {
            out[i] = static_cast<float*>(o->a_.portGetBuffer(o->out_[i], frames));
            std::fill(out[i], out[i] + frames, 0.0f);
        }
        uint32_t at = 0;
        uint64_t usecs = 0, next = 0;
        float period = 0;
        o->a_.getCycleTimes(o->client_, &at, &usecs, &next, &period);
        jack::LatencyRange lat{};
        const int rate = o->rate_.load(std::memory_order_relaxed);
        uint64_t host;
        if (o->outs_ && o->ins_) {
            jack::LatencyRange in{};
            o->a_.portGetLatencyRange(o->in_[0], Lib::kCaptureLatency, &in);
            o->a_.portGetLatencyRange(o->out_[0], Lib::kPlaybackLatency, &lat);
            o->trip_.store(int(in.max + lat.max + frames), std::memory_order_relaxed);
        }
        if (o->outs_) {  // when this cycle's output plays
            o->a_.portGetLatencyRange(o->out_[0], Lib::kPlaybackLatency, &lat);
            host = usecs * 1000ull + uint64_t(lat.max) * 1000000000ull / uint64_t(rate);
        } else {  // when its first frame was recorded
            o->a_.portGetLatencyRange(o->in_[0], Lib::kCaptureLatency, &lat);
            const uint64_t back = uint64_t(lat.max) * 1000000000ull / uint64_t(rate);
            host = usecs * 1000ull > back ? usecs * 1000ull - back : 0;
        }
        if (o->cycle_) o->cycle_(in, o->ins_, o->outs_ ? out : nullptr, o->outs_, int(frames), host);
        return 0;
    }

    const Lib& a_;
    const bool output_;
    jack::Client* client_ = nullptr;
    std::atomic<int> trip_{0};  // roundTripHint, 0 until the first cycle
    jack::Port* in_[kMax] = {};
    jack::Port* out_[kMax] = {};
    int ins_ = 0, outs_ = 0;
    Cycle cycle_;
    mutable std::mutex mutex_;
    Info info_;
};

}  // namespace

std::unique_ptr<AudioDuplex> makeJackDuplex() {
    const Lib* a = jack::running() ? jack::lib() : nullptr;
    return a ? std::make_unique<JackIo>(*a, true) : nullptr;
}

std::unique_ptr<AudioDuplex> makeJackMic() {
    const Lib* a = jack::running() ? jack::lib() : nullptr;
    return a ? std::make_unique<JackIo>(*a, false) : nullptr;
}

}  // namespace bridge
