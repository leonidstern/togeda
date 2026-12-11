// MIDI on Linux (Midi.h makeSystemMidi): the ALSA sequencer's ports (MidiAlsa.cpp) and other programs' PipeWire and
// JACK ports (MidiPipeWire.cpp) in one list. A PipeWire port named like an ALSA one is listed as "Name (PipeWire)".
#include <algorithm>
#include <memory>

#include "Midi.h"

namespace bridge {

namespace {

class LinuxMidi final : public MidiPorts {
public:
    LinuxMidi(std::unique_ptr<MidiPorts> alsa, std::unique_ptr<MidiPorts> pw) : alsa_(std::move(alsa)), pw_(std::move(pw)) {}

    void start(Callbacks cb) override {
        if (alsa_) alsa_->start(cb);
        if (pw_) {
            Callbacks mine = cb;
            mine.message = [this, cb](const std::string& input, const uint8_t* d, size_t n) {
                if (cb.message) cb.message(shown(true, input), d, n);
            };
            mine.sent = [this, cb](const std::string& output, const uint8_t* d, size_t n) {
                if (cb.sent) cb.sent(shown(false, output), d, n);
            };
            pw_->start(mine);
        }
    }
    bool notifies() const override { return (!alsa_ || alsa_->notifies()) && (!pw_ || pw_->notifies()); }
    std::vector<std::string> inputs() override { return list(true); }
    std::vector<std::string> outputs() override { return list(false); }
    bool open(bool input, const std::string& name, std::string& error) override {
        std::string own;
        MidiPorts* p = owner(input, name, own);
        if (!p) {
            error = "No MIDI port named " + name;
            return false;
        }
        return p->open(input, own, error);
    }
    void close(bool input, const std::string& name) override {
        std::string own;
        if (MidiPorts* p = owner(input, name, own)) p->close(input, own);
    }
    void send(const std::string& output, const uint8_t* data, size_t n) override {
        std::string own;
        if (MidiPorts* p = owner(false, output, own)) p->send(own, data, n);
    }
    void sendAt(const std::string& output, const uint8_t* data, size_t n, uint64_t when) override {
        std::string own;
        if (MidiPorts* p = owner(false, output, own)) p->sendAt(own, data, n, when);
    }

private:
    static constexpr const char* kTag = " (PipeWire)";

    std::vector<std::string> alsaNames(bool input) const {
        return alsa_ ? (input ? alsa_->inputs() : alsa_->outputs()) : std::vector<std::string>{};
    }
    // A PipeWire name as listed: tagged when ALSA has one like it.
    std::string shown(bool input, const std::string& name) const {
        const auto a = alsaNames(input);
        return std::find(a.begin(), a.end(), name) != a.end() ? name + kTag : name;
    }
    std::vector<std::string> list(bool input) const {
        auto v = alsaNames(input);
        const size_t alsaCount = v.size();
        if (pw_)
            for (const auto& n : input ? pw_->inputs() : pw_->outputs())
                v.push_back(std::find(v.begin(), v.begin() + long(alsaCount), n) != v.begin() + long(alsaCount) ? n + kTag : n);
        return v;
    }
    MidiPorts* owner(bool input, const std::string& name, std::string& own) const {
        const auto a = alsaNames(input);
        if (std::find(a.begin(), a.end(), name) != a.end()) return own = name, alsa_.get();
        if (!pw_) return nullptr;
        const auto p = input ? pw_->inputs() : pw_->outputs();
        std::string bare = name;
        const std::string tag = kTag;
        if (bare.size() > tag.size() && bare.compare(bare.size() - tag.size(), tag.size(), tag) == 0)
            bare.resize(bare.size() - tag.size());
        if (std::find(p.begin(), p.end(), bare) != p.end()) return own = bare, pw_.get();
        return nullptr;
    }

    std::unique_ptr<MidiPorts> alsa_, pw_;
};

}  // namespace

std::unique_ptr<MidiPorts> makeSystemMidi() {
    auto alsa = makeAlsaMidi();
    auto pw = makePipeWireMidi();
    if (!pw) return alsa;
    if (!alsa) return pw;
    return std::make_unique<LinuxMidi>(std::move(alsa), std::move(pw));
}

}  // namespace bridge
