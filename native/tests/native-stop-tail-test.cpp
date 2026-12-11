// Stop lets tails ring on (#850, Leo 2026-12-11 "do recs" 1 and 5): a note through an echo, Stop pressed after the
// note and before its echo; the echo is heard after Stop, the note itself is let go, and the tail ends. A Play cuts a
// tail still sounding. Silent: render() is called by a thread here, nothing goes to a device.
//
//   native-stop-tail-test     about 10 s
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
    return ntest::finish();
}
