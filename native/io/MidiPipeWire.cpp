// MIDI on Linux from other programs through PipeWire (Midi.h): the MIDI ports of PipeWire and JACK programs (synths,
// sequencers, virtual keyboards), which the ALSA sequencer doesn't see. Hardware ports stay the ALSA sequencer's
// (MidiAlsa.cpp; PipeWire's own copies of them, its Midi-Bridge, are left out), and MidiLinux.cpp lists both.
//
// One filter node, "Togeda MIDI", gets a port for each port opened, linked to the program's port. Messages coming in
// are taken off PipeWire's real-time thread through a ring and handed to Bridge from a thread of their own; messages
// going out wait in a queue for the next cycle, timed sends at their frame in it.
#include <sys/eventfd.h>
#include <unistd.h>

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <cstring>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Midi.h"
#include "PipeWireLib.h"

namespace bridge {

namespace {

using pw::Graph;
using pw::Lib;

// One-reader, one-writer bytes: the real-time thread writes [port][len][bytes], the reader takes them.
class Ring {
public:
    bool push(uint16_t port, const uint8_t* d, uint32_t n) {
        if (n > 0xffff) return false;
        const size_t need = 4 + n;
        const size_t w = w_.load(std::memory_order_relaxed), r = r_.load(std::memory_order_acquire);
        if (kSize - (w - r) < need) return false;
        put(w, &port, 2);
        const uint16_t len = uint16_t(n);
        put(w + 2, &len, 2);
        put(w + 4, d, n);
        w_.store(w + need, std::memory_order_release);
        return true;
    }
    template <class F>
    void drain(F f) {
        size_t r = r_.load(std::memory_order_relaxed);
        const size_t w = w_.load(std::memory_order_acquire);
        std::vector<uint8_t> msg;
        while (r < w) {
            uint16_t port, len;
            get(r, &port, 2), get(r + 2, &len, 2);
            msg.resize(len);
            get(r + 4, msg.data(), len);
            r += 4 + len;
            f(port, msg.data(), msg.size());
        }
        r_.store(r, std::memory_order_release);
    }

private:
    static constexpr size_t kSize = 1 << 16;
    void put(size_t at, const void* p, size_t n) {
        for (size_t i = 0; i < n; ++i) buf_[(at + i) % kSize] = static_cast<const uint8_t*>(p)[i];
    }
    void get(size_t at, void* p, size_t n) const {
        for (size_t i = 0; i < n; ++i) static_cast<uint8_t*>(p)[i] = buf_[(at + i) % kSize];
    }
    uint8_t buf_[kSize] = {};
    std::atomic<size_t> w_{0}, r_{0};
};

class PipeWireMidi final : public MidiPorts {
public:
    explicit PipeWireMidi(Graph& g) : g_(g), a_(g.lib()) {}
    ~PipeWireMidi() override {
        g_.unlisten(listen_);
        if (filter_) {
            Graph::Guard l(g_);
            pw::hookRemove(hook_);
            a_.filterDestroy(filter_);
        }
        quit_ = true;
        if (wake_ >= 0) {
            const uint64_t one = 1;
            (void)!write(wake_, &one, sizeof one);
        }
        if (reader_.joinable()) reader_.join();
        if (wake_ >= 0) ::close(wake_);
    }

    void start(Callbacks cb) override {
        cb_ = std::move(cb);
        wake_ = eventfd(0, EFD_CLOEXEC);
        {
            Graph::Guard l(g_);
            const pw::SpaDictItem items[] = {{"media.type", "Midi"},
                                         {"media.category", "Duplex"},
                                         {"media.role", "Production"},
                                         {"node.name", "togeda.midi"},
                                         {"node.description", "Togeda MIDI"},
                                         {"application.name", "Togeda"}};
            const pw::SpaDict dict{0, 6, items};
            filter_ = a_.filterNew(g_.core(), "Togeda MIDI", a_.propertiesNewDict(&dict));
            if (filter_) {
                events_.process = &PipeWireMidi::onProcess;
                a_.filterAddListener(filter_, &hook_, &events_, this);
                if (a_.filterConnect(filter_, Lib::kFilterRtProcess, nullptr, 0) < 0) {
                    pw::hookRemove(hook_);
                    a_.filterDestroy(filter_);
                    filter_ = nullptr;
                }
            }
        }
        listen_ = g_.listen([this] {
            relink();
            if (cb_.changed) cb_.changed();
        });
        reader_ = std::thread([this] { read(); });
    }
    bool notifies() const override { return true; }
    std::vector<std::string> inputs() override { return names(true); }
    std::vector<std::string> outputs() override { return names(false); }

    // Lock order everywhere: PipeWire's loop, then mutex_ (relink runs on the loop with it held).
    bool open(bool input, const std::string& name, std::string& error) override {
        if (!filter_) {
            error = "PipeWire's MIDI isn't running";
            return false;
        }
        {
            Graph::Guard lock(g_);
            std::lock_guard<std::mutex> l(mutex_);
            for (auto& p : ports_)
                if (p->input == input && p->name == name) return true;
            auto p = std::make_unique<Port>();
            p->input = input, p->name = name, p->index = uint16_t(nextIndex_++);
            p->portName = std::string(input ? "in_" : "out_") + std::to_string(p->index);
            const pw::SpaDictItem items[] = {{"format.dsp", "8 bit raw midi"}, {"port.name", p->portName.c_str()}};
            const pw::SpaDict dict{0, 2, items};
            p->data = a_.filterAddPort(filter_, input ? Lib::kDirInput : Lib::kDirOutput, Lib::kFilterPortMapBuffers,
                                       sizeof(Port*), a_.propertiesNewDict(&dict), nullptr, 0);
            if (!p->data) {
                error = "PipeWire refused a MIDI port";
                return false;
            }
            *static_cast<Port**>(p->data) = p.get();
            ports_.push_back(std::move(p));
            snapshot();
        }
        g_.sync();  // the new port is in the graph: link it now (and again on every change)
        relink();
        return true;
    }
    void close(bool input, const std::string& name) override {
        std::unique_ptr<Port> gone;
        Graph::Guard lock(g_);
        {
            std::lock_guard<std::mutex> l(mutex_);
            auto it = std::find_if(ports_.begin(), ports_.end(),
                                   [&](const std::unique_ptr<Port>& p) { return p->input == input && p->name == name; });
            if (it == ports_.end()) return;
            gone = std::move(*it);
            ports_.erase(it);
            snapshot();
        }
        if (gone->linkOut) g_.unlink(gone->linkOut, gone->linkIn);
        a_.filterRemovePort(gone->data);
    }
    void send(const std::string& output, const uint8_t* data, size_t n) override { sendAt(output, data, n, 0); }
    void sendAt(const std::string& output, const uint8_t* data, size_t n, uint64_t when) override {
        std::lock_guard<std::mutex> l(mutex_);
        for (auto& p : ports_)
            if (!p->input && p->name == output) {
                std::lock_guard<std::mutex> q(p->queueMutex);
                p->queue.push_back({when, std::vector<uint8_t>(data, data + n)});
            }
    }

private:
    struct Out {
        uint64_t when;
        std::vector<uint8_t> bytes;
    };
    struct Port {
        bool input = false;
        std::string name, portName;
        uint16_t index = 0;
        void* data = nullptr;
        uint32_t linkOut = 0, linkIn = 0;
        std::mutex queueMutex;
        std::deque<Out> queue;
    };

    // Other programs' MIDI ports, named by their node ("Name", or "Name port" when a node has several).
    struct Found {
        std::string name;
        uint32_t port;
    };
    std::vector<Found> found(bool input) const {
        const auto nodes = g_.nodes();
        const auto ports = g_.ports();
        const uint32_t self = filter_ ? ownNode() : 0;
        std::vector<Found> v;
        std::vector<std::string> raw;
        for (const auto& n : nodes) {
            if (n.bridge || n.id == self) continue;
            std::vector<const Graph::Port*> mine;
            // An input of Togeda reads another program's output port.
            for (const auto& p : ports)
                if (p.node == n.id && p.midi && p.output == input) mine.push_back(&p);
            for (const auto* p : mine) {
                raw.push_back(mine.size() == 1 ? n.description : n.description + " " + p->name);
                v.push_back({"", p->id});
            }
        }
        const auto unique = uniqueNames(raw);
        for (size_t i = 0; i < v.size(); ++i) v[i].name = unique[i];
        return v;
    }
    std::vector<std::string> names(bool input) const {
        std::vector<std::string> v;
        for (const auto& f : found(input)) v.push_back(f.name);
        return v;
    }
    uint32_t ownNode() const {
        Graph::Guard l(g_);
        const uint32_t id = a_.filterGetNodeId(filter_);
        return id == Lib::kIdAny ? 0 : id;
    }

    // Each open port linked to the program's port of that name (again after it comes back).
    void relink() {
        if (!filter_) return;
        Graph::Guard lock(g_);
        const uint32_t self = ownNode();
        const auto ports = g_.ports();
        const auto ins = found(true), outs = found(false);
        std::lock_guard<std::mutex> l(mutex_);
        for (auto& p : ports_) {
            uint32_t ours = 0;
            for (const auto& gp : ports)
                if (gp.node == self && gp.name == p->portName) ours = gp.id;
            uint32_t theirs = 0;
            for (const auto& f : p->input ? ins : outs)
                if (f.name == p->name) theirs = f.port;
            if (!ours || !theirs) continue;
            const uint32_t o = p->input ? theirs : ours, i = p->input ? ours : theirs;
            if (o == p->linkOut && i == p->linkIn) continue;
            if (p->linkOut) g_.unlink(p->linkOut, p->linkIn);
            g_.link(o, i);
            p->linkOut = o, p->linkIn = i;
        }
    }

    // The ports process() walks: rebuilt when ports come and go (the loop's lock and mutex_ held).
    void snapshot() {
        live_.clear();
        for (auto& p : ports_) live_.push_back(p.get());
    }

    static void onProcess(void* self, pw::SpaIoClock* position) { static_cast<PipeWireMidi*>(self)->process(position); }
    void process(pw::SpaIoClock* position) {
        const uint64_t nsec = position ? position->nsec : 0;
        const uint64_t frames = position && position->duration ? position->duration : 1024;
        const double rate = position && position->rate.denom ? double(position->rate.denom) / std::max(1u, position->rate.num) : 48000;
        bool woke = false;
        for (Port* p : live_) {
            pw::PwBuffer* b = a_.filterDequeueBuffer(p->data);
            if (!b) continue;
            pw::SpaData& d = b->buffer->datas[0];
            if (p->input) {
                if (d.data && d.chunk) {
                    const auto* base = static_cast<const uint8_t*>(d.data) + std::min(d.chunk->offset, d.maxsize);
                    pw::readMidi(base, std::min(d.chunk->size, d.maxsize), [&](uint32_t, const uint8_t* m, uint32_t n) {
                        if (ring_.push(p->index, m, n)) woke = true;
                    });
                }
            } else if (d.data) {
                // What's due by this cycle's end, at its frame in it; the rest waits.
                std::vector<Out> due;  // allocation on a short path; MIDI out is sparse
                const uint64_t end = nsec + uint64_t(double(frames) * 1e9 / rate);
                if (p->queueMutex.try_lock()) {
                    while (!p->queue.empty() && (p->queue.front().when == 0 || p->queue.front().when < end)) {
                        due.push_back(std::move(p->queue.front()));
                        p->queue.pop_front();
                    }
                    p->queueMutex.unlock();
                }
                std::vector<pw::MidiEvent> ev;
                uint32_t last = 0;
                for (const auto& o : due) {
                    uint32_t at = 0;
                    if (o.when > nsec) at = uint32_t(std::min<double>(double(frames - 1), double(o.when - nsec) * rate / 1e9));
                    at = std::max(at, last);  // in order
                    last = at;
                    ev.push_back({at, o.bytes.data(), uint32_t(o.bytes.size())});
                }
                const uint32_t used = pw::writeMidi(d.data, d.maxsize, ev.data(), ev.size());
                if (d.chunk) d.chunk->offset = 0, d.chunk->size = used, d.chunk->stride = 1;
            }
            a_.filterQueueBuffer(p->data, b);
        }
        if (woke && wake_ >= 0) {
            const uint64_t one = 1;
            (void)!write(wake_, &one, sizeof one);
        }
    }

    void read() {
        uint64_t n;
        while (!quit_) {
            if (::read(wake_, &n, sizeof n) < 0 && errno != EINTR) break;
            std::vector<std::pair<std::string, std::vector<uint8_t>>> got;
            {
                std::lock_guard<std::mutex> l(mutex_);
                ring_.drain([&](uint16_t port, const uint8_t* d, size_t len) {
                    for (auto& p : ports_)
                        if (p->index == port) got.push_back({p->name, std::vector<uint8_t>(d, d + len)});
                });
            }
            for (auto& [name, bytes] : got) {
                // PipeWire hands whole messages; split running status or several in one, as Bridge expects.
                MidiParser parser;
                parser.feed(bytes.data(), bytes.size(), [&](const uint8_t* m, size_t len) {
                    if (cb_.message) cb_.message(name, m, len);
                });
            }
        }
    }

    Graph& g_;
    const Lib& a_;
    Callbacks cb_;
    void* filter_ = nullptr;
    pw::SpaHook hook_{};
    pw::FilterEvents events_{};
    int listen_ = 0, wake_ = -1, nextIndex_ = 1;
    std::mutex mutex_;
    std::vector<std::unique_ptr<Port>> ports_;
    std::vector<Port*> live_;  // under the loop's lock
    Ring ring_;
    std::atomic<bool> quit_{false};
    std::thread reader_;
};

}  // namespace

std::unique_ptr<MidiPorts> makePipeWireMidi() {
    Graph* g = Graph::get();
    return g ? std::make_unique<PipeWireMidi>(*g) : nullptr;
}

}  // namespace bridge
