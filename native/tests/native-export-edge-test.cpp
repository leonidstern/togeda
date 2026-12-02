// Export edge cases made in the app (services/NativeExport.h; rec 13 from the release notes of Pro Tools, Logic
// and Live: exports of odd ranges and routings that came out wrong). Each case is checked against what it must
// be, not only that it ran:
//
//   ranges      zero-length (fails, saying why), past the project's end (silent, the range's length), one
//               sample (the same sample as the whole export's), plain and printed through a plug-in
//   rates       every Engine Rate into every file rate: the length Resampler::outFrames gives and 440 Hz still
//               440 Hz
//   tail        Tail Until Silent with an endless reverb (feedback 1) stops at the tail asked for; a decaying
//               one stops where it falls silent
//   mutes       a muted (or inactive: muted with no plug-ins) track isn't heard; a soloed one changes nothing
//               (solo is personal); a muted track whose file isn't in the folder doesn't stop the mix
//   empty       a project with no tracks or clips exports silence (or says why), with Main's plug-in too
//   1000 clips  on 10 tracks, a print among them, in a few seconds
//   stems       groups (Output to a group track), a VCA, a return with sends, volume automation: the As Heard
//               stems of what reaches Main sum to the mix; a For Mixing stem is unity, pre-VCA
//   twice       the same export twice is the same to the bit (24-bit, 16-bit with its dither, float)
//
//   native-export-edge-test      about 5 s
#include <unistd.h>
#include <chrono>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <random>

#include "NativeExport.h"
#include "esn1.h"
#include "native-test-util.h"
#include "daw/export.h"

using namespace bridge;
using ntest::expect;

namespace {

// A feedback delay as a stand-in for a reverb: y = x + fb * y[n - 4800]. Feedback 1 rings for ever.
class Echo final : public Plugin {
public:
    explicit Echo(float fb) : fb_(fb) {}
    int latency() override { return 0; }
    double tailSeconds() override { return 600; }
    void reset() override {
        for (auto& b : buf_) std::fill(std::begin(b), std::end(b), 0.0f);
        pos_ = 0;
    }
    bool process(float* l, float* r, int frames, const BlockTime&) override {
        for (int i = 0; i < frames; ++i) {
            float* io[2] = {l, r};
            for (int c = 0; c < 2; ++c) {
                const float y = io[c][i] + fb_ * buf_[c][pos_];
                buf_[c][pos_] = y;
                io[c][i] = y;
            }
            pos_ = (pos_ + 1) % kLen;
        }
        return true;
    }
    bool maySleep() const override { return false; }
    std::vector<ParamInfo> params() override { return {}; }
    void setParam(int, float) override {}
    bool paramValue(int, float&, std::string&) override { return false; }
    std::vector<uint8_t> state() override { return {}; }
    bool setState(const std::vector<uint8_t>&) override { return true; }
    bool hasEditor() override { return false; }
    void openEditor(const std::string&) override {}
    void closeEditor() override {}

private:
    static constexpr int kLen = 4800;
    float fb_;
    float buf_[2][kLen] = {};
    int pos_ = 0;
};

std::shared_ptr<Chain> chainOf(std::shared_ptr<Plugin> p, const std::string& id, int stream, int rate) {
    auto c = std::make_shared<Chain>(stream, rate, [](std::vector<uint8_t>) {}, false);
    c->setSlots({ntest::slotOf(std::move(p), id)});
    c->refreshLatency();
    return c;
}

esn1::Clip cl(int track, double start, double length, int source, int fade = 0) {
    esn1::Clip c;
    c.track = track, c.start = start, c.length = length, c.source = source, c.fadeIn = c.fadeOut = fade;
    return c;
}

std::vector<uint8_t> bytesOf(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    return {std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>()};
}

double peak(const ntest::Wav& w) {
    double m = 0;
    for (const auto& c : w.ch)
        for (float v : c) m = std::max(m, double(std::fabs(v)));
    return m;
}
bool finite(const ntest::Wav& w) {
    for (const auto& c : w.ch)
        for (float v : c)
            if (!std::isfinite(v)) return false;
    return true;
}
// Rising zero crossings a second on channel 0 over [a, b).
double hz(const ntest::Wav& w, int64_t a, int64_t b) {
    int n = 0;
    int64_t first = -1, last = -1;
    for (int64_t i = std::max<int64_t>(1, a); i < b && i < w.frames(); ++i)
        if (w.ch[0][size_t(i - 1)] < 0 && w.ch[0][size_t(i)] >= 0) {
            if (first < 0) first = i;
            last = i, ++n;
        }
    return n > 1 ? double(n - 1) * w.rate / double(last - first) : 0;
}

}  // namespace

int main() {
    const auto began = std::chrono::steady_clock::now();
    const fs::path dir = fs::temp_directory_path() / ("native-export-edge-test-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    std::atomic<bool> no{false};
    const auto quiet = [](double) {};
    const std::string hashA(64, 'a'), hashB(64, 'b'), hashGone(64, 'c');
    const fs::path toneA = dir / "a.wav", toneB = dir / "b.wav";
    esn1::writeBytes(toneA.string(), esn1::sineWav(48000, 2, 3 * 48000, 440.0));
    esn1::writeBytes(toneB.string(), esn1::sineWav(48000, 2, 3 * 48000, 660.0));

    const auto job = [&](const esn1::Song& s, const fs::path& to, int64_t start, int64_t end) {
        ExportJob j;
        j.snapshot = s.bytes();
        j.sources = {{0, toneA, hashA}, {1, toneB, hashB}};
        j.start = start, j.end = end;
        j.format = 1;
        j.bext = false;
        j.dir = to;
        j.passes = {{"mix", "mix.wav", -1, 2, false, 1.0f, "mix"}};
        return j;
    };
    const auto read = [](const ExportOut& o, size_t i, ntest::Wav& w) { return o.files.size() > i && ntest::readWav(o.files[i].path, w); };

    // One track playing a from 0.25 s for 2 s.
    esn1::Song one;
    one.tracks.resize(1);
    one.clips.push_back(cl(0, 12000, 96000, 0));

    // ---- Ranges ----
    {
        const ExportOut zero = runExport(job(one, dir / "zero", 5000, 5000), quiet, no);
        expect(!zero.error.empty() && zero.files.empty(), "a zero-length range fails and says why (" + zero.error + ")");
        const ExportOut back = runExport(job(one, dir / "back", 6000, 5000), quiet, no);
        expect(!back.error.empty() && back.files.empty(), "a range that ends before it starts fails too");

        ntest::Wav w;
        const ExportOut past = runExport(job(one, dir / "past", 20 * 48000, 21 * 48000), quiet, no);
        const bool pastRead = read(past, 0, w);
        expect(past.error.empty() && pastRead && w.frames() == 48000 && peak(w) == 0,
               "a range past the project's end is silence, the range's length (" + std::to_string(w.frames()) + " frames)");

        ntest::Wav whole, single;
        const ExportOut all = runExport(job(one, dir / "whole", 0, 4 * 48000), quiet, no);
        bool same = all.error.empty() && read(all, 0, whole);
        int checked = 0;
        for (int64_t at : {int64_t(12000), int64_t(12001), int64_t(50000), int64_t(12000 + 96000 - 1)}) {
            const ExportOut o = runExport(job(one, dir / ("one" + std::to_string(at)), at, at + 1), quiet, no);
            const bool ok = o.error.empty() && read(o, 0, single) && single.frames() == 1 &&
                            single.ch[0][0] == whole.ch[0][size_t(at)] && single.ch[1][0] == whole.ch[1][size_t(at)];
            same = same && ok, checked += ok;
        }
        expect(same, "a one-sample range is that sample of the whole export (" + std::to_string(checked) + " of 4)");

        // The same through a printed plug-in (Test Delay, latency 1000 compensated; preroll fed before the range).
        auto delay = ntest::testPlugin("Test:Bridge:Delay:1", 48000);
        auto dchain = chainOf(delay, "Test:Bridge:Delay:1", 1, 48000);
        esn1::Song fx = one;
        fx.tracks[0].link = 0;
        ExportJob jw = job(fx, dir / "fxwhole", 0, 4 * 48000);
        jw.prints = {{0, dchain, ""}};
        ntest::Wav fw, f1;
        const ExportOut fo = runExport(jw, quiet, no);
        bool fsame = fo.error.empty() && read(fo, 0, fw) && peak(fw) > 0.1;
        for (int64_t at : {int64_t(12000), int64_t(60000)}) {
            ExportJob j1 = job(fx, dir / ("fxone" + std::to_string(at)), at, at + 1);
            j1.prints = {{0, dchain, ""}};
            const ExportOut o = runExport(j1, quiet, no);
            fsame = fsame && o.error.empty() && read(o, 0, f1) && f1.frames() == 1 && std::fabs(f1.ch[0][0] - fw.ch[0][size_t(at)]) < 1e-6f;
        }
        expect(fsame, "a one-sample range through a printed plug-in is that sample too");
    }

    // ---- Every Engine Rate into every file rate ----
    {
        const int rates[4] = {44100, 48000, 88200, 96000};
        int good = 0;
        std::string bad;
        for (int er : rates) {
            esn1::Song s;
            s.tracks.resize(1);
            s.clips.push_back(cl(0, std::round(0.1 * er), std::round(1.0 * er), 0));
            for (int fr : rates) {
                ExportJob j = job(s, dir / ("rate" + std::to_string(er) + "-" + std::to_string(fr)), 0, int64_t(std::round(1.2 * er)));
                j.engineRate = er, j.rate = fr;
                j.format = 0;
                const ExportOut o = runExport(j, quiet, no);
                ntest::Wav w;
                const int64_t want = er == fr ? j.end : daw::Resampler::outFrames(j.end, er, fr);
                const double f = read(o, 0, w) ? hz(w, int64_t(0.2 * fr), int64_t(1.0 * fr)) : 0;
                const bool ok = o.error.empty() && w.rate == fr && w.frames() == want && o.frames == want && std::fabs(f - 440) < 2;
                if (ok) ++good;
                else bad += " " + std::to_string(er) + "→" + std::to_string(fr) + " (" + std::to_string(w.frames()) + " frames, " + std::to_string(f) + " Hz)";
            }
        }
        expect(good == 16, "every Engine Rate into every file rate: the right length, 440 Hz stays 440 Hz (" + std::to_string(good) + " of 16" + bad + ")");
    }

    // ---- Tail Until Silent ----
    {
        esn1::Song s;
        s.tracks.resize(1);
        s.tracks[0].link = 0;
        s.clips.push_back(cl(0, 0, 24000, 0));  // half a second of a, then the echo
        const int64_t end = 48000, cap = 3 * 48000;
        ExportJob j = job(s, dir / "endless", 0, end);
        j.prints = {{0, chainOf(std::make_shared<Echo>(1.0f), "endless", 1, 48000), ""}};
        j.tail = cap, j.untilSilent = true;
        const auto t0 = std::chrono::steady_clock::now();
        const ExportOut o = runExport(j, quiet, no);
        const double secs = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        ntest::Wav w;
        double last = 0;  // the loudest of the file's last echo
        const bool got = read(o, 0, w);
        if (got && w.frames() == end + cap)
            for (int64_t i = end + cap - 4800; i < end + cap; ++i) last = std::max(last, double(std::fabs(w.ch[0][size_t(i)])));
        expect(o.error.empty() && o.tail == cap && got && w.frames() == end + cap && finite(w) && last > 0.1,
               "an endless reverb stops at the tail asked for, still sounding (" + std::to_string(o.tail) + " frames, " +
                   std::to_string(secs).substr(0, 4) + " s)");

        ExportJob d = job(s, dir / "decay", 0, end);
        d.prints = {{0, chainOf(std::make_shared<Echo>(0.5f), "decay", 1, 48000), ""}};
        d.tail = cap, d.untilSilent = true;
        const ExportOut od = runExport(d, quiet, no);
        ntest::Wav wd;
        double after = 0;  // the loudest the echo still is past the cut: it was silent there
        if (read(od, 0, wd)) {
            ExportJob full = d;
            full.untilSilent = false, full.dir = dir / "decay-full";
            full.prints = {{0, chainOf(std::make_shared<Echo>(0.5f), "decay", 1, 48000), ""}};
            const ExportOut of = runExport(full, quiet, no);
            ntest::Wav wf;
            if (read(of, 0, wf))
                for (int64_t i = wd.frames(); i < wf.frames(); ++i) after = std::max(after, double(std::fabs(wf.ch[0][size_t(i)])));
        }
        expect(od.error.empty() && od.tail > 0 && od.tail < cap && wd.frames() == end + od.tail && after < 1e-4,
               "a decaying one stops where it falls silent (" + std::to_string(od.tail) + " frames, loudest after " + std::to_string(after) + ")");
    }

    // ---- Mute, inactive, solo, a missing file on a muted track ----
    {
        esn1::Song s;
        s.tracks.resize(3);
        s.clips.push_back(cl(0, 0, 96000, 0));
        s.clips.push_back(cl(1, 0, 96000, 1));
        s.clips.push_back(cl(2, 0, 96000, 1));
        esn1::Song alone = s;
        alone.clips.resize(1);
        ntest::Wav want, w;
        const ExportOut a = runExport(job(alone, dir / "alone", 0, 96000), quiet, no);
        read(a, 0, want);
        esn1::Song muted = s;
        muted.tracks[1].mute = muted.tracks[2].mute = true;
        muted.tracks[2].link = 0;  // inactive: muted, its plug-in not printed
        const ExportOut m = runExport(job(muted, dir / "muted", 0, 96000), quiet, no);
        expect(m.error.empty() && read(m, 0, w) && w.ch == want.ch, "muted and inactive tracks aren't heard in the mix");
        esn1::Song soloed = s;
        soloed.tracks[1].solo = true;
        ntest::Wav ws, wn;
        const ExportOut so = runExport(job(soloed, dir / "soloed", 0, 96000), quiet, no);
        const ExportOut sn = runExport(job(s, dir / "nosolo", 0, 96000), quiet, no);
        expect(so.error.empty() && read(so, 0, ws) && read(sn, 0, wn) && ws.ch == wn.ch && peak(ws) > peak(want),
               "a soloed track changes nothing in the mix (solo is personal)");
        // The muted track's file isn't in the folder: the mix doesn't need it.
        esn1::Song gone = muted;
        gone.clips[1].source = 2;
        ExportJob j = job(gone, dir / "gone", 0, 96000);
        j.sources.push_back({2, dir / "not-here.wav", hashGone});
        const ExportOut g = runExport(j, quiet, no);
        expect(g.error.empty() && read(g, 0, w) && w.ch == want.ch,
               "a muted track's file missing from the folder doesn't stop the mix (" + g.error + ")");
        // But its stem does need it, and says which file.
        j.dir = dir / "gone-stem";
        j.passes = {{"t1", "t1.wav", 1, 2, false, 1.0f, "t1"}};
        const ExportOut gs = runExport(j, quiet, no);
        expect(!gs.error.empty() && gs.missing.size() == 1 && gs.missing[0] == hashGone, "its own stem fails, naming the missing file");
    }

    // ---- An empty project ----
    {
        esn1::Song s;
        ExportOut o = runExport(job(s, dir / "empty", 0, 48000), quiet, no);
        ntest::Wav w;
        const bool silent = o.error.empty() && read(o, 0, w) && w.frames() == 48000 && peak(w) == 0;
        expect(silent || (!o.error.empty() && o.files.empty()), "an empty project exports silence or says why (" +
                                                                    (o.error.empty() ? std::string("silence") : o.error) + ")");
        s.masterLink = 0;
        ExportJob j = job(s, dir / "empty-main", 0, 48000);
        j.prints = {{-1, chainOf(ntest::testPlugin("Test:Bridge:Gain:1", 48000), "Test:Bridge:Gain:1", 1, 48000), ""}};
        j.tail = 48000, j.untilSilent = true;
        o = runExport(j, quiet, no);
        const bool silent2 = o.error.empty() && read(o, 0, w) && w.frames() == 48000 && peak(w) == 0 && o.tail == 0;
        expect(silent2 || (!o.error.empty() && o.files.empty()), "with a plug-in on Main too (" +
                                                                     (o.error.empty() ? std::string("silence, no tail") : o.error) + ")");
    }

    // ---- 1000 clips ----
    {
        esn1::Song s;
        s.tracks.resize(10);
        s.tracks[3].link = 0;
        std::mt19937 rnd(13);
        for (int i = 0; i < 1000; ++i) {
            const int t = i % 10;
            esn1::Clip c;
            c.track = t, c.source = int(rnd() % 2), c.start = double(rnd() % (60 * 48000)), c.length = double(2400 + rnd() % 48000);
            c.offset = double(rnd() % 48000), c.fadeIn = int(rnd() % 480), c.fadeOut = int(rnd() % 480), c.gain = 0.1f;
            s.clips.push_back(c);
        }
        const auto run = [&](const fs::path& to) {
            ExportJob j = job(s, to, 0, 62 * 48000);
            j.prints = {{3, chainOf(ntest::testPlugin("Test:Bridge:Delay:1", 48000), "Test:Bridge:Delay:1", 1, 48000), ""}};
            j.passes.push_back({"t3", "t3.wav", 3, 2, false, 1.0f, "t3"});
            return runExport(j, quiet, no);
        };
        const auto t0 = std::chrono::steady_clock::now();
        const ExportOut o = run(dir / "many");
        const double secs = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        ntest::Wav w;
        expect(o.error.empty() && read(o, 0, w) && w.frames() == 62 * 48000 && finite(w) && peak(w) > 0.05 && secs < 20,
               "1000 clips on 10 tracks with a print: a minute of mix and a stem in " + std::to_string(secs).substr(0, 4) + " s");
        const ExportOut o2 = run(dir / "many2");
        expect(o2.error.empty() && o2.files.size() == 2 && bytesOf(o.files[0].path) == bytesOf(o2.files[0].path) &&
                   bytesOf(o.files[1].path) == bytesOf(o2.files[1].path),
               "and twice, the same to the bit");
    }

    // ---- Stems with groups, a VCA, a return; the same export twice ----
    {
        // 0, 1 → group 2 → Main; 0 sends into return 3; 1 under a VCA at 0.5; 4 straight to Main, panned, with
        // a volume step; 5 muted. Main at 0.9.
        esn1::Song s;
        s.tracks.resize(6);
        s.tracks[0].out = 2, s.tracks[0].send[0] = 0.5f;
        s.tracks[1].out = 2, s.tracks[1].vca = 0.5f, s.tracks[1].gain = 1.0f;
        s.tracks[2].gain = 0.7f;
        s.tracks[3].ret = 0, s.tracks[3].gain = 0.6f;
        s.tracks[4].pan = 0.4f, s.tracks[4].vol = {{0, 0.8f}, {47999, 0.8f}, {48000, 0.3f}};
        s.tracks[5].mute = true;
        for (int t : {0, 1, 4, 5}) s.clips.push_back(cl(t, double(t * 4800), 96000, t % 2, 240));
        const int64_t end = 2 * 48000 + 30000;
        const auto stems = [&](const fs::path& to, int format) {
            ExportJob j = job(s, to, 0, end);
            j.heard = true, j.masterGain = 0.9f, j.format = format, j.bext = true, j.stampAt = 3600;
            j.passes = {{"mix", "mix.wav", -1, 2, true, 1.0f, "mix"},
                        {"t2", "group.wav", 2, 2, false, 1.0f, "group"},
                        {"t3", "return.wav", 3, 2, false, 1.0f, "return"},
                        {"t4", "straight.wav", 4, 2, false, 1.0f, "straight"},
                        {"t5", "muted.wav", 5, 2, false, 1.0f, "muted"}};
            return runExport(j, quiet, no);
        };
        const ExportOut o = stems(dir / "stems", 1);
        std::vector<ntest::Wav> w(5);
        bool all = o.error.empty();
        for (size_t i = 0; i < 5; ++i) all = all && read(o, i, w[i]);
        double worst = 0;
        if (all)
            for (int c = 0; c < 2; ++c)
                for (int64_t i = 0; i < end; ++i) {
                    const double sum = double(w[1].ch[size_t(c)][size_t(i)]) + w[2].ch[size_t(c)][size_t(i)] + w[3].ch[size_t(c)][size_t(i)];
                    worst = std::max(worst, std::fabs(sum - w[0].ch[size_t(c)][size_t(i)]));
                }
        expect(all && peak(w[1]) > 0.05 && peak(w[2]) > 0.01 && peak(w[3]) > 0.05 && worst < 1e-5,
               "As Heard stems of the group, the return and a straight track sum to the mix (worst " + std::to_string(worst) + ")");
        expect(all && peak(w[4]) > 0.1, "a muted track's own stem still has its audio");

        // For Mixing: the VCA'd track's stem at unity, pre-VCA, pre-fader.
        ExportJob fm = job(s, dir / "formix", 0, end);
        fm.passes = {{"t1", "t1.wav", 1, 2, false, 1.0f, "t1"}};
        const ExportOut fo = runExport(fm, quiet, no);
        ntest::Wav f1;
        const double p = read(fo, 0, f1) ? peak(f1) : 0;
        expect(fo.error.empty() && std::fabs(p - 0.5) < 2e-3, "a For Mixing stem is unity, before its VCA and fader (peak " + std::to_string(p) + ")");

        // Twice, in every format: the samples are the same to the bit (the BWF stamp carries the clock time).
        for (int format : {0, 1, 2}) {
            const ExportOut a = stems(dir / ("twice-a" + std::to_string(format)), format);
            const ExportOut b = stems(dir / ("twice-b" + std::to_string(format)), format);
            bool same = a.error.empty() && b.error.empty() && a.files.size() == 5 && b.files.size() == 5;
            for (size_t i = 0; same && i < 5; ++i) {
                auto x = bytesOf(a.files[i].path), y = bytesOf(b.files[i].path);
                // The bext chunk's date and time (8 + 320 .. 8 + 338 into it) may differ by a second.
                const auto blank = [](std::vector<uint8_t>& v) {
                    for (size_t k = 12; k + 8 <= v.size();) {
                        const uint32_t n = uint32_t(v[k + 4]) | uint32_t(v[k + 5]) << 8 | uint32_t(v[k + 6]) << 16 | uint32_t(v[k + 7]) << 24;
                        if (!std::memcmp(v.data() + k, "bext", 4)) std::fill(v.begin() + long(k + 8 + 320), v.begin() + long(k + 8 + 338), 0);
                        k += 8 + n + (n & 1);
                    }
                };
                blank(x), blank(y);
                same = same && x == y && a.lufs == b.lufs;
            }
            expect(same, std::string("the same export twice is the same to the bit (") + (format == 0 ? "24-bit" : format == 1 ? "32-bit float" : "16-bit dithered") + ")");
        }
    }

    fs::remove_all(dir);
    std::printf("     %.1f s\n", std::chrono::duration<double>(std::chrono::steady_clock::now() - began).count());
    return ntest::finish();
}
