// What a plug-in is told about the song's time, EB-TM10 (Leo 2026-12-04, rec 3 of the open-source DAW testing survey; Zrythm's
// pos-probe.lv2 and pluginval's playhead_probe do the same). The engine plays a song with a tempo map (a ramp, a
// step, 4/4 then 3/4 then 6/8) and its send blocks go, as the app hands them over (SendHeader.h), into a chain with
// "Test CLAP Delay" in probe mode (TEST_CLAP_PROBE), which writes down the transport of every process call. Each
// call's transport must match the song at that place:
//
// - song_pos_seconds is the block's timeline place; song_pos_beats the tempo map's quarter there.
// - tempo, the signature and bar_start (the quarter its bar starts on) are the map's there.
// - bar_number counts bars from the song's start through the signature changes. (The host counts them at the
//   current signature, which is right for this map's changes but not for every map: the block carries no bar count.)
//
// It found (2026-12-04) that the bar start's tick rounding told plug-ins the next bar for a block just before a bar
// line, and bar -1 for the song's first bar after a loop wrap (Protocol.h barOf now snaps to the bar grid).
// - IS_PLAYING is set; IS_LOOP_ACTIVE exactly while Loop Playback is on.
// - The same holds through a loop's wraps and after a locate into the 6/8 part.
//
// No sound card, no window, silent.
//
//   transport-probe-test <folder with Test CLAP Delay.clap>
#include <algorithm>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include <unistd.h>

#include "Chain.h"
#include "ClapHost.h"
#include "Host.h"
#include "SendHeader.h"
#include "Util.h"
#include <clap/clap.h>
#include "daw/bridge.h"
#include "daw/player.h"
#include "clap-delay/Probe.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

constexpr double kRate = 48000;

// The engine with one track playing through the bridge, as tempo_midi_test's Rig: takes every send block it makes.
struct Engine {
    daw::Snapshot snap;
    std::unique_ptr<daw::BridgeLink> link = std::make_unique<daw::BridgeLink>();
    daw::BridgeStreams streams{link.get()};
    daw::Player player;
    daw::Transport t;
    daw::BridgeTempo tempo;
    std::vector<daw::BridgeSendSlot> taken;
    Engine() {
        snap.tracks.resize(1);
        snap.tracks[0].link = 0;
        link->on = 1;
        link->horizon = 14400;
        snap.prepare();
    }
    void answer() {  // the worker's part: every unread block of this epoch is taken and its audio returned as is
        int32_t r = link->sendR.load();
        const int32_t w = link->sendW.load();
        for (; r < w; ++r) {
            const daw::BridgeSendSlot& s = link->send[uint32_t(r) % daw::kBridgeSlots];
            if (s.epoch != link->epoch.load()) continue;
            taken.push_back(s);
            for (int i = 0; i < s.frames; ++i) {
                link->retLeft[uint32_t(s.pos + i) % daw::kBridgeRet] = s.left[i];
                link->retRight[uint32_t(s.pos + i) % daw::kBridgeRet] = s.right[i];
            }
            int64_t cur = link->ret.load();
            if (int32_t(cur >> 32) == s.epoch) link->ret.compare_exchange_strong(cur, (int64_t(s.epoch) << 32) | uint32_t(s.pos + s.frames));
        }
        link->sendR.store(r);
    }
    void play(int quanta, bool restart) {
        for (int q = 0; q < quanta; ++q) {
            const float* ext[1];
            float l[128], r[128], peaks[1], master;
            answer();
            if (!streams.prepare(snap, t, restart && q == 0, 128, tempo, ext, 1)) {
                answer();
                continue;
            }
            player.process(snap, t, l, r, 128, peaks, master, ext);
            streams.advance(128);
        }
        answer();
    }
};

// Bars from the song's start to the bar starting at quarter `barStart`, through the signature changes.
int barsBefore(const daw::TempoMap& m, double barStart) {
    if (m.sigs.empty()) return 0;
    if (barStart < m.sigs[0].q)  // the pre-roll before the song's start: bar -1 and earlier at the first signature
        return int(std::lround((barStart - m.sigs[0].q) / (m.sigs[0].num * 4.0 / m.sigs[0].den)));
    double bars = 0;
    for (size_t i = 0; i < m.sigs.size(); ++i) {
        const double from = m.sigs[i].q;
        if (barStart <= from) break;
        const double to = i + 1 < m.sigs.size() ? std::min(m.sigs[i + 1].q, barStart) : barStart;
        bars += (to - from) / (m.sigs[i].num * 4.0 / m.sigs[i].den);
    }
    return int(std::lround(bars));
}

std::vector<ProbeRecord> readProbe(const std::string& file) {
    std::vector<ProbeRecord> out;
    if (FILE* f = std::fopen(file.c_str(), "rb")) {
        ProbeRecord r;
        while (std::fread(&r, sizeof r, 1, f) == 1) out.push_back(r);
        std::fclose(f);
    }
    return out;
}

// Plays the engine's blocks through the chain and checks what the probe was told against the map.
struct Check {
    int sent = 0, done = 0;  // blocks pushed, blocks the chain gave back
    int covered = 0;  // blocks whose every frame a call covered, in the order they were sent
    int calls = 0, untimed = 0, follows = 0, seconds = 0, beats = 0, tempos = 0, sigs = 0, barStarts = 0, barNumbers = 0, playing = 0, loop = 0;
    int firstBarNumber = -1;  // the first call whose bar_number was wrong (for the message)
    std::string barNumberWhy;
};

Check run(Chain& chain, const std::string& probeFile, const std::vector<daw::BridgeSendSlot>& blocks, const daw::TempoMap& m,
          bool looping) {
    // Only what this run sends: skip the records already there. (Not a truncate: the plug-in keeps the file open at its
    // old end, so its next write would leave a hole of zeros that reads as calls with no transport.)
    const size_t before = readProbe(probeFile).size();
    auto got = std::make_shared<std::atomic<int>>(0);
    chain.setTap(std::make_shared<const Chain::Tap>([got](std::vector<uint8_t>&) { got->fetch_add(1); }));
    // A steady signal instead of the song's silence: a silent chain lets its plug-ins sleep (and skips their calls).
    static std::vector<float> tone(daw::kBridgeBlock, 0.25f);
    for (const daw::BridgeSendSlot& s : blocks) {
        BlockHeader h = sendHeader(s, chain.stream(), 0);
        h.sendTime = nowMs();
        chain.pushBlock(h, tone.data(), tone.data(), nullptr);
    }
    for (int t = 0; t < 2000 && got->load() < int(blocks.size()); ++t) std::this_thread::sleep_for(std::chrono::milliseconds(2));
    chain.setTap(nullptr);
    Check c;
    c.sent = int(blocks.size());
    c.done = got->load();
    std::vector<ProbeRecord> recs = readProbe(probeFile);
    recs.erase(recs.begin(), recs.begin() + std::ptrdiff_t(std::min(before, recs.size())));

    // Calls must cover the blocks in the order they were sent, frame by frame: the next call starts at the frame after
    // the last one's end (a chain may cut a block in pieces), the next block's start once a block is covered. A call
    // anywhere else (a skipped block or piece, a repeated or frozen place) doesn't follow, and the walk picks up again
    // at the block holding it.
    size_t b = 0;      // the block the next call should be in
    double off = 0;    // frames of it already covered
    for (const ProbeRecord& r : recs) {
        c.calls++;
        if (!r.hasTransport) {  // a call with no transport at all counts against every check
            c.untimed++;
            continue;
        }
        const double frame = r.songSeconds * kRate;
        const bool sent = std::any_of(blocks.begin(), blocks.end(), [&](const daw::BridgeSendSlot& s) {
            return frame >= s.timeline - 0.5 && frame < s.timeline + s.frames - 0.5;
        });
        if (sent) c.seconds++;
        if (b < blocks.size() && std::fabs(frame - (blocks[b].timeline + off)) < 0.5) {
            c.follows++;
        } else {  // pick up at the block holding it, after the expected one (a loop sends the same places again)
            size_t at = b + 1;
            while (at < blocks.size() && !(frame >= blocks[at].timeline - 0.5 && frame < blocks[at].timeline + blocks[at].frames - 0.5)) at++;
            if (at >= blocks.size()) continue;
            b = at;
            off = frame - blocks[b].timeline;
        }
        off += r.frames;
        if (off >= blocks[b].frames - 0.5) {
            if (std::fabs(off - blocks[b].frames) < 0.5) c.covered++;
            b++;
            off = 0;
        }
        const double q = m.quarterAt(frame);
        int n = 0, d = 0;
        double bs = 0;
        m.barAt(q, n, d, bs);
        if (std::fabs(r.songBeats - q) < 1e-6) c.beats++;
        if (std::fabs(r.tempo - m.bpmAt(q)) < 1e-6) c.tempos++;
        if (r.sigNum == n && r.sigDen == d) c.sigs++;
        if (std::fabs(r.barStart - bs) < 1e-6) c.barStarts++;
        else if (std::getenv("PROBE_VERBOSE")) std::printf("  bar_start %.6f want %.6f at q %.6f frames %d\n", r.barStart, bs, q, r.frames);
        if (std::getenv("PROBE_VERBOSE") && r.barNumber != barsBefore(m, bs))
            std::printf("  bar_number %d want %d at q %.6f bar_start %.9f\n", r.barNumber, barsBefore(m, bs), q, r.barStart);
        const int wantBar = barsBefore(m, bs);
        if (r.barNumber == wantBar) {
            c.barNumbers++;
        } else if (c.firstBarNumber < 0) {
            c.firstBarNumber = c.calls;
            char why[160];
            std::snprintf(why, sizeof why, "at quarter %.3f (%d/%d) it said bar %d, the song's bar is %d", q, n, d, r.barNumber,
                          wantBar);
            c.barNumberWhy = why;
        }
        if (r.flags & CLAP_TRANSPORT_IS_PLAYING) c.playing++;
        if (bool(r.flags & CLAP_TRANSPORT_IS_LOOP_ACTIVE) == looping) c.loop++;
    }
    return c;
}

void report(const Check& c, const std::string& where) {
    expect(c.done == c.sent, where + ": the chain gave back every block (" + std::to_string(c.done) + " of " +
                                 std::to_string(c.sent) + ")");
    expect(c.calls > 50, where + ": the probe was called (" + std::to_string(c.calls) + " calls)");
    expect(c.covered == c.sent, where + ": calls covered every block sent, in order, frame by frame (" +
                                    std::to_string(c.covered) + " of " + std::to_string(c.sent) + ")");
    expect(c.untimed == 0, where + ": every call had a transport (" + std::to_string(c.untimed) + " without)");
    expect(c.follows == c.calls, where + ": each call starts where the last one ended, or at its block's start (" +
                                     std::to_string(c.follows) + " of " + std::to_string(c.calls) + ")");
    expect(c.seconds == c.calls, where + ": song_pos_seconds is a place the engine sent, every call");
    expect(c.beats == c.calls, where + ": song_pos_beats is the tempo map's quarter there (" + std::to_string(c.beats) + " of " +
                                   std::to_string(c.calls) + ")");
    expect(c.tempos == c.calls, where + ": the tempo is the map's there, through the ramp and the step (" +
                                    std::to_string(c.tempos) + " of " + std::to_string(c.calls) + ")");
    expect(c.sigs == c.calls, where + ": the signature is the map's there (" + std::to_string(c.sigs) + " of " +
                                  std::to_string(c.calls) + ")");
    expect(c.barStarts == c.calls, where + ": bar_start is the quarter its bar starts on (" + std::to_string(c.barStarts) +
                                       " of " + std::to_string(c.calls) + ")");
    expect(c.barNumbers == c.calls, where + ": bar_number counts bars through the signature changes (" +
                                        std::to_string(c.barNumbers) + " of " + std::to_string(c.calls) + ")" +
                                        (c.barNumberWhy.empty() ? "" : ": " + c.barNumberWhy));
    expect(c.playing == c.calls, where + ": IS_PLAYING on every call");
    expect(c.loop == c.calls, where + ": IS_LOOP_ACTIVE exactly while Loop Playback is on");
}

}  // namespace

int main(int argc, char** argv) {
    if (argc < 2) {
        std::fprintf(stderr, "usage: transport-probe-test <test-clap folder>\n");
        return 2;
    }
    const fs::path dir = fs::u8path(argv[1]);
    fs::path file;
    for (const auto& e : fs::directory_iterator(dir))
        if (e.path().extension() == ".clap") file = e.path();
    expect(!file.empty(), "the test CLAP is built");
    if (file.empty()) return 1;

    const fs::path data = fs::temp_directory_path() / ("transport-probe-test-" + std::to_string(getpid()));
    fs::create_directories(data);
    const std::string probeFile = (data / "probe.bin").string();
    setenv("TEST_CLAP_PROBE", probeFile.c_str(), 1);

    auto host = makeClapHost(data, {}, [](std::function<void()> f) { f(); });
    host->learn("CLAP:com.dawbridge.test-delay", file.string());
    std::unique_ptr<Plugin> plugin;
    std::string error;
    host->create("CLAP:com.dawbridge.test-delay", kRate, kMaxFrames,  // as Bridge makes them
                 [&](std::unique_ptr<Plugin> p, std::string e) {
        plugin = std::move(p);
        error = std::move(e);
    });
    expect(plugin != nullptr, "the probe loads: " + error);
    if (!plugin) return 1;

    Chain chain(1, kRate, [](std::vector<uint8_t>) {}, false);  // a render chain: every block is processed
    auto slot = std::make_shared<Slot>();
    slot->key = slot->pluginId = "CLAP:com.dawbridge.test-delay";
    slot->name = "Probe";
    slot->plugin = std::shared_ptr<Plugin>(std::move(plugin));
    chain.setSlots({slot});
    chain.refreshLatency();

    // 4/4 at 60 BPM for 4 quarters, a ramp to 120 over 8 quarters, then a step to 90; 3/4 from quarter 4, 6/8 from 10.
    daw::TempoMap m;
    m.rate = kRate;
    const double rampFrame = 4.0 * kRate;  // 4 quarters at 60 BPM
    const double rampLen = 8.0 / ((60.0 + 120.0) / 2.0 / 60.0) * kRate;  // 8 quarters ramping 60 -> 120: 5.33 s
    m.segs = {{0, 0, 4, 60, 60}, {rampFrame, 4, 12, 60, 120}, {rampFrame + rampLen, 12, INFINITY, 90, 90}};
    m.sigs = {{0, 4, 4}, {4, 3, 4}, {10, 6, 8}};

    {  // The whole song from the start: 4/4, the ramp into 3/4, the step and 6/8.
        Engine e;
        e.tempo.map = &m;
        e.tempo.bpm = 60;
        e.t.playing = true;
        e.t.position = 0;
        e.play(5200, true);  // about 14 s
        bool reached = false;
        for (const auto& s : e.taken) reached = reached || (s.sigNum == 6 && s.bpm == 90);
        expect(reached, "the run reaches 6/8 at 90 BPM");
        report(run(chain, probeFile, e.taken, m, false), "from the start");
    }
    {  // Loop Playback over the ramp (3 s to 7 s), several wraps.
        Engine e;
        e.tempo.map = &m;
        e.tempo.bpm = 60;
        e.t.playing = true;
        e.t.position = int64_t(3 * kRate);
        e.t.loop = true;
        e.t.loopStart = int64_t(3 * kRate);
        e.t.loopEnd = int64_t(7 * kRate);
        e.play(5000, true);
        int wraps = 0;
        for (size_t i = 1; i < e.taken.size(); ++i) wraps += e.taken[i].timeline < e.taken[i - 1].timeline;
        expect(wraps >= 2, "the loop wrapped " + std::to_string(wraps) + " times");
        report(run(chain, probeFile, e.taken, m, true), "looping over the ramp");
    }
    {  // A locate into the 6/8 part, the way Play from a clicked place starts.
        Engine e;
        e.tempo.map = &m;
        e.tempo.bpm = 60;
        e.t.playing = true;
        e.t.position = int64_t(rampFrame + rampLen + 5 * kRate);
        e.play(1500, true);
        report(run(chain, probeFile, e.taken, m, false), "after a locate into 6/8");
    }

    chain.setSlots({});
    std::error_code ec;
    fs::remove_all(data, ec);
    std::printf("%s\n", bad ? "FAIL transport-probe-test" : "transport-probe-test: all passed");
    return bad ? 1 : 0;
}
