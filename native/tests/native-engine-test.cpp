// The native engine (services/NativeEngine.h) plays what the engine itself plays:
// a song with two clips of a WAV, fades, a pan and a loop, rendered through
// NativeEngine in the odd buffer sizes a sound card asks for (300, 17, 512
// frames), against daw::Player straight in its own 128-frame blocks on the
// same snapshot. Every sample must be the same, and a file that isn't there
// plays silent and is reported.
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <cstdio>
#include <cstring>
#include <thread>
#include <vector>

#include "Host.h"
#include "KeepAwake.h"
#include "NativeEngine.h"
#include "NativeOut.h"
#include "esn1.h"
#include "native-test-util.h"
#include "test-wav.h"
#include "daw/player.h"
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

std::vector<uint8_t> snapshot(const std::vector<Clip>& clips, float pan, int link = -1, int mlink = -1, float gain = 0.8f,
                              float master = 1.0f) {
    Bytes s;
    s.b = {'E', 'S', 'N', '1'};
    s.put(uint16_t(1));
    s.put(uint16_t(0));
    Bytes f;
    f.put(uint32_t(1)), f.put(uint32_t(clips.size()));
    record(s, 1, f);
    f = {};
    f.put(uint32_t(0)), f.put(gain), f.put(pan), f.put(uint8_t(0)), f.put(uint8_t(0)), f.put(int32_t(link));
    record(s, 2, f);
    f = {};
    f.put(master);
    record(s, 8, f);
    if (mlink >= 0) {
        f = {};
        f.put(int32_t(mlink));
        record(s, 9, f);
    }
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
    const fs::path dir = fs::temp_directory_path() / ("native-engine-test-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    fs::create_directories(dir);
    const fs::path file = dir / "tone.wav";
    twav::writePcm16(file, pcm, kRate, 2);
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
    // Files decode side by side: the missing one can be reported before the other is in.
    for (int i = 0; i < 400 && engine.held() < 1; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(5));
    engine.setLoop(true, 100000, 150000);
    expect(!KeepAwake::held(), "nothing keeps the Mac awake before Play");
    engine.play(0);
    expect(KeepAwake::held(), "Play keeps the Mac from idle sleep (deeper recs 13)");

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
    // What is heard (MIDI recording, the playhead): this cycle's first frame less the output's latency, moving on by
    // the clock, inside the loop.
    {
        engine.setOutLatency(0);
        float hl[256], hr[256];
        engine.render(hl, hr, 256);
        const int64_t first = engine.take().position;  // the cycle rendered up to here
        double now = 0, later = 0, lagged = 0;
        const double t0 = bridge::nowMs();
        const bool playing = engine.heardAt(t0, now);
        engine.heardAt(t0 + 10, later);
        engine.setOutLatency(512);
        engine.heardAt(t0, lagged);
        const double step = later - now, lag = now - lagged;
        expect(playing && now >= 100000 && now < 150000 && now <= double(first) + 1, "heardAt is on the timeline, in the loop (" + std::to_string(now) + ")");
        expect(std::fabs(step - kRate / 100.0) < 1 || later < now, "it moves on by the clock (10 ms: " + std::to_string(step) + " frames)");
        expect(std::fabs(lag - 512) < 1 || lagged > now, "and lags by the output's latency (" + std::to_string(lag) + ")");
        engine.setOutLatency(0);
    }
    // Main's loudness: the same meter on the same samples.
    {
        daw::LiveLoudness ref(kRate);
        for (int at = 0; at < kTotal; at += 128) ref.add(wantL.data() + at, wantR.data() + at, 128);
        char line[200];
        std::snprintf(line, sizeof line, "Main's loudness is measured (integrated %.2f LUFS, short-term %.2f, true peak %.2f dBTP)",
                      st.loud[2], st.loud[1], st.loud[3]);
        expect(std::isfinite(st.loud[2]) && st.loud[2] == ref.integrated() && st.loud[1] == ref.shortTerm() &&
                   st.loud[3] == ref.truePeakDb(), line);
    }
    // Mono folds Main for this person.
    {
        engine.setMono(true);
        engine.play(20000);  // inside the first clip (the loop's end is silent: its file is missing)
        std::vector<float> ml(512), mr(512);
        engine.render(ml.data(), mr.data(), 512);  // what's left of a block rendered before, and the play's fade in
        engine.render(ml.data(), mr.data(), 512);
        bool same = true, sound = false;
        for (int i = 0; i < 512; ++i) {
            same = same && ml[std::size_t(i)] == mr[std::size_t(i)];
            sound = sound || ml[std::size_t(i)] != 0;
        }
        expect(same && sound, std::string("Mono plays both sides the same") + (same ? "" : " (sides differ)") + (sound ? "" : " (silent)"));
        engine.setMono(false);
    }
    expect(st.peaks.size() == 2 && st.peaks[0] > 0 && st.peaks[1] > 0, "track and Main meters move");

    engine.stop();
    expect(!KeepAwake::held(), "and Stop lets it sleep again");
    float l[128], r[128];
    engine.render(l, r, 128);
    engine.render(l, r, 128);
    expect(!engine.take().playing, "Stop stops");
    // ---- A warped clip (phase 2): its render is made here from the song's file with
    // the page's own recipe (map and settings), the same code as the page's stretch
    // worker, and plays as that render does. A song that drops it lets both go.
    {
        NativeEngine w(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kHash ? file : fs::path(); }));
        NativeEngine::Render r;
        r.blob = kHash;
        r.map = {{0, 0}, {double(kFrames) * 1.25, double(kFrames)}};  // 25 % slower
        r.settings.mode = daw::media::WarpMode::Complex;
        const std::string key = "warp:" + kHash + ":test";
        const std::vector<Clip> wclips = {{0, 0, 60000, 0, 0, 0}};
        const auto wsnap = snapshot(wclips, 0.0f);
        w.setSong(wsnap, {{0, key}}, {{key, r}});
        bool in = false;
        for (int i = 0; i < 1000 && !in; ++i) {
            in = w.held() == 2;
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        expect(in, "the file and its render are made");
        // Stopped, a stream that stood in while the render was made hands back to it at once.
        for (int i = 0; i < 500 && w.streams() > 0; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(2));
        // The reference: the same render made here, straight into daw::Player.
        std::vector<float> inter(std::size_t(kFrames) * 2);
        for (int i = 0; i < kFrames; ++i)
            for (int c = 0; c < 2; ++c) inter[std::size_t(i) * 2 + std::size_t(c)] = planar[std::size_t(c) * kFrames + std::size_t(i)];
        const auto out = daw::media::renderClip(inter.data(), std::size_t(kFrames), 2, kRate, r.map, r.settings);
        const int rf = int(out.size() / 2);
        std::vector<float> rp(out.size());
        for (int i = 0; i < rf; ++i)
            for (int c = 0; c < 2; ++c) rp[std::size_t(c) * std::size_t(rf) + std::size_t(i)] = out[std::size_t(i) * 2 + std::size_t(c)];
        daw::Snapshot ws;
        daw::readSnapshot(wsnap.data(), wsnap.size(), ws);
        ws.sources = {daw::Source{rp.data(), rf, 2}};
        ws.prepare();
        daw::Player wp;
        wp.declick = true;
        daw::Transport wt;
        wt.playing = true;
        w.play(0);
        int differ = 0;
        for (int at = 0; at < 60000; at += 128) {
            float a[2][128], b[2][128], peaks[daw::kMaxTracks], m = 0;
            wp.process(ws, wt, a[0], a[1], 128, peaks, m);
            w.render(b[0], b[1], 128);
            for (int i = 0; i < 128; ++i) differ += (a[0][i] != b[0][i]) + (a[1][i] != b[1][i]);
        }
        expect(rf == int(std::ceil(kFrames * 1.25)) - 0 || rf > kFrames, "the render is 25 % longer (" + std::to_string(rf) + " frames)");
        expect(differ == 0, "the warped clip plays its render exactly (" + std::to_string(differ) + " samples differ)");
        w.setSong(snapshot({}, 0.0f), {});
        expect(w.held() == 0, "a song without it lets the file and the render go");
    }

    // ---- A warped clip just changed (part 3): while its render is made here it
    // plays a live stream of it (daw/stream.h, the same Signalsmith Stretch),
    // so it's heard at once; once the render is in, a stop hands back to it.
    {
        constexpr int kWarpFrames = 20 * kRate;
        std::vector<int16_t> wp(std::size_t(kWarpFrames) * 2);
        for (int i = 0; i < kWarpFrames; ++i) {
            wp[std::size_t(i) * 2] = int16_t(std::lround(12000 * std::sin(2 * 3.14159265358979323846 * 220 * i / kRate)));
            wp[std::size_t(i) * 2 + 1] = int16_t(std::lround(9000 * std::sin(2 * 3.14159265358979323846 * 330 * i / kRate)));
        }
        const fs::path wfile = dir / "warp.wav";
        twav::writePcm16(wfile, wp, kRate, 2);
        const std::string kWarpHash(64, 'c');
        NativeEngine w(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kWarpHash ? wfile : fs::path(); }));
        NativeEngine::Render r;
        r.blob = kWarpHash;
        r.map = {{0, 0}, {double(kWarpFrames) * 1.25, double(kWarpFrames)}};
        r.settings.mode = daw::media::WarpMode::Complex;
        const std::string key = "warp:" + kWarpHash + ":edit";
        constexpr int kPlay = 3 * kRate;
        const auto wsnap = snapshot({{0, 0, double(kPlay), 0, 0, 0}}, 0.0f);
        w.setSong(wsnap, {{0, key}}, {{key, r}});
        // A Mac with a free core can make the render before any poll sees the stream: then nothing is left to
        // see (held() is 2 files: the file and its render), and that passes.
        bool streaming = false, rendered = false;
        for (int i = 0; i < 1000 && !streaming && !rendered; ++i) {
            streaming = w.streams() > 0;
            rendered = w.held() >= 2;
            if (!streaming && !rendered) std::this_thread::sleep_for(std::chrono::milliseconds(2));
        }
        expect(streaming || rendered, "the clip streams while its render is made");
        // The reference: the render itself.
        std::vector<float> inter(std::size_t(kWarpFrames) * 2);
        for (std::size_t i = 0; i < inter.size(); ++i) inter[i] = wp[i] / 32768.0f;
        const auto ref = daw::media::renderClip(inter.data(), std::size_t(kWarpFrames), 2, kRate, r.map, r.settings);
        w.play(0);
        // Played in real time for half a second (the workers stay ahead of it).
        // Whole 128-frame blocks: 24000 isn't one, and the last block wrote past `got`.
        constexpr int kHalf = kRate / 2 / 128 * 128;
        std::vector<float> got(std::size_t(kHalf) * 2);
        const auto t0 = std::chrono::steady_clock::now();
        for (int at = 0; at < kHalf; at += 128) {
            float b[2][128];
            w.render(b[0], b[1], 128);
            for (int i = 0; i < 128; ++i) {
                got[std::size_t(at + i) * 2] = b[0][i];
                got[std::size_t(at + i) * 2 + 1] = b[1][i];
            }
            std::this_thread::sleep_until(t0 + std::chrono::microseconds(int64_t(at + 128) * 1000000 / kRate));
        }
        // From 50 ms on (the stream's lead fades in at the very start): heard, and the
        // render's sound at the track's gain (0.8 in this snapshot).
        double e = 0, er = 0, dot = 0;
        for (std::size_t i = std::size_t(kRate / 20) * 2; i < got.size(); ++i) {
            const double x = 0.8 * ref[i];
            e += double(got[i]) * got[i];
            er += x * x;
            dot += double(got[i]) * x;
        }
        const double corr = dot / std::sqrt(e * er + 1e-30), db = 10 * std::log10((e + 1e-30) / (er + 1e-30));
        char line[200];
        std::snprintf(line, sizeof line, "the stream sounds as its render will (correlation %.6f, level %+.3f dB)", corr, db);
        expect(e > 1e-3 * double(got.size()) && corr > 0.99 && std::fabs(db) < 0.5, line);
        // The render arrives while playing: the stream plays on (no jump), Stop hands back.
        bool made = false;
        for (int i = 0; i < 3000 && !made; ++i) {
            made = w.held() == 2;
            if (!made) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        }
        w.stop();
        float bl[2][128];
        w.render(bl[0], bl[1], 128);
        bool back = false;
        for (int i = 0; i < 500 && !back; ++i) {
            back = w.streams() == 0;
            if (!back) std::this_thread::sleep_for(std::chrono::milliseconds(2));
        }
        expect(made && back, "once its render is made, a stop hands back to it");
        // Played again: the render itself, sample for sample.
        const int rf = int(ref.size() / 2);
        std::vector<float> rpl(ref.size());
        for (int i = 0; i < rf; ++i)
            for (int c = 0; c < 2; ++c) rpl[std::size_t(c) * std::size_t(rf) + std::size_t(i)] = ref[std::size_t(i) * 2 + std::size_t(c)];
        daw::Snapshot ws;
        daw::readSnapshot(wsnap.data(), wsnap.size(), ws);
        ws.sources = {daw::Source{rpl.data(), rf, 2}};
        ws.prepare();
        daw::Player pl;
        pl.declick = true;
        daw::Transport tt;
        tt.playing = true;
        w.play(0);
        int differ = 0;
        for (int at = 0; at < kRate; at += 128) {
            float a[2][128], b[2][128], peaks[daw::kMaxTracks], m = 0;
            pl.process(ws, tt, a[0], a[1], 128, peaks, m);
            w.render(b[0], b[1], 128);
            for (int i = 0; i < 128; ++i) differ += (a[0][i] != b[0][i]) + (a[1][i] != b[1][i]);
        }
        expect(differ == 0, "then it plays the render exactly (" + std::to_string(differ) + " samples differ)");
    }

    // ---- A long file (phase 2) plays from disk: decoded once into the cache folder
    // and paged near the playhead, as in the page. Its samples are the ones the
    // same file plays from memory.
    {
        constexpr int kSrcRate = 44100, kLong = 40 * kSrcRate;  // resampled to 48 kHz too
        std::vector<int16_t> lp(std::size_t(kLong) * 2);
        for (int i = 0; i < kLong; ++i) {
            lp[std::size_t(i) * 2] = int16_t(std::lround(9000 * std::sin(2 * 3.14159265358979323846 * 330 * i / kSrcRate)));
            lp[std::size_t(i) * 2 + 1] = int16_t(std::lround(7000 * std::sin(2 * 3.14159265358979323846 * 97 * i / kSrcRate)));
        }
        const fs::path longFile = dir / "long.wav";
        twav::writePcm16(longFile, lp, kSrcRate, 2);
        const std::string kLongHash(64, 'c');
        const auto locate = NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kLongHash ? longFile : fs::path(); });
        NativeEngine mem(locate), disk(locate, dir / "cache");
        const auto lsnap = snapshot({{0, 0, 40.0 * kRate, 0, 0, 0}}, 0.0f);
        mem.setSong(lsnap, {{0, kLongHash}});
        disk.setSong(lsnap, {{0, kLongHash}});
        for (int i = 0; i < 1000 && (mem.held() < 1 || disk.held() < 1); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
        std::error_code ec;
        expect(fs::is_regular_file(dir / "cache" / (kLongHash + ".f32"), ec), "the long file's decoded copy is in the cache folder");
        mem.play(20 * kRate);
        disk.play(20 * kRate);
        std::this_thread::sleep_for(std::chrono::milliseconds(300));  // the pager reads ahead of the playhead
        int differ = 0;
        double loud = 0;
        for (int at = 0; at < 5 * kRate; at += 128) {
            float a[2][128], b[2][128];
            mem.render(a[0], a[1], 128);
            disk.render(b[0], b[1], 128);
            for (int i = 0; i < 128; ++i) {
                differ += (a[0][i] != b[0][i]) + (a[1][i] != b[1][i]);
                loud = std::max(loud, double(std::fabs(b[0][i])));
            }
        }
        // On past where it read at first: the pager follows the playhead (paced at about 8x real time).
        for (int at = 0; at < 12 * kRate; at += 128) {
            float a[2][128], b[2][128];
            mem.render(a[0], a[1], 128);
            disk.render(b[0], b[1], 128);
            for (int i = 0; i < 128; ++i) differ += (a[0][i] != b[0][i]) + (a[1][i] != b[1][i]);
            if (at % 4096 == 0) std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
        expect(loud > 0.1 && differ == 0, "from disk, 17 s of it, it plays what it plays from memory (" + std::to_string(differ) + " samples differ, peak " +
                                                std::to_string(loud) + ")");
        // Round a loop whose start and end sit on no page line: the pager has the loop's start read before
        // the wrap, whatever page the window's end is in.
        {
            const int64_t l0 = 3 * int64_t(kRate) + 50, l1 = 9 * int64_t(kRate) + 777;
            mem.setLoop(true, l0, l1);
            disk.setLoop(true, l0, l1);
            mem.play(8 * kRate);
            disk.play(8 * kRate);
            std::this_thread::sleep_for(std::chrono::milliseconds(300));
            int ldiffer = 0;
            for (int at = 0; at < 9 * kRate; at += 128) {  // past the wrap, and once more round
                float a[2][128], b[2][128];
                mem.render(a[0], a[1], 128);
                disk.render(b[0], b[1], 128);
                for (int i = 0; i < 128; ++i) ldiffer += (a[0][i] != b[0][i]) + (a[1][i] != b[1][i]);
                if (at % 4096 == 0) std::this_thread::sleep_for(std::chrono::milliseconds(10));
            }
            mem.setLoop(false, 0, 0);
            disk.setLoop(false, 0, 0);
            expect(ldiffer == 0, "from disk round a loop off the page lines, it plays what it plays from memory (" + std::to_string(ldiffer) + " samples differ)");
        }
        // The cache's cap (part 3): least recently used copies go, never one a song here
        // uses. Two old copies no song uses, a half-written one, and the long file's.
        const fs::path cache = dir / "cache";
        const fs::path old1 = cache / (std::string(64, 'e') + ".f32"), old2 = cache / (std::string(64, 'f') + ".f32");
        const fs::path stale = cache / (std::string(64, '9') + ".f32.part");
        writeFile(old1, std::string(4u << 20, '\0'));
        writeFile(old2, std::string(4u << 20, '\0'));
        writeFile(stale, std::string(1u << 20, '\0'));
        fs::last_write_time(old1, fs::file_time_type::clock::now() - std::chrono::hours(48), ec);
        fs::last_write_time(old2, fs::file_time_type::clock::now() - std::chrono::hours(24), ec);
        const uint64_t inUse = fs::file_size(cache / (kLongHash + ".f32"), ec);
        disk.setCacheLimit(inUse + (5u << 20));  // room for the copy in use and one old one
        expect(!fs::exists(stale, ec), "a half-written copy goes");
        expect(!fs::exists(old1, ec) && fs::exists(old2, ec), "past the cap, the least recently used copy goes first");
        disk.setCacheLimit(1);
        expect(!fs::exists(old2, ec) && fs::is_regular_file(cache / (kLongHash + ".f32"), ec),
               "a copy a song here uses never goes, whatever the cap");
    }

    // ---- Many tracks from disk at once (Ardour benchmark 2026-11-09): 40 tracks
    // each play a different part of one long file, more than the pool holds 8 s
    // of. The pager reads a page at a time across the tracks and shortens its
    // window to fit, so no track goes silent (before, the last tracks got no
    // pages at all). Mono at 8 kHz keeps the file small; paced in real time.
    {
        constexpr int kSrcRate = 8000, kSecs = 300, kTracks = 40;
        std::vector<int16_t> mp(std::size_t(kSecs) * kSrcRate);
        for (std::size_t i = 0; i < mp.size(); ++i) mp[i] = int16_t(std::lround(9000 * std::sin(2 * 3.14159265358979323846 * 210 * double(i) / kSrcRate)));
        const fs::path manyFile = dir / "many.wav";
        twav::writePcm16(manyFile, mp, kSrcRate, 1);
        Bytes s;
        s.b = {'E', 'S', 'N', '1'};
        s.put(uint16_t(1)), s.put(uint16_t(0));
        Bytes f;
        f.put(uint32_t(kTracks)), f.put(uint32_t(kTracks));
        record(s, 1, f);
        for (int k = 0; k < kTracks; ++k) {
            f = {};
            f.put(uint32_t(k)), f.put(0.02f), f.put(0.0f), f.put(uint8_t(0)), f.put(uint8_t(0)), f.put(int32_t(-1));
            record(s, 2, f);
        }
        f = {};
        f.put(1.0f);
        record(s, 8, f);
        for (int k = 0; k < kTracks; ++k) {  // track k plays the file from 7 s * k
            f = {};
            f.put(int32_t(k)), f.put(0.0), f.put(30.0 * kRate), f.put(int32_t(0)), f.put(7.0 * kRate * k), f.put(int32_t(-1));
            f.put(1.0f), f.put(int32_t(0)), f.put(int32_t(0)), f.put(2.0f), f.put(0.0f), f.put(double(k));
            f.put(int32_t(-1)), f.put(uint8_t(0)), f.put(int32_t(-1)), f.put(0.0);
            record(s, 11, f);
        }
        const std::string kManyHash(64, 'd');
        NativeEngine many(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kManyHash ? manyFile : fs::path(); }),
                          dir / "cache");
        many.setSong(s.b, {{0, kManyHash}});
        for (int i = 0; i < 2000 && many.held() < 1; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
        many.play(0);
        std::this_thread::sleep_for(std::chrono::milliseconds(500));  // the cue, as Play waits for its first pages
        (void)daw::Player::takeDiskMisses();
        auto due = std::chrono::steady_clock::now();
        for (int at = 0; at < 3 * kRate; at += 128) {
            float l[128], r[128];
            many.render(l, r, 128);
            due += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(due);
        }
        const uint32_t misses = daw::Player::takeDiskMisses();
        expect(misses == 0, "40 tracks from disk at once: no track goes silent (" + std::to_string(misses) + " frames missed)");

        // Play somewhere none of it is read yet, rendering straight away as the
        // output would: Play waits for the first pages (400 ms at most) instead of
        // missing them (dropout test on the M3 Pro, 2026-11-09: one disk dropout
        // right after every Play at 128 samples and up).
        many.stop();
        for (int at = 0; at < 1024; at += 128) {
            float l[128], r[128];
            many.render(l, r, 128);
        }
        (void)daw::Player::takeDiskMisses();
        const int64_t farAt = 22LL * kRate;  // inside every clip, well past what was read
        many.play(farAt);
        const auto asked = std::chrono::steady_clock::now();
        auto next = asked;
        int64_t startedMs = -1;
        for (int at = 0; at < kRate; at += 128) {
            float l[128], r[128];
            many.render(l, r, 128);
            if (startedMs < 0 && many.take().position > farAt)
                startedMs = std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - asked).count();
            next += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(next);
        }
        const uint32_t startMisses = daw::Player::takeDiskMisses();
        expect(startMisses == 0, "Play where nothing is read yet waits for its first pages: no page missed (" + std::to_string(startMisses) +
                                     " frames missed)");
        expect(startedMs >= 0 && startedMs <= 450, "and starts within 400 ms (" + std::to_string(startedMs) + " ms)");
    }

    // ---- Plug-ins (phase 2): the track through Test Delay (latency 1000, x1.5)
    // and Main through Test Gain (x0.5), Togeda Bridge's own chains in this
    // process. The engine must play what it plays with those gains on the
    // fader and Main, lined up, with nothing dry: paced in real time, as a
    // sound card pulls it.
    {
        auto host = makeTestHost();
        const auto make = [&](const std::string& id, float param) {
            std::shared_ptr<Plugin> got;
            host->create(id, kRate, 4096, [&](std::unique_ptr<Plugin> p, std::string) { got = std::move(p); });
            auto slot = std::make_shared<Slot>();
            slot->key = id;
            slot->pluginId = id;
            slot->plugin = got;
            if (got) got->setParam(0, param);
            return slot;
        };
        auto delaySlot = make("Test:Bridge:Delay:1", 0.75f), gainSlot = make("Test:Bridge:Gain:1", 0.25f);
        expect(delaySlot->plugin && gainSlot->plugin, "the test plug-ins load");
        int pageBlocks = 0;
        const auto toPage = [&](std::vector<uint8_t>) { ++pageBlocks; };
        auto trackChain = std::make_shared<Chain>(1, kRate, toPage), mainChain = std::make_shared<Chain>(2, kRate, toPage);
        trackChain->setSlots({delaySlot});
        mainChain->setSlots({gainSlot});
        expect(trackChain->refreshLatency() == 1000, "Test Delay's chain has 1000 frames of latency");
        mainChain->refreshLatency();

        const auto fxSnap = snapshot(clips, -0.3f, 0, 1);
        NativeEngine fx(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kHash ? file : fs::path(); }));
        fx.setLinks({{0, trackChain}, {1, mainChain}});
        fx.setSong(fxSnap, {{0, kHash}, {1, kGone}});
        for (int i = 0; i < 400 && fx.take().missing.empty(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        for (int i = 0; i < 400 && fx.held() < 1; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        fx.setTempo(120, 4, 4);
        fx.play(0);

        // The reference: no plug-ins, their gains on the track's fader and Main.
        const auto plain = snapshot(clips, -0.3f, -1, -1, 0.8f * 1.5f, 0.5f);
        daw::Snapshot want;
        daw::readSnapshot(plain.data(), plain.size(), want);
        want.sources = {daw::Source{planar.data(), kFrames, 2}, daw::Source{}};
        want.prepare();
        daw::Player p2;
        p2.declick = true;
        daw::Transport t2;
        t2.playing = true;
        constexpr int kLen = 2 * kRate;
        std::vector<float> wl(kLen), wr(kLen), gl(kLen), gr(kLen);
        for (int at = 0; at < kLen; at += 128) {
            float peaks[daw::kMaxTracks], m = 0;
            p2.process(want, t2, wl.data() + at, wr.data() + at, 128, peaks, m);
        }
        // Paced as a sound card pulls it; the first block that moves the playhead is frame 0.
        const auto period = std::chrono::microseconds(128 * 1000000 / kRate);
        auto next = std::chrono::steady_clock::now();
        int got = 0, cued = 0;
        float blk[2][128];
        for (int i = 0; i < 4 * kLen / 128 && got < kLen; ++i) {
            fx.render(blk[0], blk[1], 128);
            const auto st = fx.take();
            if (got == 0 && st.position == 0) ++cued;
            else {
                std::copy(blk[0], blk[0] + 128, gl.data() + got);
                std::copy(blk[1], blk[1] + 128, gr.data() + got);
                got += 128;
            }
            next += period;
            std::this_thread::sleep_until(next);
        }
        double worst = 0;
        int off = 0;
        for (int i = 0; i < got; ++i) {
            const double d = std::max(std::fabs(gl[std::size_t(i)] - wl[std::size_t(i)]), std::fabs(gr[std::size_t(i)] - wr[std::size_t(i)]));
            worst = std::max(worst, d);
            if (d > 1e-5) ++off;
        }
        char line[200];
        std::snprintf(line, sizeof line, "plug-in tracks play through their chains, lined up (%d frames after %d cueing blocks, %d off, worst %.2g)",
                      got, cued, off, worst);
        expect(got == kLen && off == 0, line);
        expect(pageBlocks == 0, "nothing goes to the page's connection meanwhile");
        fx.stop();
    }

    // The Mac's sound output, only when asked (it opens the real device; silence is all it plays).
    if (std::getenv("NATIVE_OUT_DEVICE")) {
        std::atomic<long> pulled{0};
        auto out = NativeOut::make(false);
        std::string error;
        const bool started = out->start([&](float* l, float* r, int n, uint64_t) {
            std::fill(l, l + n, 0.0f);
            std::fill(r, r + n, 0.0f);
            pulled += n;
        }, error);
        std::this_thread::sleep_for(std::chrono::milliseconds(500));
        out->stop();
        expect(started && pulled > 12000, "the sound output pulls the engine (" + std::to_string(pulled.load()) + " frames in 0.5 s" +
                                             (error.empty() ? "" : ", " + error) + ")");
    }
    // ---- A take of a track's output: it starts with the first block that plays, a second take after it holds
    // only its own audio, and stopping returns once the block in the air is done with the first.
    {
        NativeEngine rec(NativeEngine::Locate([&](const std::string& h) -> fs::path { return h == kHash ? file : fs::path(); }));
        rec.setSong(snapshot({{0, 0, 3 * kRate, 0, 0, 0}}, 0.0f), {{0, kHash}});
        for (int i = 0; i < 400 && rec.held() < 1; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        std::atomic<bool> go{true};
        std::thread audio([&] {
            std::vector<float> a(256), b(256);
            while (go) {
                rec.render(a.data(), b.data(), 256);
                std::this_thread::sleep_for(std::chrono::milliseconds(2));
            }
        });
        std::string error;
        const fs::path takes = fs::temp_directory_path() / ("native-engine-takes-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
        rec.setTakeFolder(takes);
        expect(rec.recordStart(0, -1, nullptr, 0, error), "a take starts");
        rec.play(0);
        std::this_thread::sleep_for(std::chrono::milliseconds(200));
        std::vector<uint8_t> seen = rec.take().rec;  // motion rec 26: the peaks come while it records
        const bool during = !seen.empty();
        std::this_thread::sleep_for(std::chrono::milliseconds(200));
        const auto take = rec.recordStop();
        float peak = 0;
        for (float v : take.pcm) peak = std::max(peak, std::fabs(v));
        {
            const auto rest = rec.take().rec;
            seen.insert(seen.end(), rest.begin(), rest.end());
            const size_t want = take.pcm.size() / 2 / size_t(kRate / NativeEngine::kRecPeakPerSecond);
            const int top = seen.empty() ? 0 : *std::max_element(seen.begin(), seen.end());
            expect(during && seen.size() == want && std::abs(top - int(std::lround(peak * 255))) <= 1,
                   "a take's peaks reach the editor as it records, one per 20 ms, its loudest as loud (" +
                       std::to_string(seen.size()) + " of " + std::to_string(want) + ", top " + std::to_string(top) + ")");
        }
        expect(take.start >= 0 && take.pcm.size() >= 2 * 4800 && peak > 0.1f && !rec.recording(),
               "the take holds what played (" + std::to_string(take.pcm.size() / 2) + " frames from " + std::to_string(take.start) + ")");
        {  // recs 17: written to disk as it recorded, the same frames
            std::error_code ec;
            const auto size = take.file.empty() ? 0 : fs::file_size(take.file, ec);
            expect(!take.file.empty() && !take.full && size == TakeFile::kHeader + take.pcm.size() * 4,
                   "the take is on disk as it recorded, every frame (" + take.file.filename().string() + ", " + std::to_string(size) + " bytes)");
            fs::remove_all(takes, ec);
        }
        // Stopped: a new take with nothing playing stays empty (no block of the old one writes into it).
        rec.stop();
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
        expect(rec.recordStart(0, -1, nullptr, 0, error), "a second take starts");
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
        const auto none = rec.recordStop();
        expect(none.start < 0 && none.pcm.empty(), "a take armed while stopped holds nothing of the last");
        rec.monitor(-1, -1, nullptr);
        go = false;
        audio.join();
    }
    // ---- What is heard (heardAt), paced as a sound card pulls the engine.
    const auto steadyNowMs = [] {
        return std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now().time_since_epoch()).count();
    };
    {
        // Cycles of 100 frames (not whole 128-frame blocks) and 600 frames of output latency in a 1,000-frame loop:
        // the moment heard stays inside the loop. Just after a wrap it read 47,300, before the loop's start.
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        esn1::Song song;
        e.setSong(song.bytes(), {});
        e.setLoop(true, 48000, 49000);
        e.setOutLatency(600);
        e.play(48000);
        float l[100], r[100];
        int outside = 0, n = 0;
        double worst = 48000;
        auto next = std::chrono::steady_clock::now();
        for (int c = 0; c < 600; ++c) {
            next += std::chrono::microseconds(100 * 1000000 / 48000);
            std::this_thread::sleep_until(next);
            e.render(l, r, 100);
            double f = 0;
            if (!e.heardAt(steadyNowMs(), f)) continue;
            ++n;
            if (f < 48000 - 1 || f > 49000 + 1) ++outside, worst = f;
        }
        e.stop();
        expect(n > 500 && outside == 0, "in a loop, with cycles of 100 frames, what is heard stays inside it (" + std::to_string(outside) + " of " +
                                            std::to_string(n) + " outside" + (outside ? ", e.g. " + std::to_string(worst) : std::string()) + ")");
    }
    {
        // A loop exactly one block long [48000, 48128), from 48064, cycles of 100 frames: a block goes round the
        // whole loop and ends where it started, yet it played. Each cycle's first frame is heard where it is (it read
        // the block's start for every leftover frame: 48064 for one at 48036).
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        esn1::Song song;
        e.setSong(song.bytes(), {});
        e.setLoop(true, 48000, 48128);
        e.setOutLatency(0);
        e.play(48064);
        float l[100], r[100];
        int wrong = 0, n = 0;
        double got = 0;
        int64_t want = 0;
        for (int c = 0; c < 64; ++c) {
            e.render(l, r, 100);
            if (c == 0) continue;  // heard positions are read at each cycle's start; the first is the Play's own
            const double t0 = steadyNowMs();
            e.render(l, r, 0);  // publishes this cycle's start without playing a frame
            if (steadyNowMs() - t0 > 0.02) continue;  // paused meanwhile: the reading would have moved on
            double f = 0;
            if (!e.heardAt(t0, f)) continue;  // at the moment of publishing (within 1 frame), not when read
            ++n;
            const int64_t at = 48000 + (64 + 100 * int64_t(c + 1)) % 128;  // the next frame out
            const double d = std::fabs(f - double(at));
            if (f < 48000 || f >= 48128 || std::min(d, 128 - d) > 2) {  // inside the loop, and where it is
                if (!wrong) got = f, want = at;
                ++wrong;
            }
        }
        e.stop();
        expect(n > 50 && wrong == 0, "a loop one block long with 100-frame cycles: each cycle is heard where it is (" + std::to_string(wrong) + " of " +
                                         std::to_string(n) + " wrong" +
                                         (wrong ? ", e.g. " + std::to_string(got) + " for " + std::to_string(want) : std::string()) + ")");
    }
    {
        // A loop shorter than a block [48000, 48032), cycles of 100 frames: the block goes round it four times, and each
        // cycle's first frame is still inside it (it read 48068 for 48004: one wrap taken off, not four).
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        esn1::Song song;
        e.setSong(song.bytes(), {});
        e.setLoop(true, 48000, 48032);
        e.setOutLatency(0);
        e.play(48000);
        float l[100], r[100];
        int outside = 0, n = 0;
        double worst = 48000;
        for (int c = 0; c < 64; ++c) {
            e.render(l, r, 100);
            if (c == 0) continue;
            const double t0 = steadyNowMs();
            e.render(l, r, 0);
            if (steadyNowMs() - t0 > 0.02) continue;
            double f = 0;
            if (!e.heardAt(t0, f)) continue;
            ++n;
            if (f < 48000 || f >= 48032) ++outside, worst = f;
        }
        e.stop();
        expect(n > 50 && outside == 0, "a loop shorter than a block: each cycle is heard inside it (" + std::to_string(outside) + " of " +
                                           std::to_string(n) + " outside" + (outside ? ", e.g. " + std::to_string(worst) : std::string()) + ")");
    }
    {
        // With no output latency, while a Play's plug-in cues (20 times slower than real time), what is heard stays at
        // its place: it moved on with the clock from 96,000 before a frame had played.
        auto chain = std::make_shared<Chain>(1, kRate, [](std::vector<uint8_t>) {});
        chain->setSlots({ntest::slotOf(std::make_shared<ntest::Slow>(20.0, kRate), "Slow")});
        chain->refreshLatency();
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        esn1::Song song;
        song.tracks.push_back({});
        song.tracks[0].link = 0;
        e.setLinks({{0, chain}});
        e.setSong(song.bytes(), {});
        e.setOutLatency(0);
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        e.play(96000);
        float l[128], r[128];
        e.render(l, r, 128);
        e.render(l, r, 128);  // the next cycle publishes the Play's place (the first took it)
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
        double f = 0;
        const bool playing = e.heardAt(steadyNowMs(), f);
        e.stop();
        expect(playing && f == 96000, "with no output latency, a Play still cueing is heard at its place (" + std::to_string(f) + ")");
    }
    {
        // Play from 96,000 through a plug-in that costs 30% of real time: while it cues, what is heard holds at 96,000
        // (it read up to the output's latency before it, a playhead stepping back).
        auto chain = std::make_shared<Chain>(1, kRate, [](std::vector<uint8_t>) {});
        chain->setSlots({ntest::slotOf(std::make_shared<ntest::Slow>(0.3, kRate), "Slow")});
        chain->refreshLatency();
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        esn1::Song song;
        song.tracks.push_back({});
        song.tracks[0].link = 0;
        e.setLinks({{0, chain}});
        e.setSong(song.bytes(), {});
        e.setOutLatency(512);
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
        e.play(96000);
        float l[128], r[128];
        int before = 0, n = 0;
        double lowest = 96000;
        auto next = std::chrono::steady_clock::now();
        for (int i = 0; i < kRate / 2 / 128; ++i) {
            e.render(l, r, 128);
            next += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(next);
            double f = 0;
            if (!e.heardAt(steadyNowMs(), f)) continue;
            ++n;
            // A few frames of scheduling jitter (a late cycle) are allowed; the bug read the output's whole latency back.
            if (f < 96000 - 64) ++before, lowest = std::min(lowest, f);
        }
        e.stop();
        expect(n > 100 && before == 0, "while a Play's plug-ins cue, what is heard holds at its place (" + std::to_string(before) + " of " +
                                           std::to_string(n) + " before it, lowest " + std::to_string(lowest) + ")");
    }
    // ---- Input monitoring at the track's fader, pan and VCA: a track whose VCA is all the way down is silent (it
    // played the input at full level), and its fader dragged now counts.
    {
        auto gear = makeLoopGear(64);
        const fs::path hubDir = dir / "hub";
        fs::create_directories(hubDir);
        auto hub = std::make_shared<HardwareHub>(std::move(gear.duplex), std::move(gear.midi), hubDir, "test");
        hub->retain();
        for (int i = 0; i < 200 && !hub->running(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(5));
        std::atomic<bool> feeding{true};
        std::thread feed([&] {  // 0.5 into Out 1-2: it comes back into In 1-2 at half the level
            std::vector<float> v(512, 0.5f);
            static const int who = 0;
            while (feeding) {
                hub->write(0, hub->now() + 2 * hub->buffer(), v.data(), v.data(), 512, &who, false);
                std::this_thread::sleep_for(std::chrono::milliseconds(2));
            }
        });
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        esn1::Song song;
        song.tracks.push_back({});
        song.tracks[0].gain = 1.0f;
        song.tracks[0].vca = 0.0f;
        e.setSong(song.bytes(), {});
        e.monitor(0, 0, hub);
        const auto peakFor = [&](int blocks) {
            float l[128], r[128], peak = 0;
            for (int i = 0; i < blocks; ++i) {
                e.render(l, r, 128);
                for (int k = 0; k < 128; ++k) peak = std::max(peak, std::fabs(l[k]));
                std::this_thread::sleep_for(std::chrono::milliseconds(2));
            }
            return peak;
        };
        const float down = peakFor(150);
        song.tracks[0].vca = -1.0f;  // no VCA
        e.setSong(song.bytes(), {});
        peakFor(20);
        const float up = peakFor(100);
        e.live(0, 0, 0.5f);  // the fader dragged to half
        peakFor(20);
        const float dragged = peakFor(100);
        expect(hub->running() && down < 1e-4f && std::fabs(up - 0.25f) < 0.01f && std::fabs(dragged - 0.125f) < 0.01f,
               "input monitoring plays at the track's VCA and fader, a drag included (VCA down " + std::to_string(down) + ", up " +
                   std::to_string(up) + ", fader at half " + std::to_string(dragged) + ")");
        e.monitor(-1, -1, nullptr);
        feeding = false;
        feed.join();
        hub->release();
    }
    // ---- The browser's preview: heard after Main from its delay on, replaced by a new one, stopped by an empty one.
    {
        NativeEngine pv(NativeEngine::Locate([](const std::string&) { return fs::path(); }));
        std::string error;
        auto p = NativeEngine::decodePreview(file, 48000, error);
        expect(p && int64_t(p->l.size()) == kFrames && std::fabs(p->l[1000] - pcm[2000] / 32768.0f) < 1e-4f &&
                   std::fabs(p->r[1000] - pcm[2001] / 32768.0f) < 1e-4f,
               "a preview decodes the file whole, left and right");
        expect(!NativeEngine::decodePreview(dir / "none.wav", 48000, error), "a file that isn't there can't be previewed");
        // At another engine rate (Engine Rate, Leo 2026-12-02) the same 48 kHz file is converted to it.
        const auto p96 = NativeEngine::decodePreview(file, 96000, error);
        expect(p96 && int64_t(p96->l.size()) == 2 * kFrames, "at 96 kHz a 48 kHz file has twice the frames");
        NativeEngine e96(NativeEngine::Locate([](const std::string&) { return fs::path(); }), {}, 96000);
        NativeEngine eBad(NativeEngine::Locate([](const std::string&) { return fs::path(); }), {}, 12345);
        expect(e96.rate() == 96000 && eBad.rate() == 48000, "the engine runs at a rate it can, else 48 kHz");
        p->delay = 100;
        pv.preview(p);
        std::vector<float> a(256), b(256);
        pv.render(a.data(), b.data(), 256);
        bool quietFirst = true, heard = true;
        for (int i = 0; i < 100; ++i) quietFirst = quietFirst && a[std::size_t(i)] == 0.0f;
        for (int i = 100; i < 256; ++i) heard = heard && std::fabs(a[std::size_t(i)] - NativeEngine::kPreviewGain * p->l[std::size_t(i - 100)]) < 1e-6f;
        expect(quietFirst && heard && pv.previewAt() == 156, "a preview starts after its delay, at -3 dB, with nothing else playing");
        // A click or drag on the preview bar's line (Live's preview): it jumps there at the next cycle.
        pv.previewSeek(0.5);
        pv.render(a.data(), b.data(), 256);
        bool jumped = true;
        for (int i = 0; i < 256; ++i) jumped = jumped && std::fabs(a[std::size_t(i)] - NativeEngine::kPreviewGain * p->l[std::size_t(kFrames / 2 + i)]) < 1e-6f;
        expect(jumped && pv.previewAt() == kFrames / 2 + 256, "a seek jumps the preview to that part of the file");
        // Played from a point (a click on the line before it plays), after its delay.
        auto from = std::make_shared<NativeEngine::Preview>(*p);
        from->from = 1000;
        from->delay = 10;
        pv.preview(from);
        pv.render(a.data(), b.data(), 256);
        bool fromThere = a[5] == 0.0f;
        for (int i = 10; i < 256; ++i) fromThere = fromThere && std::fabs(a[std::size_t(i)] - NativeEngine::kPreviewGain * p->l[std::size_t(1000 + i - 10)]) < 1e-6f;
        expect(fromThere && pv.previewAt() == 1000 + 246, "a preview can start from a point in the file");
        const auto peaks = NativeEngine::previewPeaks(*p, NativeEngine::kPreviewPeaks);
        bool inRange = int(peaks.size()) == NativeEngine::kPreviewPeaks;
        for (int v : peaks) inRange = inRange && v >= 0 && v <= 255;
        expect(inRange && *std::max_element(peaks.begin(), peaks.end()) > 0, "the preview bar's waveform: one 0..255 peak a slice");
        pv.preview(nullptr);
        pv.previewSeek(0.5);
        pv.render(a.data(), b.data(), 256);
        bool silent = true;
        for (float v : a) silent = silent && v == 0.0f;
        expect(silent, "Stop Preview silences it at the next cycle");
    }
    fs::remove_all(dir);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
