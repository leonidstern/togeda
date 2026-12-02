// The engine inside another program: see togeda_engine.h. Set up as tools/daw-bridge-headless.cpp sets up its own; on a
// Mac, EngineMac.mm adds what the bridge needs from the Mac (the Mac's networking, AVFoundation, the microphone, MIDI,
// the audio interface, Audio Units).
#include "togeda_engine.h"

#include <algorithm>
#include <atomic>
#include <condition_variable>
#include <cstring>
#include <deque>
#include <functional>
#include <future>
#include <memory>
#include <mutex>
#include <sstream>
#include <string>
#include <thread>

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

#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
namespace bridge {
std::unique_ptr<Host> makeAuHost();
}
namespace togeda_embed {
// EngineMac.mm: the Mac's own parts of the platform (the networking, AVFoundation, MIDI, the microphone), and the computer's name.
void fillMacPlatform(bridge::Platform& p);
std::string macComputerName();
void watchPluginWindows(bridge::Bridge& b, std::function<void(const std::string& combo, bool repeat)> key);
void unwatchPluginWindows();
}  // namespace togeda_embed
#endif

using namespace bridge;

namespace {

std::string str(const char* s) { return s ? s : ""; }

std::vector<std::string> dirsFrom(const char* var) {
    std::vector<std::string> dirs;
    const char* v = std::getenv(var);
    std::stringstream ss(v ? v : "");
    for (std::string d; std::getline(ss, d, kPathListSeparator);)
        if (!d.empty()) dirs.push_back(d);
    return dirs;
}

// The main-thread queue when the host gives none and there is no Mac main queue: one thread of our own.
class OwnLoop {
public:
    OwnLoop() : thread_([this] { run(); }) {}
    ~OwnLoop() {
        {
            std::lock_guard<std::mutex> l(m_);
            quit_ = true;
        }
        cv_.notify_all();
        if (thread_.joinable()) thread_.join();
    }
    // Runs `fn` on the loop after everything queued before it, waits for it, and ends the loop: what is queued
    // later is dropped (the bridge it was for is gone).
    void finish(std::function<void()> fn) {
        std::promise<void> done;
        post([&] {
            fn();
            std::lock_guard<std::mutex> l(m_);
            quit_ = true;
            done.set_value();
        });
        done.get_future().wait();
    }
    void post(std::function<void()> fn) {
        {
            std::lock_guard<std::mutex> l(m_);
            q_.push_back(std::move(fn));
        }
        cv_.notify_one();
    }
    bool here() const { return std::this_thread::get_id() == thread_.get_id(); }

private:
    void run() {
        for (;;) {
            std::function<void()> fn;
            {
                std::unique_lock<std::mutex> l(m_);
                cv_.wait(l, [this] { return quit_ || !q_.empty(); });
                if (quit_) return;
                fn = std::move(q_.front());
                q_.pop_front();
            }
            fn();
        }
    }
    std::mutex m_;
    std::condition_variable cv_;
    std::deque<std::function<void()>> q_;
    bool quit_ = false;
    std::thread thread_;
};

using Post = std::function<void(std::function<void()>)>;

Post postFor(TogedaPostFn fn, void* ctx, std::shared_ptr<OwnLoop>& own, bool ownThread = false) {
    if (fn)
        return [fn, ctx](std::function<void()> work) {
            auto* heap = new std::function<void()>(std::move(work));
            fn(ctx, [](void* a) {
                auto* f = static_cast<std::function<void()>*>(a);
                (*f)();
                delete f;
            }, heap);
        };
#ifdef __APPLE__
    if (ownThread) {
        own = std::make_shared<OwnLoop>();
        std::weak_ptr<OwnLoop> weak = own;
        return [weak](std::function<void()> work) {
            if (auto l = weak.lock()) l->post(std::move(work));
        };
    }
    return [](std::function<void()> work) {
        auto* heap = new std::function<void()>(std::move(work));
        dispatch_async_f(dispatch_get_main_queue(), heap, [](void* a) {
            auto* f = static_cast<std::function<void()>*>(a);
            (*f)();
            delete f;
        });
    };
#else
    (void)ownThread;
    own = std::make_shared<OwnLoop>();
    std::weak_ptr<OwnLoop> weak = own;
    return [weak](std::function<void()> work) {
        if (auto l = weak.lock()) l->post(std::move(work));
    };
#endif
}

// A helper process's own main-thread queue (helpers are this same program, started again).
Post gHelperPost;
std::shared_ptr<OwnLoop> gHelperLoop;

std::unique_ptr<Host> makeHostFor(const std::string& format, const fs::path& dataDir, const Post& post) {
    (void)dataDir;
    (void)post;
#ifdef __APPLE__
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

}  // namespace

struct TogedaEngine {
    std::shared_ptr<OwnLoop> own;  // before the bridge: destroyed after it
    std::unique_ptr<Bridge> bridge;
    TogedaEventFn event = nullptr;
    void* eventCtx = nullptr;
    void say(const char* kind, const std::string& text) const {
        if (event) event(eventCtx, kind, text.c_str());
    }
};

extern "C" int togeda_engine_run_helper(int argc, const char* const* argv) {
    int rc = 0;
    if (runScanHelper(argc, const_cast<const char**>(argv), rc)) return rc;
    gHelperPost = postFor(nullptr, nullptr, gHelperLoop);
    HelperHooks hooks;
    hooks.makeHost = [](const std::string& format, const fs::path& dataDir) { return makeHostFor(format, dataDir, gHelperPost); };
    hooks.post = gHelperPost;
    hooks.runMain = [](const std::function<void(std::function<void()>)>& setQuit) {
#ifdef __APPLE__
        setQuit([] { std::exit(0); });
        // The main thread stays the main thread: a plug-in that makes its view or a window of its own needs it.
        for (;;) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1e9, false);
#else
        std::mutex m;
        std::condition_variable cv;
        bool quit = false;
        setQuit([&] {
            std::lock_guard<std::mutex> l(m);
            quit = true;
            cv.notify_all();
        });
        std::unique_lock<std::mutex> l(m);
        cv.wait(l, [&] { return quit; });
#endif
    };
    if (runPluginHelper(argc, argv, rc, hooks)) return rc;
    gHelperPost = nullptr;
    gHelperLoop.reset();
    return -1;
}

extern "C" TogedaEngine* togeda_engine_start(const TogedaEngineConfig* c, char* err, size_t errLen) {
    auto fail = [&](const std::string& why) -> TogedaEngine* {
        if (err && errLen) {
            std::strncpy(err, why.c_str(), errLen - 1);
            err[errLen - 1] = 0;
        }
        return nullptr;
    };
    if (!c || !c->data_dir || !*c->data_dir) return fail("no data folder");
    auto e = std::make_unique<TogedaEngine>();
    e->event = c->event;
    e->eventCtx = c->event_ctx;
    const Post post = postFor(c->post, c->post_ctx, e->own, c->own_thread != 0);

    BridgeOptions o;
    o.dataDir = fs::u8path(c->data_dir);
    if (c->port > 0) o.port = c->port;
    o.appOrigin = str(c->app_origin);
    if (c->songs_dir && *c->songs_dir) o.songsDir = fs::u8path(c->songs_dir);
    o.nativeNullOut = c->null_out != 0;

    Platform p;
    p.postMain = post;
    p.changed = [] {};
#ifdef __APPLE__
    togeda_embed::fillMacPlatform(p);
#endif
    TogedaEngine* self = e.get();
    p.opened = [self] { self->say("opened", ""); };  // a song file asked for the window
    p.songFolder = [self](const std::string& path) { self->say("songFolder", path); };  // Open Recent, the Dock menu
    e->bridge = std::make_unique<Bridge>(o, p);

    // Plug-ins run in helper processes (RemoteHost.h): the given helper, else this program again.
    const std::string helper = c->plugin_helper && *c->plugin_helper ? c->plugin_helper : helperPath();
    const std::string formats = c->formats ? c->formats : "au,vst3,clap";
    const auto add = [&](const std::string& format) {
        if (auto h = makeHostFor(format, o.dataDir, post)) e->bridge->addHost(makeRemoteHost(std::move(h), helper, o.dataDir));
    };
#ifdef __APPLE__
    if (formats.find("au") != std::string::npos) add("AU");
#endif
#ifdef DAW_BRIDGE_VST3
    if (formats.find("vst3") != std::string::npos) add("VST3");
#endif
#ifdef DAW_BRIDGE_CLAP
    if (formats.find("clap") != std::string::npos) add("CLAP");
#endif
    if (formats.find("test") != std::string::npos) add("Test");
#ifdef __APPLE__
    // MIDI controllers, the audio interface for outboard gear and the microphone.
    e->bridge->setMidi(makeSystemMidi());
    if (!c->null_out) {
        const std::string mac = togeda_embed::macComputerName();
        e->bridge->setHardware(std::make_shared<HardwareHub>(makeSystemDuplex(), makeHardwareMidi(makeSystemMidi()), o.dataDir, mac));
        std::error_code ec;
        fs::create_directories(o.dataDir / "mic", ec);
        e->bridge->setMic(std::make_shared<HardwareHub>(makeSystemMic(), nullptr, o.dataDir / "mic", mac));
    }
#endif
    if (!e->bridge->start()) return fail(e->bridge->status().error);
#ifdef __APPLE__
    // Plug-in windows above the editor, hidden behind other apps, and Togeda's keys back from them ("key").
    if (!c->own_thread) {
        TogedaEngine* me = e.get();
        togeda_embed::watchPluginWindows(*e->bridge, [me](const std::string& combo, bool repeat) { me->say(repeat ? "keyRepeat" : "key", combo); });
    }
#endif
    return e.release();
}

extern "C" int togeda_engine_port(const TogedaEngine* e) { return e && e->bridge ? e->bridge->status().port : 0; }

extern "C" void togeda_engine_offer_file(TogedaEngine* e, const char* path) {
    if (e && e->bridge && path) e->bridge->offerFile(fs::u8path(path));
}

extern "C" int togeda_engine_uploads_pending(TogedaEngine* e) { return e && e->bridge ? e->bridge->uploadsPending() : 0; }

extern "C" void togeda_engine_set_plugin_keys(TogedaEngine* e, const char* const* combos, int count) {
    if (!e) return;
    std::vector<std::string> keys;
    for (int i = 0; i < count; ++i)
        if (combos[i]) keys.emplace_back(combos[i]);
    std::sort(keys.begin(), keys.end());
    setPluginHelperKeys(keys);
}

extern "C" void togeda_engine_stop(TogedaEngine* e) {
    if (!e) return;
#ifdef __APPLE__
    if (!e->own) togeda_embed::unwatchPluginWindows();
#endif
    // Our own loop: the bridge ends on it, after the work already queued for it (a closing connection's).
    if (e->own) e->own->finish([e] { e->bridge.reset(); });
    else e->bridge.reset();  // the host's main thread (the Mac's main queue): call this there
    delete e;
}
