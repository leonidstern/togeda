#include <algorithm>
#include <atomic>
#include <chrono>
#include <thread>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <vector>

#include "Host.h"

namespace bridge {

namespace {

class TestPlugin final : public Plugin {
public:
    TestPlugin(bool delay, int maxFrames) : delay_(delay) {
        for (auto& b : buf_) b.assign(size_t(kMaxDelay + maxFrames), 0.0f);
    }
    int latency() override { return delay_ ? (long_.load() ? 2000 : 1000) : 0; }
    double tailSeconds() override { return 0; }
    void reset() override {
        for (auto& b : buf_) std::fill(b.begin(), b.end(), 0.0f);
        w_ = 0;
    }
    bool process(float* left, float* right, int frames, const BlockTime&) override {
        burn(frames);
        crashes();
        if (breaks()) {
            std::snprintf(failure_, sizeof failure_, "error -66745 from its render (test)");
            for (int i = 0; i < frames; ++i) left[i] = right[i] = 0.5f;  // garbage the chain must not pass on
            return false;
        }
        const float g = gain_.load() * 2.0f;
        if (!delay_) {
            for (int i = 0; i < frames; ++i) left[i] *= g, right[i] *= g;
            return true;
        }
        const int d = latency();
        const size_t n = buf_[0].size();
        float* ch[2] = {left, right};
        for (int c = 0; c < 2; ++c) {
            size_t w = w_;
            for (int i = 0; i < frames; ++i) {
                buf_[c][w] = ch[c][i];
                ch[c][i] = g * buf_[c][(w + n - size_t(d)) % n];
                w = (w + 1) % n;
            }
        }
        w_ = (w_ + size_t(frames)) % n;
        return true;
    }
    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out;
        ParamInfo p;
        p.index = 0;
        p.id = "gain";
        p.name = "Gain";
        paramValue(0, p.value, p.text);
        out.push_back(p);
        if (delay_) {
            ParamInfo l;
            l.index = 1;
            l.id = "latency";
            l.name = "Latency";
            l.steps = 2;
            paramValue(1, l.value, l.text);
            out.push_back(l);
        }
        return out;
    }
    void setParam(int index, float v) override {
        if (index == 0) gain_ = v;
        if (index == 1 && delay_) {
            const bool was = long_.exchange(v >= 0.5f);
            if (was != long_.load() && onLatencyChanged) onLatencyChanged();
        }
        if (onParamChanged) onParamChanged(index);
    }
    bool paramValue(int index, float& v, std::string& text) override {
        if (index == 0) {
            v = gain_;
            text = std::to_string(gain_.load() * 2.0f).substr(0, 4) + "x";
            return true;
        }
        if (index == 1 && delay_) {
            v = long_ ? 1.0f : 0.0f;
            text = long_ ? "2000" : "1000";
            return true;
        }
        return false;
    }
    std::vector<uint8_t> state() override {
        std::vector<uint8_t> s(5);
        const float g = gain_;
        std::memcpy(s.data(), &g, 4);
        s[4] = long_ ? 1 : 0;
        return s;
    }
    bool setState(const std::vector<uint8_t>& s) override {
        // DAW_BRIDGE_TEST_STATE_MS=n: restoring settings takes n ms, as an instrument
        // loading its samples does (tests: a project opens with the window answering).
        static const int slow = [] { const char* v = std::getenv("DAW_BRIDGE_TEST_STATE_MS"); return v ? std::max(0, std::atoi(v)) : 0; }();
        if (slow) std::this_thread::sleep_for(std::chrono::milliseconds(slow));
        if (s.size() != 5) return false;
        float g;
        std::memcpy(&g, s.data(), 4);
        gain_ = g;
        long_ = s[4] != 0;
        return true;
    }
    // Test Gain meters its cut as gain reduction (dB), like a compressor.
    bool meter(float& raw) override {
        if (delay_) return false;
        raw = std::min(0.0f, 20.0f * std::log10(std::max(gain_.load() * 2.0f, 1e-6f)));
        return true;
    }
    // Two presets of its own: Gain at 1x ("Unity") and 0.5x ("Half").
    std::vector<PresetInfo> presets() override { return {{"Unity", "", false}, {"Half", "", false}}; }
    bool loadPreset(int index) override {
        if (index < 0 || index > 1) return false;
        gain_ = index == 0 ? 0.5f : 0.25f;
        if (onParamChanged) onParamChanged(0);
        return true;
    }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

private:
    static constexpr int kMaxDelay = 2000;
    bool delay_;
    std::atomic<float> gain_{0.5f};
    // DAW_BRIDGE_TEST_LOAD=n: n dependent multiply-adds per sample, so the
    // bench (tests/bridge-bench.mjs) has plug-ins that take real CPU time.
    static int load() {
        static const int n = [] { const char* v = std::getenv("DAW_BRIDGE_TEST_LOAD"); return v ? std::max(0, std::atoi(v)) : 0; }();
        return n;
    }
    void burn(int frames) {
        const int n = load();
        if (!n) return;
        float acc = sink_;
        for (int i = 0; i < frames * n; ++i) acc = acc * 0.999999f + 1e-7f;
        sink_ = acc;
    }
    float sink_ = 0;
    // DAW_BRIDGE_TEST_BREAK=n: the first Test Delay to process n blocks fails
    // every block from then on (tests of a plug-in that stops working); one
    // made later, by Reload, works. "n+": every Test Delay does.
    bool breaks() {
        static const char* v = std::getenv("DAW_BRIDGE_TEST_BREAK");
        static const int after = v ? std::atoi(v) : 0;
        static const bool every = v && std::strchr(v, '+');
        static std::atomic<bool> claimed{false};  // the one-shot failure is taken once, by whoever gets there first
        if (!after || !delay_) return false;
        if (broken_) return true;  // this instance (not an address a later one may reuse) keeps failing
        if (++blocks_ < after) return false;
        if (every) return true;
        bool none = false;
        return broken_ = claimed.compare_exchange_strong(none, true);
    }
    // DAW_BRIDGE_TEST_CRASH=n[:file]: a Test Delay that processes n blocks
    // takes its whole process down (tests of plug-ins in their own process:
    // the helper dies, the bridge and the song go on). With a file, only
    // while the file isn't there (it's made first), so Reload's new one works.
    void crashes() {
        static const char* v = std::getenv("DAW_BRIDGE_TEST_CRASH");
        static const int after = v ? std::atoi(v) : 0;
        if (!after || !delay_ || ++crashBlocks_ != after) return;
        const char* colon = std::strchr(v, ':');
        if (colon) {
            if (FILE* f = std::fopen(colon + 1, "r")) return (void)std::fclose(f);
            if (FILE* f = std::fopen(colon + 1, "w")) std::fclose(f);
        }
        std::abort();
    }
    int crashBlocks_ = 0;
    int blocks_ = 0;
    bool broken_ = false;
    std::atomic<bool> long_{false};
    std::vector<float> buf_[2];
    size_t w_ = 0;
};

// A test instrument (Leo 2026-11-28, instruments on MIDI tracks): a square wave per held note, at the note's
// pitch, full on its note-on frame and off on its note-off frame, so tests can find where notes landed.
class TestSynth final : public Plugin {
public:
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {
        std::fill(std::begin(on_), std::end(on_), 0.0);
        std::fill(std::begin(kept_), std::end(kept_), false);
        volume_ = 1.0f, bend_ = 0.0, sustain_ = false;
    }
    bool instrument() const override { return true; }
    void midi(const MidiEvent* e, int n) override { ev_ = e, nev_ = n; }
    bool process(float* left, float* right, int frames, const BlockTime& t) override {
        // DAW_BRIDGE_TEST_PAUSE=file: blocks wait while the file is there (tests of blocks that come back late).
        static const char* pause = std::getenv("DAW_BRIDGE_TEST_PAUSE");
        while (pause)
            if (FILE* f = std::fopen(pause, "r")) std::fclose(f), std::this_thread::sleep_for(std::chrono::milliseconds(1));
            else break;
        int e = 0;
        for (int i = 0; i < frames; ++i) {
            for (; e < nev_ && ev_[e].frame <= i; ++e) {
                const int kind = ev_[e].status & 0xF0, key = ev_[e].data1 & 0x7F;
                if (kind == 0xB0 && key == 7) { volume_ = float(ev_[e].data2 & 0x7F) / 127.0f; continue; }  // CC7 Volume
                if (kind == 0xB0 && key == 64) {  // CC64 Sustain: notes let go of while it's down end when it's up
                    sustain_ = (ev_[e].data2 & 0x7F) >= 64;
                    if (!sustain_)
                        for (int k = 0; k < 128; ++k)
                            if (kept_[k]) on_[k] = 0, kept_[k] = false;
                    continue;
                }
                if (kind == 0x80 || (kind == 0x90 && ev_[e].data2 == 0)) {
                    if (sustain_ && on_[key] > 0) { kept_[key] = true; continue; }
                }
                if (kind == 0xE0) { bend_ = (double((ev_[e].data2 & 0x7F) << 7 | key) - 8192.0) / 8192.0 * 2.0; continue; }  // ±2 semitones
                if (kind != 0x90 && kind != 0x80) continue;
                on_[key] = kind == 0x90 && ev_[e].data2 > 0 ? std::pow(2.0, (key - 69) / 12.0) * 440.0 / t.rate : 0.0;
                if (on_[key] > 0) ph_[key] = 0, kept_[key] = false;  // played again: the pedal no longer ends it
            }
            float v = 0;
            const double bend = std::pow(2.0, bend_ / 12.0);
            for (int k = 0; k < 128; ++k)
                if (on_[k] > 0) { v += ph_[k] < 0.5 ? 0.25f : -0.25f; ph_[k] = std::fmod(ph_[k] + on_[k] * bend, 1.0); }
            left[i] = right[i] = v * volume_;
        }
        nev_ = 0;
        return true;
    }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

private:
    double on_[128] = {}, ph_[128] = {}, bend_ = 0.0;  // bend in semitones
    bool kept_[128] = {}, sustain_ = false;            // notes the sustain pedal keeps on
    float volume_ = 1.0f;
    const MidiEvent* ev_ = nullptr;
    int nev_ = 0;
};

class TestHost final : public Host {
public:
    std::string format() const override { return "Test"; }
    std::vector<PluginDesc> list(const std::atomic<bool>&) override {
        return {{"Test:Bridge:Delay:1", "Test", "Test Delay", "DAW Bridge", "1.0", "Effect"},
                {"Test:Bridge:Gain:1", "Test", "Test Gain", "DAW Bridge", "1.0", "Effect"},
                {"Test:Bridge:Synth:1", "Test", "Test Synth", "DAW Bridge", "1.0", "Instrument"}};
    }
    void create(const std::string& id, double, int maxFrames,
                std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        if (id == "Test:Bridge:Delay:1") return done(std::make_unique<TestPlugin>(true, maxFrames), {});
        if (id == "Test:Bridge:Gain:1") return done(std::make_unique<TestPlugin>(false, maxFrames), {});
        if (id == "Test:Bridge:Synth:1") return done(std::make_unique<TestSynth>(), {});
        done(nullptr, "no such test plug-in");
    }
};

}  // namespace

std::unique_ptr<Host> makeTestHost() { return std::make_unique<TestHost>(); }

}  // namespace bridge
