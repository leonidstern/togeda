// The four Engine Rates (rec 16, from Logic's and Live's release notes on sample-rate bugs): 44.1, 48, 88.2 and
// 96 kHz, each one through the native engine's playback and the app's export (NativeExport) from the same snapshot.
// What #581 checked (a 96 kHz export and Render with Plug-in at the file's pitch, the preview's decode, the null
// clock's rate) isn't repeated; this adds, at every rate:
//
//   - playback and export give the same samples (files at 44.1, 48 and 96 kHz, mono and stereo, in one project);
//   - files at another rate are resampled: right length (the whole file plays for its own seconds) and pitch;
//   - automation lands on time: a volume step at 1.5 s is heard there (within the block it falls in), the same in
//     playback and export;
//   - MIDI notes land on their frame: Test Synth's first sample of each note is the note's frame, in playback
//     through the engine's chains and in an export's print.
//
//   native-rates-test      about 15 s (playback with plug-ins is paced in real time)
#include <unistd.h>
#include <map>

#include "NativeExport.h"
#include "esn1.h"
#include "native-test-util.h"

using namespace bridge;
using ntest::expect;

namespace {

struct Planar {
    std::vector<float> l, r;
};

// The engine played from 0 for `frames`, its blocks as a sound card pulls them (300, 17, 512 frames); paced in
// real time when plug-ins play (their chains run on threads of their own). Blocks while it cues are left out.
Planar play(NativeEngine& e, int64_t frames, bool paced) {
    Planar p;
    p.l.reserve(size_t(frames)), p.r.reserve(size_t(frames));
    e.play(0);
    const int sizes[] = {300, 17, 512, 128};
    float l[512], r[512];
    auto next = std::chrono::steady_clock::now();
    for (int k = 0; int64_t(p.l.size()) < frames && k < 200000; ++k) {
        const int n = paced ? 128 : sizes[k % 4];
        e.render(l, r, n);
        const bool cueing = p.l.empty() && e.take().position == 0;
        if (!cueing)
            for (int i = 0; i < n && int64_t(p.l.size()) < frames; ++i) p.l.push_back(l[i]), p.r.push_back(r[i]);
        if (paced) {
            next += std::chrono::nanoseconds(int64_t(1e9 * n / e.rate()));
            std::this_thread::sleep_until(next);
        }
    }
    e.stop();
    return p;
}

// Rising zero crossings a second over [from, from + n).
double hz(const std::vector<float>& x, int64_t from, int64_t n, int rate) {
    int k = 0;
    for (int64_t i = from + 1; i < from + n && i < int64_t(x.size()); ++i) k += x[size_t(i - 1)] < 0 && x[size_t(i)] >= 0;
    return double(k) * rate / double(n);
}
float peak(const std::vector<float>& x, int64_t a, int64_t b) {
    float m = 0;
    for (int64_t i = std::max<int64_t>(0, a); i < b && i < int64_t(x.size()); ++i) m = std::max(m, std::fabs(x[size_t(i)]));
    return m;
}

}  // namespace

int main() {
    const fs::path dir = fs::temp_directory_path() / ("native-rates-test-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    // Files at three rates: 2 s of 440 Hz at 48 kHz (stereo), 1 s of 1 kHz at 44.1 kHz (mono), 1 s of 220 Hz at
    // 96 kHz (stereo, float).
    struct File {
        std::string hash;
        fs::path path;
        int rate;
        double seconds, hz;
    };
    const std::vector<File> files = {{std::string(64, 'a'), dir / "a48.wav", 48000, 2.0, 440},
                                     {std::string(64, 'b'), dir / "b441.wav", 44100, 1.0, 1000},
                                     {std::string(64, 'c'), dir / "c96.wav", 96000, 1.0, 220}};
    esn1::writeBytes(files[0].path.string(), esn1::sineWav(48000, 2, 2 * 48000, 440));
    esn1::writeBytes(files[1].path.string(), esn1::sineWav(44100, 1, 44100, 1000));
    esn1::writeBytes(files[2].path.string(), esn1::sineWav(96000, 2, 96000, 220, true));
    std::map<std::string, fs::path> where;
    std::vector<std::pair<int, std::string>> sources;
    for (size_t k = 0; k < files.size(); ++k) where[files[k].hash] = files[k].path, sources.push_back({int(k), files[k].hash});
    const auto locate = NativeEngine::Locate([&](const std::string& h) { auto it = where.find(h); return it == where.end() ? fs::path() : it->second; });
    std::atomic<bool> no{false};
    const auto toPage = [](std::vector<uint8_t>) {};

    for (const int R : {44100, 48000, 88200, 96000}) {
        std::printf("---- %g kHz\n", R / 1000.0);
        const auto f = [&](double sec) { return double(std::llround(sec * R)); };  // frames at R, as build_snapshot scales them
        // Three tracks, one per file: each file whole from its start (a, b, c at 0.1, 0.2, 0.3 s); a fourth plays the
        // 48 kHz file again from 0.4 s under a volume step at 1.5 s.
        esn1::Song song;
        song.rate = R;
        song.tracks.resize(4);
        for (int t = 0; t < 3; ++t) {
            esn1::Clip c;
            c.track = t, c.source = t, c.start = f(0.1 * (t + 1));
            c.length = f(files[size_t(t)].seconds);
            song.clips.push_back(c);
        }
        song.clips.push_back({3, f(0.4), f(2.0), 0, 0, -1, 1, 0, 0});  // the 48 kHz file again, under the step
        const double step = f(1.5);
        song.tracks[3].vol = {{0, 0.8f}, {step - 1, 0.8f}, {step, 0.0f}};
        const int64_t end = int64_t(f(2.6));

        // ---- playback, no plug-ins (render as fast as it goes) ----
        NativeEngine e(locate, {}, R);
        e.setSong(song.bytes(), sources);
        expect(ntest::waitHeld(e, 3) && e.rate() == R, "the engine runs at " + std::to_string(R) + " and decodes the files");
        const Planar pb = play(e, end, false);

        // ---- the same snapshot exported at R ----
        ExportJob j;
        j.snapshot = song.bytes();
        for (size_t k = 0; k < files.size(); ++k) j.sources.push_back({int(k), files[k].path, files[k].hash});
        j.start = 0, j.end = end, j.format = 1, j.bext = false, j.rate = R, j.engineRate = R, j.dir = dir / ("x" + std::to_string(R));
        j.passes = {{"mix", "mix.wav", -1, 2, true, 1.0f, "mix"}};
        for (int t = 0; t < 3; ++t) j.passes.push_back({"t" + std::to_string(t), "t" + std::to_string(t) + ".wav", t, 2, false, 1.0f, ""});
        const ExportOut out = runExport(j, [](double) {}, no);
        ntest::Wav mix;
        expect(out.error.empty() && out.files.size() == 4 && ntest::readWav(out.files[0].path, mix) && mix.rate == R && mix.frames() == end,
               "the export writes " + std::to_string(end) + " frames at " + std::to_string(R) + " (" + out.error + ")");
        if (mix.frames() != end || int64_t(pb.l.size()) != end) continue;
        int64_t differ = 0;
        double worst = 0;
        for (int64_t i = 0; i < end; ++i) {
            const double d = std::max(std::fabs(pb.l[size_t(i)] - mix.ch[0][size_t(i)]), std::fabs(pb.r[size_t(i)] - mix.ch[1][size_t(i)]));
            worst = std::max(worst, d);
            differ += d > 0;
        }
        char line[240];
        std::snprintf(line, sizeof line, "playback and export are the same samples (%lld of %lld frames differ, worst %.3g)", (long long)differ,
                      (long long)end, worst);
        expect(differ == 0, line);

        // ---- each file at R: its length and pitch (the stems are For Mixing: the clip alone, unity) ----
        for (int t = 0; t < 3; ++t) {
            ntest::Wav w;
            if (!ntest::readWav(out.files[size_t(t + 1)].path, w)) {
                expect(false, "stem " + std::to_string(t) + " reads");
                continue;
            }
            const auto& x = w.ch[0];
            const int64_t s = int64_t(f(0.1 * (t + 1))), n = int64_t(f(files[size_t(t)].seconds));
            // Sound right from the clip's start to its end (a 64-frame margin for the resampler's edges), none after.
            int64_t first = -1, last = -1;
            for (int64_t i = 0; i < w.frames(); ++i)
                if (std::fabs(x[size_t(i)]) > 1e-4f) (first < 0 ? first : last) = i, last = i;
            const double got = hz(x, s + n / 4, n / 2, R);
            std::snprintf(line, sizeof line, "%s (%d Hz file) at %d: sounds %lld..%lld (clip %lld..%lld), %.1f Hz (%.0f)",
                          files[size_t(t)].path.filename().string().c_str(), files[size_t(t)].rate, R, (long long)first, (long long)last,
                          (long long)s, (long long)(s + n), got, files[size_t(t)].hz);
            const bool lengthOk = std::llabs(first - s) <= 64 && std::llabs(last - (s + n - 1)) <= 64;
            expect(lengthOk && std::fabs(got - files[size_t(t)].hz) <= files[size_t(t)].hz * 0.005 + 2, line);
        }

        // ---- the volume step at 1.5 s: full a block before, silent a block after, the change inside the block ----
        {
            // Measured on track 3 alone (its stem is For Mixing, without its fader): the project with only its clip.
            esn1::Song one = song;
            one.clips.erase(std::remove_if(one.clips.begin(), one.clips.end(), [](const esn1::Clip& c) { return c.track != 3; }), one.clips.end());
            ExportJob k = j;
            k.snapshot = one.bytes();
            k.dir = dir / ("step" + std::to_string(R));
            k.passes = {{"mix", "mix.wav", -1, 2, false, 1.0f, "mix"}};
            const ExportOut o2 = runExport(k, [](double) {}, no);
            ntest::Wav s1;
            ntest::readWav(o2.files.empty() ? fs::path() : o2.files[0].path, s1);
            if (s1.frames() > int64_t(step) + 512) {
                const int64_t blk = int64_t(step) / 128 * 128;  // the 128-frame block the step falls in
                const float before = peak(s1.ch[0], blk - 400, blk), after = peak(s1.ch[0], blk + 128, blk + 528);
                std::snprintf(line, sizeof line, "a volume step at 1.5 s (frame %lld) is heard in its block: %.3f before, %.5f after", (long long)step,
                              before, after);
                expect(before > 0.3f && after == 0.0f, line);
                // And the same in playback.
                NativeEngine e1(locate, {}, R);
                e1.setSong(one.bytes(), sources);
                // Its own wait, not the default 4 s: a sanitizer build resamples several times slower (2026-12-04).
                expect(ntest::waitHeld(e1, 1, 60000), "…the playback engine decodes the file");
                const Planar p1 = play(e1, int64_t(step) + 1024, false);
                const float pb4 = peak(p1.l, blk - 400, blk), pa4 = peak(p1.l, blk + 128, blk + 528);
                std::snprintf(line, sizeof line, "…and in playback: %.3f before, %.5f after", pb4, pa4);
                expect(pb4 > 0.3f && pa4 == 0.0f, line);
            } else {
                expect(false, "the step's export (" + o2.error + ")");
            }
        }

        // ---- MIDI: Test Synth's notes on their frames, in playback (live chain) and an export's print ----
        {
            esn1::Song m;
            m.rate = R;
            m.tracks.resize(1);
            m.tracks[0].link = 0;
            m.tracks[0].gain = 0.8f;
            const std::vector<int64_t> at = {int64_t(f(0.25)) + 7, int64_t(f(0.6)) + 3, int64_t(f(1.0)) + 1, int64_t(f(1.37))};
            for (size_t i = 0; i < at.size(); ++i) m.notes.push_back({0, double(at[i]), f(0.1), 60 + int(i) * 5, 100, true});
            const int64_t mEnd = int64_t(f(1.6));
            // The first sample at or after `from` that isn't silent.
            const auto onset = [](const std::vector<float>& x, int64_t from) {
                for (int64_t i = std::max<int64_t>(0, from - 2000); i < int64_t(x.size()); ++i)
                    if (x[size_t(i)] != 0.0f) return i;
                return int64_t(-1);
            };
            // Playback.
            auto synth = ntest::testPlugin("Test:Bridge:Synth:1", R);
            auto chain = std::make_shared<Chain>(1, R, toPage);
            chain->setSlots({ntest::slotOf(synth, "synth")});
            chain->refreshLatency();
            NativeEngine em(locate, {}, R);
            em.setLinks({{0, chain}});
            em.setTempo(120, 4, 4);
            em.setSong(m.bytes(), {});
            const Planar pm = play(em, mEnd, true);
            std::string offs;
            bool good = true;
            for (int64_t a : at) {
                const int64_t o = onset(pm.l, a);
                offs += " " + std::to_string(o - a);
                good = good && o == a;
            }
            expect(good, "in playback each note's first sample is its frame (off by" + offs + ")");
            // An export with the synth printed (a render chain of its own).
            auto synth2 = ntest::testPlugin("Test:Bridge:Synth:1", R);
            auto pchain = std::make_shared<Chain>(2, R, toPage, false);
            pchain->setSlots({ntest::slotOf(synth2, "synth")});
            pchain->refreshLatency();
            ExportJob k;
            k.snapshot = m.bytes();
            k.start = 0, k.end = mEnd, k.format = 1, k.bext = false, k.rate = R, k.engineRate = R, k.dir = dir / ("midi" + std::to_string(R));
            k.passes = {{"mix", "mix.wav", -1, 2, false, 1.0f, "mix"}};
            k.prints = {{0, pchain, ""}};
            const ExportOut o3 = runExport(k, [](double) {}, no);
            ntest::Wav w;
            const bool read = o3.error.empty() && !o3.files.empty() && ntest::readWav(o3.files[0].path, w);
            offs.clear();
            good = read;
            for (int64_t a : at) {
                const int64_t o = read ? onset(w.ch[0], a) : -1;
                offs += " " + std::to_string(o - a);
                good = good && o == a;
            }
            expect(good, "in an export's print each note's first sample is its frame (off by" + offs + (o3.error.empty() ? "" : ", " + o3.error) + ")");
        }
    }
    fs::remove_all(dir);
    return ntest::finish();
}
