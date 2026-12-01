// MIDI ports on macOS through CoreMIDI (io/Midi.h). CoreMIDI shares ports
// between apps, so Togeda and another DAW can listen to one controller.
// Inputs arrive on CoreMIDI's own thread; sends go out from the main thread.

#include <CoreMIDI/CoreMIDI.h>

#include <map>
#include <memory>
#include <mutex>

#include "Midi.h"

namespace bridge {

namespace {

std::string displayName(MIDIEndpointRef ep) {
    CFStringRef s = nullptr;
    if (MIDIObjectGetStringProperty(ep, kMIDIPropertyDisplayName, &s) != noErr || !s) {
        if (MIDIObjectGetStringProperty(ep, kMIDIPropertyName, &s) != noErr || !s) return {};
    }
    char buf[512];
    std::string out = CFStringGetCString(s, buf, sizeof buf, kCFStringEncodingUTF8) ? buf : "";
    CFRelease(s);
    return out;
}

class CoreMidi final : public MidiPorts {
public:
    ~CoreMidi() override {
        std::lock_guard<std::mutex> lock(mutex_);
        for (auto& [name, src] : ins_) {
            MIDIPortDisconnectSource(inPort_, src->endpoint);
            closed_.push_back(std::move(src));
        }
        ins_.clear();
        // A read block may still be running: the sources and callbacks go
        // with the blocks, which CoreMIDI lets go of when the port is disposed.
        shared_->sources = std::move(closed_);
        if (inPort_) MIDIPortDispose(inPort_);
        if (outPort_) MIDIPortDispose(outPort_);
        if (client_) MIDIClientDispose(client_);
    }

    bool notifies() const override { return true; }

    void start(Callbacks cb) override {
        shared_->cb = std::move(cb);
        auto shared = shared_;
        MIDIClientCreateWithBlock(CFSTR("Togeda"), &client_, ^(const MIDINotification* n) {
          if (n->messageID == kMIDIMsgSetupChanged && shared->cb.changed) shared->cb.changed();
        });
        if (!client_) return;
        MIDIInputPortCreateWithBlock(client_, CFSTR("Togeda In"), &inPort_, ^(const MIDIPacketList* list, void* ref) {
          auto* src = static_cast<Source*>(ref);
          const MIDIPacket* p = &list->packet[0];
          for (UInt32 i = 0; i < list->numPackets; ++i) {
              src->parser.feed(p->data, p->length, [&](const uint8_t* d, size_t n) {
                  if (shared->cb.message) shared->cb.message(src->name, d, n);
              });
              p = MIDIPacketNext(p);
          }
        });
        MIDIOutputPortCreate(client_, CFSTR("Togeda Out"), &outPort_);
    }

    std::vector<std::string> inputs() override { return names(true).first; }
    std::vector<std::string> outputs() override { return names(false).first; }

    bool open(bool input, const std::string& name, std::string& error) override {
        const auto [list, eps] = names(input);
        MIDIEndpointRef ep = 0;
        for (size_t i = 0; i < list.size(); ++i)
            if (list[i] == name) ep = eps[i];
        if (!ep || !client_) {
            error = "Not connected";
            return false;
        }
        std::lock_guard<std::mutex> lock(mutex_);
        if (!input) {
            outs_[name] = ep;
            return true;
        }
        if (ins_.count(name)) return true;
        auto src = std::make_unique<Source>();
        src->name = name;
        src->endpoint = ep;
        if (MIDIPortConnectSource(inPort_, ep, src.get()) != noErr) {
            error = "macOS didn't open it";
            return false;
        }
        ins_[name] = std::move(src);
        return true;
    }

    void close(bool input, const std::string& name) override {
        std::lock_guard<std::mutex> lock(mutex_);
        if (!input) {
            outs_.erase(name);
            return;
        }
        auto it = ins_.find(name);
        if (it == ins_.end()) return;
        MIDIPortDisconnectSource(inPort_, it->second->endpoint);
        // CoreMIDI may still be inside the read block with this source: keep it.
        closed_.push_back(std::move(it->second));
        ins_.erase(it);
    }

    void send(const std::string& output, const uint8_t* data, size_t n) override { sendAt(output, data, n, 0); }

    void sendAt(const std::string& output, const uint8_t* data, size_t n, uint64_t when) override {
        MIDIEndpointRef ep = 0;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            auto it = outs_.find(output);
            if (it == outs_.end()) return;
            ep = it->second;
        }
        alignas(8) Byte buf[MidiParser::kMaxSysex + 256];
        auto* list = reinterpret_cast<MIDIPacketList*>(buf);
        MIDIPacket* p = MIDIPacketListInit(list);
        p = MIDIPacketListAdd(list, sizeof buf, p, (MIDITimeStamp)when, n, data);
        if (p) MIDISend(outPort_, ep, list);
    }

private:
    struct Source {
        std::string name;
        MIDIEndpointRef endpoint = 0;
        MidiParser parser;  // SysEx can span packets
    };

    // Unique names, and the endpoint behind each.
    std::pair<std::vector<std::string>, std::vector<MIDIEndpointRef>> names(bool input) {
        std::vector<std::string> raw;
        std::vector<MIDIEndpointRef> eps;
        const ItemCount n = input ? MIDIGetNumberOfSources() : MIDIGetNumberOfDestinations();
        for (ItemCount i = 0; i < n; ++i) {
            const MIDIEndpointRef ep = input ? MIDIGetSource(i) : MIDIGetDestination(i);
            SInt32 offline = 0;
            if (!ep || (MIDIObjectGetIntegerProperty(ep, kMIDIPropertyOffline, &offline) == noErr && offline)) continue;
            raw.push_back(displayName(ep));
            eps.push_back(ep);
        }
        return {uniqueNames(raw), eps};
    }

    // What CoreMIDI's blocks use, kept alive by them (see ~CoreMidi).
    struct Shared {
        Callbacks cb;
        std::vector<std::unique_ptr<Source>> sources;
    };
    std::shared_ptr<Shared> shared_ = std::make_shared<Shared>();
    MIDIClientRef client_ = 0;
    MIDIPortRef inPort_ = 0, outPort_ = 0;
    std::mutex mutex_;
    std::map<std::string, std::unique_ptr<Source>> ins_;
    std::vector<std::unique_ptr<Source>> closed_;
    std::map<std::string, MIDIEndpointRef> outs_;
};

}  // namespace

std::unique_ptr<MidiPorts> makeSystemMidi() { return std::make_unique<CoreMidi>(); }

}  // namespace bridge
