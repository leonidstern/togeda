// Click, Countoff and Low Latency Monitoring (Leo 2026-12-02, release-notes recs 1, 2 and 4):
//
//   - the click's beats: every beat of a steady 4/4 and 6/8, of a tempo map with a step and a ramp, and through a
//     signature change, accented on each bar's start;
//   - the engine clicks on the beats while it plays (output only), not with Click off, and with Only While
//     Recording not without a take; around a loop it clicks the loop's first beat again;
//   - Countoff: the bars' beats click first, the state says playing at the Play's place, and the song starts one beat
//     after the last count beat;
//   - Click to Cue and Preview to Cue (Leo 2026-12-04): on the cue pair only, Main silent; Main again with no cue pair;
//   - Low Latency Monitoring: a chain's slots over the limit are switched off with their latency (instruments and
//     slots under it stay), and come back.
//
//   native-click-test      about 1 s
#include "daw/metronome.h"
#include "esn1.h"
#include "native-test-util.h"

using namespace bridge;
using ntest::expect;

namespace {

constexpr int kRate = 48000;

std::vector<std::pair<int64_t, bool>> beats(int64_t from, int64_t to, const daw::TempoMap* map, double bpm, int num, int den) {
    std::vector<std::pair<int64_t, bool>> out;
    for (int64_t f = from; f < to; f += 128) {
        daw::ClickHit h[16];
        const int n = daw::clickHits(f, int(std::min<int64_t>(128, to - f)), map, bpm, num, den, kRate, h, 16);
        for (int i = 0; i < n; ++i) out.push_back({f + h[i].offset, h[i].accent});
    }
    return out;
}

// Where each tick starts in a rendered output: the first loud frame after at least 2 ms of silence.
std::vector<int64_t> onsets(const std::vector<float>& x) {
    std::vector<int64_t> out;
    int64_t quiet = 1 << 20;
    for (size_t i = 0; i < x.size(); ++i) {
        if (std::fabs(x[i]) > 1e-6f) {
            if (quiet > 96) out.push_back(int64_t(i));
            quiet = 0;
        } else {
            ++quiet;
        }
    }
    return out;
}

}  // namespace

int main() {
    // ---- The beats.
    {
        const auto b = beats(0, 4 * kRate, nullptr, 120, 4, 4);  // 2 beats a second
        bool ok = b.size() == 8;
        for (size_t k = 0; ok && k < b.size(); ++k) ok = b[k].first == int64_t(k) * 24000 && b[k].second == (k % 4 == 0);
        expect(ok, "4/4 at 120: a beat every 24,000 frames, the accent every 4th (" + std::to_string(b.size()) + " beats)");
        const auto c = beats(0, 3 * kRate, nullptr, 120, 6, 8);  // an eighth: 12,000 frames
        ok = c.size() == 12;
        for (size_t k = 0; ok && k < c.size(); ++k) ok = c[k].first == int64_t(k) * 12000 && c[k].second == (k % 6 == 0);
        expect(ok, "6/8 at 120: a beat every eighth, the accent every 6th");
        const auto d = beats(1000, 1000 + 24000, nullptr, 120, 4, 4);
        expect(d.size() == 1 && d[0].first == 24000 && !d[0].second, "a stretch starting off the beat clicks only the next one");
    }
    {
        // 120 for 4 quarters (2 s), then 60 for 4 quarters, then a ramp 60 -> 120 over 8 quarters; 3/4 from quarter 8.
        daw::TempoMap m;
        m.rate = kRate;
        m.segs = {{0, 0, 4, 120, 120}, {96000, 4, 8, 60, 60}, {96000 + 4 * 48000, 8, 16, 60, 120}, {0, 16, INFINITY, 120, 120}};
        // The last segment's frame: where quarter 16 is heard.
        {
            double lo = 288000, hi = 288000 + 8 * 48000.0;
            for (int i = 0; i < 80; ++i) {
                const double mid = (lo + hi) / 2;
                if (daw::TempoMap{{m.segs[0], m.segs[1], m.segs[2]}, {}, double(kRate)}.quarterAt(mid) < 16) lo = mid;
                else hi = mid;
            }
            m.segs[3].frame = hi;
        }
        m.sigs = {{0, 4, 4}, {8, 3, 4}};
        const auto b = beats(0, int64_t(m.segs[3].frame) + 4 * 24000, &m, 120, 4, 4);
        bool steps = b.size() >= 8 && b[4].first == 96000 && b[5].first == 96000 + 48000 && b[7].first == 96000 + 3 * 48000;
        expect(steps, "a step from 120 to 60: beats every 24,000 frames, then every 48,000");
        // Every beat sits on a whole quarter of the map, to the frame.
        bool onQuarter = true;
        for (const auto& [f, acc] : b) {
            const double q = m.quarterAt(double(f)), qn = m.quarterAt(double(f + 1));
            onQuarter = onQuarter && std::ceil(q - 1e-6) <= qn + 1e-6;  // the quarter is reached within this frame
        }
        expect(onQuarter, "through the ramp every beat falls on its quarter note, to the frame (" + std::to_string(b.size()) + ")");
        // Accents: bars of 4 to quarter 8, then of 3.
        std::vector<int> acc;
        for (const auto& [f, a] : b)
            if (a) acc.push_back(int(std::lround(m.quarterAt(double(f)))));
        const std::vector<int> want = {0, 4, 8, 11, 14, 17};
        bool accOk = acc.size() >= want.size();
        for (size_t i = 0; accOk && i < want.size(); ++i) accOk = acc[i] == want[i];
        expect(accOk, "accents on each bar's start through 4/4 then 3/4 (0, 4, 8, 11, 14, 17)");
        int perBar = 0;
        const double bf = daw::beatFrames(96000 + 100, &m, 120, 4, 4, kRate, perBar);
        expect(std::fabs(bf - 48000) < 1 && perBar == 4, "Countoff's beat at 60 is 48,000 frames, 4 to the bar");
    }

    // ---- The engine: an empty song, the click alone.
    NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }), {}, kRate);
    esn1::Song song;
    expect(e.setSong(song.bytes(), {}), "takes an empty song");
    e.setTempo(120, 4, 4);
    auto run = [&](int64_t frames, std::vector<int64_t>* positions = nullptr, std::vector<bool>* playing = nullptr) {
        std::vector<float> out;
        float l[256], r[256];
        for (int64_t done = 0; done < frames; done += 256) {
            e.render(l, r, 256);
            out.insert(out.end(), l, l + 256);
            const auto st = e.take();
            if (positions) positions->push_back(st.position);
            if (playing) playing->push_back(st.playing);
        }
        return out;
    };
    {
        e.setClick(true, false, 0.5f, 0);
        e.play(0);
        const auto out = run(3 * kRate);
        e.stop();
        run(kRate / 10);
        const auto on = onsets(out);
        // The first block to play may start after the Play (cueing): beats are 24,000 apart from the first.
        bool ok = on.size() == 7;  // 0 to 144,000: the last call renders past 3 s
        for (size_t k = 1; ok && k < on.size(); ++k) ok = on[k] - on[k - 1] == 24000;
        expect(ok, "Click on: a tick every 24,000 frames while it plays (" + std::to_string(on.size()) + " ticks)");
        float a = 0, b = 0;
        for (int i = 0; i < 960 && ok; ++i) a = std::max(a, std::fabs(out[size_t(on[0] + i)])), b = std::max(b, std::fabs(out[size_t(on[1] + i)]));
        expect(ok && a > b * 1.3f, "the bar's first beat is louder than the others");
    }
    {
        e.setClick(false, false, 0.5f, 0);
        e.play(0);
        const auto out = run(kRate);
        e.stop();
        run(kRate / 10);
        expect(onsets(out).empty(), "Click off: silence");
        e.setClick(true, true, 0.5f, 1);
        e.play(0);
        const auto out2 = run(kRate);
        e.stop();
        run(kRate / 10);
        expect(onsets(out2).empty(), "Only While Recording, with no take: silence");
    }
    {
        // A loop of 1.25 beats from beat 1: it clicks beat 1 again each time round.
        e.setClick(true, false, 0.5f, 0);
        e.setLoop(true, 24000, 24000 + 30000);
        e.play(24000);
        const auto out = run(2 * kRate);
        e.stop();
        e.setLoop(false, 0, 0);
        run(kRate / 10);
        const auto on = onsets(out);
        bool ok = on.size() >= 3;
        for (size_t k = 1; ok && k < on.size(); ++k) ok = (on[k] - on[k - 1] == 24000) || (on[k] - on[k - 1] == 6000);
        expect(ok, "in a loop the click keeps the beats and clicks the loop's first beat again");
    }
    {
        // Countoff: 1 bar of 4/4 at 120 before bar 3 (frame 192,000), Click off (the count clicks anyway).
        e.setClick(false, false, 0.5f, 0);
        std::vector<int64_t> pos;
        std::vector<bool> playing;
        e.play(192000, 1);
        const auto out = run(3 * kRate, &pos, &playing);
        e.stop();
        run(kRate / 10);
        const auto on = onsets(out);
        bool ok = on.size() == 4;
        for (size_t k = 1; ok && k < on.size(); ++k) ok = on[k] - on[k - 1] == 24000;
        expect(ok, "Countoff of 1 bar: 4 ticks a beat apart (" + std::to_string(on.size()) + ")");
        // The song starts one beat after the last tick: the first take whose position passed 192,000.
        size_t first = pos.size();
        for (size_t i = 0; i < pos.size(); ++i)
            if (pos[i] > 192000) {
                first = i;
                break;
            }
        bool counted = first < pos.size();
        for (size_t i = 0; i < first && counted; ++i) counted = playing[i] && pos[i] == 192000;
        expect(counted, "while it counts the state says playing at the Play's place");
        // The block that moved the transport ended at pos[first]: it started at (first + 1) * 256 - (pos - 192000).
        const int64_t start = int64_t(first + 1) * 256 - (first < pos.size() ? pos[first] - 192000 : 0);
        expect(ok && start - on.back() == 24000, "the song starts one beat after the last count tick (" +
                                                     std::to_string(ok ? start - on.back() : -1) + " frames)");
        expect(!e.counting(), "done counting");
        e.play(192000, 2);
        run(kRate / 2);
        e.stop();
        run(256);
        expect(!e.counting() && !e.take().playing, "Stop while counting stops the count");
    }

    // ---- Countoff with a plug-in track whose cue takes long (a plug-in costing 30% of real time): its pre-roll runs
    // during the count, so the song still starts one beat after the last tick (it started 85 ms late, the cue after
    // the count). Paced as a sound card pulls it.
    {
        auto chain = std::make_shared<Chain>(1, kRate, [](std::vector<uint8_t>) {});
        chain->setSlots({ntest::slotOf(std::make_shared<ntest::Slow>(0.3, kRate), "Slow")});
        chain->refreshLatency();
        NativeEngine fx(NativeEngine::Locate([](const std::string&) { return fs::path(); }), {}, kRate);
        esn1::Song s1;
        s1.tracks.push_back({});
        s1.tracks[0].link = 0;
        fx.setLinks({{0, chain}});
        fx.setSong(s1.bytes(), {});
        fx.setTempo(120, 4, 4);
        fx.setClick(false, false, 0.5f, 0);
        ntest::sleepMs(50);
        fx.play(192000, 1);
        std::vector<float> out;
        std::vector<int64_t> pos;
        float l[128], r[128];
        auto next = std::chrono::steady_clock::now();
        for (int i = 0; i < 3 * kRate / 128; ++i) {
            fx.render(l, r, 128);
            out.insert(out.end(), l, l + 128);
            pos.push_back(fx.take().position);
            next += std::chrono::microseconds(128 * 1000000 / kRate);
            std::this_thread::sleep_until(next);
        }
        fx.stop();
        const auto on = onsets(out);
        size_t first = pos.size();
        for (size_t i = 0; i < pos.size(); ++i)
            if (pos[i] > 192000) {
                first = i;
                break;
            }
        const int64_t start = int64_t(first + 1) * 128 - (first < pos.size() ? pos[first] - 192000 : 0);
        const int64_t gap = on.empty() || first == pos.size() ? -1 : start - on.back();
        expect(on.size() == 4 && gap == 24000, "with a slow plug-in track the song still starts one beat after the last count tick (" +
                                                   std::to_string(gap) + " frames)");
    }
    // ---- Cue Out (Leo 2026-12-04, G1 + G3 of the cue options): Click to Cue and Preview to Cue send them to the
    // cue pair only (takeCue), Main stays silent; with no cue pair playing they stay on Main as before.
    {
        auto runCue = [&](int64_t frames, std::vector<float>& main, std::vector<float>& cue) {
            float l[256], r[256], cl[256], cr[256];
            for (int64_t done = 0; done < frames; done += 256) {
                e.render(l, r, 256);
                e.takeCue(cl, cr, 256);
                main.insert(main.end(), l, l + 256);
                cue.insert(cue.end(), cl, cl + 256);
                (void)e.take();
            }
        };
        e.setClick(true, false, 0.5f, 0);
        e.setCue(true, false, true);
        e.play(0);
        std::vector<float> main, cue;
        runCue(kRate, main, cue);
        e.stop();
        run(kRate / 10);
        expect(onsets(main).empty() && onsets(cue).size() == 3,  // 0 to 48,000: the last call renders past 1 s
               "Click to Cue: the ticks play on the cue pair only (" + std::to_string(onsets(cue).size()) + " there, " +
                   std::to_string(onsets(main).size()) + " on Main)");
        auto p = std::make_shared<NativeEngine::Preview>();
        p->l.assign(4800, 0.5f);
        p->r.assign(4800, 0.5f);
        e.setClick(false, false, 0.5f, 0);
        e.setCue(true, true, false);
        e.preview(p);
        main.clear(), cue.clear();
        runCue(9600, main, cue);
        float pm = 0, pc = 0;
        for (float v : main) pm = std::max(pm, std::fabs(v));
        for (float v : cue) pc = std::max(pc, std::fabs(v));
        expect(pm == 0.0f && std::fabs(pc - 0.5f * NativeEngine::kPreviewGain) < 1e-6f,
               "Preview to Cue: the preview plays on the cue pair only, at its own level");
        auto p2 = std::make_shared<NativeEngine::Preview>(*p);
        e.setCue(false, true, true);  // ticked, but no cue pair playing: Main as before
        e.preview(p2);
        main.clear(), cue.clear();
        runCue(9600, main, cue);
        pm = 0, pc = 0;
        for (float v : main) pm = std::max(pm, std::fabs(v));
        for (float v : cue) pc = std::max(pc, std::fabs(v));
        expect(pm > 0.3f && pc == 0.0f, "with no cue pair playing the preview stays on Main");
        e.preview(nullptr);
        run(512);
    }

    // ---- Low Latency Monitoring on a chain.
    {
        auto toPage = [](std::vector<uint8_t>) {};
        auto c = std::make_shared<Chain>(1, kRate, toPage);
        auto gain = ntest::testPlugin("Test:Bridge:Gain:1", kRate);
        auto delay = ntest::testPlugin("Test:Bridge:Delay:1", kRate);  // 1,000 frames of latency
        auto synth = ntest::testPlugin("Test:Bridge:Synth:1", kRate);
        expect(gain && delay && synth, "test plug-ins");
        c->setSlots({ntest::slotOf(synth, "Synth"), ntest::slotOf(gain, "Gain"), ntest::slotOf(delay, "Delay")});
        expect(c->refreshLatency() == 1000, "the chain's latency is the delay's 1,000 frames");
        const auto off = c->setLowLatency(true, 240);
        expect(off.size() == 1 && off[0] == "Delay", "on: only the slot over 5 ms is switched off");
        expect(c->latency() == 0, "and the chain's latency is 0");
        expect(c->setLowLatency(true, 2000).empty() && c->latency() == 1000, "a limit above it keeps it on");
        expect(c->setLowLatency(false, 240).empty() && c->latency() == 1000, "off: it comes back with its latency");
    }
    return ntest::finish();
}
