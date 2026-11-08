// daw-bridge-headless: the bridge without a window, for tests and CI.
//
//   DAW_BRIDGE_DATA     data folder (default ./bridge-data)
//   DAW_BRIDGE_PORT     port (default 47800)
//   DAW_BRIDGE_ORIGINS  extra allowed origins, comma separated
//   DAW_BRIDGE_CODE     fixed pairing code
//   DAW_BRIDGE_FORMATS  any of "au", "vst3", "clap", "test", comma separated
//                       (default "au,vst3,clap" on macOS, "test" elsewhere)
//   DAW_BRIDGE_VST3_PATH  extra folders with .vst3 bundles, colon separated (Windows: ;)
//   DAW_BRIDGE_CLAP_PATH  extra folders with .clap plug-ins, colon separated (Windows: ;)
//   DAW_BRIDGE_HIDE     formats left out of the DAW's list ("AU", "VST3",
//                       "CLAP", "Test"), comma separated; saved like the
//                       window's checkboxes
//   DAW_BRIDGE_PICK     the folder a page's "Add Folder…" picks (no dialog
//                       here); unset: pages can't add places
#include <condition_variable>
#include <csignal>
#include <cstdio>
#include <deque>
#include <functional>
#include <mutex>
#include <sstream>

#include "Bridge.h"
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
void onSignal(int) {
    gQuit = 1;
    gCv.notify_all();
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

}  // namespace

int main(int argc, char** argv) {
    using namespace bridge;
    if (int rc = 0; runScanHelper(argc, argv, rc)) return rc;  // a scan helper (Scan.h)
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
    std::stringstream origins(env("DAW_BRIDGE_ORIGINS"));
    for (std::string item; std::getline(origins, item, ',');)
        if (!item.empty()) o.extraOrigins.push_back(item);

    Platform p;
    p.postMain = post;
    p.changed = [] {};
    if (const std::string pick = env("DAW_BRIDGE_PICK"); !pick.empty())
        p.pickFolder = [pick](std::function<void(std::string)> done) { post([done, pick] { done(pick); }); };

    static std::unique_ptr<Bridge> b;  // lives until exit (dispatch_main never returns)
    b = std::make_unique<Bridge>(o, p);
#ifdef DAW_BRIDGE_AU
    const std::string formats = env("DAW_BRIDGE_FORMATS", "au,vst3,clap");
#else
    const std::string formats = env("DAW_BRIDGE_FORMATS", "test");
#endif
#ifdef DAW_BRIDGE_AU
    if (formats.find("au") != std::string::npos) b->addHost(makeAuHost());
#endif
#ifdef DAW_BRIDGE_VST3
    if (formats.find("vst3") != std::string::npos) {
        std::vector<std::string> dirs;
        std::stringstream ss(env("DAW_BRIDGE_VST3_PATH"));
        for (std::string d; std::getline(ss, d, kPathListSeparator);)
            if (!d.empty()) dirs.push_back(d);
        b->addHost(makeVst3Host(o.dataDir, dirs));
    }
#endif
#ifdef DAW_BRIDGE_CLAP
    if (formats.find("clap") != std::string::npos) {
        std::vector<std::string> dirs;
        std::stringstream ss(env("DAW_BRIDGE_CLAP_PATH"));
        for (std::string d; std::getline(ss, d, kPathListSeparator);)
            if (!d.empty()) dirs.push_back(d);
        b->addHost(makeClapHost(o.dataDir, dirs, post));
    }
#endif
    if (formats.find("test") != std::string::npos) b->addHost(makeTestHost());
    if (env("DAW_BRIDGE_MIDI") == "test") b->setMidi(makeTestMidi());  // "Togeda Test Controller" (Midi.h)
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
    std::printf("listening on 127.0.0.1:%d%s\n", st.port, st.tls ? " (ws and wss)" : " (ws only)");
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
