// The real sound output for Native playback (io/NativeOut.h): silence through
// it for a second once it has started (a USB interface can take over half a
// second to wake), at 48 and 96 kHz. Silence because tests never sound out loud
// (the nightly runs on a studio Mac with its interface on). On CI a slow rate is a warning. Prints what the output says about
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

// rate_after_start: frames counted in the second after the output's first callback (waits up to 3 s for it), so a
// device's wake-up time doesn't count against it.
long rate_after_start(const std::atomic<long>& frames) {
    for (int i = 0; i < 300 && frames.load() == 0; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
    const long first = frames.load();
    std::this_thread::sleep_for(std::chrono::seconds(1));
    return frames.load() - first;
}

// rate_ok: the device's rate check. On a CI runner (CI set) a slow rate only warns: the Mac Studio's runner is a hidden
// user without the console, and Core Audio runs its interface at about 40 % rate there (Leo 2026-12-04, "warn only").
// No frames at all still fails there.
void rate_ok(long got, bool ok, const std::string& what) {
    if (!ok && got > 0 && std::getenv("CI")) std::printf("warn %s (slow on this CI runner's user)\n", what.c_str());
    else expect(ok, what);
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
    const auto render = [&](float* l, float* r, int n, uint64_t) {
        for (int i = 0; i < n; ++i) l[i] = r[i] = 0;
        frames.fetch_add(n);
    };
    std::string error;
    if (!out->start(render, error)) {
        std::printf("skip no sound output here (%s)\n", error.c_str());
        return 0;
    }
    const long shared = rate_after_start(frames);
    show(*out, "shared");
    rate_ok(shared, shared > NativeEngine::kDefaultRate / 2, "it asks for sound (" + std::to_string(shared) + " frames in 1 s)");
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
            const long got = rate_after_start(n96);
            show(*o96, "96 kHz");
            rate_ok(got, got > 96000 * 3 / 4, "at 96 kHz it asks for 96 kHz of frames (" + std::to_string(got) + " in 1 s)");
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
    // Cue Out (Leo 2026-12-04, G1 of the cue options): a pair the device doesn't have is refused; on a 4-channel
    // output pair 1 (outputs 3/4) takes the cue, and TOGEDA_OUT_WAV keeps it in "<file>-cue.wav" beside Main's.
    {
        auto two = NativeOut::make(true, 48000);
        expect(two->info().channels == 2 && !two->setCuePair(1) && two->info().cuePair == 0,
               "a 2-out output has no cue pair: the pick is refused");
        const auto path = std::filesystem::temp_directory_path() / "native-out-cue.wav";
        const auto cuePath = std::filesystem::temp_directory_path() / "native-out-cue-cue.wav";
        setenv("TOGEDA_OUT_WAV", path.string().c_str(), 1);
        setenv("TOGEDA_OUT_CHANNELS", "4", 1);
        auto out = NativeOut::make(true, 48000);
        unsetenv("TOGEDA_OUT_WAV");
        unsetenv("TOGEDA_OUT_CHANNELS");
        long k = 0, kc = 0;
        out->setCue([&](float* l, float* r, int n) {
            for (int i = 0; i < n; ++i, ++kc) l[i] = 0.5f, r[i] = -0.5f;
        });
        expect(out->setCuePair(1) && out->info().cuePair == 1 && out->info().channels == 4, "a 4-out output takes Cue Out on 3/4");
        out->start([&](float* l, float* r, int n, uint64_t) {
            for (int i = 0; i < n; ++i, ++k) l[i] = r[i] = 0.25f;
        }, error);
        std::this_thread::sleep_for(std::chrono::milliseconds(300));
        out->stop();
        const auto read = [](const std::filesystem::path& p) {
            std::ifstream f(p, std::ios::binary);
            std::vector<char> bytes((std::istreambuf_iterator<char>(f)), {});
            std::vector<float> got(bytes.size() > 80 ? (bytes.size() - 80) / 4 : 0);
            if (!got.empty()) std::memcpy(got.data(), bytes.data() + 80, got.size() * sizeof(float));
            return got;
        };
        const auto m = read(path), c = read(cuePath);
        bool mainOk = !m.empty() && m.size() == size_t(2 * k), cueOk = !c.empty() && c.size() == size_t(2 * kc) && kc == k;
        for (size_t i = 0; mainOk && i < m.size(); ++i) mainOk = m[i] == 0.25f;
        for (size_t i = 0; cueOk && i < c.size(); ++i) cueOk = c[i] == (i % 2 ? -0.5f : 0.5f);
        expect(mainOk, "Main's file holds Main only (" + std::to_string(m.size() / 2) + " frames)");
        expect(cueOk, "the cue file holds the cue pair, frame for frame (" + std::to_string(c.size() / 2) + " frames)");
        std::filesystem::remove(path);
        std::filesystem::remove(cuePath);
    }
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
