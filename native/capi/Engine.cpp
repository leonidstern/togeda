// The engine inside another program: see togeda_engine.h. Set up as tools/daw-bridge-headless.cpp sets up its own; on a
// Mac, EngineMac.mm adds what the bridge needs from the Mac (the Mac's networking, AVFoundation, the microphone, MIDI,
// the audio interface, Audio Units).
#include "DeviceHost.h"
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
#include <optional>
#include <sstream>
#include <string>
#include <thread>

#include "Bridge.h"
#include "Hardware.h"
#include "HostFor.h"
#include "RemoteHost.h"
#include "Scan.h"
#ifdef DAW_BRIDGE_X11
#include "RunLoopLinux.h"
#include "WindowX11.h"
#endif

#ifdef __APPLE__
#include <CoreFoundation/CoreFoundation.h>
#include <dispatch/dispatch.h>
namespace togeda_embed {
// EngineMac.mm: the Mac's own parts of the platform (the networking, AVFoundation, MIDI, the microphone), and the computer's name.
void fillMacPlatform(bridge::Platform& p);
std::string macComputerName();
void watchPluginWindows(bridge::Bridge& b, std::function<void(const std::string& combo, bool repeat)> key);
void unwatchPluginWindows();
}  // namespace togeda_embed
#elif defined(__linux__)
#include <unistd.h>  // gethostname
namespace togeda_embed {
// EngineLinux.cpp: Linux's own parts of the platform (curl, the browser and the file manager).
void fillLinuxPlatform(bridge::Platform& p);
}  // namespace togeda_embed
#else
#include <unistd.h>  // gethostname
#endif

using namespace bridge;

namespace {

std::string str(const char* s) { return s ? s : ""; }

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

// A connection with no socket (togeda_engine_connect): what the bridge sends goes to the editor's callback.
class LocalConnection : public Connection {
public:
    LocalConnection(TogedaConnFn fn, void* ctx) : fn_(fn), ctx_(ctx) {}
    void sendText(const std::string& text) override { deliver(0, reinterpret_cast<const unsigned char*>(text.data()), text.size()); }
    void sendBinary(std::vector<uint8_t> data) override { deliver(1, data.data(), data.size()); }
    // The bridge ends it (a refusal): the editor hears it closed, and the bridge its close, as a socket's.
    void close() override {
        if (!cut()) return;
        if (onClosed) onClosed();
    }
    size_t queued() const override { return 0; }
    // Tells the editor it closed and calls it no more; false when that already happened.
    bool cut() {
        std::lock_guard<std::mutex> l(m_);
        if (!fn_) return false;
        fn_(ctx_, 2, nullptr, 0);
        fn_ = nullptr;
        return true;
    }
    // Calls it no more without telling it (the editor closed it).
    bool drop() {
        std::lock_guard<std::mutex> l(m_);
        const bool was = fn_ != nullptr;
        fn_ = nullptr;
        return was;
    }
    std::function<void()> onClosed;

private:
    void deliver(int kind, const unsigned char* data, size_t len) {
        std::lock_guard<std::mutex> l(m_);
        if (fn_) fn_(ctx_, kind, data, len);
    }
    std::mutex m_;
    TogedaConnFn fn_;
    void* ctx_;
};

// The engine as its connections see it: the bridge while it runs, null once it stopped. A connection keeps it alive
// past the engine.
struct Link {
    std::mutex m;
    Bridge* bridge = nullptr;
    std::vector<std::weak_ptr<LocalConnection>> conns;
};

}  // namespace

struct TogedaConn {
    std::shared_ptr<LocalConnection> c;
    std::shared_ptr<Link> link;
};

struct TogedaEngine {
    std::shared_ptr<OwnLoop> own;  // before the bridge: destroyed after it
    std::shared_ptr<bool> keysLive = std::make_shared<bool>(true);  // Linux plug-in windows' keys (the editor's thread)
    std::shared_ptr<Link> link = std::make_shared<Link>();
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
#ifdef DAW_BRIDGE_X11
    // Linux: the plug-in helper's main thread is the run loop plug-in windows need (RunLoopLinux.h), as
    // helpers/PluginHelperLinux.cpp's is.
    if (argc >= 2 && std::strcmp(argv[1], "--plugins") == 0) {
        x11::prepare();
        HelperHooks hooks;
        hooks.makeHost = [](const std::string& format, const fs::path& dataDir) { return makeHostFor(format, dataDir, runloop::post); };
        hooks.post = runloop::post;
        hooks.onMain = runloop::onLoopThread;
        hooks.runMain = [](const std::function<void(std::function<void()>)>& setQuit) {
            setQuit([] { std::exit(0); });
            runloop::run();
        };
        hooks.setting = [](const std::string& name, bool on) {
            if (name == "shown") x11::setShown(on);
            if (name == "front") x11::setAbove(on);
        };
        hooks.keys = [](const std::vector<std::string>& combos) { x11::handBack(combos, pluginHelperKey); };
        if (argc >= 4) x11::rememberIn((fs::u8path(argv[3]) / "plugin-windows.json").string());
        if (runPluginHelper(argc, argv, rc, hooks)) return rc;
    }
#endif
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
#elif defined(__linux__)
    togeda_embed::fillLinuxPlatform(p);
#endif
    // The app's own keyring (Linux: the Secret Service through crates/engine) over the platform's.
    if (c->secret_read && c->secret_write) {
        const auto read = c->secret_read;
        const auto write = c->secret_write;
        void* ctx = c->secret_ctx;
        p.secrets.read = [read, ctx](const std::string& key) -> std::optional<std::string> {
            std::string out;
            const auto put = [](void* to, const unsigned char* data, size_t len) {
                static_cast<std::string*>(to)->assign(reinterpret_cast<const char*>(data), len);
            };
            if (read(ctx, key.c_str(), put, &out) != 1) return std::nullopt;
            return out;
        };
        p.secrets.write = [write, ctx](const std::string& key, const std::string* value) {
            return write(ctx, key.c_str(), value ? reinterpret_cast<const unsigned char*>(value->data()) : nullptr,
                         value ? value->size() : 0) == 1;
        };
    }
    TogedaEngine* self = e.get();
    p.songFolder = [self](const std::string& path) { self->say("songFolder", path); };  // Open Recent, the Dock menu
    e->bridge = std::make_unique<Bridge>(o, p);

    // A person is at the app (its own main queue, not togeda-play's thread): plug-ins that didn't load before are
    // tried again there; headless runs skip them (RemoteHost.h setPluginsAttended).
    setPluginsAttended(c->own_thread == 0);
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
    add("Togeda");  // user devices (issue #631): part of the app, whatever formats are picked
#if defined(__APPLE__) || defined(__linux__)
    // MIDI controllers, the audio interface for outboard gear and the microphone (Core Audio and CoreMIDI on a Mac,
    // ALSA on Linux).
    e->bridge->setMidi(makeSystemMidi());
    if (!c->null_out) {
#ifdef __APPLE__
        const std::string mac = togeda_embed::macComputerName();
#else
        char host[256] = {};
        const std::string mac = gethostname(host, sizeof host - 1) == 0 && host[0] ? host : "Linux";
#endif
        e->bridge->setHardware(std::make_shared<HardwareHub>(makeSystemDuplex(), makeHardwareMidi(makeSystemMidi()), o.dataDir, mac));
        std::error_code ec;
        fs::create_directories(o.dataDir / "mic", ec);
        e->bridge->setMic(std::make_shared<HardwareHub>(makeSystemMic(), nullptr, o.dataDir / "mic", mac));
    }
#endif
    if (!e->bridge->start()) return fail(e->bridge->status().error);
    e->link->bridge = e->bridge.get();
#ifdef __APPLE__
    // Plug-in windows above the editor, hidden behind other apps, and Togeda's keys back from them ("key").
    if (!c->own_thread) {
        TogedaEngine* me = e.get();
        togeda_embed::watchPluginWindows(*e->bridge, [me](const std::string& combo, bool repeat) { me->say(repeat ? "keyRepeat" : "key", combo); });
    }
#endif
#ifdef DAW_BRIDGE_X11
    // Linux: Togeda's keys back from the plug-in helpers' windows (WindowX11.h handBack), on the editor's thread.
    if (!c->own_thread) {
        TogedaEngine* me = e.get();
        auto live = me->keysLive;  // false once stopped: a key still queued then goes nowhere
        onPluginHelperKey([me, live, post](const std::string& combo, bool repeat) {
            post([me, live, combo, repeat] {
                if (*live) me->say(repeat ? "keyRepeat" : "key", combo);
            });
        });
    }
#endif
    return e.release();
}

extern "C" int togeda_engine_port(const TogedaEngine* e) { return e && e->bridge ? e->bridge->status().port : 0; }

extern "C" void togeda_engine_offer_file(TogedaEngine*, const char*) {}  // nothing opens project files by token any more

extern "C" int togeda_engine_uploads_pending(TogedaEngine* e) { return e && e->bridge ? e->bridge->uploadsPending() : 0; }

extern "C" void togeda_engine_set_plugin_keys(TogedaEngine* e, const char* const* combos, int count) {
    if (!e) return;
    std::vector<std::string> keys;
    for (int i = 0; i < count; ++i)
        if (combos[i]) keys.emplace_back(combos[i]);
    std::sort(keys.begin(), keys.end());
    setPluginHelperKeys(keys);
}

extern "C" TogedaConn* togeda_engine_connect(TogedaEngine* e, int window, TogedaConnFn fn, void* ctx) {
    if (!e || !fn) return nullptr;
    auto* conn = new TogedaConn{std::make_shared<LocalConnection>(fn, ctx), e->link};
    conn->c->origin = e->bridge ? e->bridge->appOrigin() : std::string();
    conn->c->local = window != 0;
    std::lock_guard<std::mutex> l(e->link->m);
    if (!e->link->bridge) {
        conn->c->cut();
        return conn;
    }
    std::weak_ptr<Link> weak = e->link;
    std::weak_ptr<LocalConnection> me = conn->c;
    conn->c->onClosed = [weak, me] {
        auto link = weak.lock();
        auto c = me.lock();
        if (!link || !c) return;
        std::lock_guard<std::mutex> l(link->m);
        if (link->bridge) link->bridge->closeLocal(c);
    };
    e->link->conns.erase(std::remove_if(e->link->conns.begin(), e->link->conns.end(), [](const auto& w) { return w.expired(); }),
                         e->link->conns.end());
    e->link->conns.push_back(conn->c);
    e->link->bridge->openLocal(conn->c);
    return conn;
}

extern "C" void togeda_engine_conn_send(TogedaConn* conn, int kind, const unsigned char* data, size_t len) {
    if (!conn || (len && !data)) return;
    std::lock_guard<std::mutex> l(conn->link->m);
    if (!conn->link->bridge) return;
    if (kind == 0) conn->link->bridge->localText(conn->c, std::string(reinterpret_cast<const char*>(data), len));
    else if (kind == 1) conn->link->bridge->localBinary(conn->c, std::vector<uint8_t>(data, data + len));
}

extern "C" void togeda_engine_conn_close(TogedaConn* conn) {
    if (!conn) return;
    if (conn->c->drop()) {
        std::lock_guard<std::mutex> l(conn->link->m);
        if (conn->link->bridge) conn->link->bridge->closeLocal(conn->c);
    }
    delete conn;
}

extern "C" void togeda_engine_stop(TogedaEngine* e) {
    if (!e) return;
    {
        // Connections first: the editor hears them closed, and nothing reaches the bridge from now on.
        std::vector<std::shared_ptr<LocalConnection>> open;
        {
            std::lock_guard<std::mutex> l(e->link->m);
            e->link->bridge = nullptr;
            for (auto& w : e->link->conns)
                if (auto c = w.lock()) open.push_back(std::move(c));
            e->link->conns.clear();
        }
        for (auto& c : open) c->cut();
    }
#ifdef __APPLE__
    if (!e->own) togeda_embed::unwatchPluginWindows();
#endif
#ifdef DAW_BRIDGE_X11
    if (!e->own) {
        onPluginHelperKey(nullptr);
        *e->keysLive = false;
    }
#endif
    // Our own loop: the bridge ends on it, after the work already queued for it (a closing connection's).
    if (e->own) e->own->finish([e] { e->bridge.reset(); });
    else e->bridge.reset();  // the host's main thread (the Mac's main queue): call this there
    delete e;
}
