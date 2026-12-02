// Shared bits of the native engine tests added for the release-notes recs (stuck notes, dropouts at 64 frames,
// Engine Rates, export edges, device loss): expect(), waiting for the engine's loader, plug-in slots, and a
// recording instrument that logs every MIDI message it gets and what it holds.
#pragma once

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Chain.h"
#include "Host.h"
#include "NativeEngine.h"

namespace ntest {

inline int bad = 0;
inline void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    std::fflush(stdout);
    if (!ok) bad++;
}
inline int finish() {
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}

inline void sleepMs(int ms) { std::this_thread::sleep_for(std::chrono::milliseconds(ms)); }

// Waits until the engine holds `n` decoded files (its loader runs on threads of its own).
inline bool waitHeld(bridge::NativeEngine& e, std::size_t n, int ms = 4000) {
    for (int i = 0; i < ms / 5; ++i) {
        if (e.held() >= n) return true;
        sleepMs(5);
    }
    return e.held() >= n;
}

inline std::shared_ptr<bridge::Slot> slotOf(std::shared_ptr<bridge::Plugin> p, const std::string& id) {
    auto s = std::make_shared<bridge::Slot>();
    s->key = id;
    s->pluginId = id;
    s->name = id;
    s->plugin = std::move(p);
    return s;
}

inline std::shared_ptr<bridge::Plugin> testPlugin(const std::string& id, double rate) {
    static auto host = bridge::makeTestHost();
    std::shared_ptr<bridge::Plugin> got;
    host->create(id, rate, 4096, [&](std::unique_ptr<bridge::Plugin> p, std::string) { got = std::move(p); });
    return got;
}

// An instrument that writes down every note on and off it gets (and every reset: a new epoch lets go of all) and
// plays a square per held note, so the audio shows where notes landed. Holding is counted per pitch: a second note
// on of a held pitch is a stack, as most synths voice it.
class Recorder final : public bridge::Plugin {
public:
    struct Msg {
        int64_t at;  // the timeline frame (block start + frame)
        uint8_t status, pitch;
    };
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    bool instrument() const override { return true; }
    void reset() override {
        std::lock_guard<std::mutex> l(m_);
        std::fill(std::begin(held_), std::end(held_), 0);
        log_.push_back({-1, 0xFF, 0});
        ++resets_;
    }
    void midi(const bridge::MidiEvent* e, int n) override { ev_ = e, nev_ = n; }
    bool process(float* left, float* right, int frames, const bridge::BlockTime& t) override {
        std::lock_guard<std::mutex> l(m_);
        int e = 0;
        for (int i = 0; i < frames; ++i) {
            for (; e < nev_ && ev_[e].frame <= i; ++e) {
                const int kind = ev_[e].status & 0xF0, key = ev_[e].data1 & 0x7F;
                if (kind == 0xB0 && (ev_[e].data1 == 123 || ev_[e].data1 == 120)) {  // All Notes Off / All Sound Off
                    std::fill(std::begin(held_), std::end(held_), 0);
                    log_.push_back({int64_t(t.sample) + i, 0xB0, uint8_t(ev_[e].data1)});
                    continue;
                }
                if (kind != 0x90 && kind != 0x80) continue;
                const bool on = kind == 0x90 && ev_[e].data2 > 0;
                log_.push_back({int64_t(t.sample) + i, uint8_t(on ? 0x90 : 0x80), uint8_t(key)});
                if (on) { if (held_[key] > 0) ++stacks_; ++held_[key], ++ons_; }
                else if (held_[key] > 0) --held_[key];
                else ++strayOffs_;
            }
            float v = 0;
            for (int k = 0; k < 128; ++k)
                if (held_[k] > 0) v += (int64_t(t.sample + i) / 50) % 2 ? 0.05f : -0.05f;
            left[i] = right[i] = v;
        }
        nev_ = 0;
        ++blocks_;
        return true;
    }
    std::vector<bridge::ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

    int heldCount() {
        std::lock_guard<std::mutex> l(m_);
        int n = 0;
        for (int k : held_) n += k;
        return n;
    }
    std::vector<int> heldPitches() {
        std::lock_guard<std::mutex> l(m_);
        std::vector<int> p;
        for (int k = 0; k < 128; ++k)
            if (held_[k]) p.push_back(k);
        return p;
    }
    std::vector<Msg> log() {
        std::lock_guard<std::mutex> l(m_);
        return log_;
    }
    long ons() const { return ons_; }
    long strayOffs() const { return strayOffs_; }
    long stacks() const { return stacks_; }  // a note on of a pitch already held
    long blocks() const { return blocks_; }
    long resets() const { return resets_; }

private:
    std::mutex m_;  // the test reads while the chain's thread plays
    int held_[128] = {};
    std::vector<Msg> log_;
    std::atomic<long> ons_{0}, stacks_{0}, strayOffs_{0}, blocks_{0}, resets_{0};
    const bridge::MidiEvent* ev_ = nullptr;
    int nev_ = 0;
};

}  // namespace ntest
