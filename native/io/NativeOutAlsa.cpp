// Sound on Linux (Leo 2026-12-03, "need sound on linux for our tests"): the native engine plays through ALSA, which
// also reaches PipeWire and PulseAudio through their ALSA plug-ins. libasound is opened at run time (dlopen), so the
// build needs no ALSA headers and a computer without it (CI, containers) gets the null clock instead.
//
// TOGEDA_OUT_DEVICE: the ALSA device ("default" unless set, or "pulse", "hw:1", ...); "none" keeps the null clock even
// with a sound card.
#include <algorithm>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <thread>
#include <type_traits>
#include <vector>

#include "AlsaLib.h"
#include "AudioPriority.h"
#include "NativeOut.h"
#include "Realtime.h"

namespace bridge {

namespace {

using alsa::Lib;
using Alsa = alsa::Lib;

// Interleaved float at the engine's rate (ALSA resamples when the device can't run at it), two periods of the
// Buffer Size. The thread writes a period at a time and ALSA's blocking write keeps it on the device's clock.
class AlsaOut : public NativeOut {
public:
    AlsaOut(const Alsa& alsa, std::string device, int rate) : a_(alsa), device_(std::move(device)), rate_(rate) {}
    ~AlsaOut() override { stop(); }

    // Whether the device opens now (make() falls back to the null clock when it doesn't), and how many channels it
    // takes (8, 4 or 2: Cue Out's pairs).
    bool probe(std::string& error) {
        alsa::Pcm* pcm = nullptr;
        if (int e = a_.pcmOpen(&pcm, device_.c_str(), Alsa::kPlayback, 0); e < 0) {
            error = device_ + ": " + a_.strerror(e);
            return false;
        }
        a_.pcmClose(pcm);
        for (int ch : {8, 4}) {
            if (a_.pcmOpen(&pcm, device_.c_str(), Alsa::kPlayback, 0) < 0) break;
            const bool ok = a_.pcmSetParams(pcm, Alsa::kFloatLE, Alsa::kInterleaved, unsigned(ch), unsigned(rate_), 1, 50000) >= 0;
            a_.pcmClose(pcm);
            if (ok) {
                channels_ = ch;
                break;
            }
        }
        return true;
    }
    void setCue(Cue cue) override { cue_ = std::move(cue); }  // before start()
    bool setCuePair(int pair) override {  // the thread reopens with the channels it needs
        const bool ok = pair >= 0 && 2 * pair + 2 <= channels_;
        cueWant_ = ok ? pair : 0;
        return ok;
    }

    bool start(Render render, std::string& error) override {
        stop();
        overloads_ = 0;
        alsa::Pcm* pcm = nullptr;
        if (!open(pcm, error)) return false;
        run_ = true;
        thread_ = std::thread([this, pcm, render = std::move(render)]() mutable { loop(pcm, render); });
        return true;
    }
    void stop() override {
        run_ = false;
        if (thread_.joinable()) thread_.join();
    }
    void setBuffer(int frames) override { buffer_ = std::clamp(frames, kMin, kMax); }  // the thread reopens at it
    // Output Device: an ALSA device name from info().devices, or "" for the system's (TOGEDA_OUT_DEVICE, else
    // "default"). The thread moves to it; a picked device that won't open plays the system's until it does.
    bool setDevice(const std::string& uid) override {
        const bool ok = (!uid.empty() && opens(uid, true)) || opens(device_, true);
        {
            std::lock_guard<std::mutex> lock(infoMutex_);
            if (picked_ == uid) return ok;
            picked_ = uid;
            listedAt_ = {};  // list again: a device may have come or gone
        }
        deviceGen_.fetch_add(1);
        infoVersion_.fetch_add(1);
        return ok;
    }
    Info info() const override {
        std::lock_guard<std::mutex> lock(infoMutex_);
        Info i = info_;
        i.min = kMin, i.max = kMax;
        i.rate = rate_;
        i.uid = playing_.empty() ? device_ : playing_;
        i.picked = picked_;
        // The list opens each card to see it's there: at most every 3 s.
        const auto now = std::chrono::steady_clock::now();
        if (listedAt_ == std::chrono::steady_clock::time_point{} || now - listedAt_ > std::chrono::seconds(3)) {
            listed_.clear();
            for (const auto& d : alsa::pcmDevices(a_, false)) listed_.push_back({d.id, d.name});
            if (std::none_of(listed_.begin(), listed_.end(), [&](const Device& d) { return d.uid == device_; }))
                listed_.insert(listed_.begin(), {device_, device_});
            listedAt_ = now;
        }
        i.devices = listed_;
        i.device = i.uid;
        for (const auto& d : listed_)
            if (d.uid == i.uid) i.device = d.name;
        i.channels = channels_;
        if (!i.buffer) i.buffer = buffer_.load();
        return i;
    }
    long overloads() const override { return overloads_.load(std::memory_order_relaxed); }
    int infoVersion() const override { return infoVersion_.load(); }
    double hostRate() const override { return 1e9; }  // steady clock nanoseconds
    void setEvents(Events events) override {
        std::lock_guard<std::mutex> lock(eventsMutex_);
        events_ = std::move(events);
    }

private:
    static constexpr int kMin = 32, kMax = 4096;

    // busyOk: a device another program (or this output) holds counts as there.
    bool opens(const std::string& id, bool busyOk = false) const {
        alsa::Pcm* pcm = nullptr;
        if (const int e = a_.pcmOpen(&pcm, id.c_str(), Alsa::kPlayback, Alsa::kNonblock); e < 0) return busyOk && e == -EBUSY;
        a_.pcmClose(pcm);
        return true;
    }

    // The picked device, else the system's.
    bool open(alsa::Pcm*& pcm, std::string& error) {
        std::string picked;
        {
            std::lock_guard<std::mutex> lock(infoMutex_);
            picked = picked_;
        }
        openedGen_ = deviceGen_.load();
        if (!picked.empty() && picked != device_ && openOn(picked, pcm, error)) return true;
        return openOn(device_, pcm, error);
    }

    bool openOn(const std::string& device, alsa::Pcm*& pcm, std::string& error) {
        const int frames = buffer_.load();
        const int pair = cue_ ? cueWant_.load() : 0;
        const unsigned channels = pair > 0 ? unsigned(2 * pair + 2) : 2;
        if (int e = a_.pcmOpen(&pcm, device.c_str(), Alsa::kPlayback, 0); e < 0) {
            error = device + ": " + a_.strerror(e);
            return false;
        }
        const unsigned latencyUs = unsigned(2.0 * frames * 1e6 / rate_);
        if (int e = a_.pcmSetParams(pcm, Alsa::kFloatLE, Alsa::kInterleaved, channels, unsigned(rate_), 1, latencyUs); e < 0) {
            error = device + ": " + a_.strerror(e);
            a_.pcmClose(pcm);
            pcm = nullptr;
            return false;
        }
        unsigned long size = 0, period = 0;
        a_.pcmGetParams(pcm, &size, &period);
        if (!period) period = static_cast<unsigned long>(frames);
        {
            std::lock_guard<std::mutex> lock(infoMutex_);
            info_.buffer = int(period);
            info_.deviceMs = size > period ? 1000.0 * double(size - period) / rate_ : 0;
            info_.cuePair = pair;
            playing_ = device;
        }
        opened_ = frames;
        openedPair_ = pair;
        infoVersion_.fetch_add(1);
        return true;
    }

    void tell(Event e) {
        std::lock_guard<std::mutex> lock(eventsMutex_);
        if (events_) events_(e);
    }

    void loop(alsa::Pcm* pcm, Render& render) {
        RealtimeThread rt(rate_);
        int period = info().buffer;
        rt.begin(period);
        rt.end();
        audio_priority::setDevice(rt.workgroup(), double(period) / rate_);
        std::vector<float> l(kMax), r(kMax), cl(kMax), cr(kMax), lr(32 * kMax);
        bool lost = false;
        const int checkEvery = std::max(1, int(2.0 * rate_ / std::max(1, period)));  // about every 2 s
        int sinceCheck = 0;
        while (run_) {
            // A picked device that wasn't there when the output opened: back on it as soon as it opens.
            if (pcm && ++sinceCheck >= checkEvery) {
                sinceCheck = 0;
                std::string picked, playing;
                {
                    std::lock_guard<std::mutex> lock(infoMutex_);
                    picked = picked_, playing = playing_;
                }
                if (!picked.empty() && picked != playing && opens(picked)) deviceGen_.fetch_add(1);
            }
            if (!pcm || buffer_.load() != opened_ || (cue_ && cueWant_.load() != openedPair_) ||
                deviceGen_.load() != openedGen_) {  // gone, a new Buffer Size, Cue Out pair or device: (re)open
                // What's queued plays out first (a Buffer Size's worth at most), so a move skips nothing.
                if (pcm) a_.pcmDrain(pcm), a_.pcmClose(pcm), pcm = nullptr;
                std::string error;
                if (!open(pcm, error)) {
                    if (!lost) lost = true, tell(Event::Lost);
                    std::this_thread::sleep_for(std::chrono::milliseconds(500));
                    continue;
                }
                if (lost) lost = false, tell(Event::Back);
                period = info().buffer;
                audio_priority::setDevice(rt.workgroup(), double(period) / rate_);
            }
            const int n = std::min(period, kMax);
            long delay = 0;
            if (a_.pcmDelay(pcm, &delay) < 0) delay = 0;
            const auto now = std::chrono::steady_clock::now().time_since_epoch();
            const uint64_t host = uint64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(now).count()) +
                                  uint64_t(std::max(0L, delay)) * 1000000000ull / uint64_t(rate_);
            rt.begin(n);
            render(l.data(), r.data(), n, host);
            rt.end();
            // Interleaved: Main on 1/2, Cue Out on its pair, silence between.
            const int ch = openedPair_ > 0 ? 2 * openedPair_ + 2 : 2;
            if (ch > 2) {
                cue_(cl.data(), cr.data(), n);
                std::fill(lr.begin(), lr.begin() + size_t(ch) * size_t(n), 0.0f);
            }
            for (int i = 0; i < n; ++i) {
                lr[size_t(ch) * i] = l[i], lr[size_t(ch) * i + 1] = r[i];
                if (ch > 2) lr[size_t(ch) * i + ch - 2] = cl[i], lr[size_t(ch) * i + ch - 1] = cr[i];
            }
            for (int done = 0; done < n && run_;) {
                const long w = a_.pcmWritei(pcm, lr.data() + size_t(ch) * done, static_cast<unsigned long>(n - done));
                if (w >= 0) {
                    done += int(w);
                    continue;
                }
                if (w == -EPIPE) overloads_.fetch_add(1, std::memory_order_relaxed);  // ran dry: the engine was late
                if (a_.pcmRecover(pcm, int(w), 1) < 0) {  // unplugged, or the server went away
                    a_.pcmClose(pcm);
                    pcm = nullptr;
                    break;
                }
            }
        }
        if (pcm) a_.pcmDrop(pcm), a_.pcmClose(pcm);
        audio_priority::clearDevice();
    }

    const Alsa& a_;
    const std::string device_;
    const int rate_;
    std::atomic<int> buffer_{NativeOut::kDefaultBuffer};
    int opened_ = 0;  // the Buffer Size the device was opened at
    int openedPair_ = 0;  // the Cue Out pair it was opened with
    int channels_ = 2;    // what probe() found it takes
    Cue cue_;
    std::atomic<int> cueWant_{0};
    std::atomic<int> deviceGen_{0};  // bumped by setDevice and when a picked device comes back
    int openedGen_ = 0;
    std::string picked_, playing_;   // under infoMutex_
    mutable std::vector<Device> listed_;
    mutable std::chrono::steady_clock::time_point listedAt_;
    std::atomic<long> overloads_{0};
    std::atomic<int> infoVersion_{0};
    std::atomic<bool> run_{false};
    std::thread thread_;
    mutable std::mutex infoMutex_;
    Info info_;
    std::mutex eventsMutex_;
    Events events_;
};

}  // namespace

// The ALSA output, or nullptr (and why) when libasound isn't here, the device won't open or TOGEDA_OUT_DEVICE=none.
std::unique_ptr<NativeOut> makeAlsaOut(int rate, std::string& why) {
    const char* env = std::getenv("TOGEDA_OUT_DEVICE");
    const std::string device = env && *env ? env : "default";
    if (device == "none") {
        why = "TOGEDA_OUT_DEVICE=none";
        return nullptr;
    }
    const Alsa* alsa = alsa::lib();
    if (!alsa) {
        why = "no libasound.so.2";
        return nullptr;
    }
    auto out = std::make_unique<AlsaOut>(*alsa, device, rate);
    if (!out->probe(why)) return nullptr;
    return out;
}

}  // namespace bridge
