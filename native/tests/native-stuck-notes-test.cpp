// Stuck-note fuzz through the whole native path (rec 28, from Logic's and Live's release notes: notes hanging
// after edits while playing). The native engine plays two MIDI tracks into recording instruments in Togeda's own
// chains, paced as a sound card pulls it, while random edits land: notes added, moved, trimmed and deleted, whole
// clips deleted, loops turned on and moved, jumps, tempo changes (the notes re-timed and play relocated to the
// same beat, as the editor does), mutes, stops and plays, and the controllers' track (thru) switched. At the end
// every instrument holds nothing, and no pitch got a second note on while it was held.
// bridge_test's stuck-note case covers BridgeStreams alone (one track, jumps, loops, edits, stops); this one adds
// the chains, the link thread, tempo, mutes, clip deletes, two instruments and the stopped (thru) path.
//
//   native-stuck-notes-test [--seed N] [--steps N]     about 15 s
#include <cstdlib>
#include <cstring>
#include <random>

#include "esn1.h"
#include "native-test-util.h"

using namespace bridge;
using ntest::expect;

namespace {

constexpr int kRate = 48000;

// A clip: notes of one track between start and end, kept so a whole clip can go.
struct NoteClip {
    int track;
    std::vector<esn1::Note> notes;
};

struct Fuzz {
    std::mt19937 rnd;
    std::vector<NoteClip> clips;
    bool mute[2] = {false, false};
    double bpm = 120;
    int64_t songEnd = 8 * kRate;

    explicit Fuzz(unsigned seed) : rnd(seed) {}
    int64_t r(int64_t n) { return n > 0 ? int64_t(rnd() % uint64_t(n)) : 0; }

    NoteClip clip() {
        NoteClip c;
        c.track = int(r(2));
        const int64_t at = r(songEnd - kRate), len = kRate / 2 + r(2 * kRate);
        const int n = 1 + int(r(24));
        for (int i = 0; i < n; ++i) {
            esn1::Note x;
            x.track = c.track;
            x.start = double(at + r(len));
            x.length = double(1 + r(i % 5 == 0 ? 3 * kRate : kRate / 2));  // some long ones that cross jumps
            x.pitch = 48 + int(r(24));
            x.velocity = 1 + int(r(127));
            x.out = true;
            c.notes.push_back(x);
        }
        // Back to back on one pitch (Logic: the second note cut off the first's off).
        esn1::Note a{c.track, double(at), double(kRate / 4), 60, 100, true}, b = a;
        b.start = a.start + a.length;
        c.notes.push_back(a), c.notes.push_back(b);
        return c;
    }
    std::vector<uint8_t> snapshot() const {
        esn1::Song s;
        s.tracks.resize(2);
        for (int t = 0; t < 2; ++t) s.tracks[std::size_t(t)].link = t, s.tracks[std::size_t(t)].mute = mute[t];
        for (const auto& c : clips)
            for (const auto& n : c.notes) s.notes.push_back(n);
        // One note at a time per pitch and track, as the piano roll keeps them: an overlapped note is trimmed to
        // where the next starts (a stack of one pitch is the song's own business, not a stuck note).
        std::sort(s.notes.begin(), s.notes.end(), [](const esn1::Note& a, const esn1::Note& b) {
            return a.track != b.track ? a.track < b.track : a.pitch != b.pitch ? a.pitch < b.pitch : a.start < b.start;
        });
        for (std::size_t i = 0; i + 1 < s.notes.size(); ++i) {
            auto &a = s.notes[i], &b = s.notes[i + 1];
            if (a.track == b.track && a.pitch == b.pitch && a.start + a.length > b.start) a.length = b.start - a.start;
        }
        std::erase_if(s.notes, [](const esn1::Note& n) { return n.length < 1; });
        return s.bytes();
    }
};

// The controllers' track switched A→C→D, again and again, between two blocks, stopped, a key held on A: no audio
// thread, the blocks rendered here, so the order is fixed (CodeRabbit on #730: setThru and the audio thread both wrote
// the let-go slots; now only the audio thread does). A lets go of its key.
void thruHops() {
    const auto toPage = [](std::vector<uint8_t>) {};
    constexpr int kN = 41;  // more than the four let-go slots, and than the ring
    constexpr int k7 = 7;
    std::shared_ptr<ntest::Recorder> rec[kN];
    std::shared_ptr<Chain> ch[kN];
    for (int i = 0; i < kN; ++i) {
        rec[i] = std::make_shared<ntest::Recorder>();
        ch[i] = std::make_shared<Chain>(10 + i, kRate, toPage);
        ch[i]->setSlots({ntest::slotOf(rec[i], "hop" + std::to_string(i))});
        ch[i]->refreshLatency();
    }
    NativeEngine engine(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
    std::vector<std::pair<int, std::shared_ptr<Chain>>> links;
    for (int i = 0; i < kN; ++i) links.emplace_back(i, ch[i]);
    engine.setLinks(links);
    engine.setTempo(120, 4, 4);
    esn1::Song song;
    song.tracks.resize(kN);
    for (int t = 0; t < kN; ++t) song.tracks[std::size_t(t)].link = t;
    engine.setSong(song.bytes(), {});
    float l[128], r[128];
    const auto blocks = [&](int n) {
        for (int i = 0; i < n; ++i) engine.render(l, r, 128);
    };
    for (int round = 0; round < 3; ++round) {
        engine.setThru(0, ch[0]);
        blocks(4);
        const uint8_t on[3] = {0x90, uint8_t(60 + round), 100};
        ch[0]->liveMidi(on, 3);
        ch[0]->wakeLive();
        blocks(8);
        const int held = rec[0]->heldCount();
        for (int hop = 0; hop < 3 + round; ++hop) {  // no block between the switches
            engine.setThru(1, ch[1]);
            engine.setThru(2, ch[2]);
            if (hop + 1 < 3 + round) engine.setThru(0, ch[0]);
        }
        blocks(16);
        expect(held == 1 && rec[0]->heldCount() == 0, "A, C, D picked again and again between two blocks, round " +
                                                          std::to_string(round + 1) + ": A's key sounded and was let go (" +
                                                          std::to_string(held) + " then " + std::to_string(rec[0]->heldCount()) + " held)");
    }
    const auto key = [&](int i, int pitch) {
        const uint8_t on[3] = {0x90, uint8_t(pitch), 100};
        ch[i]->liveMidi(on, 3);
        ch[i]->wakeLive();
    };
    // Picked again while still in the ring: A, a key held, C picked (A in the ring, no block yet), A picked again
    // and a second key held, its blocks rendered until the first let-go is done, then C picked before the next block.
    {
        engine.setThru(0, ch[0]);
        blocks(4);
        key(0, 70);
        blocks(8);
        engine.setThru(1, ch[1]);
        engine.setThru(0, ch[0]);
        blocks(16);
        key(0, 71);
        blocks(8);
        const int held = rec[0]->heldCount();
        engine.setThru(1, ch[1]);
        blocks(16);
        expect(held == 1 && rec[0]->heldCount() == 0, "A picked again while still in the let-go ring, then left: its second key is let go (" +
                                                          std::to_string(held) + " then " + std::to_string(rec[0]->heldCount()) + " held)");
    }
    // Seven tracks played and left between two blocks, a key held on each: four slots, the rest wait in the ring,
    // and every one lets go with no further switch.
    {
        int held = 0;
        for (int i = 0; i < k7; ++i) {
            engine.setThru(i, ch[i]);
            blocks(2);
            key(i, 80);
            blocks(4);
            held += rec[i]->heldCount();
        }
        engine.setThru(-1, nullptr);
        // A slot stays while its chain still sounds (a release, kLiveIdleMs after its last event): the ones waiting in
        // the ring get theirs then. Blocks until every key is let go, at most a few seconds.
        int left = k7;
        const auto until = std::chrono::steady_clock::now() + std::chrono::milliseconds(int(2 * Chain::kLiveIdleMs));
        while (left > 0 && std::chrono::steady_clock::now() < until) {
            blocks(16);
            left = 0;
            for (int i = 0; i < k7; ++i) left += rec[i]->heldCount();
            if (left > 0) ntest::sleepMs(20);
        }
        expect(held == k7 && left == 0, "seven tracks left with a key held each, more than the slots: all let go (" + std::to_string(held) +
                                            " held, " + std::to_string(left) + " left)");
    }
    // Playing, ↓ held through the tracks: a key held on the first, then forty tracks picked in turn with nothing
    // played on them (CodeRabbit on #730). Only the first has a let-go to send, so the ring never fills; stopped,
    // the first lets go.
    {
        engine.setThru(0, ch[0]);
        blocks(4);
        engine.play(0);
        blocks(4);
        key(0, 90);
        // Playing, the chain's blocks run on its link thread: wait for the key to reach the instrument.
        for (auto until = std::chrono::steady_clock::now() + std::chrono::seconds(2);
             rec[0]->heldCount() == 0 && std::chrono::steady_clock::now() < until;) {
            blocks(4);
            ntest::sleepMs(5);
        }
        const int held = rec[0]->heldCount();
        // The next track picked: the key is let go while still playing, by the chain's next playback block (it rang
        // until Stop; CodeRabbit on #730). Its blocks run on the link thread, so a few of ours may pass first.
        engine.setThru(1, ch[1]);
        int took = 0;
        for (auto until = std::chrono::steady_clock::now() + std::chrono::seconds(2);
             rec[0]->heldCount() > 0 && std::chrono::steady_clock::now() < until; ++took) {
            blocks(1);
            ntest::sleepMs(2);
        }
        const int playingLeft = rec[0]->heldCount();
        expect(held == 1 && playingLeft == 0 && took <= 64, "playing, a key held on one track, another picked: let go while playing, after " +
                                                                std::to_string(took) + " blocks (" + std::to_string(held) + " then " +
                                                                std::to_string(playingLeft) + " held)");
        int most = 0;
        for (int i = 2; i < kN; ++i) {
            engine.setThru(i, ch[i]);
            blocks(2);
            most = std::max(most, engine.letGoWaiting());
        }
        engine.stop();
        blocks(16);
        expect(most <= 1 && rec[0]->heldCount() == 0, "playing, forty tracks picked in turn after it: the ring held at most " +
                                                          std::to_string(most) + ", nothing held after Stop (" + std::to_string(rec[0]->heldCount()) + ")");
    }
    engine.setThru(-1, nullptr);
    blocks(4);
}

}  // namespace

int main(int argc, char** argv) {
    unsigned seed = 1;
    int steps = 160;
    for (int i = 1; i + 1 < argc; ++i) {
        if (!std::strcmp(argv[i], "--seed")) seed = unsigned(std::atoi(argv[i + 1]));
        if (!std::strcmp(argv[i], "--steps")) steps = std::atoi(argv[i + 1]);
    }
    std::printf("     seed %u, %d steps\n", seed, steps);
    thruHops();

    auto rec0 = std::make_shared<ntest::Recorder>(), rec1 = std::make_shared<ntest::Recorder>();
    const auto toPage = [](std::vector<uint8_t>) {};
    auto chain0 = std::make_shared<Chain>(1, kRate, toPage), chain1 = std::make_shared<Chain>(2, kRate, toPage);
    chain0->setSlots({ntest::slotOf(rec0, "rec0")});
    chain1->setSlots({ntest::slotOf(rec1, "rec1")});
    chain0->refreshLatency();
    chain1->refreshLatency();

    NativeEngine engine(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
    engine.setLinks({{0, chain0}, {1, chain1}});
    engine.setTempo(120, 4, 4);
    Fuzz fz(seed);
    for (int i = 0; i < 6; ++i) fz.clips.push_back(fz.clip());
    engine.setSong(fz.snapshot(), {});

    // The sound card: 128 frames at a time, in real time.
    std::atomic<bool> go{true};
    std::atomic<float> outPeak{0};  // the loudest output sample since the test last cleared it
    std::thread audio([&] {
        float l[128], r[128];
        auto next = std::chrono::steady_clock::now();
        const auto period = std::chrono::microseconds(128 * 1000000 / kRate);
        while (go) {
            engine.render(l, r, 128);
            float pk = 0;  // this block's only: a clear meanwhile is never written over with an older peak
            for (int i = 0; i < 128; ++i) pk = std::max(pk, std::max(std::fabs(l[i]), std::fabs(r[i])));
            float was = outPeak.load(std::memory_order_relaxed);
            while (pk > was && !outPeak.compare_exchange_weak(was, pk, std::memory_order_relaxed)) {}
            next += period;
            std::this_thread::sleep_until(next);
        }
    });
    const auto ago = [&](int ms) { ntest::sleepMs(ms); };

    engine.play(0);
    ago(300);
    int counts[9] = {};
    bool playing = true;
    for (int step = 0; step < steps; ++step) {
        const int what = int(fz.r(9));
        ++counts[what];
        switch (what) {
            case 0: {  // edit notes: move, trim, add, delete some
                if (fz.clips.empty()) break;
                auto& c = fz.clips[std::size_t(fz.r(int64_t(fz.clips.size())))];
                for (auto& n : c.notes) {
                    switch (fz.r(4)) {
                        case 0: n.start = std::max(0.0, n.start + double(fz.r(kRate) - kRate / 2)); break;
                        case 1: n.length = double(1 + fz.r(int64_t(n.length) + 1)); break;
                        case 2: n.pitch = 48 + int(fz.r(24)); break;
                        default: break;
                    }
                }
                if (!c.notes.empty() && fz.r(2)) c.notes.erase(c.notes.begin() + std::ptrdiff_t(fz.r(int64_t(c.notes.size()))));
                engine.setSong(fz.snapshot(), {});
                break;
            }
            case 1:  // a new clip
                fz.clips.push_back(fz.clip());
                engine.setSong(fz.snapshot(), {});
                break;
            case 2:  // a clip deleted
                if (!fz.clips.empty()) fz.clips.erase(fz.clips.begin() + std::ptrdiff_t(fz.r(int64_t(fz.clips.size()))));
                engine.setSong(fz.snapshot(), {});
                break;
            case 3: {  // the loop on, off or moved
                const int64_t s = fz.r(fz.songEnd - kRate);
                engine.setLoop(fz.r(3) != 0, s, s + 2400 + fz.r(2 * kRate));
                break;
            }
            case 4:  // a jump
                if (playing) engine.play(fz.r(fz.songEnd));
                break;
            case 5: {  // a tempo change: the notes keep their beats, play goes on from the same beat
                const double nb = 60 + double(fz.r(140));
                const double k = fz.bpm / nb;
                for (auto& c : fz.clips)
                    for (auto& n : c.notes) n.start *= k, n.length = std::max(1.0, n.length * k);
                fz.songEnd = int64_t(double(fz.songEnd) * k);
                fz.bpm = nb;
                const int64_t at = int64_t(double(engine.position()) * k);
                engine.setSong(fz.snapshot(), {});
                engine.setTempo(nb, 4, 4);
                if (playing) engine.play(at);
                break;
            }
            case 6:  // a mute
                fz.mute[fz.r(2)] ^= true;
                engine.setSong(fz.snapshot(), {});
                break;
            case 7:  // stop, or play again somewhere
                if (playing) engine.stop();
                else engine.play(fz.r(fz.songEnd));
                playing = !playing;
                break;
            default: {  // the controllers' track switched (stopped, Native plays it live)
                const int t = int(fz.r(3)) - 1;
                engine.setThru(t, t == 0 ? chain0 : t == 1 ? chain1 : nullptr);
                break;
            }
        }
        ago(20 + int(fz.r(120)));
    }
    std::printf("     edits %d, new clips %d, deletes %d, loops %d, jumps %d, tempo %d, mutes %d, stop/play %d, thru %d\n", counts[0],
                counts[1], counts[2], counts[3], counts[4], counts[5], counts[6], counts[7], counts[8]);

    // Still playing, every note goes (the person deletes them all): nothing may stay held.
    engine.setLoop(false, 0, 0);
    if (!playing) engine.play(0);
    ago(400);
    fz.clips.clear();
    engine.setSong(fz.snapshot(), {});
    ago(1500);
    expect(rec0->ons() + rec1->ons() > 100, "the instruments played (" + std::to_string(rec0->ons() + rec1->ons()) + " note ons)");
    expect(rec0->stacks() == 0 && rec1->stacks() == 0,
           "no pitch got a note on while still held (" + std::to_string(rec0->stacks() + rec1->stacks()) + ")");
    expect(rec0->heldCount() == 0 && rec1->heldCount() == 0,
           "with every note deleted while playing nothing is held (" + std::to_string(rec0->heldCount()) + " and " +
               std::to_string(rec1->heldCount()) + ")");

    // Stop while long notes sound, with the controllers on that track: Native plays its instrument live while
    // stopped (thru), so a note held at Stop would hang there.
    {
        esn1::Note n{0, 0, double(6 * kRate), 64, 100, true};
        fz.clips = {{0, {n}}};
        fz.mute[0] = fz.mute[1] = false;
        engine.setSong(fz.snapshot(), {});
        engine.setThru(0, chain0);
        engine.play(kRate);
        ago(800);
        const int during = rec0->heldCount();
        engine.stop();
        ago(300);
        outPeak = 0;
        ago(600);
        expect(during == 1, "a long note sounds while playing (" + std::to_string(during) + " held)");
        // Chains run only while playing: the instrument's voice isn't heard after Stop, even with the track played
        // live while stopped (thru), until a controller plays it.
        expect(outPeak.load() == 0.0f, "after Stop nothing sounds, with the track played live while stopped (peak " +
                                           std::to_string(outPeak.load()) + ")");
        // A key played on the controller while stopped: only that key sounds, the note held at Stop is let go.
        const uint8_t on[3] = {0x90, 70, 100}, off[3] = {0x80, 70, 0};
        chain0->liveMidi(on, 3);
        ago(300);
        const auto held = rec0->heldPitches();
        std::string p;
        for (int k : held) p += " " + std::to_string(k);
        expect(held.size() == 1 && held[0] == 70, "a key played while stopped sounds alone; the note held at Stop is gone (held:" + p + ")");
        chain0->liveMidi(off, 3);
        ago(300);
        expect(rec0->heldCount() == 0, "and its note off lets go of it");
        // Play again from inside the long note (chased), then stop: nothing stacks, and the next live key is alone.
        engine.play(5 * kRate);
        ago(500);
        engine.stop();
        ago(300);
        chain0->liveMidi(on, 3);
        ago(300);
        chain0->liveMidi(off, 3);
        ago(300);
        expect(rec0->heldCount() == 0 && rec0->stacks() == 0, "a second play, stop and live key leave nothing held");
        // Another track picked while a key is still down, stopped: the old track's instrument lets go of it now, not
        // when it is picked again; stopped blocks go to the picked track's chain only (CodeRabbit on #730).
        const uint8_t down[3] = {0x90, 72, 100};
        chain0->liveMidi(down, 3);
        ago(300);
        expect(rec0->heldCount() == 1, "a key held on the picked track sounds (" + std::to_string(rec0->heldCount()) + " held)");
        engine.setThru(1, chain1);
        ago(300);
        expect(rec0->heldCount() == 0, "another track picked: the old one's instrument lets go of it (" + std::to_string(rec0->heldCount()) + " held)");
        // Picked again while its let-go slot is still listed, a key held, then left again: it lets go once more (a
        // slot never goes because its chain is picked; CodeRabbit on #730).
        for (int round = 0; round < 3; ++round) {
            engine.setThru(0, chain0);
            ago(100);
            const uint8_t k[3] = {0x90, uint8_t(74 + round), 100};
            chain0->liveMidi(k, 3);
            ago(300);
            const int heldNow = rec0->heldCount();
            engine.setThru(1, chain1);
            ago(300);
            expect(heldNow == 1 && rec0->heldCount() == 0, "picked again and left again, round " + std::to_string(round + 1) +
                                                              ": its key sounded and was let go (" + std::to_string(heldNow) + " then " +
                                                              std::to_string(rec0->heldCount()) + " held)");
        }
        engine.setThru(-1, nullptr);
    }
    go = false;
    audio.join();
    return ntest::finish();
}
