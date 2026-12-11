// The microphone and the Hardware Interface on Linux (Hardware.h): PipeWire, JACK or ALSA underneath (io/LinuxAudio.h).
// The list is the devices of the system the output plays through; a picked id opens on its own system ("pw:…",
// "jack:…", else ALSA), so a pick made under one system still opens after the output moved to another.
#include <memory>

#include "Hardware.h"
#include "LinuxAudio.h"

namespace bridge {

namespace {

using linux_audio::System;

class LinuxIo final : public AudioDuplex {
public:
    explicit LinuxIo(bool output) : output_(output) {}
    ~LinuxIo() override { stop(); }

    std::vector<Device> devices() override {
        AudioDuplex* d = of(linux_audio::current());
        return d ? d->devices() : std::vector<Device>{};
    }
    bool start(const std::string& id, Cycle cycle, std::string& error) override {
        stop();
        const System s = id.empty() ? linux_audio::current() : linux_audio::systemOf(id);
        AudioDuplex* d = of(s);
        if (!d) {
            error = std::string(linux_audio::name(s)) + " isn't running.";
            return false;
        }
        d->setRate(rate());
        if (!d->start(s == System::Alsa ? linux_audio::device(id) : id, std::move(cycle), error)) return false;
        running_ = d;
        return true;
    }
    void stop() override {
        if (running_) running_->stop();
        running_ = nullptr;
    }
    Info info() const override { return running_ ? running_->info() : Info{}; }
    double hostRate() const override { return 1e9; }
    int roundTripHint() const override { return running_ ? running_->roundTripHint() : 0; }

private:
    AudioDuplex* of(System s) {
        auto& slot = made_[int(s)];
        if (!slot) {
            switch (s) {
            case System::PipeWire: slot = output_ ? makePipeWireDuplex() : makePipeWireMic(); break;
            case System::Jack: slot = output_ ? makeJackDuplex() : makeJackMic(); break;
            case System::Alsa: slot = output_ ? makeAlsaDuplex() : makeAlsaMic(); break;
            }
        }
        return slot.get();
    }

    const bool output_;
    std::unique_ptr<AudioDuplex> made_[3];
    AudioDuplex* running_ = nullptr;
};

}  // namespace

std::unique_ptr<AudioDuplex> makeSystemDuplex() { return std::make_unique<LinuxIo>(true); }
std::unique_ptr<AudioDuplex> makeSystemMic() { return std::make_unique<LinuxIo>(false); }

}  // namespace bridge
