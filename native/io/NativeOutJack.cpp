// The output as a JACK program (io/JackLib.h: PipeWire's own JACK library): a client "Togeda" with out_1 and out_2,
// connected to the picked device's first playback ports ("jack:<client>", "jack:" the default output); Cue Out adds
// cue_1 and cue_2 on the device's pair. JACK runs everyone at its own rate and buffer: the engine must run at JACK's
// rate (else start says which to pick in Engine Rate), and Buffer Size asks JACK for that size, for every program.
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "AudioPriority.h"
#include "JackLib.h"
#include "LinuxAudio.h"
#include "NativeOut.h"

namespace bridge {

namespace {

using jack::Lib;

class JackOut : public NativeOut {
public:
    JackOut(const Lib& a, jack::Client* c, int rate) : a_(a), c_(c), rate_(rate) {
        a_.setProcessCallback(c_, &JackOut::onProcess, this);
        a_.onShutdown(c_, &JackOut::onShutdown, this);
        a_.setPortRegistrationCallback(c_, &JackOut::onPorts, this);
        out_[0] = a_.portRegister(c_, "out_1", Lib::kAudio, Lib::kIsOutput, 0);
        out_[1] = a_.portRegister(c_, "out_2", Lib::kAudio, Lib::kIsOutput, 0);
        watch_ = std::thread([this] { watch(); });
    }
    ~JackOut() override {
        stop();
        quit_ = true;
        if (watch_.joinable()) watch_.join();
        a_.clientClose(c_);
    }

    bool start(Render render, std::string& error) override {
        stop();
        const uint32_t jr = a_.getSampleRate(c_);
        if (int(jr) != rate_) {
            error = "JACK runs at " + std::to_string(jr) + " Hz: pick it in Engine Rate";
            return false;
        }
        {
            std::lock_guard<std::mutex> l(mutex_);
            render_ = std::move(render);
        }
        if (want_) a_.setBufferSize(c_, uint32_t(want_));
        if (a_.activate(c_) != 0) {
            error = "JACK didn't start Togeda's client";
            return false;
        }
        active_ = true;
        relink();
        audio_priority::setDevice(nullptr, double(a_.getBufferSize(c_)) / rate_);
        return true;
    }
    void stop() override {
        if (!active_) return;
        active_ = false;
        a_.deactivate(c_);
        audio_priority::clearDevice();
    }
    void setBuffer(int frames) override {
        want_ = std::clamp(frames, kMin, kMax);
        if (active_) a_.setBufferSize(c_, uint32_t(want_));
        infoVersion_.fetch_add(1);
    }
    bool setDevice(const std::string& uid) override {
        {
            std::lock_guard<std::mutex> l(mutex_);
            picked_ = uid;
            target_ = linux_audio::device(uid);
        }
        relink();
        infoVersion_.fetch_add(1);
        std::lock_guard<std::mutex> l(mutex_);
        return target_.empty() || playing_ == target_;
    }
    void setCue(Cue cue) override { cue_ = std::move(cue); }
    bool setCuePair(int pair) override {
        int channels = 2;
        {
            const auto ds = jack::devices(a_, c_);
            std::lock_guard<std::mutex> l(mutex_);
            if (const auto* d = jack::find(ds, target_, false)) channels = int(d->playback.size());
        }
        const bool ok = pair >= 0 && 2 * pair + 2 <= channels;
        cuePair_ = ok && cue_ ? pair : 0;
        if (cuePair_ && !cueOut_[0]) {
            cueOut_[0] = a_.portRegister(c_, "cue_1", Lib::kAudio, Lib::kIsOutput, 0);
            cueOut_[1] = a_.portRegister(c_, "cue_2", Lib::kAudio, Lib::kIsOutput, 0);
        }
        relink();
        return ok;
    }
    Info info() const override {
        Info i;
        i.min = kMin, i.max = kMax;
        i.rate = rate_;
        i.buffer = int(a_.getBufferSize(c_));
        jack::LatencyRange r{};
        a_.portGetLatencyRange(out_[0], Lib::kPlaybackLatency, &r);
        i.deviceMs = 1000.0 * r.max / rate_;
        const auto ds = jack::devices(a_, c_);
        std::lock_guard<std::mutex> l(mutex_);
        for (const auto& d : ds)
            if (!d.playback.empty()) i.devices.push_back({"jack:" + d.name, d.name});
        i.picked = picked_;
        i.uid = "jack:" + playing_;
        i.device = playing_;
        for (const auto& d : ds)
            if (d.name == playing_) i.channels = std::max(2, int(d.playback.size()));
        i.cuePair = cuePair_.load();
        return i;
    }
    long overloads() const override { return overloads_.load(); }
    int infoVersion() const override { return infoVersion_.load(); }
    double hostRate() const override { return 1e9; }
    void setEvents(Events events) override {
        std::lock_guard<std::mutex> l(mutex_);
        events_ = std::move(events);
    }

private:
    static constexpr int kMin = 16, kMax = 4096;

    // Our ports to the device's: Main on its first pair, Cue Out on its pair. Ports of a device that went are
    // gone with it; when it comes back, the watcher links again.
    void relink() {
        if (!active_) return;
        const auto ds = jack::devices(a_, c_);
        std::string target;
        {
            std::lock_guard<std::mutex> l(mutex_);
            target = target_;
        }
        const jack::Device* d = jack::find(ds, target, false);
        if (!d && !target.empty()) d = jack::find(ds, "", false);  // the picked one is gone: the default plays
        std::string playing = d ? d->name : "";
        if (d) {
            for (int c = 0; c < 2 && c < int(d->playback.size()); ++c)
                a_.connect(c_, a_.portName(out_[c]), d->playback[size_t(c)].c_str());
            const int pair = cuePair_.load();
            if (pair && cueOut_[0])
                for (int c = 0; c < 2; ++c)
                    if (size_t(2 * pair + c) < d->playback.size())
                        a_.connect(c_, a_.portName(cueOut_[c]), d->playback[size_t(2 * pair + c)].c_str());
        }
        std::lock_guard<std::mutex> l(mutex_);
        if (playing != playing_) playing_ = playing, infoVersion_.fetch_add(1);
    }

    void watch() {
        while (!quit_) {
            std::this_thread::sleep_for(std::chrono::milliseconds(250));
            if (ports_.exchange(false)) {
                relink();
                infoVersion_.fetch_add(1);
            }
            if (gone_.exchange(false)) {
                std::lock_guard<std::mutex> l(mutex_);
                if (events_) events_(Event::Lost);
            }
        }
    }

    static int onProcess(uint32_t frames, void* self) {
        auto* o = static_cast<JackOut*>(self);
        const int n = int(std::min<uint32_t>(frames, kMax));
        auto* l = static_cast<float*>(o->a_.portGetBuffer(o->out_[0], frames));
        auto* r = static_cast<float*>(o->a_.portGetBuffer(o->out_[1], frames));
        uint32_t at = 0;
        uint64_t usecs = 0, next = 0;
        float period = 0;
        o->a_.getCycleTimes(o->c_, &at, &usecs, &next, &period);
        jack::LatencyRange lat{};
        o->a_.portGetLatencyRange(o->out_[0], Lib::kPlaybackLatency, &lat);
        const uint64_t host = usecs * 1000ull + uint64_t(lat.max) * 1000000000ull / uint64_t(o->rate_);
        if (o->render_) o->render_(l, r, n, host);  // render_ is only set while inactive
        else std::fill(l, l + n, 0.0f), std::fill(r, r + n, 0.0f);
        if (o->cueOut_[0]) {
            auto* cl = static_cast<float*>(o->a_.portGetBuffer(o->cueOut_[0], frames));
            auto* cr = static_cast<float*>(o->a_.portGetBuffer(o->cueOut_[1], frames));
            if (o->cuePair_.load(std::memory_order_relaxed) && o->cue_) o->cue_(cl, cr, n);
            else std::fill(cl, cl + n, 0.0f), std::fill(cr, cr + n, 0.0f);
        }
        return 0;
    }
    static void onShutdown(void* self) { static_cast<JackOut*>(self)->gone_ = true; }
    static void onPorts(uint32_t, int, void* self) { static_cast<JackOut*>(self)->ports_ = true; }

    const Lib& a_;
    jack::Client* c_;
    const int rate_;
    jack::Port* out_[2] = {};
    jack::Port* cueOut_[2] = {};
    Render render_;
    Cue cue_;
    std::atomic<bool> active_{false}, quit_{false}, ports_{false}, gone_{false};
    std::atomic<int> want_{0}, cuePair_{0}, infoVersion_{0};
    std::atomic<long> overloads_{0};
    mutable std::mutex mutex_;
    std::string picked_, target_, playing_;
    Events events_;
    std::thread watch_;
};

}  // namespace

std::unique_ptr<NativeOut> makeJackOut(int rate, std::string& why) {
    const Lib* a = jack::lib();
    if (!a) {
        why = "no PipeWire JACK library (pipewire-jack)";
        return nullptr;
    }
    int status = 0;
    jack::Client* c = a->clientOpen("Togeda", Lib::kNoStartServer, &status);
    if (!c) {
        why = "JACK isn't running";
        return nullptr;
    }
    return std::make_unique<JackOut>(*a, c, rate);
}

}  // namespace bridge
