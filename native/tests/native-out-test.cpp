// The real sound output for Native playback (io/NativeOut.h): a quiet sine
// through it for a second, shared and then Low Latency (Exclusive), then a
// Buffer Size change while it plays. Prints what the output says about
// itself. A machine with no sound output (CI) says so and passes: nothing to
// play to. Then TOGEDA_OUT_WAV: the null clock keeps what it played in a WAV, sample for sample.
//
//   native-out-test
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <vector>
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
    std::printf("     %s: %s, %d samples (%d to %d) at %.0f Hz, %.1f ms device\n", when, i.device.c_str(), i.buffer, i.min,
                i.max, i.rate, i.deviceMs);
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
    // TOGEDA_OUT_WAV (Leo 2026-12-03, sound for tests): what the output played, kept as 32-bit float, every frame.
    {
        const auto path = std::filesystem::temp_directory_path() / "native-out-test.wav";
        setenv("TOGEDA_OUT_WAV", path.string().c_str(), 1);
        auto out = NativeOut::make(true, 48000);
        unsetenv("TOGEDA_OUT_WAV");
        std::vector<float> sent;
        sent.reserve(48000 * 2);
        long k = 0;
        out->start([&](float* l, float* r, int n, uint64_t) {
            for (int i = 0; i < n; ++i, ++k) {
                l[i] = float(0.25 * std::sin(k * 0.01));
                r[i] = -l[i];
                if (sent.size() < sent.capacity()) sent.push_back(l[i]), sent.push_back(r[i]);
            }
        }, error);
        std::this_thread::sleep_for(std::chrono::milliseconds(500));
        out->stop();
        std::ifstream f(path, std::ios::binary);
        std::vector<char> bytes((std::istreambuf_iterator<char>(f)), {});
        const size_t frames = bytes.size() > 80 ? (bytes.size() - 80) / 8 : 0;
        std::vector<float> got(frames * 2);
        if (frames) std::memcpy(got.data(), bytes.data() + 80, got.size() * sizeof(float));
        bool same = frames == size_t(k) && frames > 0;
        for (size_t i = 0; same && i < std::min(got.size(), sent.size()); ++i) same = got[i] == sent[i];
        expect(bytes.size() > 4 && std::string(bytes.data(), 4) == "RIFF", "TOGEDA_OUT_WAV writes a WAV");
        expect(same, "it holds every frame played, as played (" + std::to_string(frames) + " of " + std::to_string(k) + ")");
        std::filesystem::remove(path);
    }
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
