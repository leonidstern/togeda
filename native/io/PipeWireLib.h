// libpipewire-0.3, opened at run time (dlopen) so the build needs no PipeWire headers and a computer without it still
// runs (ALSA then plays): the sound output (NativeOutPipeWire.cpp), the microphone and audio interface
// (plugin_host/HardwarePipeWire.cpp) and MIDI from other programs (MidiPipeWire.cpp) share this one loader and one
// connection to the PipeWire server (Graph). PipeWire is MIT: only the calls Togeda makes are declared here, with
// PipeWire's own values for the enums and layouts of the structs (pipewire/stream.h, pipewire/filter.h,
// pipewire/core.h, spa/buffer/buffer.h, spa/pod/pod.h, spa/param/...). pipewire-abi-test checks them against the real
// headers where those are installed. Linux only.
#pragma once

#include <cstddef>
#include <cstdint>
#include <functional>
#include <map>
#include <mutex>
#include <string>
#include <vector>

namespace bridge::pw {

// ---- spa (spa/utils/hook.h, dict.h, buffer.h, pod.h) ----
struct SpaList {
    SpaList *next = nullptr, *prev = nullptr;
};
struct SpaCallbacks {
    const void* funcs = nullptr;
    void* data = nullptr;
};
struct SpaInterface {
    const char* type;
    uint32_t version;
    SpaCallbacks cb;
};
struct SpaHook {  // 48 bytes
    SpaList link;
    SpaCallbacks cb;
    void (*removed)(SpaHook*) = nullptr;
    void* priv = nullptr;
};
void hookRemove(SpaHook& h);  // spa_hook_remove (inline in spa)

struct SpaDictItem {
    const char* key;
    const char* value;
};
struct SpaDict {
    uint32_t flags = 0, n_items = 0;
    const SpaDictItem* items = nullptr;
};
const char* dictGet(const SpaDict* d, const char* key);  // nullptr when missing

struct SpaChunk {
    uint32_t offset, size;
    int32_t stride, flags;
};
struct SpaData {
    uint32_t type, flags;
    int64_t fd;
    uint32_t mapoffset, maxsize;
    void* data;
    SpaChunk* chunk;
};
struct SpaBuffer {
    uint32_t n_metas, n_datas;
    void* metas;
    SpaData* datas;
};
struct PwBuffer {  // struct pw_buffer: its first fields
    SpaBuffer* buffer;
    void* user_data;
    uint64_t size;
    uint64_t requested;
};
struct SpaFraction {
    uint32_t num, denom;
};
struct PwTime {  // struct pw_time, 64 bytes in 1.0 (callers pass its size)
    int64_t now;
    SpaFraction rate;
    uint64_t ticks;
    int64_t delay;
    uint64_t queued, buffered;
    uint32_t queued_buffers, avail_buffers;
    uint64_t size;
};
struct SpaIoClock {  // the head of struct spa_io_clock, which starts struct spa_io_position
    uint32_t flags, id;
    char name[64];
    uint64_t nsec;
    SpaFraction rate;
    uint64_t position, duration;
    int64_t delay;
    double rate_diff;
    uint64_t next_nsec;
};

// ---- pipewire (stream.h, filter.h, core.h) ----
struct StreamEvents {  // struct pw_stream_events, version 2
    uint32_t version = 2;
    void (*destroy)(void*) = nullptr;
    void (*state_changed)(void*, int old, int state, const char* error) = nullptr;
    void (*control_info)(void*, uint32_t, const void*) = nullptr;
    void (*io_changed)(void*, uint32_t, void*, uint32_t) = nullptr;
    void (*param_changed)(void*, uint32_t, const void*) = nullptr;
    void (*add_buffer)(void*, PwBuffer*) = nullptr;
    void (*remove_buffer)(void*, PwBuffer*) = nullptr;
    void (*process)(void*) = nullptr;
    void (*drained)(void*) = nullptr;
    void (*command)(void*, const void*) = nullptr;
    void (*trigger_done)(void*) = nullptr;
};
struct FilterEvents {  // struct pw_filter_events, version 1
    uint32_t version = 1;
    void (*destroy)(void*) = nullptr;
    void (*state_changed)(void*, int old, int state, const char* error) = nullptr;
    void (*io_changed)(void*, void* port, uint32_t, void*, uint32_t) = nullptr;
    void (*param_changed)(void*, void* port, uint32_t, const void*) = nullptr;
    void (*add_buffer)(void*, void* port, PwBuffer*) = nullptr;
    void (*remove_buffer)(void*, void* port, PwBuffer*) = nullptr;
    void (*process)(void*, SpaIoClock* position) = nullptr;
    void (*drained)(void*) = nullptr;
    void (*command)(void*, const void*) = nullptr;
};
struct CoreEvents {  // struct pw_core_events, version 0
    uint32_t version = 0;
    void (*info)(void*, const void*) = nullptr;
    void (*done)(void*, uint32_t id, int seq) = nullptr;
    void (*ping)(void*, uint32_t, int) = nullptr;
    void (*error)(void*, uint32_t id, int seq, int res, const char* message) = nullptr;
    void (*remove_id)(void*, uint32_t) = nullptr;
    void (*bound_id)(void*, uint32_t, uint32_t) = nullptr;
    void (*add_mem)(void*, uint32_t, uint32_t, int, uint32_t) = nullptr;
    void (*remove_mem)(void*, uint32_t) = nullptr;
    void (*bound_props)(void*, uint32_t, uint32_t, const SpaDict*) = nullptr;
};
struct CoreMethods {  // struct pw_core_methods, version 0 (called through the core's spa_interface)
    uint32_t version;
    int (*add_listener)(void*, SpaHook*, const CoreEvents*, void*);
    int (*hello)(void*, uint32_t);
    int (*sync)(void*, uint32_t id, int seq);
    int (*pong)(void*, uint32_t, int);
    int (*error)(void*, uint32_t, int, int, const char*);
    void* (*get_registry)(void*, uint32_t version, size_t user_data_size);
    void* (*create_object)(void*, const char* factory, const char* type, uint32_t version, const SpaDict* props,
                           size_t user_data_size);
    int (*destroy)(void*, void* proxy);
};
struct RegistryEvents {  // struct pw_registry_events, version 0
    uint32_t version = 0;
    void (*global)(void*, uint32_t id, uint32_t permissions, const char* type, uint32_t version,
                   const SpaDict* props) = nullptr;
    void (*global_remove)(void*, uint32_t id) = nullptr;
};
struct RegistryMethods {  // struct pw_registry_methods, version 0
    uint32_t version;
    int (*add_listener)(void*, SpaHook*, const RegistryEvents*, void*);
    void* (*bind)(void*, uint32_t id, const char* type, uint32_t version, size_t user_data_size);
    int (*destroy)(void*, uint32_t id);
};
struct MetadataEvents {  // struct pw_metadata_events, version 0
    uint32_t version = 0;
    int (*property)(void*, uint32_t subject, const char* key, const char* type, const char* value) = nullptr;
};
struct MetadataMethods {
    uint32_t version;
    int (*add_listener)(void*, SpaHook*, const MetadataEvents*, void*);
};

struct Lib {
    void (*init)(int*, char***) = nullptr;
    const char* (*getLibraryVersion)() = nullptr;
    void* (*threadLoopNew)(const char*, const SpaDict*) = nullptr;
    int (*threadLoopStart)(void*) = nullptr;
    void (*threadLoopStop)(void*) = nullptr;
    void (*threadLoopDestroy)(void*) = nullptr;
    void (*threadLoopLock)(void*) = nullptr;
    void (*threadLoopUnlock)(void*) = nullptr;
    void (*threadLoopWait)(void*) = nullptr;
    int (*threadLoopTimedWait)(void*, int secs) = nullptr;
    void (*threadLoopSignal)(void*, bool) = nullptr;
    void* (*threadLoopGetLoop)(void*) = nullptr;
    bool (*threadLoopInThread)(void*) = nullptr;
    void* (*contextNew)(void* loop, void* props, size_t) = nullptr;
    void (*contextDestroy)(void*) = nullptr;
    void* (*contextConnect)(void* context, void* props, size_t) = nullptr;
    int (*coreDisconnect)(void*) = nullptr;
    void* (*propertiesNewDict)(const SpaDict*) = nullptr;
    void (*proxyDestroy)(void*) = nullptr;
    void (*proxyAddListener)(void*, SpaHook*, const void* events, void* data) = nullptr;
    // streams
    void* (*streamNew)(void* core, const char* name, void* props) = nullptr;
    void (*streamDestroy)(void*) = nullptr;
    void (*streamAddListener)(void*, SpaHook*, const StreamEvents*, void*) = nullptr;
    int (*streamConnect)(void*, int direction, uint32_t target, int flags, const void** params, uint32_t n) = nullptr;
    int (*streamDisconnect)(void*) = nullptr;
    PwBuffer* (*streamDequeueBuffer)(void*) = nullptr;
    int (*streamQueueBuffer)(void*, PwBuffer*) = nullptr;
    int (*streamGetTimeN)(void*, PwTime*, size_t) = nullptr;
    int (*streamUpdateProperties)(void*, const SpaDict*) = nullptr;
    uint32_t (*streamGetNodeId)(void*) = nullptr;
    int (*streamTriggerProcess)(void*) = nullptr;
    int (*streamFlush)(void*, bool drain) = nullptr;
    // filters (MIDI)
    void* (*filterNew)(void* core, const char* name, void* props) = nullptr;
    void (*filterDestroy)(void*) = nullptr;
    void (*filterAddListener)(void*, SpaHook*, const FilterEvents*, void*) = nullptr;
    int (*filterConnect)(void*, int flags, const void** params, uint32_t n) = nullptr;
    void* (*filterAddPort)(void*, int direction, int flags, size_t data_size, void* props, const void** params,
                           uint32_t n) = nullptr;
    int (*filterRemovePort)(void* port) = nullptr;
    uint32_t (*filterGetNodeId)(void*) = nullptr;
    PwBuffer* (*filterDequeueBuffer)(void* port) = nullptr;
    int (*filterQueueBuffer)(void* port, PwBuffer*) = nullptr;
    uint64_t (*filterGetNsec)(void*) = nullptr;

    // pipewire/port.h, stream.h, filter.h, spa/param/...
    static constexpr int kDirInput = 0, kDirOutput = 1;
    static constexpr uint32_t kIdAny = 0xffffffffu;
    static constexpr int kStreamAutoconnect = 1 << 0, kStreamMapBuffers = 1 << 2, kStreamRtProcess = 1 << 4,
                         kStreamTrigger = 1 << 9, kStreamAsync = 1 << 10;
    static constexpr int kFilterRtProcess = 1 << 2, kFilterPortMapBuffers = 1 << 0;
    static constexpr int kStateError = -1, kStateUnconnected = 0, kStateConnecting = 1, kStatePaused = 2,
                         kStateStreaming = 3;
    static constexpr uint32_t kParamEnumFormat = 3, kTypeObjectFormat = 0x40003, kFormatMediaType = 1,
                              kFormatMediaSubtype = 2, kFormatAudioFormat = 0x10001, kFormatAudioRate = 0x10003,
                              kFormatAudioChannels = 0x10004, kFormatAudioPosition = 0x10005, kMediaAudio = 1,
                              kSubtypeRaw = 1, kAudioF32P = 518, kChannelFL = 3, kChannelFR = 4, kChannelAux0 = 4096;
    static constexpr uint32_t kPodId = 3, kPodInt = 4, kPodBytes = 9, kPodArray = 13, kPodObject = 15,
                              kPodSequence = 16, kControlMidi = 2;
};

// libpipewire-0.3, or nullptr when it isn't on this computer.
const Lib* lib();

// A format for a stream: 32-bit float, planar, `channels` at `rate` (FL FR, then AUX). Fills `buf` (256 bytes is
// plenty) and returns the pod.
const void* audioFormat(uint8_t* buf, size_t size, int rate, int channels);

// MIDI in a port's buffer (an spa_pod_sequence of spa_pod_controls): each raw MIDI message with its frame offset.
void readMidi(const void* data, uint32_t size, const std::function<void(uint32_t offset, const uint8_t*, uint32_t)>& f);
// Writes messages into a buffer of `max` bytes as a sequence; returns the bytes used (0 when even the header won't fit).
struct MidiEvent {
    uint32_t offset;
    const uint8_t* data;
    uint32_t size;
};
uint32_t writeMidi(void* data, uint32_t max, const MidiEvent* events, size_t n);

// One connection to the PipeWire server for all of Togeda, on PipeWire's own thread: what's in the graph (devices,
// their ports, MIDI ports, the default output and input) and the links Togeda makes for MIDI.
class Graph {
public:
    struct Node {
        uint32_t id = 0, device = 0;  // device: the card it belongs to (device.id), 0 for none
        std::string name, description, mediaClass;
        bool bluetooth = false, bridge = false;  // bridge: ALSA's own MIDI, which Togeda reads through ALSA
    };
    struct Port {
        uint32_t id = 0, node = 0;
        bool output = false, midi = false, monitor = false, physical = false;
        std::string name, alias;
    };
    // The graph, or nullptr when there's no libpipewire or no server (PipeWire isn't running). Connects once.
    static Graph* get();

    std::vector<Node> nodes() const;
    std::vector<Port> ports() const;
    std::string defaultSink() const, defaultSource() const;  // node names
    // The node a stream's port links to (by node id of the stream), or 0.
    uint32_t linkedTo(uint32_t node) const;
    // Called (on PipeWire's thread, nothing locked) when nodes, ports, links or the defaults change.
    int listen(std::function<void()> f);
    void unlisten(int token);

    // Links one port to another (by global id); a link that exists is kept. Unlink by the same pair.
    void link(uint32_t outPort, uint32_t inPort);
    void unlink(uint32_t outPort, uint32_t inPort);

    // PipeWire's thread loop: hold it for any call on a stream or filter made outside PipeWire's thread.
    void lock() const;
    void unlock() const;
    void* core() const { return core_; }
    const Lib& lib() const { return a_; }
    // Waits until the server has answered everything asked so far (the registry has sent what it has).
    void sync();

    struct Guard {
        const Graph& g;
        explicit Guard(const Graph& graph) : g(graph) { g.lock(); }
        ~Guard() { g.unlock(); }
    };

private:
    explicit Graph(const Lib& a) : a_(a) {}
    bool connect();
    void changed();
    static void onGlobal(void*, uint32_t, uint32_t, const char*, uint32_t, const SpaDict*);
    static void onGlobalRemove(void*, uint32_t);
    static int onMetadata(void*, uint32_t, const char*, const char*, const char*);
    static void onDone(void*, uint32_t, int);

    const Lib& a_;
    void *loop_ = nullptr, *context_ = nullptr, *core_ = nullptr, *registry_ = nullptr, *metadata_ = nullptr;
    SpaHook coreHook_{}, registryHook_{}, metadataHook_{};
    CoreEvents coreEvents_{};
    RegistryEvents registryEvents_{};
    MetadataEvents metadataEvents_{};
    int syncSeq_ = 0, doneSeq_ = -1;
    mutable std::mutex mutex_;  // what follows
    std::map<uint32_t, Node> nodes_;
    std::map<uint32_t, Port> ports_;
    struct LinkInfo {
        uint32_t outNode = 0, inNode = 0, outPort = 0, inPort = 0;
    };
    std::map<uint32_t, LinkInfo> links_;
    std::string defaultSink_, defaultSource_;
    std::map<std::pair<uint32_t, uint32_t>, void*> made_;  // links Togeda made: their proxies
    std::map<int, std::function<void()>> listeners_;
    int nextToken_ = 1;
};

}  // namespace bridge::pw
