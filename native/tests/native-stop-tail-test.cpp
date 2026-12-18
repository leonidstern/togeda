// Stop lets tails ring on (#850, Leo 2026-12-11 "do recs" 1 and 5): a note through an echo, Stop pressed after the
// note and before its echo; the echo is heard after Stop, the note itself is let go, and the tail ends. A Play cuts a
// tail still sounding. And Stop makes no click (#899): a synth's smooth sine, stopped while it sounds, never jumps
// from one sample to the next. And the tail rings on at the level heard (#921): under a track's volume automation,
// through a group and Main's plug-ins, and not at all for a muted or soloed-out track. Silent: render() is called by
// a thread here, nothing goes to a device.
//
//   native-stop-tail-test     about 25 s
#include <cmath>

#include "esn1.h"
#include "native-test-util.h"

using namespace bridge;
using ntest::expect;

namespace {

constexpr int kRate = 48000;

// Output = input exactly `seconds` later; reset clears the line (a delay plug-in's echo, no dry sound).
class Echo final : public Plugin {
public:
    explicit Echo(double seconds) : line_(size_t(seconds * kRate) * 2, 0.0f) {}
    int latency() override { return 0; }
    double tailSeconds() override { return double(line_.size() / 2) / kRate; }
    void reset() override {
        std::fill(line_.begin(), line_.end(), 0.0f);
        ++resets;
    }
    bool process(float* l, float* r, int frames, const BlockTime&) override {
        const size_t n = line_.size() / 2;
        for (int i = 0; i < frames; ++i) {
            const float dl = line_[2 * at_], dr = line_[2 * at_ + 1];
            line_[2 * at_] = l[i], line_[2 * at_ + 1] = r[i];
            l[i] = dl, r[i] = dr;
            at_ = (at_ + 1) % n;
        }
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
    std::atomic<int> resets{0};

private:
    std::vector<float> line_;
    size_t at_ = 0;
};

// A synth whose notes are one smooth sine (any note held: on, from phase 0; let go: a 100 ms fade), so its output
// never steps: a jump between two samples of the output is the engine's.
class Sine final : public Plugin {
public:
    int latency() override { return 0; }
    double tailSeconds() override { return 0.1; }
    bool instrument() const override { return true; }
    void reset() override { held_ = 0, level_ = 0, phase_ = 0; }
    void midi(const MidiEvent* e, int n) override { ev_ = e, nev_ = n; }
    bool process(float* l, float* r, int frames, const BlockTime&) override {
        int e = 0;
        for (int i = 0; i < frames; ++i) {
            for (; e < nev_ && ev_[e].frame <= i; ++e) {
                const int kind = ev_[e].status & 0xF0;
                if (kind == 0x90 && ev_[e].data2 > 0) {
                    if (held_++ == 0 && level_ <= 0) phase_ = 0;
                } else if (kind == 0x80 || kind == 0x90) {
                    held_ = std::max(0, held_ - 1);
                } else if (kind == 0xB0 && (ev_[e].data1 == 123 || ev_[e].data1 == 120)) {
                    held_ = 0;
                }
            }
            level_ = held_ > 0 ? 1.0f : std::max(0.0f, level_ - 1.0f / (0.1f * kRate));
            const float v = 0.3f * level_ * float(std::sin(phase_));
            phase_ += 2 * M_PI * 210.7 / kRate;
            l[i] = r[i] = v;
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
    const MidiEvent* ev_ = nullptr;
    int nev_ = 0, held_ = 0;
    float level_ = 0;
    double phase_ = 0;
};

// Stop while a synth sounds (#899): the output's biggest step between two samples, over the plays and their stops.
// The sine itself steps at most 0.3 * 2 pi * 210.7 / 48000 = 0.008 a sample.
void stopClick() {
    auto chain = std::make_shared<Chain>(2, kRate, [](std::vector<uint8_t>) {});
    chain->setSlots({ntest::slotOf(std::make_shared<Sine>(), "sine")});
    chain->refreshLatency();
    NativeEngine engine(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
    engine.setLinks({{0, chain}});
    engine.setTempo(120, 4, 4);
    esn1::Song song;
    song.tracks.resize(1);
    song.tracks[0].link = 0;
    song.tracks[0].gain = 1;
    song.notes.push_back(esn1::Note{0, 0, 60.0 * kRate, 69, 100, true});  // held for the whole test
    engine.setSong(song.bytes(), {});
    std::vector<float> out(size_t(kRate) * 30, 0.0f);
    std::atomic<size_t> at{0};
    std::atomic<bool> go{true};
    std::thread audio([&] {
        float l[128], r[128];
        auto next = std::chrono::steady_clock::now();
        while (go) {
            engine.render(l, r, 128);
            const size_t w = at.load(std::memory_order_relaxed);
            for (int i = 0; i < 128 && w + size_t(i) < out.size(); ++i) out[w + size_t(i)] = l[i];
            at.store(std::min(out.size(), w + 128), std::memory_order_release);
            next += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(next);
        }
    });
    const int kStops = 6;
    for (int k = 0; k < kStops; ++k) {
        engine.play(int64_t(kRate) * (2 + 3 * k) + 1777 * k);
        ntest::sleepMs(700 + 37 * k);
        engine.stop();
        ntest::sleepMs(500);
    }
    go = false;
    audio.join();
    const size_t n = at.load();
    float step = 0, loud = 0;
    size_t where = 0;
    for (size_t i = 1; i < n; ++i) {
        loud = std::max(loud, std::fabs(out[i]));
        const float d = std::fabs(out[i] - out[i - 1]);
        if (d > step) step = d, where = i;
    }
    expect(loud > 0.2f, "the synth was heard (peak " + std::to_string(loud) + ")");
    // The played sine and its own release ahead are alike: the handover (straight out, quarter sine in) sums them at
    // most about 1.7 dB over (#921; a power-keeping one rose 3 dB, a straight one dipped 3 dB on unlike sounds).
    expect(loud < 0.37f, "the handover at Stop rises at most about 1.7 dB over the sine's 0.3 (peak " + std::to_string(loud) + ")");
    expect(step < 0.03f, std::to_string(kStops) + " Stops while a synth sounds: no click, the output never jumps (biggest step " +
                             std::to_string(step) + " at sample " + std::to_string(where) + ", the sine's own is 0.008)");
}

// An instrument that drones a steady sine whatever it's played (note offs and resets included): what it rang at
// before a Stop it rings at after, so a level change at Stop is the engine's mix.
class Drone final : public Plugin {
public:
    int latency() override { return 0; }
    double tailSeconds() override { return 10; }
    bool instrument() const override { return true; }
    void reset() override {}
    void midi(const MidiEvent*, int) override {}
    bool process(float* l, float* r, int frames, const BlockTime&) override {
        for (int i = 0; i < frames; ++i) {
            l[i] = r[i] = 0.3f * float(std::sin(phase_));
            phase_ += 2 * M_PI * 330.0 / kRate;
        }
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
    double phase_ = 0;
};

// Output = input × gain (a plug-in on Main that turns the mix down, as a limiter pulling it in would).
class Gain final : public Plugin {
public:
    explicit Gain(float g) : g_(g) {}
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override {}
    bool process(float* l, float* r, int frames, const BlockTime&) override {
        for (int i = 0; i < frames; ++i) l[i] *= g_, r[i] *= g_;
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
    float g_;
};

std::shared_ptr<Chain> chainOf(std::shared_ptr<Plugin> p, const char* name) {
    auto c = std::make_shared<Chain>(2, kRate, [](std::vector<uint8_t>) {});
    c->setSlots({ntest::slotOf(std::move(p), name)});
    c->refreshLatency();
    return c;
}

// The song played from 1 s for 1.2 s, then stopped: the output's RMS over 100 ms ending 50 ms before the Stop and
// over 100 ms starting 30 ms after it (the handover's fade is 2.7 ms).
struct Levels {
    float before = 0, after = 0;
};
Levels aroundStop(const esn1::Song& song, const std::vector<std::pair<int, std::shared_ptr<Chain>>>& links) {
    NativeEngine engine(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
    engine.setLinks(links);
    engine.setTempo(120, 4, 4);
    engine.setSong(song.bytes(), {});
    std::vector<float> out(size_t(kRate) * 6, 0.0f);
    std::atomic<size_t> at{0};
    std::atomic<bool> go{true};
    std::thread audio([&] {
        float l[128], r[128];
        auto next = std::chrono::steady_clock::now();
        while (go) {
            engine.render(l, r, 128);
            const size_t w = at.load(std::memory_order_relaxed);
            for (int i = 0; i < 128 && w + size_t(i) < out.size(); ++i) out[w + size_t(i)] = l[i];
            at.store(std::min(out.size(), w + 128), std::memory_order_release);
            next += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(next);
        }
    });
    engine.play(kRate);
    ntest::sleepMs(1200);
    const size_t stopAt = at.load(std::memory_order_acquire);
    engine.stop();
    ntest::sleepMs(400);
    go = false;
    audio.join();
    const auto rms = [&](size_t from, size_t n) {
        double e = 0;
        for (size_t i = from; i < from + n && i < out.size(); ++i) e += double(out[i]) * out[i];
        return float(std::sqrt(e / double(n)));
    };
    const size_t ms = kRate / 1000;
    return {rms(stopAt - 150 * ms, 100 * ms), rms(stopAt + 30 * ms, 100 * ms)};
}

std::string db(float a, float b) {
    char t[32];
    std::snprintf(t, sizeof t, "%+.2f dB", 20.0 * std::log10(std::max(1e-9f, a) / std::max(1e-9f, b)));
    return t;
}

// #921: a tail rings on at the level heard before Stop, wherever the mix set it; a track the mix didn't hear rings
// on unheard.
void stopLevels() {
    const auto note = [](int track) { return esn1::Note{track, 0, 30.0 * kRate, 60, 100, true}; };
    {  // Volume automation well under the fader (0 dB): the tail stays at the automation's level.
        esn1::Song song;
        song.tracks.resize(1);
        song.tracks[0].link = 0;
        song.tracks[0].gain = 1;
        song.tracks[0].vol = {{0.0, 0.4f}, {60.0 * kRate, 0.4f}};
        song.notes.push_back(note(0));
        const Levels v = aroundStop(song, {{0, chainOf(std::make_shared<Drone>(), "drone")}});
        const float ratio = v.after / v.before;
        expect(v.before > 0.001f && ratio > 0.89f && ratio < 1.12f,
               "a track's volume automation at " + std::to_string(daw::faderGain(0.4f)) + " under its fader: the tail goes on at the level heard (before " +
                   std::to_string(v.before) + ", after " + std::to_string(v.after) + ", " + db(v.after, v.before) + ")");
    }
    {  // Into a group at half and Main through a plug-in at a quarter, Main's fader 0.8: the tail goes through them too.
        esn1::Song song;
        song.tracks.resize(2);
        song.tracks[0].link = 0;
        song.tracks[0].gain = 1;
        song.tracks[0].out = 1;
        song.tracks[1].gain = 0.5f;
        song.master = 0.8f;
        song.masterLink = 1;
        song.notes.push_back(note(0));
        const Levels v = aroundStop(song, {{0, chainOf(std::make_shared<Drone>(), "drone")}, {1, chainOf(std::make_shared<Gain>(0.25f), "main")}});
        const float ratio = v.after / v.before;
        expect(v.before > 0.001f && ratio > 0.89f && ratio < 1.12f,
               "a track into a group and Main's plug-ins: the tail goes on through them at the level heard (before " + std::to_string(v.before) +
                   ", after " + std::to_string(v.after) + ", " + db(v.after, v.before) + ")");
    }
    {  // Soloed out: another track is soloed. Muted. Neither is heard before Stop, nor its tail after.
        for (int muted = 0; muted < 2; ++muted) {
            esn1::Song song;
            song.tracks.resize(2);
            song.tracks[0].link = 0;
            song.tracks[0].gain = 1;
            song.tracks[0].mute = muted == 1;
            song.tracks[1].solo = muted == 0;
            song.notes.push_back(note(0));
            const Levels v = aroundStop(song, {{0, chainOf(std::make_shared<Drone>(), "drone")}});
            expect(v.before < 1e-4f && v.after < 1e-4f, std::string(muted ? "a muted track" : "a soloed-out track") +
                                                            " has no tail after Stop (before " + std::to_string(v.before) +
                                                            ", after " + std::to_string(v.after) + ")");
        }
    }
}

}  // namespace

int main() {
    auto rec = std::make_shared<ntest::Recorder>();
    auto echo = std::make_shared<Echo>(1.0);
    auto chain = std::make_shared<Chain>(1, kRate, [](std::vector<uint8_t>) {});
    chain->setSlots({ntest::slotOf(rec, "rec"), ntest::slotOf(echo, "echo")});
    chain->refreshLatency();
    NativeEngine engine(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
    engine.setLinks({{0, chain}});
    engine.setTempo(120, 4, 4);
    esn1::Song song;
    song.tracks.resize(1);
    song.tracks[0].link = 0;
    song.tracks[0].gain = 1;
    // A note from 1.0 s to 1.2 s; a long one from 3 s (held at the second Stop).
    song.notes.push_back(esn1::Note{0, double(kRate), double(kRate) / 5, 60, 100, true});
    song.notes.push_back(esn1::Note{0, 3.0 * kRate, 4.0 * kRate, 64, 100, true});
    engine.setSong(song.bytes(), {});

    std::atomic<bool> go{true};
    std::atomic<float> peak{0};
    std::thread audio([&] {
        float l[128], r[128];
        auto next = std::chrono::steady_clock::now();
        while (go) {
            engine.render(l, r, 128);
            float pk = 0;
            for (int i = 0; i < 128; ++i) pk = std::max(pk, std::max(std::fabs(l[i]), std::fabs(r[i])));
            float was = peak.load(std::memory_order_relaxed);
            while (pk > was && !peak.compare_exchange_weak(was, pk, std::memory_order_relaxed)) {}
            next += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(next);
        }
    });
    const auto peakOver = [&](int ms) {
        peak = 0;
        ntest::sleepMs(ms);
        return peak.load();
    };

    // Played from 0.5 s, stopped at about 1.3 s heard: the note sounded, its echo (2.0 to 2.2 s) is still to come.
    engine.play(kRate / 2);
    for (int i = 0; i < 400 && engine.take().position < 13 * kRate / 10; ++i) ntest::sleepMs(5);
    engine.stop();
    // The echo comes up to the plug-ins' lead (about 300 ms) sooner than it would have while playing.
    const float tail = peakOver(1000);   // 0 to 1 s after Stop: the echo
    ntest::sleepMs(500);
    const float after = peakOver(800);   // the echo is over: quiet again
    expect(tail > 0.03f, "the echo of a note played before Stop is heard after it (peak " + std::to_string(tail) + ")");
    expect(after < 0.01f, "and the tail ends (peak " + std::to_string(after) + ")");

    // Stopped inside a long note: the note is let go (no endless note), its echo rings on for the echo's length.
    engine.play(3 * kRate);
    ntest::sleepMs(1500);
    const int heldPlaying = rec->heldCount();
    engine.stop();
    ntest::sleepMs(300);
    const int heldStopped = rec->heldCount();
    const float ringing = peakOver(500);
    ntest::sleepMs(1000);
    const float done = peakOver(600);
    expect(heldPlaying == 1 && heldStopped == 0, "a note held at Stop is let go (" + std::to_string(heldPlaying) + " then " +
                                                     std::to_string(heldStopped) + " held)");
    expect(ringing > 0.03f && done < 0.01f, "its echo rings on after Stop, then ends (peaks " + std::to_string(ringing) + ", " +
                                                std::to_string(done) + ")");

    // A Play cuts a tail still sounding: played from a silent place, the echo of the note before Stop isn't heard.
    engine.play(kRate / 2);
    for (int i = 0; i < 400 && engine.take().position < 13 * kRate / 10; ++i) ntest::sleepMs(5);
    engine.stop();
    ntest::sleepMs(200);
    engine.play(10 * kRate);  // after the song: silence
    ntest::sleepMs(300);
    const float cut = peakOver(1200);
    engine.stop();
    expect(cut < 0.01f, "a Play cuts the tail (peak " + std::to_string(cut) + ")");
    expect(rec->stacks() == 0, "no note stacked (" + std::to_string(rec->stacks()) + ")");

    go = false;
    audio.join();
    stopClick();
    stopLevels();
    return ntest::finish();
}
