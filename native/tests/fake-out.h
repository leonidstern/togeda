// An output a test unplugs, plugs back in (with another buffer size), and puts to sleep: NativeOut's interface,
// pulling the engine in real time on a thread of its own like the null clock, with NativeOut::Event sent
// through setEvents as a real output would (Core Audio's device-alive and the Mac's sleep notices). While it is
// unplugged or asleep render isn't called, as Core Audio stops calling; when it wakes the host clock has
// not moved (mach time stops while a Mac sleeps). native-device-test drives it.
#pragma once

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "NativeOut.h"

namespace ntest {

class FakeOut final : public bridge::NativeOut {
public:
    explicit FakeOut(int rate, std::string name = "Fake Output") : rate_(rate), name_(std::move(name)) {}
    ~FakeOut() override { stop(); }

    bool start(Render render, std::string& error) override {
        stop();
        if (!render) return error = "nothing to render", false;
        render_ = std::move(render);
        running_ = true, up_ = true;
        thread_ = std::thread([this] { loop(); });
        return true;
    }
    void stop() override {
        {
            std::lock_guard<std::mutex> l(m_);
            running_ = false;
        }
        cv_.notify_all();
        if (thread_.joinable()) thread_.join();
    }
    void setBuffer(int frames) override {
        std::lock_guard<std::mutex> l(m_);
        buffer_ = std::clamp(frames, 16, 4096);
        ++version_;
    }
    Info info() const override {
        std::lock_guard<std::mutex> l(m_);
        Info i;
        i.buffer = buffer_, i.min = 16, i.max = 4096, i.rate = up_ ? rate_ : 0;
        i.device = up_ ? name_ : "";
        return i;
    }
    long overloads() const override { return 0; }
    int infoVersion() const override { return version_.load(); }
    double hostRate() const override { return 1e9; }
    void setEvents(Events e) override {
        std::lock_guard<std::mutex> l(m_);
        events_ = std::move(e);
    }

    // The test's hands. Each returns once the output's thread is out of render (unplug, sleep) or back in it.
    void unplug() { change(false, false, Event::Lost, 0, ""); }
    void plugIn(int buffer, const std::string& name) { change(true, false, Event::Back, buffer, name); }
    void sleep() { change(false, true, Event::Sleep, 0, ""); }
    void wake() { change(true, false, Event::Wake, 0, ""); }
    long cycles() const { return cycles_.load(); }

private:
    void change(bool up, bool asleep, Event ev, int buffer, const std::string& name) {
        Events tell;
        {
            std::unique_lock<std::mutex> l(m_);
            up_ = up, asleep_ = asleep;
            if (buffer > 0) buffer_ = buffer;
            if (!name.empty()) name_ = name;
            if (ev == Event::Wake) slept_ += std::chrono::steady_clock::now() - sleptAt_;
            if (ev == Event::Sleep) sleptAt_ = std::chrono::steady_clock::now();
            ++version_;
            tell = events_;
            // Wait for the thread to see it: out of render when going down, a cycle rendered when coming up.
            const long seen = ++asked_;
            cv_.notify_all();
            cv_.wait(l, [&] { return done_ >= seen || !running_; });
        }
        if (tell) tell(ev);
    }
    void loop() {
        std::vector<float> l(4096), r(4096);
        auto next = std::chrono::steady_clock::now();
        std::unique_lock<std::mutex> lk(m_);
        while (running_) {
            if (!up_ || asleep_) {
                done_ = asked_;
                cv_.notify_all();
                cv_.wait(lk, [&] { return !running_ || (up_ && !asleep_); });
                next = std::chrono::steady_clock::now();
                continue;
            }
            const int n = buffer_;
            // The host clock leaves the slept time out, as mach_absolute_time stops while a Mac sleeps.
            const uint64_t host = uint64_t(std::chrono::duration_cast<std::chrono::nanoseconds>(
                                               std::chrono::steady_clock::now().time_since_epoch() - slept_)
                                               .count());
            const long seen = asked_;
            lk.unlock();
            render_(l.data(), r.data(), n, host);
            cycles_.fetch_add(1);
            next += std::chrono::nanoseconds(int64_t(1e9 * n / rate_));
            std::this_thread::sleep_until(next);
            lk.lock();
            done_ = std::max(done_, seen);
            cv_.notify_all();
        }
        done_ = asked_;
        cv_.notify_all();
    }

    const int rate_;
    std::string name_;
    Render render_;
    Events events_;
    mutable std::mutex m_;
    std::condition_variable cv_;
    std::thread thread_;
    bool running_ = false, up_ = true, asleep_ = false;
    int buffer_ = bridge::NativeOut::kDefaultBuffer;
    long asked_ = 0, done_ = 0;
    std::chrono::steady_clock::time_point sleptAt_{};
    std::chrono::steady_clock::duration slept_{};
    std::atomic<int> version_{0};
    std::atomic<long> cycles_{0};
};

}  // namespace ntest
