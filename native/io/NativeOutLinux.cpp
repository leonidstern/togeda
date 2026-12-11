// The Linux output (io/LinuxAudio.h): PipeWire, JACK or ALSA underneath, moved between them when the Output Device's
// id names another system. What the engine asked of it (render, Buffer Size, Cue Out, events) carries over; a system
// that won't open leaves the one playing as it was.
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>

#include "AlsaLib.h"
#include "JackLib.h"
#include "LinuxAudio.h"
#include "NativeOut.h"
#include "PipeWireLib.h"

namespace bridge {

namespace linux_audio {

std::vector<System> available() {
    std::vector<System> v;
    if (pw::Graph::get()) v.push_back(System::PipeWire);
    if (jack::running()) v.push_back(System::Jack);
    if (alsa::lib()) v.push_back(System::Alsa);
    return v;
}

System preferred() {
    if (const char* e = std::getenv("TOGEDA_AUDIO_SYSTEM"); e && *e) {
        if (std::strcmp(e, "alsa") == 0) return System::Alsa;
        if (std::strcmp(e, "jack") == 0) return System::Jack;
        if (std::strcmp(e, "pipewire") == 0) return System::PipeWire;
    }
    if (const char* e = std::getenv("TOGEDA_OUT_DEVICE"); e && *e) return System::Alsa;  // tests name an ALSA device
    return pw::Graph::get() ? System::PipeWire : System::Alsa;
}

namespace {
std::atomic<int> current_{-1};
}

System current() {
    const int c = current_.load();
    return c < 0 ? preferred() : System(c);
}
void setCurrent(System s) { current_.store(int(s)); }

}  // namespace linux_audio

namespace {

using linux_audio::System;

std::unique_ptr<NativeOut> makeFor(System s, int rate, std::string& why) {
    switch (s) {
    case System::PipeWire: return makePipeWireOut(rate, why);
    case System::Jack: return makeJackOut(rate, why);
    case System::Alsa: return makeAlsaOut(rate, why);
    }
    return nullptr;
}

class LinuxOut : public NativeOut {
public:
    LinuxOut(std::unique_ptr<NativeOut> inner, System s, int rate) : inner_(std::move(inner)), system_(s), rate_(rate) {
        linux_audio::setCurrent(s);
    }
    ~LinuxOut() override { stop(); }

    bool start(Render render, std::string& error) override {
        std::lock_guard<std::mutex> l(mutex_);
        render_ = render;
        running_ = inner_->start(std::move(render), error);
        return running_;
    }
    void stop() override {
        std::lock_guard<std::mutex> l(mutex_);
        running_ = false;
        inner_->stop();
    }
    void setBuffer(int frames) override {
        std::lock_guard<std::mutex> l(mutex_);
        buffer_ = frames;
        inner_->setBuffer(frames);
    }
    bool setDevice(const std::string& uid) override {
        std::lock_guard<std::mutex> l(mutex_);
        const System want = uid.empty() ? linux_audio::preferred() : linux_audio::systemOf(uid);
        if (want != system_ && !move(want)) return false;
        picked_ = uid;
        // ALSA takes its own names; "" and "alsa:" are its default.
        return inner_->setDevice(want == System::Alsa ? linux_audio::device(uid) : uid);
    }
    void setCue(Cue cue) override {
        std::lock_guard<std::mutex> l(mutex_);
        cue_ = cue;
        inner_->setCue(std::move(cue));
    }
    bool setCuePair(int pair) override {
        std::lock_guard<std::mutex> l(mutex_);
        cuePair_ = pair;
        return inner_->setCuePair(pair);
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(mutex_);
        Info i = inner_->info();
        i.picked = picked_;
        for (System s : linux_audio::available()) i.systems.push_back({linux_audio::prefix(s), linux_audio::name(s)});
        i.system = linux_audio::prefix(system_);
        return i;
    }
    long overloads() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return before_ + inner_->overloads();
    }
    int infoVersion() const override {
        std::lock_guard<std::mutex> l(mutex_);
        return moves_ * 100000 + inner_->infoVersion();
    }
    double hostRate() const override { return 1e9; }  // steady clock ns, every system
    void setEvents(Events events) override {
        std::lock_guard<std::mutex> l(mutex_);
        events_ = events;
        inner_->setEvents(std::move(events));
    }

private:
    // Under mutex_: the new system's output, set up as the old one was, then started if the old one ran.
    bool move(System to) {
        std::string why;
        auto next = makeFor(to, rate_, why);
        if (!next) {
            std::fprintf(stderr, "Togeda: %s won't play (%s)\n", linux_audio::name(to), why.c_str());
            return false;
        }
        if (buffer_) next->setBuffer(buffer_);
        if (cue_) next->setCue(cue_);
        if (events_) next->setEvents(events_);
        if (cuePair_) next->setCuePair(cuePair_);
        const bool was = running_;
        inner_->stop();
        if (was) {
            std::string error;
            if (!next->start(render_, error)) {
                std::fprintf(stderr, "Togeda: %s won't play (%s)\n", linux_audio::name(to), error.c_str());
                std::string again;
                inner_->start(render_, again);
                return false;
            }
        }
        before_ += inner_->overloads();
        inner_ = std::move(next);
        system_ = to;
        linux_audio::setCurrent(to);
        ++moves_;
        return true;
    }

    std::unique_ptr<NativeOut> inner_;
    System system_;
    const int rate_;
    mutable std::mutex mutex_;
    Render render_;
    Cue cue_;
    Events events_;
    std::string picked_;
    int buffer_ = 0, cuePair_ = 0, moves_ = 0;
    long before_ = 0;
    bool running_ = false;
};

}  // namespace

std::unique_ptr<NativeOut> makeLinuxOut(int rate, std::string& why) {
    if (const char* env = std::getenv("TOGEDA_OUT_DEVICE"); env && std::strcmp(env, "none") == 0) {
        why = "TOGEDA_OUT_DEVICE=none";
        return nullptr;
    }
    System first = linux_audio::preferred();
    auto inner = makeFor(first, rate, why);
    if (!inner && first != System::Alsa) {  // PipeWire or JACK not here after all: ALSA
        first = System::Alsa;
        inner = makeAlsaOut(rate, why);
    }
    if (!inner) return nullptr;
    return std::make_unique<LinuxOut>(std::move(inner), first, rate);
}

}  // namespace bridge
