// A short loop over files played from disk at a 64-sample buffer, expecting no page late at any wrap (Mac check
// 2026-12-02: a 2-bar loop at 64 frames gave 128 frames of "Audio wasn't read from disk in time" at every wrap).
// At each wrap the audio past the loop's end fades out under its start (Player::fade, kDeclick frames), so the pages
// just after the loop's end are heard as well as the loop's start; the pager keeps both in. Several long files on
// several tracks, one soloed, loops of a few lengths (shorter and longer than a page, not on page lines, ending
// inside clips and at a clip's end), and the loop moved and played from while playing (a Play while playing fades
// the old place out over kDeclick frames after the new one is cued: those pages must still be in). Edits land every
// 250 ms. 32 tracks over 8 files shorten the pager's window to fit its pool. The null clock pulls 64 frames a cycle.
//
//   native-loop-pages-test [seconds per loop] [tracks]      about 40 s (2 s a loop, 32 tracks)
#include <unistd.h>
#include <cmath>
#include <cstdlib>

#include "NativeOut.h"
#include "esn1.h"
#include "native-test-util.h"
#include "daw/player.h"

using namespace bridge;
using ntest::expect;

int main(int argc, char** argv) {
    const int seconds = argc > 1 ? std::max(1, std::atoi(argv[1])) : 2;
    constexpr int kRate = 48000;
    const fs::path dir = fs::temp_directory_path() / ("native-loop-pages-test-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    // Eight 70 s files: each over 30 s, so each plays from disk through the pager. 32 tracks read them at offsets
    // apart, so the pager's window is shortened to fit its pool, as in a big project.
    const int nTracks = argc > 2 ? std::clamp(std::atoi(argv[2]), 1, 64) : 32;
    std::vector<std::pair<int, std::string>> sources;
    std::map<std::string, fs::path> files;
    for (int k = 0; k < 8; ++k) {
        const std::string hash = std::string(63, 'b') + char('0' + k);
        const fs::path f = dir / ("f" + std::to_string(k) + ".wav");
        esn1::writeBytes(f.string(), esn1::sineWav(kRate, 2, 70 * kRate, 110.0 * (k + 1)));
        files[hash] = f;
        sources.push_back({k, hash});
    }
    esn1::Song song;
    song.tracks.resize(std::size_t(nTracks));
    for (int t = 0; t < nTracks; ++t) {
        song.tracks[std::size_t(t)].gain = 0.25f;
        esn1::Clip clip;
        // Track 3's clip ends at 41.1 s, a loop's end below: the fade past the end reads nothing there.
        clip.track = t, clip.source = t % 8, clip.start = 1.0 * kRate + t * 1234, clip.length = (t == 3 ? 40.1 : 55.0) * kRate - t * 1234;
        clip.offset = (t / 8) * 3.0 * kRate + t * 777;
        song.clips.push_back(clip);
    }
    song.tracks[1].solo = true;
    song.tracks[2].solo = true;

    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) { auto it = files.find(h); return it == files.end() ? fs::path() : it->second; }),
                        dir / "cache");
    engine.setTempo(120, 4, 4);
    engine.setSong(song.bytes(), sources);
    ntest::waitHeld(engine, 8, 30000);  // decoded to the cache: paged files count once published
    ntest::sleepMs(500);

    auto out = NativeOut::make(true, kRate);
    out->setBuffer(64);
    std::string error;
    engine.setHostRate(out->hostRate());
    std::atomic<float> loud{0};  // the loudest sample since the last look: the loops play sound, not silence
    const bool started = out->start([&](float* l, float* r, int n, uint64_t host) {
        engine.render(l, r, n, host);
        float m = loud.load(std::memory_order_relaxed);
        for (int i = 0; i < n; ++i) m = std::max(m, std::max(std::fabs(l[i]), std::fabs(r[i])));
        loud.store(m, std::memory_order_relaxed);
    }, error);
    expect(started, "the output starts" + (error.empty() ? std::string() : " (" + error + ")"));
    if (!started) return ntest::finish();

    struct Loop {
        double from, to;
        const char* what;
    };
    const Loop loops[] = {
        {39.3, 41.1, "1.8 s, ends where a clip ends"},
        {20.05, 20.3, "0.25 s, shorter than a page"},
        {10.123, 14.123, "4 s, off the page lines"},
        {30.0, 38.0, "8 s, as long as the read-ahead"},
    };
    int64_t total = 0;
    for (const Loop& lp : loops) {
        const int64_t a = int64_t(lp.from * kRate), b = int64_t(lp.to * kRate);
        engine.setLoop(true, a, b);
        // Played from inside the loop, as after a click in it, and once just before its end (the wrap comes at once).
        for (const double at : {lp.from + 0.1 * (lp.to - lp.from), lp.to - 0.02}) {
            engine.play(int64_t(at * kRate));
            ntest::sleepMs(600);  // the cue (a Play waits for its own first pages)
            (void)daw::Player::takeDiskMisses();
            loud.store(0);
            for (int e = 0; e < seconds * 4; ++e) {  // edits while it loops (a new snapshot every 250 ms)
                ntest::sleepMs(250);
                song.clips[5].start += (e % 2 ? -480.0 : 480.0);
                engine.setSong(song.bytes(), sources);
            }
            const uint32_t missed = daw::Player::takeDiskMisses();
            const float heard = loud.load();
            total += missed;
            engine.stop();
            ntest::sleepMs(50);
            expect(missed == 0, std::string("loop ") + lp.what + ", played from " + std::to_string(at) + " s: no page late at its wraps (" +
                                    std::to_string(missed) + " frames)");
            expect(heard > 0.05f, std::string("loop ") + lp.what + " sounds (peak " + std::to_string(heard) + ")");
        }
    }
    // The loop moved while playing: its new start and end come in before the playhead reaches them.
    engine.setLoop(true, 5 * kRate, 7 * kRate);
    engine.play(5 * kRate);
    ntest::sleepMs(600);
    (void)daw::Player::takeDiskMisses();
    for (int k = 0; k < 6; ++k) {
        const int64_t s = int64_t((12 + 6 * k) * kRate);
        engine.setLoop(true, s, s + 2 * kRate);  // the playhead plays on to it (after the old loop, as in Live)
        ntest::sleepMs(400);
        engine.play(s + kRate / 2);  // a Play while playing: the old place fades out as the new one starts
        ntest::sleepMs(2500);
    }
    const uint32_t moved = daw::Player::takeDiskMisses();
    engine.stop();
    out->stop();
    std::printf("     %lld frames late in all loops, %u after moving the loop\n", (long long)total, moved);
    // A loop moved and played from: Play cues the new place, and the old one's fade-out finds its pages too.
    expect(moved == 0, "moved loops played from while playing: no page late (" + std::to_string(moved) + " frames late)");
    fs::remove_all(dir);
    return ntest::finish();
}
