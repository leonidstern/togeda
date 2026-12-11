// The output through PipeWire itself (io/LinuxAudio.h): one playback stream at the engine's rate, which PipeWire
// converts to the device's; the Output Device is the stream's target ("pw:<node name>", "pw:" the default output), and
// a picked device that goes plays the default output until it's back (the session manager moves the stream). Buffer
// Size asks the graph for that many frames a cycle (node.latency); other programs may keep it smaller.
#include <algorithm>
#include <atomic>
#include <mutex>
#include <string>
#include <vector>

#include "AudioPriority.h"
#include "LinuxAudio.h"
#include "NativeOut.h"
#include "PipeWireStream.h"
#include "Realtime.h"

namespace bridge {

namespace {

using pw::Graph;

class PipeWireOut : public NativeOut {
public:
    PipeWireOut(Graph& g, int rate) : g_(g), rate_(rate), stream_(g, {this, &PipeWireOut::onProcess, &PipeWireOut::onState}) {
        listen_ = g_.listen([this] { infoVersion_.fetch_add(1); });
    }
    ~PipeWireOut() override {
        stop();
        g_.unlisten(listen_);
    }

    bool start(Render render, std::string& error) override {
        stop();
        render_ = std::move(render);
        overloads_ = 0;
        if (!open()) {
            error = "PipeWire didn't open the output";
            render_ = nullptr;
            return false;
        }
        audio_priority::setDevice(nullptr, double(buffer_.load()) / rate_);
        return true;
    }
    void stop() override {
        if (!stream_.raw()) return;
        stream_.close();
        audio_priority::clearDevice();
    }
    void setBuffer(int frames) override {
        buffer_ = std::clamp(frames, kMin, kMax);
        stream_.update("node.latency", latency());
        infoVersion_.fetch_add(1);
    }
    bool setDevice(const std::string& uid) override {
        const std::string target = linux_audio::device(uid);
        {
            std::lock_guard<std::mutex> l(mutex_);
            if (picked_ == uid) return true;
            picked_ = uid, target_ = target;
        }
        if (stream_.raw()) open();  // reconnects to the new target
        infoVersion_.fetch_add(1);
        return target.empty() || hasSink(target);
    }
    void setCue(Cue cue) override { cue_ = std::move(cue); }
    bool setCuePair(int pair) override {
        const bool ok = pair >= 0 && 2 * pair + 2 <= deviceChannels();
        const int want = ok ? pair : 0;
        if (want != cuePair_.load()) {
            cuePair_ = want;
            if (stream_.raw()) open();
        }
        return ok;
    }
    Info info() const override {
        Info i;
        i.min = kMin, i.max = kMax;
        i.rate = rate_;
        i.buffer = frames_.load() ? frames_.load() : buffer_.load();
        i.deviceMs = std::max(0.0, delayMs_.load() - 1000.0 * i.buffer / rate_);
        {
            std::lock_guard<std::mutex> l(mutex_);
            i.picked = picked_;
        }
        const auto nodes = g_.nodes();
        const uint32_t playing = stream_.raw() ? g_.linkedTo(stream_.node()) : 0;
        const std::string def = g_.defaultSink();
        for (const auto& n : nodes) {
            if (n.mediaClass != "Audio/Sink" && n.mediaClass != "Audio/Duplex") continue;
            i.devices.push_back({"pw:" + n.name, n.description});
            if (n.id == playing || (!playing && n.name == def)) {
                i.uid = "pw:" + n.name, i.device = n.description, i.wireless = n.bluetooth;
            }
        }
        i.channels = deviceChannels();
        i.cuePair = stream_.channels() > 2 ? (stream_.channels() - 2) / 2 : 0;
        return i;
    }
    long overloads() const override { return overloads_.load(std::memory_order_relaxed); }
    int infoVersion() const override { return infoVersion_.load(); }
    double hostRate() const override { return 1e9; }
    void setEvents(Events events) override {
        std::lock_guard<std::mutex> l(mutex_);
        events_ = std::move(events);
    }

private:
    static constexpr int kMin = 32, kMax = 4096;

    std::string latency() const { return std::to_string(buffer_.load()) + "/" + std::to_string(rate_); }

    bool open() {
        std::string target;
        {
            std::lock_guard<std::mutex> l(mutex_);
            target = target_;
        }
        const int pair = cue_ ? cuePair_.load() : 0;
        const int channels = pair > 0 ? 2 * pair + 2 : 2;
        std::vector<std::pair<std::string, std::string>> extra = {{"node.latency", latency()}};
        if (channels > 2) extra.push_back({"stream.dont-remix", "true"});  // channel n plays on the device's n
        return stream_.open(false, "output", target, rate_, channels, 0, extra);
    }

    bool hasSink(const std::string& name) const {
        for (const auto& n : g_.nodes())
            if (n.name == name && (n.mediaClass == "Audio/Sink" || n.mediaClass == "Audio/Duplex")) return true;
        return false;
    }
    // The playing (else picked, else default) output's playback channels.
    int deviceChannels() const {
        uint32_t node = stream_.raw() ? g_.linkedTo(stream_.node()) : 0;
        std::string want;
        {
            std::lock_guard<std::mutex> l(mutex_);
            want = target_;
        }
        if (want.empty()) want = g_.defaultSink();
        if (!node)
            for (const auto& n : g_.nodes())
                if (n.name == want) node = n.id;
        int count = 0;
        for (const auto& p : g_.ports())
            if (p.node == node && !p.output && !p.monitor && !p.midi) ++count;
        return std::max(2, count);
    }

    static void onProcess(void* self) { static_cast<PipeWireOut*>(self)->process(); }
    static void onState(void* self, int, int state, const char*) {
        auto* o = static_cast<PipeWireOut*>(self);
        const bool lost = state == pw::Lib::kStateError;
        if (lost == o->lost_) return;
        o->lost_ = lost;
        std::lock_guard<std::mutex> l(o->mutex_);
        if (o->events_) o->events_(lost ? Event::Lost : Event::Back);
    }

    void process() {
        pw::Stream::Cycle c = stream_.begin(false, kMax);
        if (!c.b) {
            overloads_.fetch_add(1, std::memory_order_relaxed);
            return;
        }
        const int n = int(c.frames);
        frames_.store(n, std::memory_order_relaxed);
        delayMs_.store(c.delayMs, std::memory_order_relaxed);
        if (render_) render_(l_, r_, n, c.host);
        else std::fill(l_, l_ + n, 0.0f), std::fill(r_, r_ + n, 0.0f);
        const int ch = stream_.channels();
        for (int i = 0; i < ch; ++i)
            if (float* d = stream_.channel(c, i)) std::fill(d, d + n, 0.0f);
        if (float* d = stream_.channel(c, 0)) std::copy(l_, l_ + n, d);
        if (float* d = stream_.channel(c, 1)) std::copy(r_, r_ + n, d);
        if (ch > 2 && cue_) {
            cue_(cl_, cr_, n);
            if (float* d = stream_.channel(c, ch - 2)) std::copy(cl_, cl_ + n, d);
            if (float* d = stream_.channel(c, ch - 1)) std::copy(cr_, cr_ + n, d);
        }
        stream_.end(c, false);
    }

    Graph& g_;
    const int rate_;
    pw::Stream stream_;
    int listen_ = 0;
    Render render_;
    Cue cue_;
    std::atomic<int> buffer_{NativeOut::kDefaultBuffer}, frames_{0}, cuePair_{0}, infoVersion_{0};
    std::atomic<double> delayMs_{0};
    std::atomic<long> overloads_{0};
    bool lost_ = false;  // PipeWire's thread
    mutable std::mutex mutex_;
    std::string picked_, target_;
    Events events_;
    float l_[kMax], r_[kMax], cl_[kMax], cr_[kMax];
};

}  // namespace

std::unique_ptr<NativeOut> makePipeWireOut(int rate, std::string& why) {
    Graph* g = Graph::get();
    if (!g) {
        why = pw::lib() ? "PipeWire isn't running" : "no libpipewire-0.3.so.0";
        return nullptr;
    }
    return std::make_unique<PipeWireOut>(*g, rate);
}

}  // namespace bridge
