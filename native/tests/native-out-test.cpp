// The real sound output for Native playback (io/NativeOut.h): a quiet sine
// through it for a second, shared and then Low Latency (Exclusive), then a
// Buffer Size change while it plays. Prints what the output says about
// itself. A machine with no sound output (CI) says so and passes: nothing to
// play to.
//
//   native-out-test
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <string>
#include <thread>

#include "NativeEngine.h"
#include "NativeOut.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

void show(const NativeOut& out, const char* when) {
    const NativeOut::Info i = out.info();
    std::printf("     %s: %s, %d samples (%d to %d) at %.0f Hz, %.1f ms device%s%s%s\n", when, i.device.c_str(), i.buffer, i.min,
                i.max, i.rate, i.deviceMs, i.exclusive ? ", exclusive" : ", shared", i.note.empty() ? "" : ": ",
                i.note.c_str());
}

}  // namespace

int main() {
    auto out = NativeOut::make(false);
    std::atomic<long> frames{0};
    double phase = 0;
    const auto render = [&](float* l, float* r, int n, uint64_t) {
        for (int i = 0; i < n; ++i) {
            const float v = float(0.05 * std::sin(phase));
            phase += 2 * 3.14159265358979 * 440 / NativeEngine::kDefaultRate;
            l[i] = r[i] = v;
        }
        frames.fetch_add(n);
    };
    std::string error;
    if (!out->start(render, error)) {
        std::printf("skip no sound output here (%s)\n", error.c_str());
        return 0;
    }
    std::this_thread::sleep_for(std::chrono::seconds(1));
    show(*out, "shared");
    expect(frames.load() > NativeEngine::kDefaultRate / 2, "it asks for sound (" + std::to_string(frames.load()) + " frames in 1 s)");
    out->stop();
    // At another engine rate (Leo 2026-12-02, Engine Rate): the output asks for that many frames a second, and the
    // device runs at it when it can (the null clock always).
    {
        auto o96 = NativeOut::make(false, 96000);
        std::atomic<long> n96{0};
        if (o96->start([&](float* l, float* r, int n, uint64_t) {
                for (int i = 0; i < n; ++i) l[i] = r[i] = 0;
                n96.fetch_add(n);
            }, error)) {
            std::this_thread::sleep_for(std::chrono::seconds(1));
            show(*o96, "96 kHz");
            expect(n96.load() > 96000 * 3 / 4, "at 96 kHz it asks for 96 kHz of frames (" + std::to_string(n96.load()) + " in 1 s)");
            o96->stop();
        }
        auto n = NativeOut::make(true, 44100);
        expect(n->info().rate == 44100, "the null clock runs at the rate asked");
    }
    if (!out->info().canExclusive) {  // the Mac's output, or the null clock: nothing more to switch here
        std::printf(bad ? "%d failed\n" : "all passed\n", bad);
        return bad ? 1 : 0;
    }

    if (!out->start(render, error)) return 1;
    out->setExclusive(true);
    frames = 0;
    std::this_thread::sleep_for(std::chrono::seconds(1));
    show(*out, "Low Latency asked");
    const NativeOut::Info x = out->info();
    expect(x.exclusive || !x.note.empty(), "Low Latency runs, or says why not");
    expect(frames.load() > NativeEngine::kDefaultRate / 2, "still playing (" + std::to_string(frames.load()) + " frames in 1 s)");

    const int before = out->infoVersion();
    out->setBuffer(512);
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
    show(*out, "512 asked");
    expect(out->infoVersion() != before, "a Buffer Size change opens the output again");
    out->setExclusive(false);
    std::this_thread::sleep_for(std::chrono::milliseconds(500));
    show(*out, "shared again");
    expect(!out->info().exclusive, "back to shared");
    std::printf("     overloads: %ld\n", out->overloads());
    out->stop();
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
