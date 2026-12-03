// The Linux sound output for Native playback (NativeOut.h), on ALSA (libasound). "default" on a desktop goes to
// PipeWire or PulseAudio through their ALSA plug-ins; a picked device (setDevice) is any ALSA playback name
// (hw:1,0, plughw:..., a PipeWire or PulseAudio sink's own PCM). Stereo at the engine's rate, float when the
// device takes it, else 16-bit; ALSA's plug layer converts the rate when the device can't run at the engine's.
//
// One thread of ours plays: it renders a period, writes it and blocks in snd_pcm_writei until ALSA has room, so
// the device's clock paces it, as Core Audio's I/O thread is paced on a Mac. It runs in a real-time work interval
// of its own (Realtime.h) and publishes it as the device's (AudioPriority.h), like the null clock.
//
// Built only when CMake finds ALSA (TOGEDA_ALSA); without it Linux keeps the null clock.
#include "NativeOut.h"

#include <alsa/asoundlib.h>
#include <time.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "AudioPriority.h"
#include "Realtime.h"

namespace bridge {

namespace {

uint64_t monotonicNs() {
    timespec ts{};
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return uint64_t(ts.tv_sec) * 1000000000ull + uint64_t(ts.tv_nsec);
}

// ALSA prints its own errors to stderr (a missing card, the pulse plug-in with no server): ours say it once.
void quietAlsa(const char*, int, const char*, int, const char*, ...) {}

// The playback devices ALSA names ("pcm" hints with no IOID or IOID Output), "default" first. The null device
// and ALSA's own plumbing names are left out.
std::vector<NativeOut::Device> alsaOutputs() {
    std::vector<NativeOut::Device> out;
    void** hints = nullptr;
    if (snd_device_name_hint(-1, "pcm", &hints) < 0 || !hints) return out;
    for (void** h = hints; *h; ++h) {
        char* name = snd_device_name_get_hint(*h, "NAME");
        char* desc = snd_device_name_get_hint(*h, "DESC");
        char* io = snd_device_name_get_hint(*h, "IOID");
        const bool output = !io || std::string(io) == "Output";
        if (name && output && std::string(name) != "null") {
            std::string d = desc ? desc : name;
            if (const auto nl = d.find('\n'); nl != std::string::npos) d = d.substr(0, nl) + " (" + d.substr(nl + 1) + ")";
            NativeOut::Device dev{name, d};
            if (dev.uid == "default") out.insert(out.begin(), dev);
            else out.push_back(dev);
        }
        free(name);
        free(desc);
        free(io);
    }
    snd_device_name_free_hint(hints);
    return out;
}

class AlsaOut : public NativeOut {
public:
    explicit AlsaOut(int rate) : rate_(rate) {
        info_.rate = rate;
        info_.devices = alsaOutputs();  // the Audio menu lists them before Native starts
    }
    ~AlsaOut() override { stop(); }

    // Does ALSA's output open at all here (a sound server or card)? make() asks before choosing this output.
    static bool opens(const std::string& name) {
        snd_lib_error_set_handler(&quietAlsa);
        snd_pcm_t* pcm = nullptr;
        if (snd_pcm_open(&pcm, name.c_str(), SND_PCM_STREAM_PLAYBACK, SND_PCM_NONBLOCK) < 0) return false;
        snd_pcm_close(pcm);
        return true;
    }

    bool start(Render render, std::string& error) override {
        stop();
        std::lock_guard<std::mutex> l(mutex_);
        render_ = std::move(render);
        overloads_ = 0;
        if (open(error, false)) return true;
        if (pin_.empty()) return false;
        pin_.clear();  // a picked device that is gone: the default output meanwhile
        return open(error, false);
    }
    void stop() override {
        std::lock_guard<std::mutex> l(mutex_);
        close();
    }
    void setBuffer(int frames) override {
        std::lock_guard<std::mutex> l(mutex_);
        want_ = frames;
        if (!run_) return;
        std::string error;
        reopen(error);
    }
    bool setDevice(const std::string& uid) override {
        std::lock_guard<std::mutex> l(mutex_);
        if (uid == pin_ && (run_ || !render_)) return true;
        pin_ = uid;
        if (!render_) return true;  // not started: start() opens it
        std::string error;
        if (reopen(error)) return true;
        if (pin_.empty()) return false;
        pin_.clear();  // the device refused: back to the default output
        return reopen(error);
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(infoMutex_);
        Info i = info_;
        i.deviceMs = deviceMs_.load(std::memory_order_relaxed);
        return i;
    }
    long overloads() const override { return overloads_.load(std::memory_order_relaxed); }
    int infoVersion() const override { return version_.load(std::memory_order_relaxed); }
    double hostRate() const override { return 1e9; }  // CLOCK_MONOTONIC nanoseconds
    void setEvents(Events events) override {
        std::lock_guard<std::mutex> l(eventsMutex_);
        events_ = std::move(events);
    }

private:
    static constexpr int kMin = 32, kMax = 4096;

    // Under mutex_: out quietly, the device opens again with what's asked now, back in.
    bool reopen(std::string& error) {
        if (run_) {
            target_ = 0.0f;
            for (int i = 0; i < 100 && gain_.load() > 0.0f; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        close();
        return open(error, true);
    }

    // Under mutex_: opens the device, sets it up and starts the thread. `fadeIn`: start from silence.
    bool open(std::string& error, bool fadeIn) {
        snd_lib_error_set_handler(&quietAlsa);
        const std::string name = pin_.empty() ? "default" : pin_;
        snd_pcm_t* pcm = nullptr;
        int err = snd_pcm_open(&pcm, name.c_str(), SND_PCM_STREAM_PLAYBACK, 0);
        if (err < 0) {
            error = "the output " + name + " didn't open (" + snd_strerror(err) + ")";
            return false;
        }
        snd_pcm_hw_params_t* hw = nullptr;
        snd_pcm_hw_params_alloca(&hw);
        snd_pcm_hw_params_any(pcm, hw);
        snd_pcm_hw_params_set_rate_resample(pcm, hw, 1);
        bool ok = snd_pcm_hw_params_set_access(pcm, hw, SND_PCM_ACCESS_RW_INTERLEAVED) == 0;
        float_ = snd_pcm_hw_params_set_format(pcm, hw, SND_PCM_FORMAT_FLOAT_LE) == 0;
        if (!float_) ok = ok && snd_pcm_hw_params_set_format(pcm, hw, SND_PCM_FORMAT_S16_LE) == 0;
        ok = ok && snd_pcm_hw_params_set_channels(pcm, hw, 2) == 0;
        unsigned rate = unsigned(rate_);
        ok = ok && snd_pcm_hw_params_set_rate_near(pcm, hw, &rate, nullptr) == 0;
        if (!ok) {
            snd_pcm_close(pcm);
            error = "the output " + name + " refused stereo at the engine's rate";
            return false;
        }
        snd_pcm_uframes_t lo = 0, hi = 0;
        int dir = 0;
        snd_pcm_hw_params_get_period_size_min(hw, &lo, &dir);
        snd_pcm_hw_params_get_period_size_max(hw, &hi, &dir);
        const int min = std::max(kMin, int(lo)), max = std::max(min, std::min(kMax, int(hi)));
        snd_pcm_uframes_t period = snd_pcm_uframes_t(std::clamp(want_ > 0 ? want_ : kDefaultBuffer, min, max));
        snd_pcm_hw_params_set_period_size_near(pcm, hw, &period, &dir);
        snd_pcm_uframes_t buffer = period * 3;  // one playing, two queued: room for a late wake-up
        snd_pcm_hw_params_set_buffer_size_near(pcm, hw, &buffer);
        if ((err = snd_pcm_hw_params(pcm, hw)) < 0) {
            snd_pcm_close(pcm);
            error = "the output " + name + " didn't start (" + snd_strerror(err) + ")";
            return false;
        }
        snd_pcm_hw_params_get_period_size(hw, &period, &dir);
        snd_pcm_hw_params_get_buffer_size(hw, &buffer);
        snd_pcm_sw_params_t* sw = nullptr;
        snd_pcm_sw_params_alloca(&sw);
        snd_pcm_sw_params_current(pcm, sw);
        snd_pcm_sw_params_set_start_threshold(pcm, sw, buffer);  // starts once the queue is full (as aplay)
        snd_pcm_sw_params_set_avail_min(pcm, sw, period);
        snd_pcm_sw_params(pcm, sw);
        snd_pcm_prepare(pcm);

        pcm_ = pcm;
        period_ = int(period);
        buffer_ = int(buffer);
        {
            Info i;
            i.buffer = period_;
            i.min = min, i.max = max;
            i.rate = rate;
            snd_pcm_info_t* pi = nullptr;
            snd_pcm_info_alloca(&pi);
            std::string device = name;
            if (snd_pcm_info(pcm, pi) == 0 && snd_pcm_info_get_name(pi) && *snd_pcm_info_get_name(pi))
                device = snd_pcm_info_get_name(pi);
            i.devices = alsaOutputs();
            for (const auto& d : i.devices)
                if (d.uid == name) device = d.name;
            i.device = device;
            i.uid = name;
            i.picked = pin_;
            std::lock_guard<std::mutex> il(infoMutex_);
            info_ = i;
        }
        deviceMs_ = 1000.0 * double(buffer_ - period_) / double(rate);
        version_.fetch_add(1, std::memory_order_relaxed);
        gain_ = fadeIn ? 0.0f : 1.0f;
        target_ = 1.0f;
        run_ = true;
        thread_ = std::thread([this] { play(); });
        return true;
    }

    // Under mutex_: the thread ends and the device closes.
    void close() {
        run_ = false;
        if (thread_.joinable()) thread_.join();
        if (pcm_) {
            snd_pcm_drop(pcm_);
            snd_pcm_close(pcm_);
            pcm_ = nullptr;
        }
    }

    void tell(Event e) {
        Events events;
        {
            std::lock_guard<std::mutex> l(eventsMutex_);
            events = events_;
        }
        if (events) events(e);
    }

    // The output's thread: render a period, write it; ALSA blocks until it has room.
    void play() {
        RealtimeThread rt{double(rate_)};
        const int frames = period_;
        rt.begin(frames);
        rt.end();
        audio_priority::setDevice(rt.workgroup(), double(frames) / rate_);
        const size_t n = static_cast<size_t>(frames);
        std::vector<float> l(n), r(n), fl(n * 2);
        std::vector<int16_t> s16(float_ ? 0 : n * 2);
        // The queue starts with all but a period of silence: the first rendered period fills it and the device
        // starts (start_threshold), so the next ones have their time.
        for (int queued = 0; queued + frames <= buffer_ - frames;) {
            const snd_pcm_sframes_t wrote = float_ ? snd_pcm_writei(pcm_, fl.data(), snd_pcm_uframes_t(frames))
                                                   : snd_pcm_writei(pcm_, s16.data(), snd_pcm_uframes_t(frames));
            if (wrote <= 0) break;
            queued += int(wrote);
        }
        bool lost = false;
        auto lastDelay = std::chrono::steady_clock::now();
        while (run_) {
            if (lost) {  // the device went away: try it again twice a second, the engine waits where it was
                std::this_thread::sleep_for(std::chrono::milliseconds(500));
                if (!run_) break;
                if (snd_pcm_prepare(pcm_) == 0) {
                    lost = false;
                    tell(Event::Back);
                }
                continue;
            }
            // When this period's first frame is heard: now plus what ALSA still holds before it.
            snd_pcm_sframes_t delay = 0;
            if (snd_pcm_delay(pcm_, &delay) < 0) delay = 0;
            const uint64_t host = monotonicNs() + uint64_t(std::max<snd_pcm_sframes_t>(0, delay)) * 1000000000ull / uint64_t(rate_);
            if (const auto now = std::chrono::steady_clock::now(); now - lastDelay > std::chrono::seconds(1) && delay > 0) {
                lastDelay = now;
                deviceMs_.store(1000.0 * double(std::max<snd_pcm_sframes_t>(0, delay - frames)) / rate_, std::memory_order_relaxed);
            }
            rt.begin(frames);
            render_(l.data(), r.data(), frames, host);
            float g = gain_.load(std::memory_order_relaxed);
            const float to = target_.load(std::memory_order_relaxed);
            const float step = 1.0f / 128.0f;  // a fade of 2.7 ms at 48 kHz around a change, as the Mac's
            for (int i = 0; i < frames; ++i) {
                if (g != to) g = to > g ? std::min(to, g + step) : std::max(to, g - step);
                fl[size_t(2 * i)] = l[size_t(i)] * g;
                fl[size_t(2 * i + 1)] = r[size_t(i)] * g;
            }
            gain_.store(g, std::memory_order_relaxed);
            if (!float_)
                for (size_t i = 0; i < fl.size(); ++i) s16[i] = int16_t(std::lrintf(std::clamp(fl[i], -1.0f, 1.0f) * 32767.0f));
            rt.end();
            for (int done = 0; done < frames && run_;) {
                const snd_pcm_uframes_t left = snd_pcm_uframes_t(frames - done);
                const snd_pcm_sframes_t n = float_ ? snd_pcm_writei(pcm_, fl.data() + 2 * done, left)
                                                   : snd_pcm_writei(pcm_, s16.data() + 2 * done, left);
                if (n >= 0) {
                    done += int(n);
                    continue;
                }
                if (n == -EAGAIN) continue;
                if (n == -EPIPE) overloads_.fetch_add(1, std::memory_order_relaxed);  // an underrun: we were late
                if (snd_pcm_recover(pcm_, int(n), 1) < 0) {
                    lost = true;
                    tell(Event::Lost);
                    break;
                }
                if (n == -ESTRPIPE) continue;  // resumed after a suspend
            }
        }
        audio_priority::clearDevice();
    }

    const int rate_;
    std::mutex mutex_;  // start, stop, setBuffer, setDevice
    Render render_;
    std::string pin_;  // setDevice's ALSA name; "" plays "default"
    int want_ = 0;     // 0: kDefaultBuffer until asked
    snd_pcm_t* pcm_ = nullptr;
    int period_ = 0, buffer_ = 0;
    bool float_ = true;
    std::thread thread_;
    std::atomic<bool> run_{false};
    std::atomic<float> gain_{1.0f}, target_{1.0f};
    std::atomic<long> overloads_{0};
    std::atomic<int> version_{0};
    std::atomic<double> deviceMs_{0};
    mutable std::mutex infoMutex_;
    Info info_;
    std::mutex eventsMutex_;
    Events events_;
};

}  // namespace

// NativeOut::make on Linux: ALSA's output when "default" opens, else nullptr and the null clock plays (CI and cloud
// machines with no sound server or card).
std::unique_ptr<NativeOut> makeAlsaOut(int rate) {
    if (!AlsaOut::opens("default")) return nullptr;
    return std::make_unique<AlsaOut>(rate);
}

}  // namespace bridge
