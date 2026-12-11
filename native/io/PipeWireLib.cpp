// libpipewire-0.3 by dlopen, and the one Graph (PipeWireLib.h).
#include "PipeWireLib.h"

#include <dlfcn.h>

#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace bridge::pw {

void hookRemove(SpaHook& h) {
    if (h.link.next && h.link.prev) {
        h.link.prev->next = h.link.next;
        h.link.next->prev = h.link.prev;
    }
    h.link = {};
    if (h.removed) h.removed(&h);
}

const char* dictGet(const SpaDict* d, const char* key) {
    if (!d) return nullptr;
    for (uint32_t i = 0; i < d->n_items; ++i)
        if (d->items[i].key && std::strcmp(d->items[i].key, key) == 0) return d->items[i].value;
    return nullptr;
}

namespace {

template <typename F>
bool sym(void* h, F& f, const char* name) {
    f = reinterpret_cast<F>(dlsym(h, name));
    return f != nullptr;
}

Lib* load() {
    if (const char* off = std::getenv("TOGEDA_PIPEWIRE"); off && std::strcmp(off, "0") == 0) return nullptr;
    void* h = dlopen("libpipewire-0.3.so.0", RTLD_NOW | RTLD_LOCAL);
    if (!h) return nullptr;
    auto* a = new Lib();
    bool ok = sym(h, a->init, "pw_init") && sym(h, a->getLibraryVersion, "pw_get_library_version") &&
              sym(h, a->threadLoopNew, "pw_thread_loop_new") && sym(h, a->threadLoopStart, "pw_thread_loop_start") &&
              sym(h, a->threadLoopStop, "pw_thread_loop_stop") &&
              sym(h, a->threadLoopDestroy, "pw_thread_loop_destroy") &&
              sym(h, a->threadLoopLock, "pw_thread_loop_lock") && sym(h, a->threadLoopUnlock, "pw_thread_loop_unlock") &&
              sym(h, a->threadLoopWait, "pw_thread_loop_wait") &&
              sym(h, a->threadLoopTimedWait, "pw_thread_loop_timed_wait") &&
              sym(h, a->threadLoopSignal, "pw_thread_loop_signal") &&
              sym(h, a->threadLoopGetLoop, "pw_thread_loop_get_loop") &&
              sym(h, a->threadLoopInThread, "pw_thread_loop_in_thread") && sym(h, a->contextNew, "pw_context_new") &&
              sym(h, a->contextDestroy, "pw_context_destroy") && sym(h, a->contextConnect, "pw_context_connect") &&
              sym(h, a->coreDisconnect, "pw_core_disconnect") &&
              sym(h, a->propertiesNewDict, "pw_properties_new_dict") && sym(h, a->proxyDestroy, "pw_proxy_destroy") &&
              sym(h, a->proxyAddListener, "pw_proxy_add_listener") && sym(h, a->streamNew, "pw_stream_new") &&
              sym(h, a->streamDestroy, "pw_stream_destroy") && sym(h, a->streamAddListener, "pw_stream_add_listener") &&
              sym(h, a->streamConnect, "pw_stream_connect") && sym(h, a->streamDisconnect, "pw_stream_disconnect") &&
              sym(h, a->streamDequeueBuffer, "pw_stream_dequeue_buffer") &&
              sym(h, a->streamQueueBuffer, "pw_stream_queue_buffer") &&
              sym(h, a->streamGetTimeN, "pw_stream_get_time_n") &&
              sym(h, a->streamUpdateProperties, "pw_stream_update_properties") &&
              sym(h, a->streamGetNodeId, "pw_stream_get_node_id") &&
              sym(h, a->streamTriggerProcess, "pw_stream_trigger_process") && sym(h, a->streamFlush, "pw_stream_flush") &&
              sym(h, a->filterNew, "pw_filter_new") && sym(h, a->filterDestroy, "pw_filter_destroy") &&
              sym(h, a->filterAddListener, "pw_filter_add_listener") && sym(h, a->filterConnect, "pw_filter_connect") &&
              sym(h, a->filterAddPort, "pw_filter_add_port") && sym(h, a->filterRemovePort, "pw_filter_remove_port") &&
              sym(h, a->filterGetNodeId, "pw_filter_get_node_id") &&
              sym(h, a->filterDequeueBuffer, "pw_filter_dequeue_buffer") &&
              sym(h, a->filterQueueBuffer, "pw_filter_queue_buffer") && sym(h, a->filterGetNsec, "pw_filter_get_nsec");
    if (!ok) {  // older than Togeda needs (pw_stream_get_time_n is 0.3.50, pw_filter_get_nsec 0.3.73)
        delete a;
        dlclose(h);
        return nullptr;
    }
    a->init(nullptr, nullptr);
    return a;
}

// spa_pod writing: 8-byte aligned, as spa/pod/builder.h writes them.
struct PodWriter {
    uint8_t* buf;
    size_t size, at = 0;
    bool ok = true;
    void put(const void* p, size_t n) {
        if (at + n > size) {
            ok = false;
            return;
        }
        std::memcpy(buf + at, p, n);
        at += n;
    }
    void u32(uint32_t v) { put(&v, 4); }
    void pad() {
        static const uint8_t zero[8] = {};
        if (at % 8) put(zero, 8 - at % 8);
    }
    void prop(uint32_t key, uint32_t type, uint32_t value) {  // an Id or Int property
        u32(key), u32(0), u32(4), u32(type), u32(value), pad();
    }
};

std::string jsonName(const char* v) {  // {"name":"alsa_output..."}
    if (!v) return "";
    const char* k = std::strstr(v, "\"name\"");
    if (!k) return "";
    const char* q = std::strchr(k + 6, '"');
    if (!q) return "";
    const char* e = std::strchr(q + 1, '"');
    return e ? std::string(q + 1, e) : "";
}

bool truthy(const char* v) { return v && (std::strcmp(v, "true") == 0 || std::strcmp(v, "1") == 0); }
uint32_t num(const char* v) { return v ? uint32_t(std::strtoul(v, nullptr, 10)) : 0; }

template <typename M>
const M* methods(void* object) {
    return static_cast<const M*>(static_cast<SpaInterface*>(object)->cb.funcs);
}
void* data(void* object) { return static_cast<SpaInterface*>(object)->cb.data; }

}  // namespace

const Lib* lib() {
    static Lib* a = load();
    return a;
}

const void* audioFormat(uint8_t* buf, size_t size, int rate, int channels) {
    PodWriter w{buf, size};
    w.u32(0), w.u32(Lib::kPodObject);  // size filled in below
    w.u32(Lib::kTypeObjectFormat), w.u32(Lib::kParamEnumFormat);
    w.prop(Lib::kFormatMediaType, Lib::kPodId, Lib::kMediaAudio);
    w.prop(Lib::kFormatMediaSubtype, Lib::kPodId, Lib::kSubtypeRaw);
    w.prop(Lib::kFormatAudioFormat, Lib::kPodId, Lib::kAudioF32P);
    w.prop(Lib::kFormatAudioRate, Lib::kPodInt, uint32_t(rate));
    w.prop(Lib::kFormatAudioChannels, Lib::kPodInt, uint32_t(channels));
    w.u32(Lib::kFormatAudioPosition), w.u32(0);
    w.u32(8 + 4 * uint32_t(channels)), w.u32(Lib::kPodArray);  // array of Ids
    w.u32(4), w.u32(Lib::kPodId);
    for (int c = 0; c < channels; ++c)
        w.u32(c == 0 ? Lib::kChannelFL : c == 1 ? Lib::kChannelFR : Lib::kChannelAux0 + uint32_t(c - 2));
    w.pad();
    if (!w.ok) return nullptr;
    const uint32_t body = uint32_t(w.at - 8);
    std::memcpy(buf, &body, 4);
    return buf;
}

void readMidi(const void* data, uint32_t size, const std::function<void(uint32_t, const uint8_t*, uint32_t)>& f) {
    if (!data || size < 16) return;
    const auto* p = static_cast<const uint8_t*>(data);
    uint32_t podSize, podType;
    std::memcpy(&podSize, p, 4), std::memcpy(&podType, p + 4, 4);
    if (podType != Lib::kPodSequence) return;
    const uint32_t end = std::min<uint32_t>(size, 8 + podSize);
    for (uint32_t at = 16; at + 16 <= end;) {
        uint32_t offset, type, vsize, vtype;
        std::memcpy(&offset, p + at, 4), std::memcpy(&type, p + at + 4, 4);
        std::memcpy(&vsize, p + at + 8, 4), std::memcpy(&vtype, p + at + 12, 4);
        if (at + 16 + vsize > end) break;
        if (type == Lib::kControlMidi && vtype == Lib::kPodBytes && vsize) f(offset, p + at + 16, vsize);
        at += 16 + ((vsize + 7) & ~7u);
    }
}

uint32_t writeMidi(void* data, uint32_t max, const MidiEvent* events, size_t n) {
    PodWriter w{static_cast<uint8_t*>(data), max};
    w.u32(0), w.u32(Lib::kPodSequence), w.u32(0), w.u32(0);
    if (!w.ok) return 0;
    for (size_t i = 0; i < n; ++i) {
        const size_t need = 16 + ((events[i].size + 7) & ~7u);
        if (w.at + need > max) break;  // the rest waits for the next cycle's room (the caller keeps it)
        w.u32(events[i].offset), w.u32(Lib::kControlMidi), w.u32(events[i].size), w.u32(Lib::kPodBytes);
        w.put(events[i].data, events[i].size), w.pad();
    }
    const uint32_t body = uint32_t(w.at - 8);
    std::memcpy(w.buf, &body, 4);
    return uint32_t(w.at);
}

// ---- Graph ----

Graph* Graph::get() {
    static Graph* g = [] () -> Graph* {
        const Lib* a = pw::lib();
        if (!a) return nullptr;
        auto* graph = new Graph(*a);
        if (!graph->connect()) {
            delete graph;  // leaks PipeWire's half: the server wasn't there, nothing runs
            return nullptr;
        }
        return graph;
    }();
    return g;
}

bool Graph::connect() {
    loop_ = a_.threadLoopNew("togeda-pipewire", nullptr);
    if (!loop_) return false;
    context_ = a_.contextNew(a_.threadLoopGetLoop(loop_), nullptr, 0);
    if (!context_) return false;
    if (a_.threadLoopStart(loop_) < 0) return false;
    Guard g(*this);
    core_ = a_.contextConnect(context_, nullptr, 0);
    if (!core_) {  // no server
        a_.threadLoopUnlock(loop_);
        a_.threadLoopStop(loop_);
        a_.threadLoopLock(loop_);  // Guard unlocks
        return false;
    }
    coreEvents_.done = &Graph::onDone;
    methods<CoreMethods>(core_)->add_listener(data(core_), &coreHook_, &coreEvents_, this);
    registry_ = methods<CoreMethods>(core_)->get_registry(data(core_), 3, 0);
    registryEvents_.global = &Graph::onGlobal;
    registryEvents_.global_remove = &Graph::onGlobalRemove;
    methods<RegistryMethods>(registry_)->add_listener(data(registry_), &registryHook_, &registryEvents_, this);
    a_.threadLoopUnlock(loop_);
    sync();
    a_.threadLoopLock(loop_);
    return true;
}

void Graph::lock() const { a_.threadLoopLock(loop_); }
void Graph::unlock() const { a_.threadLoopUnlock(loop_); }

void Graph::sync() {
    Guard g(*this);
    const int seq = methods<CoreMethods>(core_)->sync(data(core_), 0, ++syncSeq_);
    for (int i = 0; i < 20 && doneSeq_ < seq; ++i) a_.threadLoopTimedWait(loop_, 1);
}

void Graph::onDone(void* self, uint32_t id, int seq) {
    auto* g = static_cast<Graph*>(self);
    if (id != 0) return;
    g->doneSeq_ = seq;
    g->a_.threadLoopSignal(g->loop_, false);
}

void Graph::onGlobal(void* self, uint32_t id, uint32_t, const char* type, uint32_t, const SpaDict* props) {
    auto* g = static_cast<Graph*>(self);
    if (!type) return;
    bool change = true;
    if (std::strcmp(type, "PipeWire:Interface:Node") == 0) {
        Node n;
        n.id = id;
        const char* name = dictGet(props, "node.name");
        n.name = name ? name : "";
        const char* desc = dictGet(props, "node.description");
        if (!desc) desc = dictGet(props, "node.nick");
        n.description = desc ? desc : n.name;
        const char* cls = dictGet(props, "media.class");
        n.mediaClass = cls ? cls : "";
        const char* api = dictGet(props, "device.api");
        n.bluetooth = (api && std::strcmp(api, "bluez5") == 0) || n.name.rfind("bluez_", 0) == 0;
        n.bridge = n.mediaClass == "Midi/Bridge";
        n.device = num(dictGet(props, "device.id"));
        std::lock_guard<std::mutex> l(g->mutex_);
        g->nodes_[id] = n;
    } else if (std::strcmp(type, "PipeWire:Interface:Port") == 0) {
        Port p;
        p.id = id;
        p.node = num(dictGet(props, "node.id"));
        const char* dir = dictGet(props, "port.direction");
        p.output = dir && std::strcmp(dir, "out") == 0;
        const char* dsp = dictGet(props, "format.dsp");
        p.midi = dsp && std::strstr(dsp, "midi");
        p.monitor = truthy(dictGet(props, "port.monitor"));
        p.physical = truthy(dictGet(props, "port.physical"));
        const char* name = dictGet(props, "port.name");
        p.name = name ? name : "";
        const char* alias = dictGet(props, "port.alias");
        p.alias = alias ? alias : "";
        std::lock_guard<std::mutex> l(g->mutex_);
        g->ports_[id] = p;
    } else if (std::strcmp(type, "PipeWire:Interface:Link") == 0) {
        LinkInfo k;
        k.outNode = num(dictGet(props, "link.output.node"));
        k.inNode = num(dictGet(props, "link.input.node"));
        k.outPort = num(dictGet(props, "link.output.port"));
        k.inPort = num(dictGet(props, "link.input.port"));
        std::lock_guard<std::mutex> l(g->mutex_);
        g->links_[id] = k;
    } else if (std::strcmp(type, "PipeWire:Interface:Metadata") == 0) {
        const char* name = dictGet(props, "metadata.name");
        if (!name || std::strcmp(name, "default") != 0 || g->metadata_) return;
        g->metadata_ = methods<RegistryMethods>(g->registry_)->bind(data(g->registry_), id, type, 3, 0);
        if (!g->metadata_) return;
        g->metadataEvents_.property = &Graph::onMetadata;
        methods<MetadataMethods>(g->metadata_)->add_listener(data(g->metadata_), &g->metadataHook_,
                                                              &g->metadataEvents_, g);
        change = false;
    } else {
        change = false;
    }
    if (change) g->changed();
}

void Graph::onGlobalRemove(void* self, uint32_t id) {
    auto* g = static_cast<Graph*>(self);
    {
        std::lock_guard<std::mutex> l(g->mutex_);
        if (!g->nodes_.erase(id) && !g->ports_.erase(id) && !g->links_.erase(id)) return;
    }
    g->changed();
}

int Graph::onMetadata(void* self, uint32_t subject, const char* key, const char*, const char* value) {
    auto* g = static_cast<Graph*>(self);
    if (subject != 0 || !key) return 0;
    {
        std::lock_guard<std::mutex> l(g->mutex_);
        if (std::strcmp(key, "default.audio.sink") == 0) g->defaultSink_ = jsonName(value);
        else if (std::strcmp(key, "default.audio.source") == 0) g->defaultSource_ = jsonName(value);
        else return 0;
    }
    g->changed();
    return 0;
}

void Graph::changed() {
    std::vector<std::function<void()>> fs;
    {
        std::lock_guard<std::mutex> l(mutex_);
        for (auto& [t, f] : listeners_) fs.push_back(f);
    }
    for (auto& f : fs) f();
}

std::vector<Graph::Node> Graph::nodes() const {
    std::lock_guard<std::mutex> l(mutex_);
    std::vector<Node> v;
    for (const auto& [id, n] : nodes_) v.push_back(n);
    return v;
}
std::vector<Graph::Port> Graph::ports() const {
    std::lock_guard<std::mutex> l(mutex_);
    std::vector<Port> v;
    for (const auto& [id, p] : ports_) v.push_back(p);
    return v;
}
std::string Graph::defaultSink() const {
    std::lock_guard<std::mutex> l(mutex_);
    return defaultSink_;
}
std::string Graph::defaultSource() const {
    std::lock_guard<std::mutex> l(mutex_);
    return defaultSource_;
}
uint32_t Graph::linkedTo(uint32_t node) const {
    std::lock_guard<std::mutex> l(mutex_);
    for (const auto& [id, k] : links_) {
        if (k.outNode == node) return k.inNode;
        if (k.inNode == node) return k.outNode;
    }
    return 0;
}
int Graph::listen(std::function<void()> f) {
    std::lock_guard<std::mutex> l(mutex_);
    listeners_[nextToken_] = std::move(f);
    return nextToken_++;
}
void Graph::unlisten(int token) {
    std::lock_guard<std::mutex> l(mutex_);
    listeners_.erase(token);
}

void Graph::link(uint32_t outPort, uint32_t inPort) {
    Guard g(*this);
    {
        std::lock_guard<std::mutex> l(mutex_);
        if (made_.count({outPort, inPort})) return;
    }
    const std::string o = std::to_string(outPort), i = std::to_string(inPort);
    const SpaDictItem items[] = {{"link.output.port", o.c_str()}, {"link.input.port", i.c_str()}, {"object.linger", "false"}};
    const SpaDict dict{0, 3, items};
    void* proxy = methods<CoreMethods>(core_)->create_object(data(core_), "link-factory", "PipeWire:Interface:Link", 3,
                                                             &dict, 0);
    if (!proxy) return;
    std::lock_guard<std::mutex> l(mutex_);
    made_[{outPort, inPort}] = proxy;
}

void Graph::unlink(uint32_t outPort, uint32_t inPort) {
    Guard g(*this);
    void* proxy = nullptr;
    {
        std::lock_guard<std::mutex> l(mutex_);
        auto it = made_.find({outPort, inPort});
        if (it == made_.end()) return;
        proxy = it->second;
        made_.erase(it);
    }
    a_.proxyDestroy(proxy);
}

}  // namespace bridge::pw
