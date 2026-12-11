// A PipeWire audio stream for Togeda's output, microphone and Hardware Interface (NativeOutPipeWire.cpp,
// plugin_host/HardwarePipeWire.cpp): planar 32-bit float at the engine's rate (PipeWire converts to the device's
// rate and channels), connected by the session manager to the device named in target.object, or to the default one,
// and moved back to the default when that device goes. Linux only.
#pragma once

#include <algorithm>
#include <cstring>
#include <string>
#include <utility>
#include <vector>

#include "PipeWireLib.h"

namespace bridge::pw {

class Stream {
public:
    struct Callbacks {
        void* data = nullptr;
        void (*process)(void*) = nullptr;
        void (*state)(void*, int old, int state, const char* error) = nullptr;
    };
    Stream(Graph& g, Callbacks cb) : g_(g), a_(g.lib()), cb_(cb) {}
    ~Stream() { close(); }
    Stream(const Stream&) = delete;
    Stream& operator=(const Stream&) = delete;

    // Opens and connects (any thread but PipeWire's). `target`: a node name, "" for the default. `extra` are more
    // properties (node.latency, stream.dont-remix, ...). False when PipeWire refused.
    bool open(bool capture, const std::string& name, const std::string& target, int rate, int channels, int flags,
              const std::vector<std::pair<std::string, std::string>>& extra = {}) {
        close();
        std::vector<std::pair<std::string, std::string>> p = {
            {"media.type", "Audio"},
            {"media.category", capture ? "Capture" : "Playback"},
            {"media.role", "Production"},
            {"node.name", "togeda." + name},
            {"node.description", "Togeda " + name},
            {"application.name", "Togeda"},
            {"node.autoconnect", "true"},
        };
        if (!target.empty()) p.push_back({"target.object", target});
        p.insert(p.end(), extra.begin(), extra.end());
        std::vector<SpaDictItem> items;
        for (const auto& [k, v] : p) items.push_back({k.c_str(), v.c_str()});
        const SpaDict dict{0, uint32_t(items.size()), items.data()};
        Graph::Guard lock(g_);
        stream_ = a_.streamNew(g_.core(), ("togeda-" + name).c_str(), a_.propertiesNewDict(&dict));
        if (!stream_) return false;
        events_.process = cb_.process;
        events_.state_changed = cb_.state;
        a_.streamAddListener(stream_, &hook_, &events_, cb_.data);
        uint8_t buf[256];
        const void* params[] = {audioFormat(buf, sizeof buf, rate, channels)};
        const int r = a_.streamConnect(stream_, capture ? Lib::kDirInput : Lib::kDirOutput, Lib::kIdAny,
                                       Lib::kStreamAutoconnect | Lib::kStreamMapBuffers | Lib::kStreamRtProcess | flags,
                                       params, 1);
        if (r < 0) {
            hookRemove(hook_);
            a_.streamDestroy(stream_);
            stream_ = nullptr;
            return false;
        }
        channels_ = channels;
        return true;
    }
    void close() {
        if (!stream_) return;
        Graph::Guard lock(g_);
        a_.streamDisconnect(stream_);
        hookRemove(hook_);
        a_.streamDestroy(stream_);
        stream_ = nullptr;
    }
    // Properties changed while it runs (node.latency for a new Buffer Size).
    void update(const std::string& key, const std::string& value) {
        if (!stream_) return;
        const SpaDictItem item{key.c_str(), value.c_str()};
        const SpaDict dict{0, 1, &item};
        Graph::Guard lock(g_);
        a_.streamUpdateProperties(stream_, &dict);
    }
    uint32_t node() const {
        if (!stream_) return 0;
        Graph::Guard lock(g_);
        const uint32_t id = a_.streamGetNodeId(stream_);
        return id == Lib::kIdAny ? 0 : id;
    }
    void* raw() const { return stream_; }
    int channels() const { return channels_; }

    // On PipeWire's thread, in process: the next buffer and its planar channels, `frames` long at most.
    struct Cycle {
        PwBuffer* b = nullptr;
        uint32_t frames = 0;
        uint64_t host = 0;  // when this cycle's first frame is heard (playback) or was recorded (capture), ns
        double delayMs = 0;
    };
    Cycle begin(bool capture, uint32_t most) {
        Cycle c;
        c.b = a_.streamDequeueBuffer(stream_);
        if (!c.b) return c;
        SpaBuffer* sb = c.b->buffer;
        if (!sb || !sb->n_datas || !sb->datas[0].data) {
            a_.streamQueueBuffer(stream_, c.b);
            c.b = nullptr;
            return c;
        }
        uint32_t n = sb->datas[0].maxsize / sizeof(float);
        if (capture) n = std::min(n, sb->datas[0].chunk->size / uint32_t(sizeof(float)));
        else if (c.b->requested) n = std::min<uint32_t>(n, uint32_t(c.b->requested));
        c.frames = std::min(n, most);
        PwTime t{};
        if (a_.streamGetTimeN(stream_, &t, sizeof t) == 0 && t.rate.denom) {
            const double ns = double(t.delay) * 1e9 * t.rate.num / t.rate.denom;
            c.delayMs = ns / 1e6;
            c.host = capture ? uint64_t(std::max<double>(0, double(t.now) - ns)) : uint64_t(double(t.now) + std::max(0.0, ns));
        } else {
            c.host = uint64_t(t.now);
        }
        return c;
    }
    float* channel(const Cycle& c, int i) const {
        SpaBuffer* sb = c.b->buffer;
        return int(sb->n_datas) > i ? static_cast<float*>(sb->datas[i].data) : nullptr;
    }
    void end(Cycle& c, bool capture) {
        if (!c.b) return;
        if (!capture) {
            SpaBuffer* sb = c.b->buffer;
            for (uint32_t i = 0; i < sb->n_datas; ++i) {
                if (!sb->datas[i].chunk) continue;
                sb->datas[i].chunk->offset = 0;
                sb->datas[i].chunk->size = c.frames * sizeof(float);
                sb->datas[i].chunk->stride = sizeof(float);
            }
        }
        a_.streamQueueBuffer(stream_, c.b);
        c.b = nullptr;
    }

private:
    Graph& g_;
    const Lib& a_;
    Callbacks cb_;
    void* stream_ = nullptr;
    SpaHook hook_{};
    StreamEvents events_{};
    int channels_ = 0;
};

}  // namespace bridge::pw
