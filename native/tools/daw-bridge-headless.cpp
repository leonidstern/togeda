// daw-bridge-headless: the bridge without a window, for tests and CI.
//
//   DAW_BRIDGE_DATA     data folder (default ./bridge-data)
//   DAW_BRIDGE_PORT     port (default 47800)
//   DAW_BRIDGE_ORIGINS  extra allowed origins, comma separated
//   DAW_BRIDGE_CODE     fixed pairing code
//   DAW_BRIDGE_FORMATS  any of "au", "vst3", "clap", "test", comma separated
//                       (default "test": real plug-ins only when asked)
//   DAW_BRIDGE_VST3_PATH  extra folders with .vst3 bundles, colon separated (Windows: ;)
//   DAW_BRIDGE_CLAP_PATH  extra folders with .clap plug-ins, colon separated (Windows: ;)
//   DAW_BRIDGE_SYSTEM_PLUGINS  0: VST3 and CLAP only from the two above, not the
//                       standard folders (tests on a Mac with plug-ins installed)
//   DAW_BRIDGE_HIDE     formats left out of the DAW's list ("AU", "VST3",
//                       "CLAP", "Test"), comma separated; saved like the
//                       window's checkboxes
//   DAW_BRIDGE_PICK     the folder a page's "Add Folder…" picks (no dialog
//                       here); unset: pages can't add places
#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
#endif
#include <condition_variable>
#include <csignal>
#include <cstdio>
#include <atomic>
#include <deque>
#include <filesystem>
#include <functional>
#include <mutex>
#include <sstream>

#include "Bridge.h"
#include "Hardware.h"
#include "RemoteHost.h"
#include "Scan.h"
#ifdef DAW_BRIDGE_VST3
#include "Vst3Host.h"
#endif
#ifdef DAW_BRIDGE_CLAP
#include "ClapHost.h"
#endif

#ifdef _WIN32
#include <windows.h>
#include <objbase.h>
#endif

#ifdef DAW_BRIDGE_AU
#include <dispatch/dispatch.h>
namespace bridge {
std::unique_ptr<Host> makeAuHost();
}
#endif

namespace {

std::string env(const char* k, const char* def = "") {
    const char* v = std::getenv(k);
    return v ? v : def;
}

#ifndef DAW_BRIDGE_AU
std::mutex gMutex;
std::condition_variable gCv;
std::deque<std::function<void()>> gQueue;
volatile std::sig_atomic_t gQuit = 0;
// Only a flag here: notifying a condition variable is not async-signal-safe.
// The loops below wake every 200 ms and see it.
void onSignal(int) {
    gQuit = 1;
}
#endif

void post(std::function<void()> fn) {
#ifdef DAW_BRIDGE_AU
    auto* heap = new std::function<void()>(std::move(fn));
    dispatch_async_f(dispatch_get_main_queue(), heap, [](void* p) {
        auto* f = static_cast<std::function<void()>*>(p);
        (*f)();
        delete f;
    });
#else
    {
        std::lock_guard<std::mutex> lock(gMutex);
        gQueue.push_back(std::move(fn));
    }
    gCv.notify_one();
#endif
}

std::vector<std::string> dirsFrom(const char* var) {
    std::vector<std::string> dirs;
    std::stringstream ss(env(var));
    for (std::string d; std::getline(ss, d, bridge::kPathListSeparator);)
        if (!d.empty()) dirs.push_back(d);
    return dirs;
}

// One format's host, here or in a plug-in helper (RemoteHost.h).
std::unique_ptr<bridge::Host> makeHostFor(const std::string& format, const bridge::fs::path& dataDir) {
    using namespace bridge;
    (void)dataDir;
#ifdef DAW_BRIDGE_AU
    if (format == "AU") return makeAuHost();
#endif
#ifdef DAW_BRIDGE_VST3
    if (format == "VST3") return makeVst3Host(dataDir, dirsFrom("DAW_BRIDGE_VST3_PATH"));
#endif
#ifdef DAW_BRIDGE_CLAP
    if (format == "CLAP") return makeClapHost(dataDir, dirsFrom("DAW_BRIDGE_CLAP_PATH"), post);
#endif
    if (format == "Test") return makeTestHost();
    return nullptr;
}

// A plug-in helper's main loop: until the bridge closes its socket.
void runHelperMain(const std::function<void(std::function<void()>)>& setQuit) {
#ifdef DAW_BRIDGE_AU
    setQuit([] { std::exit(0); });
    // The main thread stays the main thread (dispatch_main would give the main queue to pool threads): a plug-in
    // that makes its view or a window of its own (Omnisphere, while starting its engine) needs it there.
    for (;;) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1e9, false);
#else
    setQuit([] {
        gQuit = 1;
        gCv.notify_all();
    });
    while (!gQuit) {
        std::function<void()> fn;
        {
            std::unique_lock<std::mutex> lock(gMutex);
            gCv.wait_for(lock, std::chrono::milliseconds(200), [] { return gQuit || !gQueue.empty(); });
            if (gQueue.empty()) continue;
            fn = std::move(gQueue.front());
            gQueue.pop_front();
        }
        fn();
    }
#endif
}

#ifndef _WIN32
// Picture reading's stand-in for tests (DAW_BRIDGE_TEST_PICTURE, tests/native-export-e2e.mjs and the window's
// app-export-e2e): ffmpeg on the test computer decodes what the Mac's AVFoundation would (services/ReadPicture.mm).
// Tests only: nothing that ships runs ffmpeg.
std::string quoted(const std::string& s) {
    std::string o = "'";
    for (char c : s) o += c == '\'' ? std::string("'\\''") : std::string(1, c);
    return o + "'";
}
std::string testCells(const std::string& movie, double from, double to, const std::function<void(double, const uint8_t*)>& frame,
                      const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    std::vector<double> times;
    if (FILE* p = popen(("ffprobe -v error -select_streams v:0 -show_entries frame=pts_time -of csv=p=0 " + quoted(movie)).c_str(), "r")) {
        double t;
        while (std::fscanf(p, "%lf%*[^\n]", &t) == 1) times.push_back(t);
        pclose(p);
    }
    if (times.empty()) return "no picture the computer can read";
    FILE* p = popen(("ffmpeg -v error -i " + quoted(movie) + " -map 0:v:0 -vf scale=32:18:flags=area -fps_mode passthrough -f rawvideo -pix_fmt rgb24 pipe:1").c_str(), "r");
    if (!p) return "can't run ffmpeg";
    uint8_t rgb[bridge::kCellsW * bridge::kCellsH * 3];
    size_t i = 0;
    while (!cancel.load() && std::fread(rgb, 1, sizeof rgb, p) == sizeof rgb) {
        const double t = i < times.size() ? times[i] : times.back();
        ++i;
        if (t < from - 1e-6 || (to > 0 && t >= to)) continue;
        frame(t, rgb);
        progress(double(i) / double(times.size()));
    }
    pclose(p);
    return cancel.load() ? "cancelled" : "";
}
std::string testSound(const std::string& movie, const std::function<void(int, int)>& format, const std::function<void(double, const float*, int64_t)>& sound,
                      const std::function<void(double)>& progress, const std::atomic<bool>& cancel) {
    int rate = 0, ch = 0;
    if (FILE* p = popen(("ffprobe -v error -select_streams a:0 -show_entries stream=sample_rate,channels -of csv=p=0 " + quoted(movie)).c_str(), "r")) {
        if (std::fscanf(p, "%d,%d", &rate, &ch) != 2) rate = ch = 0;
        pclose(p);
    }
    if (rate <= 0 || ch <= 0) return "none";
    format(rate, ch);
    FILE* p = popen(("ffmpeg -v error -i " + quoted(movie) + " -map 0:a:0 -f f32le pipe:1").c_str(), "r");
    if (!p) return "can't run ffmpeg";
    std::vector<float> buf(size_t(4096 * ch));
    int64_t at = 0;
    size_t n;
    while (!cancel.load() && (n = std::fread(buf.data(), sizeof(float) * size_t(ch), 4096, p)) > 0) {
        sound(double(at) / rate, buf.data(), int64_t(n));
        at += int64_t(n);
    }
    pclose(p);
    progress(1);
    return cancel.load() ? "cancelled" : "";
}
#endif

}  // namespace

int main(int argc, char** argv) {
    using namespace bridge;
    if (int rc = 0; runScanHelper(argc, argv, rc)) return rc;  // a scan helper (Scan.h)
    // A plug-in helper (RemoteHost.h): plug-ins in their own process.
    if (int rc = 0; runPluginHelper(argc, argv, rc, {makeHostFor, post, runHelperMain, {}})) return rc;
#ifdef _WIN32
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);  // plug-ins are made on this thread
#endif
    BridgeOptions o;
    o.dataDir = env("DAW_BRIDGE_DATA", "bridge-data");
    o.port = std::stoi(env("DAW_BRIDGE_PORT", "47800"));
    o.fixedCode = env("DAW_BRIDGE_CODE");
    // The Togeda window's origin and songs folder (tests: tests/song-folders-e2e.mjs).
    o.appOrigin = env("DAW_BRIDGE_APP_ORIGIN");
    o.songsDir = env("DAW_BRIDGE_SONGS");
    // The native engine has no sound card here: a real-time clock pulls it (tests, CI).
    o.nativeNullOut = true;
    std::stringstream uploadHosts(env("DAW_BRIDGE_UPLOAD_HOSTS"));
    for (std::string item; std::getline(uploadHosts, item, ',');)
        if (!item.empty()) o.uploadHosts.push_back(item);
    std::stringstream origins(env("DAW_BRIDGE_ORIGINS"));
    for (std::string item; std::getline(origins, item, ',');)
        if (!item.empty()) o.extraOrigins.push_back(item);

    Platform p;
    p.postMain = post;
    p.changed = [] {};
    // To Share's stand-in for tests (tests/native-export-e2e.mjs): writes the job it got, as text, instead of a
    // video; the Mac's is services/ShareVideo.mm.
    if (!env("DAW_BRIDGE_TEST_VIDEO").empty())
        p.shareVideo = [](const ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>&) {
            std::error_code ec;
            const auto wav = std::filesystem::file_size(std::filesystem::u8path(j.wav), ec);
            FILE* f = std::fopen(j.out.c_str(), "w");
            if (!f) return std::string("can't write");
            std::fprintf(f, "first=%lld count=%lld fps=%.4f w=%d h=%d bitrate=%d burn=%d tc=%s top=%d size=%d wav=%llu\n", (long long)j.first,
                         (long long)j.count, j.fps, j.w, j.h, j.bitrate, int(j.burn), timecode(j.tcStart, j.fps, j.df).c_str(), int(j.top), j.size,
                         (unsigned long long)(ec ? 0 : wav));
            std::fclose(f);
            progress(1);
            return std::string();
        };
#ifndef _WIN32
    if (!env("DAW_BRIDGE_TEST_PICTURE").empty()) p.pictureCells = testCells, p.pictureSound = testSound;
#endif
    if (const std::string pick = env("DAW_BRIDGE_PICK"); !pick.empty())
        p.pickFolder = [pick](std::function<void(std::string)> done) { post([done, pick] { done(pick); }); };

    static std::unique_ptr<Bridge> b;  // lives until exit (dispatch_main never returns)
    b = std::make_unique<Bridge>(o, p);
    // Tests: files as if picked in the window's open panel (Bridge::picked).
    if (const std::string picked = env("DAW_BRIDGE_TEST_PICKED"); !picked.empty()) b->picked({std::filesystem::u8path(picked)});
    // Only the test plug-ins unless asked (Leo 2026-11-28): a test that left
    // it out opened every real plug-in, and iLok's licence windows with them.
    const std::string formats = env("DAW_BRIDGE_FORMATS", "test");
    // Each format's plug-ins run in helper processes unless
    // DAW_BRIDGE_PLUGIN_PROCESS=off (RemoteHost.h); this program is the helper,
    // or DAW_BRIDGE_PLUGIN_HELPER (tests: the Mac app's Togeda Plug-ins).
    const std::string pluginHelper = env("DAW_BRIDGE_PLUGIN_HELPER", helperPath().c_str());
    const auto add = [&](const std::string& format) {
        if (auto h = makeHostFor(format, o.dataDir)) b->addHost(makeRemoteHost(std::move(h), pluginHelper, o.dataDir));
    };
#ifdef DAW_BRIDGE_AU
    if (formats.find("au") != std::string::npos) add("AU");
#endif
#ifdef DAW_BRIDGE_VST3
    if (formats.find("vst3") != std::string::npos) add("VST3");
#endif
#ifdef DAW_BRIDGE_CLAP
    if (formats.find("clap") != std::string::npos) add("CLAP");
#endif
    if (formats.find("test") != std::string::npos) add("Test");
    if (env("DAW_BRIDGE_MIDI") == "test") b->setMidi(makeTestMidi());  // "Togeda Test Controller" (Midi.h)
    // Outboard gear (Hardware.h): DAW_BRIDGE_HW=loop:<frames> is the test
    // interface whose outputs come back into its inputs that many frames later.
    if (const std::string hw = env("DAW_BRIDGE_HW"); hw.rfind("loop:", 0) == 0) {
        LoopGear gear = makeLoopGear(std::max(256, std::atoi(hw.c_str() + 5)));
        auto hub = std::make_shared<HardwareHub>(std::move(gear.duplex), std::move(gear.midi), o.dataDir, env("DAW_BRIDGE_HW_MAC", "Test Mac"));
        b->setHardware(hub);
        // DAW_BRIDGE_MIC=hw: the test interface's In 1-2 stands in for the Mac's microphone (rec 18).
        if (env("DAW_BRIDGE_MIC") == "hw") b->setMic(hub);
    }
    std::stringstream hide(env("DAW_BRIDGE_HIDE"));
    for (std::string f; std::getline(hide, f, ',');)
        if (!f.empty()) b->setFormatShown(f, false);
    if (!b->start()) {
        std::fprintf(stderr, "%s\n", b->status().error.c_str());
        return 1;
    }
    // Song files "opened from the Finder" at start (tests: tests/open-file-e2e.mjs).
    std::stringstream offer(env("DAW_BRIDGE_OFFER"));
    for (std::string f; std::getline(offer, f, ',');)
        if (!f.empty()) b->offerFile(f);
    const auto st = b->status();
    std::printf("listening on 127.0.0.1:%d\n", st.port);
    if (!st.error.empty()) std::printf("%s\n", st.error.c_str());
    std::fflush(stdout);

#ifdef DAW_BRIDGE_AU
    static dispatch_source_t term = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGTERM, 0, dispatch_get_main_queue());
    signal(SIGTERM, SIG_IGN);
    dispatch_source_set_event_handler(term, ^{
      b.reset();
      std::exit(0);
    });
    dispatch_resume(term);
    dispatch_main();
#else
    std::signal(SIGINT, onSignal);
    std::signal(SIGTERM, onSignal);
    while (!gQuit) {
        std::function<void()> fn;
        {
            std::unique_lock<std::mutex> lock(gMutex);
            gCv.wait_for(lock, std::chrono::milliseconds(200), [] { return gQuit || !gQueue.empty(); });
            if (gQueue.empty()) continue;
            fn = std::move(gQueue.front());
            gQueue.pop_front();
        }
        fn();
    }
    b.reset();
    return 0;
#endif
}
