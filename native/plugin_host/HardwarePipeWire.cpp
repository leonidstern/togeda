// The microphone and the Hardware Interface through PipeWire itself (Hardware.h, io/LinuxAudio.h): capture and
// playback streams at the engine's rate. Ids are "pw:<node name>": for the microphone an input (Audio/Source) or a
// duplex node; for the interface its output node, whose card's input node records (or one duplex node for both).
// The interface's two streams run in the same graph cycle: the capture stream reads and calls the cycle, then
// starts the playback stream (a trigger stream), which plays what that cycle made. So the round trip is the same on
// every start, which outboard gear's Delay and Calibrate need.
#include <algorithm>
#include <atomic>
#include <cmath>
#include <mutex>
#include <string>
#include <vector>

#include "AudioPriority.h"
#include "DevicePick.h"
#include "Hardware.h"
#include "LinuxAudio.h"
#include "NativeOut.h"
#include "PipeWireStream.h"

namespace bridge {

namespace {

using pw::Graph;

bool isSink(const Graph::Node& n) { return n.mediaClass == "Audio/Sink" || n.mediaClass == "Audio/Duplex"; }
bool isSource(const Graph::Node& n) {
    return n.mediaClass == "Audio/Source" || n.mediaClass == "Audio/Duplex" || n.mediaClass == "Audio/Source/Virtual";
}

// A node's audio ports one way. Recording counts every output port of an input node: a loop's or a virtual
// device's are marked monitor ports, and an output node is never asked (its monitors aren't inputs).
int portCount(const std::vector<Graph::Port>& ports, uint32_t node, bool output) {
    int n = 0;
    for (const auto& p : ports)
        if (p.node == node && p.output == output && !p.midi) ++n;
    return n;
}

class PipeWireIo final : public AudioDuplex {
public:
    PipeWireIo(Graph& g, bool output)
        : g_(g), output_(output), in_(g, {this, &PipeWireIo::onCapture, nullptr}),
          out_(g, {this, &PipeWireIo::onPlayback, nullptr}) {}
    ~PipeWireIo() override { stop(); }

    std::vector<Device> devices() override {
        std::vector<Device> v;
        const auto nodes = g_.nodes();
        const auto ports = g_.ports();
        for (const auto& n : nodes) {
            if (!output_) {
                if (isSource(n)) v.push_back({"pw:" + n.name, n.description, portCount(ports, n.id, true), 0});
                continue;
            }
            if (!isSink(n)) continue;
            const Graph::Node* src = recorder(nodes, n);
            if (!src) continue;
            v.push_back({"pw:" + n.name, n.description, portCount(ports, src->id, true), portCount(ports, n.id, false)});
        }
        return v;
    }

    bool start(const std::string& picked, Cycle cycle, std::string& error) override {
        stop();
        const auto nodes = g_.nodes();
        const auto ports = g_.ports();
        std::string name = linux_audio::device(picked);
        if (name.empty() && !output_) {  // the default input, unless it's Bluetooth (DevicePick.h)
            std::vector<device_pick::Dev> devs;
            for (const auto& n : nodes)
                if (isSource(n)) devs.push_back({n.name, n.description, n.bluetooth});
            name = device_pick::input(devs, g_.defaultSource());
            if (name.empty()) {
                error = "No microphone is connected. Togeda doesn't open a Bluetooth microphone: it would turn the headset's sound down to call quality.";
                return false;
            }
        }
        if (name.empty()) name = g_.defaultSink();
        const Graph::Node* node = nullptr;
        for (const auto& n : nodes)
            if (n.name == name && (output_ ? isSink(n) : isSource(n))) node = &n;
        if (!node) {
            error = "Couldn't find " + (name.empty() ? std::string("an interface") : name) + " in PipeWire.";
            return false;
        }
        const Graph::Node* src = output_ ? recorder(nodes, *node) : node;
        if (!src) {
            error = node->description + " has no inputs.";
            return false;
        }
        const int ins = std::max(1, portCount(ports, src->id, true));
        const int outs = output_ ? std::max(1, portCount(ports, node->id, false)) : 0;
        const int rate = rate_.load(std::memory_order_relaxed);
        const std::string latency = std::to_string(NativeOut::kDefaultBuffer) + "/" + std::to_string(rate);
        cycle_ = std::move(cycle);
        ins_ = std::min(ins, kMaxChannels), outs_ = std::min(outs, kMaxChannels);
        ready_ = 0;
        const std::vector<std::pair<std::string, std::string>> extra = {{"node.latency", latency},
                                                                        {"stream.dont-remix", "true"}};
        if (output_ && !out_.open(false, "interface-out", node->name, rate, outs_,
                                  pw::Lib::kStreamTrigger, extra)) {
            error = "PipeWire didn't open " + node->description + ".";
            return false;
        }
        if (!in_.open(true, output_ ? "interface-in" : "microphone", src->name, rate, ins_, 0, extra)) {
            out_.close();
            error = "PipeWire didn't open " + src->description + ".";
            return false;
        }
        {
            std::lock_guard<std::mutex> l(mutex_);
            info_ = {picked.empty() ? "pw:" + node->name : picked, node->description, ins_, outs_,
                     NativeOut::kDefaultBuffer};
        }
        return true;
    }

    void stop() override {
        in_.close();
        out_.close();
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        Info i = info_;
        if (const int f = frames_.load()) i.buffer = f;
        return i;
    }
    double hostRate() const override { return 1e9; }
    // The graph's own delays: what waits to be read, what waits to play, and this cycle (one graph cycle: the
    // capture stream drives the playback stream, so nothing else queues between them).
    int roundTripHint() const override {
        const int n = frames_.load(std::memory_order_relaxed);
        if (!output_ || !n) return 0;
        const double ms = inDelayMs_.load(std::memory_order_relaxed) + std::max(0.0, outDelayMs_.load(std::memory_order_relaxed));
        return n + int(std::lround(ms * rate_.load(std::memory_order_relaxed) / 1000.0));
    }

private:
    static constexpr int kMaxChannels = 32;
    static constexpr uint32_t kMaxFrames = 8192;

    // The node that records for an output node: itself when duplex, else an input of the same card.
    static const Graph::Node* recorder(const std::vector<Graph::Node>& nodes, const Graph::Node& sink) {
        if (sink.mediaClass == "Audio/Duplex") return &sink;
        if (!sink.device) return nullptr;
        for (const auto& n : nodes)
            if (n.device == sink.device && n.mediaClass == "Audio/Source") return &n;
        return nullptr;
    }

    static void onCapture(void* self) { static_cast<PipeWireIo*>(self)->capture(); }
    static void onPlayback(void* self) { static_cast<PipeWireIo*>(self)->playback(); }

    void capture() {
        pw::Stream::Cycle c = in_.begin(true, kMaxFrames);
        if (!c.b) return;
        const int n = int(c.frames);
        frames_.store(n, std::memory_order_relaxed);
        inDelayMs_.store(std::max(0.0, c.delayMs), std::memory_order_relaxed);
        const float* in[kMaxChannels];
        float* out[kMaxChannels];
        static const float silence[kMaxFrames] = {};
        for (int i = 0; i < ins_; ++i) {
            const float* d = in_.channel(c, i);
            in[i] = d ? d : silence;
        }
        for (int i = 0; i < outs_; ++i) {
            out[i] = played_[i];
            std::fill(played_[i], played_[i] + n, 0.0f);
        }
        uint64_t host = c.host;  // the microphone: when its first frame was recorded
        if (output_) {  // the interface: when this cycle's output plays, as the ALSA interface says
            const double outMs = outDelayMs_.load(std::memory_order_relaxed);
            host = c.host + uint64_t((c.delayMs + std::max(0.0, outMs)) * 1e6);
        }
        if (cycle_) cycle_(in, ins_, output_ ? out : nullptr, outs_, n, host);
        in_.end(c, true);
        if (output_) {
            ready_.store(n, std::memory_order_release);
            g_.lib().streamTriggerProcess(out_.raw());
        }
    }

    void playback() {
        pw::Stream::Cycle c = out_.begin(false, kMaxFrames);
        if (!c.b) return;
        const int made = ready_.exchange(0, std::memory_order_acquire);
        outDelayMs_.store(c.delayMs, std::memory_order_relaxed);
        for (int i = 0; i < outs_; ++i) {
            float* d = out_.channel(c, i);
            if (!d) continue;
            const int n = std::min<int>(int(c.frames), made);
            std::copy(played_[i], played_[i] + n, d);
            std::fill(d + n, d + c.frames, 0.0f);
        }
        out_.end(c, false);
    }

    Graph& g_;
    const bool output_;
    pw::Stream in_, out_;
    Cycle cycle_;
    int ins_ = 0, outs_ = 0;
    std::atomic<int> frames_{0}, ready_{0};
    std::atomic<double> outDelayMs_{0}, inDelayMs_{0};
    float played_[kMaxChannels][kMaxFrames];
    mutable std::mutex mutex_;
    Info info_;
};

}  // namespace

std::unique_ptr<AudioDuplex> makePipeWireDuplex() {
    Graph* g = Graph::get();
    return g ? std::make_unique<PipeWireIo>(*g, true) : nullptr;
}

std::unique_ptr<AudioDuplex> makePipeWireMic() {
    Graph* g = Graph::get();
    return g ? std::make_unique<PipeWireIo>(*g, false) : nullptr;
}

}  // namespace bridge
