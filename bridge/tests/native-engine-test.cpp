// The native engine (core/NativeEngine.h) plays what the engine itself plays:
// a song with two clips of a WAV, fades, a pan and a loop, rendered through
// NativeEngine in the odd buffer sizes a sound card asks for (300, 17, 512
// frames), against daw::Player straight in its own 128-frame blocks on the
// same snapshot. Every sample must be the same, and a file that isn't there
// plays silent and is reported.
#include <atomic>
#include <cmath>
#include <cstdlib>
#include <cstdio>
#include <cstring>
#include <thread>
#include <unistd.h>
#include <vector>

#include "NativeEngine.h"
#include "NativeOut.h"
#include "daw/snapshot_io.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

struct Bytes {
    std::vector<uint8_t> b;
    template <typename T>
    void put(T v) {
        const auto* p = reinterpret_cast<const uint8_t*>(&v);
        b.insert(b.end(), p, p + sizeof(T));
    }
};

// An ESN1 record: op, size, fields.
void record(Bytes& out, uint8_t op, const Bytes& f) {
    out.put(op);
    out.put(uint32_t(f.b.size()));
    out.b.insert(out.b.end(), f.b.begin(), f.b.end());
}

struct Clip {
    int source;
    double start, length, offset;
    int fadeIn, fadeOut;
};

std::vector<uint8_t> snapshot(const std::vector<Clip>& clips, float pan) {
    Bytes s;
    s.b = {'E', 'S', 'N', '1'};
    s.put(uint16_t(1));
    s.put(uint16_t(0));
    Bytes f;
    f.put(uint32_t(1)), f.put(uint32_t(clips.size()));
    record(s, 1, f);
    f = {};
    f.put(uint32_t(0)), f.put(0.8f), f.put(pan), f.put(uint8_t(0)), f.put(uint8_t(0)), f.put(int32_t(-1));
    record(s, 2, f);
    f = {};
    f.put(1.0f);
    record(s, 8, f);
    int order = 0;
    for (const Clip& c : clips) {
        f = {};
        f.put(int32_t(0)), f.put(c.start), f.put(c.length), f.put(int32_t(c.source)), f.put(c.offset), f.put(int32_t(-1));
        f.put(1.0f), f.put(int32_t(c.fadeIn)), f.put(int32_t(c.fadeOut)), f.put(2.0f), f.put(0.0f), f.put(double(order++));
        f.put(int32_t(-1)), f.put(uint8_t(0)), f.put(int32_t(-1)), f.put(0.0);
        record(s, 11, f);
    }
    return s.b;
}

}  // namespace

int main() {
    // A 48 kHz 16-bit stereo WAV: a sine left, a slower one right.
    constexpr int kRate = 48000, kFrames = 3 * kRate;
    std::vector<int16_t> pcm(std::size_t(kFrames) * 2);
    for (int i = 0; i < kFrames; ++i) {
        pcm[std::size_t(i) * 2] = int16_t(std::lround(16000 * std::sin(2 * 3.14159265358979323846 * 440 * i / kRate)));
        pcm[std::size_t(i) * 2 + 1] = int16_t(std::lround(12000 * std::sin(2 * 3.14159265358979323846 * 110 * i / kRate)));
    }
    const fs::path dir = fs::temp_directory_path() / ("native-engine-test-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    const fs::path file = dir / "tone.wav";
    {
        Bytes w;
        const uint32_t bytes = uint32_t(pcm.size() * 2);
        w.b = {'R', 'I', 'F', 'F'};
        w.put(uint32_t(36 + bytes));
        for (char c : std::string("WAVEfmt ")) w.put(c);
        w.put(uint32_t(16)), w.put(uint16_t(1)), w.put(uint16_t(2)), w.put(uint32_t(kRate)), w.put(uint32_t(kRate * 4));
        w.put(uint16_t(4)), w.put(uint16_t(16));
        for (char c : std::string("data")) w.put(c);
        w.put(bytes);
        const auto* p = reinterpret_cast<const uint8_t*>(pcm.data());
        w.b.insert(w.b.end(), p, p + bytes);
        writeFile(file, std::string(w.b.begin(), w.b.end()));
    }
    const std::string kHash(64, 'a'), kGone(64, 'b');

    const std::vector<Clip> clips = {{0, 1000, 60000, 0, 4800, 9600}, {0, 70000, 50000, 24000, 0, 2400}, {1, 130000, 20000, 0, 0, 0}};
    const auto snap = snapshot(clips, -0.3f);

    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kHash ? file : fs::path(); }));
    expect(engine.setSong(snap, {{0, kHash}, {1, kGone}}), "takes the snapshot");
    std::vector<uint8_t> junk = {'n', 'o', 'p', 'e'};
    expect(!engine.setSong(junk, {}), "refuses bytes that aren't a snapshot");
    // The loader decodes the file (it reports the missing one after it, in source order).
    std::vector<std::string> missing;
    for (int i = 0; i < 400 && missing.empty(); ++i) {
        missing = engine.take().missing;
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    expect(missing.size() == 1 && missing[0] == kGone, "a file that isn't there is reported");
    engine.setLoop(true, 100000, 150000);
    engine.play(0);

    // The reference: the same snapshot, the same samples, straight into daw::Player.
    daw::Snapshot ref;
    daw::readSnapshot(snap.data(), snap.size(), ref);
    std::vector<float> planar(pcm.size());
    for (int i = 0; i < kFrames; ++i)
        for (int c = 0; c < 2; ++c) planar[std::size_t(c) * kFrames + std::size_t(i)] = pcm[std::size_t(i) * 2 + std::size_t(c)] / 32768.0f;
    ref.sources = {daw::Source{planar.data(), kFrames, 2}, daw::Source{}};
    ref.prepare();
    daw::Player player;
    player.declick = true;
    daw::Transport t;
    t.playing = true;
    t.loop = true, t.loopStart = 100000, t.loopEnd = 150000;

    constexpr int kTotal = 4 * kRate;  // past the loop's end several times
    std::vector<float> wantL(kTotal), wantR(kTotal), gotL(kTotal), gotR(kTotal);
    for (int at = 0; at < kTotal; at += 128) {
        float peaks[daw::kMaxTracks], master = 0;
        player.process(ref, t, wantL.data() + at, wantR.data() + at, 128, peaks, master);
    }
    const int sizes[] = {300, 17, 512, 128, 1};
    for (int at = 0, k = 0; at < kTotal; ++k) {
        const int n = std::min(sizes[k % 5], kTotal - at);
        engine.render(gotL.data() + at, gotR.data() + at, n);
        at += n;
    }
    int differ = 0;
    double loud = 0;
    for (int i = 0; i < kTotal; ++i) {
        if (gotL[std::size_t(i)] != wantL[std::size_t(i)] || gotR[std::size_t(i)] != wantR[std::size_t(i)]) ++differ;
        loud = std::max(loud, double(std::fabs(gotL[std::size_t(i)])));
    }
    expect(loud > 0.1, "it plays the file (peak " + std::to_string(loud) + ")");
    expect(differ == 0, "every sample equals the engine's own render (" + std::to_string(differ) + " differ of " +
                            std::to_string(2 * kTotal) + ")");
    const auto st = engine.take();
    expect(st.playing && st.position >= 100000 && st.position < 150000, "the playhead loops (at " + std::to_string(st.position) + ")");
    expect(st.peaks.size() == 2 && st.peaks[0] > 0 && st.peaks[1] > 0, "track and Main meters move");

    engine.stop();
    float l[128], r[128];
    engine.render(l, r, 128);
    engine.render(l, r, 128);
    expect(!engine.take().playing, "Stop stops");
    // The Mac's sound output, only when asked (it opens the real device; silence is all it plays).
    if (std::getenv("NATIVE_OUT_DEVICE")) {
        std::atomic<long> pulled{0};
        auto out = NativeOut::make(false);
        std::string error;
        const bool started = out->start([&](float* l, float* r, int n) {
            std::fill(l, l + n, 0.0f);
            std::fill(r, r + n, 0.0f);
            pulled += n;
        }, error);
        std::this_thread::sleep_for(std::chrono::milliseconds(500));
        out->stop();
        expect(started && pulled > 12000, "the sound output pulls the engine (" + std::to_string(pulled.load()) + " frames in 0.5 s" +
                                             (error.empty() ? "" : ", " + error) + ")");
    }
    fs::remove_all(dir);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
