#include "Midi.h"

#include <map>
#include <mutex>
#include <set>

namespace bridge {

int midiDataBytes(uint8_t s) {
    if (s < 0x80) return 0;
    if (s < 0xF0) return (s & 0xF0) == 0xC0 || (s & 0xF0) == 0xD0 ? 1 : 2;
    switch (s) {
        case 0xF0: return -1;
        case 0xF1: case 0xF3: return 1;
        case 0xF2: return 2;
        default: return 0;  // F6 tune request, F7, real-time
    }
}

void MidiParser::feed(const uint8_t* data, size_t n, const std::function<void(const uint8_t*, size_t)>& out) {
    for (size_t i = 0; i < n; ++i) {
        const uint8_t b = data[i];
        if (b >= 0xF8) {  // real-time: may come anywhere, even inside SysEx
            if (b != 0xF8 && b != 0xFE) out(&b, 1);
            continue;
        }
        if (sysex_) {
            if (b == 0xF7) {
                sysex_ = false;
                if (!overflow_) {
                    msg_.push_back(b);
                    out(msg_.data(), msg_.size());
                }
                msg_.clear();
                continue;
            }
            if (b < 0x80) {
                if (msg_.size() < kMaxSysex - 1) msg_.push_back(b);
                else overflow_ = true;
                continue;
            }
            sysex_ = false;  // a status byte ends an unfinished SysEx, which is dropped
            msg_.clear();
        }
        if (b >= 0x80) {
            msg_.clear();
            if (b == 0xF0) {
                sysex_ = true;
                overflow_ = false;
                msg_.push_back(b);
                running_ = 0;
                continue;
            }
            if (b == 0xF7) continue;  // a stray end of SysEx
            running_ = b < 0xF0 ? b : 0;  // system common messages cancel running status
            msg_.push_back(b);
            if (midiDataBytes(b) == 0) {
                out(msg_.data(), 1);
                msg_.clear();
            }
            continue;
        }
        // A data byte.
        if (msg_.empty()) {
            if (!running_) continue;  // no status to go with it
            msg_.push_back(running_);
        }
        msg_.push_back(b);
        if (int(msg_.size()) == 1 + midiDataBytes(msg_[0])) {
            out(msg_.data(), msg_.size());
            msg_.clear();
        }
    }
}

std::vector<std::string> uniqueNames(const std::vector<std::string>& names) {
    std::vector<std::string> out;
    // Every name that exists is reserved first, so a generated "Keys 2" never lands on a port that is
    // really called that, nor on another generated one.
    std::set<std::string> taken;
    for (const auto& n : names) taken.insert(n.empty() ? "MIDI Port" : n);
    std::map<std::string, int> seen;
    for (const auto& n : names) {
        const std::string base = n.empty() ? "MIDI Port" : n;
        int& k = seen[base];
        if (++k == 1) {
            out.push_back(base);
            continue;
        }
        std::string name = base + " " + std::to_string(k);
        while (taken.count(name)) name = base + " " + std::to_string(++k);
        taken.insert(name);
        out.push_back(name);
    }
    return out;
}

namespace {

class TestMidi final : public MidiPorts {
public:
    void start(Callbacks cb) override { cb_ = std::move(cb); }
    std::vector<std::string> inputs() override { return {kName}; }
    std::vector<std::string> outputs() override { return {kName}; }
    bool open(bool input, const std::string& name, std::string& error) override {
        if (name != kName) {
            error = "No such port";
            return false;
        }
        std::lock_guard<std::mutex> lock(mutex_);
        (input ? ins_ : outs_).insert(name);
        return true;
    }
    void close(bool input, const std::string& name) override {
        std::lock_guard<std::mutex> lock(mutex_);
        (input ? ins_ : outs_).erase(name);
    }
    void send(const std::string& output, const uint8_t* data, size_t n) override {
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (!outs_.count(output)) return;
        }
        if (cb_.sent) cb_.sent(output, data, n);
    }
    bool inject(const std::string& input, const std::vector<uint8_t>& bytes) override {
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (!ins_.count(input)) return true;  // closed: a real controller's messages would go nowhere too
        }
        parser_.feed(bytes.data(), bytes.size(), [&](const uint8_t* d, size_t n) {
            if (cb_.message) cb_.message(input, d, n);
        });
        return true;
    }

private:
    static constexpr const char* kName = "Togeda Test Controller";
    Callbacks cb_;
    std::mutex mutex_;
    std::set<std::string> ins_, outs_;
    MidiParser parser_;
};

}  // namespace

std::unique_ptr<MidiPorts> makeTestMidi() { return std::make_unique<TestMidi>(); }

#if !defined(__APPLE__) && !defined(__linux__)  // MidiMac.mm, MidiAlsa.cpp
std::unique_ptr<MidiPorts> makeSystemMidi() { return nullptr; }
#endif

}  // namespace bridge
