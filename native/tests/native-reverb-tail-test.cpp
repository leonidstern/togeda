// A reverb on a track is heard as reverb (#856): Apple's AUMatrixReverb (on every Mac; AUReverb2 is nearly dry by default) on an audio track, a short burst
// then silence, through the native engine, silently (render() is called here, nothing goes to a device). The tail
// after the burst must be there, as loud as the plug-in alone makes it.
//
// --remote runs the plug-in in its own helper process, as the app does by default (this program is the helper).
//
//   native-reverb-tail-test [--remote] [AU id]     a few seconds
#include <CoreFoundation/CoreFoundation.h>

#include <cmath>
#include <cstdio>

#include "esn1.h"
#include "native-test-util.h"
#include "RemoteHost.h"
#include "Util.h"
#include "test-wav.h"

namespace bridge {
std::unique_ptr<Host> makeAuHost();
}

using namespace bridge;
using ntest::expect;

namespace {

constexpr int kRate = 48000, kBlock = 128;
constexpr int kBurst = kRate / 10;        // 100 ms of noise
constexpr int64_t kAt = kRate;            // the clip starts 1 s in
constexpr int kFile = kBurst + 2 * kRate;  // then 2 s of silence in the file

std::unique_ptr<Plugin> make(Host& h, const std::string& id) {
    std::unique_ptr<Plugin> got;
    bool done = false;
    h.create(id, kRate, 4096, [&](std::unique_ptr<Plugin> p, std::string e) {
        if (!e.empty()) std::printf("     %s\n", e.c_str());
        got = std::move(p), done = true;
    });
    for (int i = 0; i < 2000 && !done; ++i) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.005, true);
    return got;
}

float burst(int i) {  // the same noise every time
    uint32_t x = uint32_t(i) * 2654435761u;
    x ^= x >> 13, x *= 0x5bd1e995u, x ^= x >> 15;
    return i < kBurst ? (float(x & 0xFFFF) / 32768.0f - 1.0f) * 0.5f : 0.0f;
}

// RMS of what comes 20-250 ms after the burst ends, from `out` (frame 0 = the burst's start).
double tailRms(const std::vector<float>& out) {
    double s = 0;
    int n = 0;
    for (int i = kBurst + kRate / 50; i < kBurst + kRate / 4 && i < int(out.size()); ++i, ++n) s += double(out[size_t(i)]) * out[size_t(i)];
    return n ? std::sqrt(s / n) : 0;
}

}  // namespace

int main(int argc, char** argv) {
    const auto post = [](std::function<void()> fn) {
        auto* heap = new std::function<void()>(std::move(fn));
        CFRunLoopPerformBlock(CFRunLoopGetMain(), kCFRunLoopDefaultMode, ^{
          (*heap)();
          delete heap;
        });
        CFRunLoopWakeUp(CFRunLoopGetMain());
    };
    const auto runMain = [](const std::function<void(std::function<void()>)>& setQuit) {
        setQuit([] { CFRunLoopStop(CFRunLoopGetMain()); });
        CFRunLoopRun();
    };
    if (int rc = 0; runPluginHelper(argc, argv, rc, {[](const std::string&, const fs::path&) { return makeAuHost(); }, post, runMain, {}}))
        return rc;
    bool remote = false;
    std::string id = "AU:aufx:mrev:appl";
    for (int i = 1; i < argc; ++i)
        if (!std::strcmp(argv[i], "--remote")) remote = true;
        else id = argv[i];
    const fs::path data = fs::temp_directory_path() / "reverb-tail-data";
    fs::create_directories(data);
    if (remote) setPluginProcess(PluginProcess::PerPlugin);
    auto host = remote ? makeRemoteHost(makeAuHost(), selfPath(), data) : makeAuHost();
    std::printf("     %s, %s\n", id.c_str(), remote ? "in a helper process" : "in this process");
    // The plug-in alone: the burst, then silence.
    double alone = 0;
    {
        auto p = make(*host, id);
        expect(p != nullptr, id + " loads");
        if (!p) return ntest::finish();
        std::vector<float> out(static_cast<size_t>(kFile), 0.0f);
        BlockTime t;
        t.rate = kRate, t.playing = true;
        p->reset();
        for (int at = 0; at < kFile; at += kBlock) {
            float l[kBlock], r[kBlock];
            for (int i = 0; i < kBlock; ++i) l[i] = r[i] = burst(at + i);
            t.sample = at;
            p->process(l, r, kBlock, t);
            std::copy(l, l + kBlock, out.begin() + at);
        }
        int s0 = 0;  // the first loud frame, as below: the reverb's own delay counts the same in both
        while (s0 < kFile && std::fabs(out[size_t(s0)]) < 1e-3f) ++s0;
        alone = tailRms(std::vector<float>(out.begin() + s0, out.end()));
        expect(alone > 1e-3, "alone, " + id + " rings on after the burst (tail RMS " + std::to_string(alone) + ")");
    }
    // Through the engine: the burst as an audio clip on a track whose chain is the reverb.
    const fs::path dir = fs::temp_directory_path() / ("reverb-tail-" + std::to_string(::getpid()));
    fs::create_directories(dir);
    const fs::path file = dir / "burst.wav";
    std::vector<int16_t> pcm(size_t(kFile) * 2);
    for (int i = 0; i < kFile; ++i) pcm[size_t(i) * 2] = pcm[size_t(i) * 2 + 1] = int16_t(std::lround(burst(i) * 32767.0f));
    twav::writePcm16(file, pcm, kRate, 2);
    const std::string kHash(64, 'a');

    auto chain = std::make_shared<Chain>(1, kRate, [](std::vector<uint8_t>) {});
    chain->setSlots({ntest::slotOf(std::shared_ptr<Plugin>(make(*host, id)), "rvb")});
    chain->refreshLatency();
    NativeEngine engine(NativeEngine::Locate([&](const std::string& h) { return h == kHash ? file : fs::path(); }));
    engine.setLinks({{0, chain}});
    engine.setTempo(120, 4, 4);
    esn1::Song song;
    song.tracks.resize(1);
    song.tracks[0].link = 0;
    song.tracks[0].gain = 1;
    esn1::Clip c;
    c.track = 0, c.start = double(kAt), c.length = double(kFile), c.source = 0;
    song.clips.push_back(c);
    engine.setSong(song.bytes(), {{0, kHash}});
    expect(ntest::waitHeld(engine, 1), "the burst's file is read");
    engine.play(0);
    // Paced as a sound card: 128 frames every 2.67 ms, for 3.5 s.
    const int total = int(kAt) + kFile + kRate / 2;
    std::vector<float> got(static_cast<size_t>(total), 0.0f);
    auto next = std::chrono::steady_clock::now();
    for (int at = 0; at + kBlock <= total; at += kBlock) {
        float l[kBlock], r[kBlock];
        engine.render(l, r, kBlock);
        std::copy(l, l + kBlock, got.begin() + at);
        next += std::chrono::microseconds(kBlock * 1000000 / kRate);
        std::this_thread::sleep_until(next);
    }
    engine.stop();
    // Where the burst landed: the first loud frame.
    int start = 0;
    while (start < total && std::fabs(got[size_t(start)]) < 1e-3f) ++start;
    std::vector<float> from(got.begin() + start, got.end());
    const double engineTail = tailRms(from);
    std::printf("     burst heard at %d (clip at %lld), engine dropouts %d\n", start, (long long)kAt, engine.dropouts());
    expect(engineTail > alone * 0.8, "through the engine the tail is there too (RMS " + std::to_string(engineTail) + ", alone " +
                                         std::to_string(alone) + ")");
    fs::remove_all(dir);
    return ntest::finish();
}
