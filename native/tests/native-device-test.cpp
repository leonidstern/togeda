// The output unplugged, another one plugged in, and the computer asleep, while playing, recording and exporting
// (rec 24, from Logic's, Live's and Pro Tools' release notes: "recording no longer lost when the audio device is
// disconnected", "playback resumes after sleep"). The native engine plays two tracks (one through Test Delay's
// chain) into a fake output (fake-out.h: NativeOut's interface with unplug, plugIn, sleep and wake) while it
// records track 1's output after its fader, and an export runs while the output is asleep. It checks:
//
//   events     the output says Lost, Back, Sleep, Wake through NativeOut::setEvents, in that order
//   kept       while the output is gone or asleep the song stays loaded and the playhead stays where it was
//   resumes    with the new output (another buffer size) every timeline frame is heard once, the same samples an
//              export of the song makes, before and after each change (play is pressed again if the engine
//              stopped on Lost: either is fine, the place and the song are what must stay)
//   take       the take runs from where it started to where it stopped with nothing missing, the same samples
//              as the track's stem
//   export     an export made while the output sleeps is the same to the bit as one made before
//
// The engine waits while nothing pulls it; Bridge (nativeOutEvent) only tells the page, and MacOut restarts
// itself on the new output or after wake (recs 24), so the checks hold with no handler here.
//
//   native-device-test      about 8 s
#include <unistd.h>
#include <cstdlib>
#include <fstream>

#include "NativeExport.h"
#include "esn1.h"
#include "fake-out.h"
#include "native-test-util.h"

using namespace bridge;
using ntest::expect;

int main() {
    constexpr int kRate = 48000;
    const fs::path dir = fs::temp_directory_path() / ("native-device-test-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    const std::string hashA(64, 'a'), hashB(64, 'b');
    const fs::path fileA = dir / "a.wav", fileB = dir / "b.wav";
    esn1::writeBytes(fileA.string(), esn1::sineWav(kRate, 2, 12 * kRate, 440.0));
    esn1::writeBytes(fileB.string(), esn1::sineWav(kRate, 2, 12 * kRate, 330.0));

    esn1::Song song;
    song.tracks.resize(2);
    song.tracks[0].gain = 0.5f;
    song.tracks[1].gain = 0.6f, song.tracks[1].pan = -0.3f, song.tracks[1].link = 0;
    for (int t = 0; t < 2; ++t) {
        esn1::Clip c;
        c.track = t, c.source = t, c.start = 0, c.length = 10.0 * kRate, c.fadeIn = 480;
        song.clips.push_back(c);
    }
    const std::vector<uint8_t> snap = song.bytes();
    const std::vector<std::pair<int, std::string>> sources = {{0, hashA}, {1, hashB}};

    // ---- The reference: an export of the mix and of track 1 as heard, through its own print chain ----
    const auto delayChain = [&](int stream, bool live) {
        auto c = std::make_shared<Chain>(stream, kRate, [](std::vector<uint8_t>) {}, live);
        c->setSlots({ntest::slotOf(ntest::testPlugin("Test:Bridge:Delay:1", kRate), "Test:Bridge:Delay:1")});
        c->refreshLatency();
        return c;
    };
    constexpr int64_t kEnd = 6 * kRate;
    std::atomic<bool> no{false};
    const auto exportTo = [&](const fs::path& to) {
        ExportJob j;
        j.snapshot = snap;
        j.sources = {{0, fileA, hashA}, {1, fileB, hashB}};
        j.start = 0, j.end = kEnd;
        j.format = 1, j.bext = false, j.heard = true, j.dir = to;
        j.prints = {{1, delayChain(9, false), ""}};
        j.passes = {{"mix", "mix.wav", -1, 2, false, 1.0f, "mix"}, {"t1", "t1.wav", 1, 2, false, 1.0f, "t1"}};
        return runExport(j, [](double) {}, no);
    };
    const ExportOut ref = exportTo(dir / "ref");
    ntest::Wav mix, stem;
    const bool refOk = ref.error.empty() && ntest::readWav(ref.files[0].path, mix) && ntest::readWav(ref.files[1].path, stem);
    expect(refOk, "the reference export (" + ref.error + ")");
    if (!refOk) return ntest::finish();

    // ---- The engine on the fake output ----
    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) -> fs::path { if (h == hashA) return fileA; if (h == hashB) return fileB; return {}; }));
    engine.setLinks({{0, delayChain(1, true)}});
    engine.setTempo(120, 4, 4);
    engine.setSong(snap, sources);
    expect(ntest::waitHeld(engine, 2), "the files are decoded");

    ntest::FakeOut out(kRate, "Built-in Output");
    out.setBuffer(256);
    std::mutex em;
    std::vector<NativeOut::Event> events;
    bool stoppedOnLost = false;
    out.setEvents([&](NativeOut::Event e) {
        std::lock_guard<std::mutex> l(em);
        events.push_back(e);
    });
    // What was heard, by timeline frame: each frame's sample on the left and how often it was heard.
    std::vector<float> heardL(size_t(kEnd), 0), heardR(size_t(kEnd), 0);
    std::vector<uint8_t> times(size_t(kEnd), 0);
    // The timeline frame of the next sample out: the engine renders 128-frame blocks and keeps what a short cycle
    // didn't take for the next one, so a cycle's frames follow the last cycle's, once play has started (the
    // first cycle that plays is a whole number of blocks: 256 frames).
    int64_t cursor = -1, skew = 0;
    engine.setHostRate(out.hostRate());
    std::string error;
    const bool started = out.start([&](float* l, float* r, int n, uint64_t host) {
        engine.render(l, r, n, host);
        const int64_t pos = engine.position();
        if (cursor < 0) {
            if (pos == 0) return;  // cueing
            cursor = pos - n;
        }
        for (int i = 0; i < n; ++i) {
            const int64_t f = cursor + i;
            if (f < 0 || f >= kEnd) continue;
            heardL[size_t(f)] = l[i], heardR[size_t(f)] = r[i];
            if (times[size_t(f)] < 255) ++times[size_t(f)];
        }
        cursor += n;
        if (pos - cursor < 0 || pos - cursor >= 128) ++skew, cursor = pos;  // not where the engine is: say so, follow it
    }, error);
    expect(started, "the fake output starts (" + error + ")");
    const auto until = [&](int64_t frame) {
        for (int i = 0; i < 2000 && engine.position() < frame; ++i) ntest::sleepMs(5);
        return engine.position() >= frame;
    };
    const auto playingNow = [&] { return engine.playingOrAsked(); };

    engine.play(0);
    until(kRate / 2);
    std::string recError;
    const int64_t recFrom = engine.position();  // before the take starts: the engine moves on meanwhile
    const bool recording = engine.recordStart(1, -1, nullptr, 0, recError);
    expect(recording, "a take of track 2's output starts (" + recError + ")");

    // ---- Unplugged while playing and recording ----
    until(kRate);
    out.unplug();
    const int64_t atLost = engine.position();
    ntest::sleepMs(300);
    const bool kept1 = engine.position() == atLost && engine.held() == 2 && engine.recording();
    out.plugIn(64, "USB Interface");
    if (!playingNow()) stoppedOnLost = true, engine.play(engine.position());
    expect(kept1, "unplugged: the playhead stays at " + std::to_string(atLost) + ", the song and the take are kept");
    expect(until(atLost + kRate / 2), "a new output at 64 frames: play goes on from there");

    // ---- Asleep, with an export running meanwhile ----
    until(2 * kRate);
    out.sleep();
    const int64_t atSleep = engine.position();
    ExportOut during;
    std::thread exporter([&] { during = exportTo(dir / "asleep"); });
    exporter.join();
    ntest::sleepMs(200);
    const bool kept2 = engine.position() == atSleep && engine.held() == 2 && engine.recording();
    out.wake();
    if (!playingNow()) stoppedOnLost = true, engine.play(engine.position());
    expect(kept2, "asleep: the playhead stays, the song and the take are kept");
    const auto bytes = [](const fs::path& p) {
        std::ifstream f(p, std::ios::binary);
        return std::vector<uint8_t>(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>());
    };
    expect(during.error.empty() && during.files.size() == 2 && bytes(during.files[0].path) == bytes(ref.files[0].path) &&
               bytes(during.files[1].path) == bytes(ref.files[1].path),
           "an export made while the output sleeps is the same to the bit (" + during.error + ")");

    // ---- Another device again: 512 frames ----
    until(3 * kRate);
    out.unplug();
    out.plugIn(512, "Headphones");
    if (!playingNow()) stoppedOnLost = true, engine.play(engine.position());
    until(4 * kRate);
    const int64_t recTo = engine.position();
    const NativeEngine::Take take = engine.recordStop();
    // Past 5 s by more than a block: position() counts the leftover of the last block, not heard yet, so stopping
    // right at 5 s could leave a 64-frame piece before it unheard (1 run in 8 at 512 frames).
    until(5 * kRate + 1024);
    engine.stop();
    out.stop();

    {
        std::lock_guard<std::mutex> l(em);
        const std::vector<NativeOut::Event> want = {NativeOut::Event::Lost, NativeOut::Event::Back, NativeOut::Event::Sleep,
                                                    NativeOut::Event::Wake, NativeOut::Event::Lost, NativeOut::Event::Back};
        expect(events == want, "the output said Lost, Back, Sleep, Wake, Lost, Back (" + std::to_string(events.size()) + " events)");
    }
    if (stoppedOnLost) std::printf("     note: the engine stopped on a lost output; the test pressed Play there again\n");

    // Every frame up to 5 s heard once, as the export has it.
    int64_t twice = 0, never = 0, off = 0, firstOff = -1, lastOff = -1;
    double worst = 0;
    for (int64_t f = 0; f < 5 * kRate; ++f) {
        if (times[size_t(f)] == 0) { ++never; continue; }
        if (times[size_t(f)] > 1) ++twice;
        if (f < 128) continue;  // a plug-in fades in over play's first block (live edits 2); the export has no fade
        const double d = std::max(std::fabs(heardL[size_t(f)] - mix.ch[0][size_t(f)]), std::fabs(heardR[size_t(f)] - mix.ch[1][size_t(f)]));
        if (d > 1e-5) {
            if (firstOff < 0) firstOff = f;
            lastOff = f, ++off;
        }
        worst = std::max(worst, d);
    }
    expect(never == 0 && twice == 0 && skew == 0, "every frame to 5 s was heard once across the changes (" + std::to_string(never) +
                                                      " never, " + std::to_string(twice) + " twice, " + std::to_string(skew) + " jumps)");
    expect(off == 0, "and is what the export has there, plug-in included (" + std::to_string(off) + " off, first at " +
                         std::to_string(firstOff) + ", last at " + std::to_string(lastOff) + ", worst " + std::to_string(worst) + ")");

    // The take: from where it started to where it stopped, whole, the track's stem.
    const int64_t takeFrames = int64_t(take.pcm.size() / 2);
    int64_t tOff = 0;
    for (int64_t i = 0; i < takeFrames && take.start + i < kEnd; ++i) {
        const int64_t f = take.start + i;
        if (std::fabs(take.pcm[size_t(2 * i)] - stem.ch[0][size_t(f)]) > 1e-5 || std::fabs(take.pcm[size_t(2 * i + 1)] - stem.ch[1][size_t(f)]) > 1e-5) ++tOff;
    }
    expect(!take.lost && take.start >= recFrom && take.start <= recFrom + 1024 && std::llabs(take.start + takeFrames - recTo) <= 1024,
           "the take runs from " + std::to_string(take.start) + " to " + std::to_string(take.start + takeFrames) + " (asked " +
               std::to_string(recFrom) + " to " + std::to_string(recTo) + "), nothing lost");
    expect(takeFrames > 0 && tOff == 0, "and holds the track's output across the changes (" + std::to_string(tOff) + " frames off)");

    fs::remove_all(dir);
    return ntest::finish();
}
