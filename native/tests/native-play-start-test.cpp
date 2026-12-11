// Play started inside held notes (#842, #854): every MIDI track sounds its notes from the first moment, each time,
// also when an instrument is slow to start (a heavy synth's reset, Omnisphere-like) or slow to run; and a note held
// for over a minute keeps sounding. Silent: the "sound card" is a thread calling render(), nothing goes out loud.
//
//   native-play-start-test [--rounds N]     about 30 s
#include <cstdlib>
#include <cstring>
#include <random>

#include "esn1.h"
#include "native-test-util.h"

using namespace bridge;
using ntest::expect;

namespace {

constexpr int kRate = 48000;
constexpr int kTracks = 3;

// Passes its audio through; its reset takes `resetMs` (a big sampler or synth clearing its voices) and each block
// `share` of real time.
class Heavy final : public Plugin {
public:
    Heavy(int resetMs, double share) : resetMs_(resetMs), share_(share) {}
    std::atomic<int> stallMs{0};  // the next block takes this long, once (a plug-in's hiccup)
    int latency() override { return 0; }
    double tailSeconds() override { return 0; }
    void reset() override { std::this_thread::sleep_for(std::chrono::milliseconds(resetMs_)); }
    bool process(float*, float*, int frames, const BlockTime&) override {
        if (const int st = stallMs.exchange(0)) std::this_thread::sleep_for(std::chrono::milliseconds(st));
        if (share_ > 0) std::this_thread::sleep_for(std::chrono::microseconds(int64_t(1e6 * share_ * frames / kRate)));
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
    int resetMs_;
    double share_;
};

struct Rig {
    std::shared_ptr<ntest::Recorder> rec[kTracks];
    std::shared_ptr<Chain> ch[kTracks];
    std::shared_ptr<Heavy> heavy[kTracks];
    NativeEngine engine{NativeEngine::Locate([](const std::string&) { return fs::path(); })};
    std::atomic<bool> go{true};
    std::atomic<float> peak[kTracks] = {};  // unused: the recorders' own state says what sounds
    std::atomic<float> outPeak{0};
    std::thread audio;

    Rig(int resetMs, double share, double songSeconds) {
        const auto toPage = [](std::vector<uint8_t>) {};
        std::vector<std::pair<int, std::shared_ptr<Chain>>> links;
        for (int i = 0; i < kTracks; ++i) {
            rec[i] = std::make_shared<ntest::Recorder>();
            ch[i] = std::make_shared<Chain>(1 + i, kRate, toPage);
            std::vector<std::shared_ptr<Slot>> slots{ntest::slotOf(rec[i], "rec" + std::to_string(i))};
            heavy[i] = std::make_shared<Heavy>(resetMs, share);
            slots.push_back(ntest::slotOf(heavy[i], "heavy" + std::to_string(i)));
            ch[i]->setSlots(slots);
            ch[i]->refreshLatency();
            links.emplace_back(i, ch[i]);
        }
        engine.setLinks(links);
        engine.setTempo(120, 4, 4);
        // A pad: one chord per track held for the whole song.
        esn1::Song s;
        s.tracks.resize(kTracks);
        for (int t = 0; t < kTracks; ++t) {
            s.tracks[std::size_t(t)].link = t;
            for (int p : {48, 52, 55}) s.notes.push_back(esn1::Note{t, 0, songSeconds * kRate, p + 12 * t, 100, true});
        }
        engine.setSong(s.bytes(), {});
        audio = std::thread([this] {
            float l[128], r[128];
            auto next = std::chrono::steady_clock::now();
            const auto period = std::chrono::microseconds(128 * 1000000 / kRate);
            while (go) {
                engine.render(l, r, 128);
                float pk = 0;
                for (int i = 0; i < 128; ++i) pk = std::max(pk, std::max(std::fabs(l[i]), std::fabs(r[i])));
                float was = outPeak.load(std::memory_order_relaxed);
                while (pk > was && !outPeak.compare_exchange_weak(was, pk, std::memory_order_relaxed)) {}
                next += period;
                std::this_thread::sleep_until(next);
            }
        });
    }
    // Each track's loudest output over the next ms.
    std::vector<float> trackPeaks(int ms) {
        engine.take();
        ntest::sleepMs(ms);
        auto st = engine.take();
        st.peaks.resize(kTracks);
        return st.peaks;
    }
    ~Rig() {
        go = false;
        audio.join();
    }
};

// Plays from random places inside the chords `rounds` times; each time every track must hold its chord within
// `withinMs` and the output must not be silent at `withinMs`.
void starts(const char* what, int resetMs, double share, int rounds, unsigned seed) {
    Rig rig(resetMs, share, 40.0);
    std::mt19937 rnd(seed);
    int bad = 0, silent = 0;
    std::string firstBad;
    for (int round = 0; round < rounds; ++round) {
        const int64_t at = kRate + int64_t(rnd() % uint64_t(30 * kRate));
        rig.engine.play(at);
        ntest::sleepMs(700);
        rig.outPeak = 0;
        ntest::sleepMs(150);
        const float pk = rig.outPeak.load();
        int heldTracks = 0;
        std::string held;
        for (int t = 0; t < kTracks; ++t) {
            const int h = rig.rec[t]->heldCount();
            heldTracks += h == 3;
            held += " " + std::to_string(h);
        }
        if (heldTracks != kTracks) {
            if (bad++ == 0) firstBad = "round " + std::to_string(round + 1) + " at " + std::to_string(at) + " held" + held;
        }
        if (pk == 0.0f) ++silent;
        rig.engine.stop();
        ntest::sleepMs(200);
    }
    expect(bad == 0 && silent == 0, std::string(what) + ": " + std::to_string(rounds) + " plays inside a held chord on " +
                                        std::to_string(kTracks) + " tracks, every track held its chord each time (" +
                                        std::to_string(bad) + " not, " + std::to_string(silent) + " silent" +
                                        (firstBad.empty() ? "" : "; first: " + firstBad) + ")");
}

// A plug-in that stalls once for `ms` while playing (a hiccup: a big sample load, a page, the Mac busy): its track
// is silent for the gap at most, then sounds again (#842, #854: a track gone quiet until Play was pressed again).
void stall(int ms, double share) {
    Rig rig(0, share, 40.0);
    rig.engine.play(kRate);
    ntest::sleepMs(800);
    auto before = rig.trackPeaks(300);
    rig.heavy[0]->stallMs = ms;
    ntest::sleepMs(ms + 1500);
    auto after = rig.trackPeaks(500);
    int held = 0, stacks = 0;
    for (int t = 0; t < kTracks; ++t) held += rig.rec[t]->heldCount(), stacks += int(rig.rec[t]->stacks());
    rig.engine.stop();
    expect(held == 3 * kTracks && stacks == 0, "and each holds its chord once (" + std::to_string(held) + " held, " +
                                                   std::to_string(stacks) + " stacked)");
    std::string b, a;
    for (int t = 0; t < kTracks; ++t) b += " " + std::to_string(before[t]), a += " " + std::to_string(after[t]);
    expect(before[0] > 0 && after[0] > 0 && after[1] > 0 && after[2] > 0,
           "a plug-in on track 1 stalls once for " + std::to_string(ms) + " ms (load " + std::to_string(share) +
               "): every track sounds again 1.5 s later (peaks before" + b + ", after" + a + ")");
}

// A pad held for 75 s keeps sounding to the end (#854).
void longPad() {
    Rig rig(0, 0, 90.0);
    rig.engine.play(0);
    int lost = 0;
    for (int s = 0; s < 75; ++s) {
        ntest::sleepMs(1000);
        int held = 0;
        for (int t = 0; t < kTracks; ++t) held += rig.rec[t]->heldCount();
        if (held != 3 * kTracks && lost == 0) lost = s + 1;
    }
    rig.engine.stop();
    expect(lost == 0, "a chord held for 75 s sounds to the end" + (lost ? " (lost at " + std::to_string(lost) + " s)" : std::string()));
}

}  // namespace

int main(int argc, char** argv) {
    int rounds = 12;
    bool pad = false;
    for (int i = 1; i < argc; ++i) {
        if (!std::strcmp(argv[i], "--rounds") && i + 1 < argc) rounds = std::atoi(argv[i + 1]);
        if (!std::strcmp(argv[i], "--pad")) pad = true;
    }
    starts("plain instruments", 0, 0, rounds, 1);
    starts("an instrument whose reset takes 150 ms", 150, 0, rounds, 2);
    starts("an instrument whose reset takes 600 ms", 600, 0, rounds, 3);
    starts("a heavy instrument (60% of real time)", 0, 0.6, rounds, 4);
    for (int ms : {100, 400, 1200, 3000}) stall(ms, 0);
    for (int ms : {400, 1200}) stall(ms, 0.6);
    if (pad) longPad();
    return ntest::finish();
}
