// MIDI on Linux through the ALSA sequencer (Midi.h makeAlsaMidi; MidiLinux.cpp adds PipeWire's): USB controllers, hardware ports and other
// programs' ports all show up there, PipeWire's and JACK's MIDI bridges included. libasound is opened at run time
// (io/AlsaLib.h); a computer without it or without /dev/snd/seq has no MIDI ports, as before.
//
// Togeda is two sequencer clients named "Togeda": one reads (its port "Togeda In", subscribed to each open input and
// to the system's announcements, so plugging and unplugging tell Bridge at once), one writes (its port "Togeda Out",
// events addressed straight to each open output). Timed sends (sendAt, on the host clock: steady-clock nanoseconds,
// as NativeOut's on Linux) wait in a thread of their own and go out within a fraction of a millisecond; the
// sequencer's own queues run on the kernel's timer, which on many kernels ticks only every 4 ms.
//
// No stuck notes: notes and sustain pedals an input left down when it is closed or unplugged are let go in Togeda (a
// Note Off for each, a pedal up), and notes Togeda left on at an output are let go there when it closes or Togeda
// quits. A port unplugged and plugged back in while open is subscribed again by itself.
#include <poll.h>

#include <algorithm>
#include <atomic>
#include <bitset>
#include <cerrno>
#include <chrono>
#include <condition_variable>
#include <map>
#include <memory>
#include <mutex>
#include <queue>
#include <thread>
#include <utility>
#include <vector>

#include "AlsaLib.h"
#include "Midi.h"

namespace bridge {

namespace {

using alsa::Lib;
using alsa::SeqEvent;
using Addr = std::pair<int, int>;  // client, port
using Message = std::vector<uint8_t>;

uint64_t hostNow() {
    return uint64_t(
        std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
}

// What went through a port and is still down: notes by channel, and each channel's sustain pedal.
class Held {
public:
    void track(const uint8_t* d, size_t n) {
        if (n < 3) return;
        const int kind = d[0] & 0xF0, ch = d[0] & 0x0F;
        if (kind == 0x90 && d[2] > 0) notes_[size_t(ch)].set(d[1] & 0x7F);
        else if (kind == 0x80 || kind == 0x90) notes_[size_t(ch)].reset(d[1] & 0x7F);
        else if (kind == 0xB0 && d[1] == 64) pedal_.set(size_t(ch), d[2] >= 64);
        else if (kind == 0xB0 && (d[1] == 120 || d[1] == 123)) notes_[size_t(ch)].reset();  // All Sound / Notes Off
    }
    // The messages that let all of it go, and forgets it.
    std::vector<Message> release() {
        std::vector<Message> out;
        for (int ch = 0; ch < 16; ++ch) {
            if (pedal_.test(size_t(ch))) out.push_back({uint8_t(0xB0 | ch), 64, 0});
            for (int k = 0; k < 128; ++k)
                if (notes_[size_t(ch)].test(size_t(k))) out.push_back({uint8_t(0x80 | ch), uint8_t(k), 0});
            notes_[size_t(ch)].reset();
        }
        pedal_.reset();
        return out;
    }

private:
    std::bitset<128> notes_[16];
    std::bitset<16> pedal_;
};

class AlsaMidi final : public MidiPorts {
public:
    explicit AlsaMidi(const Lib& a) : a_(a) {}
    ~AlsaMidi() override {
        {
            std::lock_guard<std::mutex> l(sendMutex_);  // so the sender can't miss it between its check and its wait
            quit_ = true;
        }
        sendWake_.notify_all();
        if (reader_.joinable()) reader_.join();
        if (sender_.joinable()) sender_.join();
        // Notes Togeda left on at its outputs.
        std::vector<std::pair<Addr, std::vector<Message>>> offs;
        {
            std::lock_guard<std::mutex> l(mutex_);
            for (auto& [name, o] : outs_)
                if (o.live) offs.emplace_back(o.addr, o.held.release());
        }
        for (const auto& [addr, msgs] : offs)
            for (const auto& m : msgs) write(addr, m.data(), m.size());
        std::lock_guard<std::mutex> l(mutex_);
        for (auto& [name, in] : ins_)
            if (in.codec) a_.midiFree(in.codec);
        if (enc_) a_.midiFree(enc_);
        if (in_) a_.seqClose(in_);
        if (out_) a_.seqClose(out_);
    }

    // False when the sequencer isn't here (no /dev/snd/seq).
    bool open() {
        if (a_.seqOpen(&in_, "default", Lib::kSeqInput, Lib::kSeqNonblock) < 0) return in_ = nullptr, false;
        if (a_.seqOpen(&out_, "default", Lib::kSeqOutput, 0) < 0) return out_ = nullptr, false;
        a_.seqSetClientName(in_, "Togeda");
        a_.seqSetClientName(out_, "Togeda");
        inPort_ = a_.seqCreateSimplePort(in_, "Togeda In", Lib::kCapWrite | Lib::kCapSubsWrite,
                                         Lib::kTypeMidiGeneric | Lib::kTypeApplication);
        outPort_ = a_.seqCreateSimplePort(out_, "Togeda Out", Lib::kCapRead | Lib::kCapSubsRead,
                                          Lib::kTypeMidiGeneric | Lib::kTypeApplication);
        if (inPort_ < 0 || outPort_ < 0 || a_.midiNew(kCodecBytes, &enc_) < 0) return false;
        self_[0] = a_.seqClientId(in_);
        self_[1] = a_.seqClientId(out_);
        a_.seqConnectFrom(in_, inPort_, Lib::kClientSystem, Lib::kPortAnnounce);  // ports come and go
        return true;
    }

    void start(Callbacks cb) override {
        cb_ = std::move(cb);
        reader_ = std::thread([this] { read(); });
        sender_ = std::thread([this] { sendLoop(); });
    }
    bool notifies() const override { return true; }
    std::vector<std::string> inputs() override { return names(list(Lib::kCapRead | Lib::kCapSubsRead)); }
    std::vector<std::string> outputs() override { return names(list(Lib::kCapWrite | Lib::kCapSubsWrite)); }

    bool open(bool input, const std::string& name, std::string& error) override {
        const auto ports = list(input ? Lib::kCapRead | Lib::kCapSubsRead : Lib::kCapWrite | Lib::kCapSubsWrite);
        const auto it = std::find_if(ports.begin(), ports.end(), [&](const Port& p) { return p.name == name; });
        if (it == ports.end()) {
            error = "No such port";
            return false;
        }
        std::lock_guard<std::mutex> l(mutex_);
        if (input) {
            auto& in = ins_[name];
            if (in.live) return true;
            if (!in.codec && a_.midiNew(kCodecBytes, &in.codec) >= 0) a_.midiNoStatus(in.codec, 1);
            if (int e = a_.seqConnectFrom(in_, inPort_, it->addr.first, it->addr.second); e < 0) {
                error = "Couldn't open it: " + std::string(a_.strerror(e));
                if (in.codec) a_.midiFree(in.codec);
                ins_.erase(name);
                return false;
            }
            in.addr = it->addr, in.live = true;
        } else {
            auto& o = outs_[name];
            o.addr = it->addr, o.live = true;
        }
        return true;
    }

    void close(bool input, const std::string& name) override {
        std::vector<Message> offs;
        Addr addr;
        {
            std::lock_guard<std::mutex> l(mutex_);
            if (input) {
                const auto it = ins_.find(name);
                if (it == ins_.end()) return;
                if (it->second.live) a_.seqDisconnectFrom(in_, inPort_, it->second.addr.first, it->second.addr.second);
                offs = it->second.held.release();
                if (it->second.codec) a_.midiFree(it->second.codec);
                ins_.erase(it);
            } else {
                const auto it = outs_.find(name);
                if (it == outs_.end()) return;
                offs = it->second.held.release();
                addr = it->second.addr;
                const bool live = it->second.live;
                outs_.erase(it);
                if (!live) offs.clear();
            }
        }
        for (const auto& m : offs) {
            if (input) deliver(name, m);  // Togeda hears the controller let go
            else write(addr, m.data(), m.size());
        }
    }

    void send(const std::string& output, const uint8_t* data, size_t n) override { sendAt(output, data, n, 0); }

    void sendAt(const std::string& output, const uint8_t* data, size_t n, uint64_t when) override {
        if (!n) return;
        if (when == 0 || when <= hostNow() + kEarlyNs) return sendNow(output, data, n);
        {
            std::lock_guard<std::mutex> l(sendMutex_);
            if (queue_.size() >= kMaxQueued) return;  // nobody is taking them: drop, don't grow
            queue_.push({when, ++order_, output, Message(data, data + n)});
        }
        sendWake_.notify_all();
    }

private:
    static constexpr size_t kCodecBytes = 4096;           // a SysEx chunk the codec takes whole
    static constexpr uint64_t kEarlyNs = 200'000;         // closer than this goes now
    static constexpr size_t kMaxQueued = 65536;
    static constexpr uint64_t kNapNs = 2'000'000;         // the sender sleeps the last 2 ms to a send

    struct Port {
        Addr addr;
        std::string name;
    };
    struct In {
        Addr addr;
        bool live = false;  // subscribed (false: unplugged while open, subscribed again when it's back)
        alsa::MidiCodec* codec = nullptr;
        MidiParser parser;
        Held held;
    };
    struct Out {
        Addr addr;
        bool live = false;
        Held held;
    };
    struct Timed {
        uint64_t when, order;
        std::string port;
        Message bytes;
        bool operator>(const Timed& o) const { return when != o.when ? when > o.when : order > o.order; }
    };

    // Every port with these capabilities but Togeda's own, named "Name", "Name 2" (Midi.h uniqueNames).
    std::vector<Port> list(unsigned caps) {
        std::vector<Port> out;
        std::lock_guard<std::mutex> l(queryMutex_);
        if (!out_) return out;
        alsa::ClientInfo* ci = nullptr;
        alsa::PortInfo* pi = nullptr;
        if (a_.clientInfoMalloc(&ci) < 0) return out;
        if (a_.portInfoMalloc(&pi) < 0) return a_.clientInfoFree(ci), out;
        std::vector<std::string> raw;
        a_.clientInfoSetClient(ci, -1);
        while (a_.queryNextClient(out_, ci) >= 0) {
            const int client = a_.clientInfoGetClient(ci);
            const std::string clientName = a_.clientInfoGetName(ci) ? a_.clientInfoGetName(ci) : "";
            // The system's timer and announcements, the kernel's loopback and Togeda itself are no instruments.
            if (client == Lib::kClientSystem || client == self_[0] || client == self_[1] || clientName == "Midi Through")
                continue;
            a_.portInfoSetClient(pi, client);
            a_.portInfoSetPort(pi, -1);
            while (a_.queryNextPort(out_, pi) >= 0) {
                const unsigned c = a_.portInfoGetCapability(pi);
                if ((c & caps) != caps || (c & Lib::kCapNoExport)) continue;
                const std::string portName = a_.portInfoGetName(pi) ? a_.portInfoGetName(pi) : "";
                // Kernel ports carry their device's name ("nanoKONTROL2 MIDI 1"); programs' often don't ("out").
                raw.push_back(portName.find(clientName) != std::string::npos ? portName
                              : portName.empty()                             ? clientName
                                                                             : clientName + " " + portName);
                out.push_back({{client, a_.portInfoGetPort(pi)}, {}});
            }
        }
        a_.portInfoFree(pi);
        a_.clientInfoFree(ci);
        const auto unique = uniqueNames(raw);
        for (size_t i = 0; i < out.size(); ++i) out[i].name = unique[i];
        return out;
    }
    static std::vector<std::string> names(const std::vector<Port>& ports) {
        std::vector<std::string> out;
        for (const auto& p : ports) out.push_back(p.name);
        return out;
    }

    void deliver(const std::string& input, const Message& m) {
        if (cb_.message) cb_.message(input, m.data(), m.size());
    }

    void sendNow(const std::string& output, const uint8_t* data, size_t n) {
        Addr addr;
        {
            std::lock_guard<std::mutex> l(mutex_);
            const auto it = outs_.find(output);
            if (it == outs_.end() || !it->second.live) return;
            it->second.held.track(data, n);
            addr = it->second.addr;
        }
        write(addr, data, n);
    }

    // Bytes to events (the codec splits several messages and SysEx), straight to the port.
    void write(Addr to, const uint8_t* data, size_t n) {
        std::lock_guard<std::mutex> l(writeMutex_);
        if (!out_ || !enc_) return;
        a_.midiResetEncode(enc_);
        for (size_t at = 0; at < n;) {
            SeqEvent ev;
            const long used = a_.midiEncode(enc_, data + at, long(n - at), &ev);
            if (used <= 0) break;
            at += size_t(used);
            if (ev.type == Lib::kEvNone) continue;  // more bytes to come
            ev.queue = Lib::kQueueDirect;
            ev.srcPort = uint8_t(outPort_);
            ev.dstClient = uint8_t(to.first), ev.dstPort = uint8_t(to.second);
            a_.seqEventOutputDirect(out_, &ev);
        }
    }

    void sendLoop() {
        std::unique_lock<std::mutex> l(sendMutex_);
        while (!quit_) {
            if (queue_.empty()) {
                sendWake_.wait(l);
                continue;
            }
            const uint64_t when = queue_.top().when, now = hostNow();
            if (when > now + kNapNs) {  // far: wait for it or for an earlier one
                sendWake_.wait_until(l, std::chrono::steady_clock::time_point(std::chrono::nanoseconds(when - kNapNs)));
                continue;
            }
            if (when > now) {  // the last stretch asleep: a timed sleep wakes closer to its time than a condition wait
                l.unlock();
                std::this_thread::sleep_until(std::chrono::steady_clock::time_point(std::chrono::nanoseconds(when)));
                l.lock();
                continue;
            }
            Timed t = queue_.top();
            queue_.pop();
            l.unlock();
            sendNow(t.port, t.bytes.data(), t.bytes.size());
            l.lock();
        }
    }

    // A port went away: what its input held is let go now (it can't send the Note Offs any more).
    void gone(Addr addr, bool wholeClient, std::vector<std::pair<std::string, Message>>& out) {
        for (auto& [name, in] : ins_)
            if (in.live && in.addr.first == addr.first && (wholeClient || in.addr.second == addr.second)) {
                in.live = false;
                for (auto& m : in.held.release()) out.emplace_back(name, std::move(m));
                in.parser = MidiParser();
            }
        for (auto& [name, o] : outs_)
            if (o.live && o.addr.first == addr.first && (wholeClient || o.addr.second == addr.second)) {
                o.live = false;
                o.held.release();  // the synth is gone with its notes
            }
    }

    // Ports open in name whose device went away: subscribed again once a port of that name is back.
    void back() {
        const auto ins = list(Lib::kCapRead | Lib::kCapSubsRead), outs = list(Lib::kCapWrite | Lib::kCapSubsWrite);
        std::lock_guard<std::mutex> l(mutex_);
        for (auto& [name, in] : ins_) {
            if (in.live) continue;
            for (const auto& p : ins)
                if (p.name == name && a_.seqConnectFrom(in_, inPort_, p.addr.first, p.addr.second) >= 0) {
                    in.addr = p.addr, in.live = true;
                    if (in.codec) a_.midiResetDecode(in.codec);
                }
        }
        for (auto& [name, o] : outs_) {
            if (o.live) continue;
            for (const auto& p : outs)
                if (p.name == name) o.addr = p.addr, o.live = true;
        }
    }

    void read() {
        const int count = a_.seqPollCount(in_, POLLIN);
        std::vector<pollfd> fds(size_t(std::max(1, count)));
        a_.seqPollDescriptors(in_, fds.data(), unsigned(fds.size()), POLLIN);
        std::vector<uint8_t> buf(kCodecBytes);
        while (!quit_) {
            if (poll(fds.data(), nfds_t(fds.size()), 100) <= 0) continue;
            bool changed = false;
            std::vector<std::pair<std::string, Message>> msgs;
            for (;;) {
                SeqEvent* ev = nullptr;
                const int left = a_.seqEventInput(in_, &ev);
                if (left == -EAGAIN || left == -EINTR) break;
                if (left < 0 || !ev) {
                    if (left == -ENOSPC) continue;  // the kernel's queue overran: some events are lost
                    break;
                }
                if (ev->type >= Lib::kEvClientStart && ev->type <= Lib::kEvPortChange) {
                    changed = true;
                    if (ev->type == Lib::kEvPortExit || ev->type == Lib::kEvClientExit) {
                        std::lock_guard<std::mutex> l(mutex_);
                        gone({ev->data[0], ev->data[1]}, ev->type == Lib::kEvClientExit, msgs);
                    }
                    continue;
                }
                std::lock_guard<std::mutex> l(mutex_);
                const Addr from{ev->srcClient, ev->srcPort};
                for (auto& entry : ins_) {
                    In& in = entry.second;
                    const std::string& name = entry.first;
                    if (!in.live || in.addr != from || !in.codec) continue;
                    const long n = a_.midiDecode(in.codec, buf.data(), long(buf.size()), ev);
                    if (n > 0)
                        in.parser.feed(buf.data(), size_t(n), [&](const uint8_t* d, size_t k) {
                            in.held.track(d, k);
                            msgs.emplace_back(name, Message(d, d + k));
                        });
                    break;
                }
            }
            for (const auto& [name, m] : msgs) deliver(name, m);
            if (changed) {
                back();
                if (cb_.changed) cb_.changed();
            }
        }
    }

    const Lib& a_;
    Callbacks cb_;
    alsa::Seq* in_ = nullptr;   // the reading client: only the reader thread reads it
    alsa::Seq* out_ = nullptr;  // the writing client, also asked for the port list
    int inPort_ = -1, outPort_ = -1;
    int self_[2] = {-1, -1};
    alsa::MidiCodec* enc_ = nullptr;
    std::atomic<bool> quit_{false};
    std::thread reader_, sender_;
    std::mutex mutex_;  // ins_, outs_
    std::map<std::string, In> ins_;
    std::map<std::string, Out> outs_;
    std::mutex queryMutex_, writeMutex_;
    std::mutex sendMutex_;
    std::condition_variable sendWake_;
    std::priority_queue<Timed, std::vector<Timed>, std::greater<Timed>> queue_;
    uint64_t order_ = 0;
};

}  // namespace

std::unique_ptr<MidiPorts> makeAlsaMidi() {
    const Lib* a = alsa::lib();
    if (!a) return nullptr;
    auto midi = std::make_unique<AlsaMidi>(*a);
    if (!midi->open()) return nullptr;
    return midi;
}

}  // namespace bridge
