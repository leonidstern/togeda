// What the real sound output plays, heard back (Linux, Leo 2026-12-03, "need sound on linux for our tests"):
// NativeOut::make(false) must reach a sound server through ALSA (io/NativeOutLinux.cpp), and a recorder on that
// server's monitor (parec by default) must hear:
//
//   - a 1 kHz tone at -15 dBFS from the output: its pitch within 1% and its level within 1.5 dB;
//   - the native engine's click at 120 BPM (an empty song, Click on): ticks half a second apart, and as loud as
//     the engine rendered them.
//
// Without TOGEDA_SOUND_TEST=1, or on a Mac, it says skip and passes. In CI and in a container the "sound card"
// is a PipeWire null sink set up by .github/linux-sound.sh. TOGEDA_SOUND_RECORD: another recorder (a command
// writing raw mono float32 at 48 kHz to stdout until it is stopped).
//
//   TOGEDA_SOUND_TEST=1 native-sound-test       about 5 s
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#ifdef __linux__
#include <csignal>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>
extern char** environ;
#endif

#include "esn1.h"
#include "native-test-util.h"
#include "NativeOut.h"

using namespace bridge;
using ntest::expect;

#ifdef __linux__
namespace {

constexpr int kRate = 48000;

// The recorder: a command writing raw mono float32 at 48 kHz to stdout, read on a thread of its own.
class Recorder {
public:
    bool start(std::string& error) {
        const char* cmd = std::getenv("TOGEDA_SOUND_RECORD");
        const std::string line = std::string("exec ") + (cmd && *cmd ? cmd :
            "parec --device=@DEFAULT_MONITOR@ --raw --format=float32le --rate=48000 --channels=1 --latency-msec=10");
        int fds[2];
        if (pipe(fds) != 0) return (error = "no pipe", false);
        posix_spawn_file_actions_t fa;
        posix_spawn_file_actions_init(&fa);
        posix_spawn_file_actions_adddup2(&fa, fds[1], 1);
        posix_spawn_file_actions_addclose(&fa, fds[0]);
        const char* argv[] = {"/bin/sh", "-c", line.c_str(), nullptr};
        const int err = posix_spawn(&pid_, "/bin/sh", &fa, nullptr, const_cast<char**>(argv), environ);
        posix_spawn_file_actions_destroy(&fa);
        close(fds[1]);
        if (err != 0) {
            close(fds[0]);
            return (error = "the recorder didn't start: " + line, false);
        }
        fd_ = fds[0];
        reader_ = std::thread([this] {
            std::vector<float> buf(4096);
            for (;;) {
                const ssize_t n = read(fd_, buf.data(), buf.size() * sizeof(float));
                if (n <= 0) break;
                std::lock_guard<std::mutex> l(m_);
                bytes_.insert(bytes_.end(), reinterpret_cast<const uint8_t*>(buf.data()), reinterpret_cast<const uint8_t*>(buf.data()) + n);
            }
        });
        return true;
    }
    // Stops it and hands over what it heard.
    std::vector<float> stop() {
        if (pid_ > 0) {
            kill(pid_, SIGTERM);
            int status = 0;
            waitpid(pid_, &status, 0);
            pid_ = -1;
        }
        if (reader_.joinable()) reader_.join();
        if (fd_ >= 0) close(fd_), fd_ = -1;
        std::lock_guard<std::mutex> l(m_);
        std::vector<float> out(bytes_.size() / sizeof(float));
        std::memcpy(out.data(), bytes_.data(), out.size() * sizeof(float));
        return out;
    }
    size_t heard() {
        std::lock_guard<std::mutex> l(m_);
        return bytes_.size() / sizeof(float);
    }

private:
    pid_t pid_ = -1;
    int fd_ = -1;
    std::thread reader_;
    std::mutex m_;
    std::vector<uint8_t> bytes_;
};

// Plays `render` through a fresh output for `seconds` with the recorder running around it; what it heard.
std::vector<float> playAndHear(const NativeOut::Render& render, double seconds) {
    Recorder rec;
    std::string error;
    if (!rec.start(error)) {
        expect(false, error);
        return {};
    }
    for (int i = 0; i < 200 && rec.heard() == 0; ++i) ntest::sleepMs(10);  // the recorder is listening
    ntest::sleepMs(200);
    auto out = NativeOut::make(false, kRate);
    const bool started = out->start(render, error);
    expect(started, "the output starts (" + out->info().device + (error.empty() ? "" : ", " + error) + ")");
    ntest::sleepMs(int(seconds * 1000));
    out->stop();
    ntest::sleepMs(300);  // the server's queue drains
    return rec.stop();
}

double rmsOf(const std::vector<float>& x, size_t from, size_t n) {
    double s = 0;
    for (size_t i = from; i < from + n && i < x.size(); ++i) s += double(x[i]) * x[i];
    return n ? std::sqrt(s / double(n)) : 0;
}

// Where each tick starts: the first frame over `floor` after at least 20 ms under it.
std::vector<int64_t> onsets(const std::vector<float>& x, float floor) {
    std::vector<int64_t> out;
    int64_t quiet = 1 << 20;
    for (size_t i = 0; i < x.size(); ++i) {
        if (std::fabs(x[i]) > floor) {
            if (quiet > kRate / 50) out.push_back(int64_t(i));
            quiet = 0;
        } else {
            ++quiet;
        }
    }
    return out;
}

}  // namespace
#endif

int main() {
#ifndef __linux__
    std::printf("skip the sound check runs on Linux (TOGEDA_SOUND_TEST=1 after .github/linux-sound.sh)\n");
    return 0;
#else
    const char* on = std::getenv("TOGEDA_SOUND_TEST");
    if (!on || std::string(on) != "1") {
        std::printf("skip TOGEDA_SOUND_TEST=1 plays through the real output and records it (.github/linux-sound.sh)\n");
        return 0;
    }
    // The sound server linux-sound.sh started when the machine had no session of its own (its XDG_RUNTIME_DIR).
    if (!std::getenv("XDG_RUNTIME_DIR")) {
        const std::string dir = "/tmp/togeda-sound-" + std::to_string(getuid());
        if (access(dir.c_str(), F_OK) == 0) setenv("XDG_RUNTIME_DIR", dir.c_str(), 1);
    }
    {
        auto out = NativeOut::make(false, kRate);
        const auto i = out->info();
        std::string names;
        for (const auto& d : i.devices) names += (names.empty() ? "" : ", ") + d.uid;
        std::printf("     output: %s; ALSA outputs: %s\n", i.device.empty() ? "default" : i.device.c_str(), names.c_str());
        if (i.device == "No output (null clock)") {
            expect(false, "a real output opens (ALSA's default; is a sound server running? .github/linux-sound.sh)");
            return ntest::finish();
        }
    }

    // ---- A tone: 1 kHz at -15 dBFS (amplitude 0.25) for a second.
    {
        constexpr double kAmp = 0.25, kHz = 1000;
        std::atomic<int64_t> at{0};
        const auto heard = playAndHear([&](float* l, float* r, int n, uint64_t) {
            for (int i = 0; i < n; ++i) {
                const int64_t f = at++;
                l[i] = r[i] = f < kRate ? float(kAmp * std::sin(2 * M_PI * kHz * double(f) / kRate)) : 0.0f;
            }
        }, 1.5);
        // The tone's place in the recording: from the first frame over a tenth of its level.
        size_t start = 0;
        while (start < heard.size() && std::fabs(heard[start]) < kAmp / 10) ++start;
        const bool found = start + kRate <= heard.size();
        expect(found, "the recorder hears the tone (" + std::to_string(heard.size()) + " frames recorded)");
        if (found) {
            const size_t from = start + kRate / 4, n = kRate / 2;  // its middle half second
            const double rms = rmsOf(heard, from, n), want = kAmp / std::sqrt(2.0);
            const double db = 20 * std::log10(rms / want);
            char line[160];
            std::snprintf(line, sizeof line, "its level: %.1f dB from what was played (%.4f rms)", db, rms);
            expect(std::fabs(db) < 1.5, line);
            int crossings = 0;
            for (size_t i = from + 1; i < from + n; ++i) crossings += (heard[i - 1] < 0) != (heard[i] < 0);
            const double hz = crossings / 2.0 / (double(n) / kRate);
            std::snprintf(line, sizeof line, "its pitch: %.1f Hz (1000 played)", hz);
            expect(std::fabs(hz - kHz) < kHz / 100, line);
        }
    }

    // ---- The engine's click: an empty song at 120 BPM, Click on.
    {
        NativeEngine e(NativeEngine::Locate([](const std::string&) { return fs::path(); }), {}, kRate);
        esn1::Song song;
        expect(e.setSong(song.bytes(), {}), "the engine takes an empty song");
        e.setTempo(120, 4, 4);
        e.setClick(true, false, 0.5f, 0);
        std::atomic<float> peak{0};
        e.play(0);  // the transport moves only as the output pulls it
        const auto heard = playAndHear([&](float* l, float* r, int n, uint64_t host) {
            e.render(l, r, n, host);
            float p = peak.load();
            for (int i = 0; i < n; ++i) p = std::max(p, std::fabs(l[i]));
            peak.store(p);
        }, 2.2);
        float got = 0;
        for (float v : heard) got = std::max(got, std::fabs(v));
        const auto ticks = onsets(heard, peak.load() / 4);
        bool apart = ticks.size() >= 4;
        for (size_t k = 1; apart && k < ticks.size(); ++k) apart = std::llabs(ticks[k] - ticks[k - 1] - 24000) < 480;
        std::string gaps;
        for (size_t k = 1; k < ticks.size(); ++k) gaps += (k > 1 ? ", " : "") + std::to_string(ticks[k] - ticks[k - 1]);
        expect(apart, "the click: " + std::to_string(ticks.size()) + " ticks half a second apart (" + gaps + " frames)");
        const double db = peak.load() > 0 && got > 0 ? 20 * std::log10(double(got) / peak.load()) : -999;
        char line[160];
        std::snprintf(line, sizeof line, "the click is heard as loud as the engine played it (%.1f dB, peak %.3f)", db, got);
        expect(std::fabs(db) < 2, line);
    }
    return ntest::finish();
#endif
}
