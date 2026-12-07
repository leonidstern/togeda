#include "RemoteHost.h"

#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <mutex>
#include <thread>

#include <nlohmann/json.hpp>

#include "AudioPriority.h"
#include "Scan.h"
#include "Realtime.h"
#include "ShmWait.h"
#include "Workgroup.h"

extern char** environ;

namespace bridge {

using json = nlohmann::json;

namespace {

// ---------- Shared memory: one block per instance ----------

struct ShmTime {
    double sample, bpm, rate;
    int32_t sigNum, sigDen;
    uint8_t playing, looping, pad[6];
    double beat, beatAt, bar;  // BlockTime's tempo map place (NaN beat: none)
};

// The chain thread writes `frames`, `time`, `reset` and the audio, then
// bumps `in` and wakes it; the helper's thread for the instance processes
// in place, writes `ok`, `failure` and the meter, then bumps `out` to the
// same number and wakes it. `quit` asks the helper's thread to end.
struct ShmBlock {
    std::atomic<uint32_t> in;
    std::atomic<uint32_t> out;
    std::atomic<uint32_t> quit;
    int32_t maxFrames;
    int32_t frames;
    int32_t reset;
    ShmTime time;
    int32_t ok;
    int32_t hasMeter;
    float meter;
    char failure[120];
    // Automation values for this block (Plugin::automate), set before it.
    static constexpr int kAutos = 64;
    int32_t autos;
    struct Auto { int32_t index; float v; };
    Auto auto_[kAutos];
    // An instrument's MIDI messages for this block (Plugin::midi), set before it.
    int32_t events;
    MidiEvent event_[kMaxEvents];
    float* left() { return reinterpret_cast<float*>(this + 1); }
    float* right() { return left() + maxFrames; }
};
static_assert(std::is_trivially_destructible_v<ShmBlock>, "lives in shared memory");

size_t shmSize(int maxFrames) { return sizeof(ShmBlock) + sizeof(float) * 2 * size_t(maxFrames); }

// Windows has no waiting on an address across processes: each block has two
// named auto-reset events beside it, rung when `in` or `out` moves (a ring
// left over only makes a later wait return early; callers check again).
struct ShmMap {
    ShmBlock* block = nullptr;
    size_t size = 0;
    ShmMap() = default;
    ShmMap(const ShmMap&) = delete;
    ShmMap& operator=(const ShmMap&) = delete;
    ShmMap(ShmMap&& o) noexcept : block(o.block), size(o.size) { o.block = nullptr; }
    ~ShmMap() {
        if (block) munmap(block, size);
    }
    static void unlink(const std::string& name) { shm_unlink(name.c_str()); }
    void ringIn() { shm::wake(&block->in); }
    void ringOut() { shm::wake(&block->out); }
    void waitIn(uint32_t seen, uint32_t timeoutUs) { shm::wait(&block->in, seen, timeoutUs); }
    void waitOut(uint32_t seen, uint32_t timeoutUs) { shm::wait(&block->out, seen, timeoutUs); }
    // create: a new named block (the name is unlinked once both sides map it).
    bool open(const std::string& name, int maxFrames, bool create) {
        size = shmSize(maxFrames);
        const int fd = shm_open(name.c_str(), create ? (O_CREAT | O_EXCL | O_RDWR) : O_RDWR, 0600);
        if (fd < 0) return false;
        if (create && ftruncate(fd, off_t(size)) != 0) {
            close(fd);
            shm_unlink(name.c_str());
            return false;
        }
        void* p = mmap(nullptr, size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
        close(fd);
        if (p == MAP_FAILED) return false;
        block = static_cast<ShmBlock*>(p);
        if (create) {
            std::memset(p, 0, sizeof(ShmBlock));
            block->maxFrames = maxFrames;
        }
        return true;
    }
};

// ---------- The socket: JSON messages, a length first ----------
// (Windows: two anonymous pipes, one each way.)

struct Conn {
    int fd = -1;
};

#ifdef MSG_NOSIGNAL
constexpr int kSendFlags = MSG_NOSIGNAL;
#else
constexpr int kSendFlags = 0;  // macOS: SO_NOSIGPIPE on the socket
#endif

bool writeAll(Conn& c, const void* data, size_t n) {
    const int fd = c.fd;
    const char* p = static_cast<const char*>(data);
    while (n) {
        const ssize_t w = ::send(fd, p, n, kSendFlags);
        if (w < 0 && errno == EINTR) continue;
        if (w <= 0) return false;
        p += w;
        n -= size_t(w);
    }
    return true;
}
bool readAll(Conn& c, void* data, size_t n) {
    const int fd = c.fd;
    char* p = static_cast<char*>(data);
    while (n) {
        const ssize_t r = ::recv(fd, p, n, 0);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) return false;
        p += r;
        n -= size_t(r);
    }
    return true;
}
void noSigPipe(Conn& c) {
#ifdef SO_NOSIGPIPE
    int on = 1;
    setsockopt(c.fd, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
#else
    (void)c;
#endif
}

constexpr uint32_t kMaxMessage = 64u << 20;  // plug-in states can be big; nothing else is
bool sendMessage(Conn& c, std::mutex& m, const json& j) {
    const std::string s = j.dump(-1, ' ', false, json::error_handler_t::replace);
    // The reader refuses a length past kMaxMessage and drops the whole connection: nothing of it is written.
    if (s.size() > kMaxMessage) return false;
    const uint32_t n = uint32_t(s.size());
    std::lock_guard<std::mutex> lock(m);
    return writeAll(c, &n, 4) && writeAll(c, s.data(), s.size());
}
bool readMessage(Conn& c, json& out) {
    uint32_t n = 0;
    if (!readAll(c, &n, 4) || n > kMaxMessage) return false;
    std::string s(n, '\0');
    if (!readAll(c, s.data(), n)) return false;
    try {
        out = json::parse(s);
    } catch (...) {
        return false;
    }
    return true;
}
std::string str(const json& j, const char* k) {
    auto it = j.find(k);
    return it != j.end() && it->is_string() ? it->get<std::string>() : std::string();
}
double num(const json& j, const char* k, double def = 0) {
    auto it = j.find(k);
    return it != j.end() && it->is_number() ? it->get<double>() : def;
}

std::atomic<int> gGrouping{-1};

class HelperProcess;
// Every helper still running, and the settings each new one is told first
// (setPluginHelperSetting).
std::mutex gLiveMutex;
std::vector<std::weak_ptr<HelperProcess>> gLive;
std::map<std::string, bool> gSettings;
std::vector<std::string> gKeys;  // setPluginHelperKeys
std::mutex gKeyHookMutex;
std::function<void(const std::string&, bool)> gKeyHook;  // onPluginHelperKey
PluginProcess startGrouping() {
    const char* v = std::getenv("DAW_BRIDGE_PLUGIN_PROCESS");
    const std::string s = v ? v : "";
    if (s == "off") return PluginProcess::Off;
    if (s == "instance") return PluginProcess::PerInstance;
    if (s == "together") return PluginProcess::Together;
    return shm::available() ? PluginProcess::PerPlugin : PluginProcess::Off;
}

// ---------- The bridge's side ----------


class RemotePlugin;

// Time limits (recs 23): one thread for every helper's deadlines, started with the first. `fire` runs on it once
// `at` has passed; it does nothing when the answer came first.
void watch(std::chrono::steady_clock::time_point at, std::function<void()> fire) {
    struct Watch {
        std::mutex m;
        std::condition_variable cv;
        std::multimap<std::chrono::steady_clock::time_point, std::function<void()>> due;
    };
    static Watch* w = [] {
        auto* x = new Watch;  // lives as long as the process (helpers' callbacks may come at exit)
        std::thread([x] {
            std::unique_lock<std::mutex> lock(x->m);
            for (;;) {
                if (x->due.empty()) {
                    x->cv.wait(lock);
                    continue;
                }
                const auto first = x->due.begin()->first;
                if (std::chrono::steady_clock::now() < first) {
                    x->cv.wait_until(lock, first);
                    continue;
                }
                auto f = std::move(x->due.begin()->second);
                x->due.erase(x->due.begin());
                lock.unlock();
                f();
                lock.lock();
            }
        }).detach();
        return x;
    }();
    {
        std::lock_guard<std::mutex> lock(w->m);
        w->due.emplace(at, std::move(fire));
    }
    w->cv.notify_one();
}

// How long a plug-in may take (recs 23), in ms: to be made and set up with its settings (a licence check or a big
// sample library can take a while: a minute, as long as the project's loader waits), and to be let go.
// DAW_BRIDGE_PLUGIN_START_MS and DAW_BRIDGE_PLUGIN_STOP_MS set them (tests).
int limitMs(const char* env, int def) {
    const char* v = std::getenv(env);
    const int n = v ? std::atoi(v) : 0;
    return n > 0 ? n : def;
}
int startLimitMs() { return limitMs("DAW_BRIDGE_PLUGIN_START_MS", 60000); }
int stopLimitMs() { return limitMs("DAW_BRIDGE_PLUGIN_STOP_MS", 10000); }
// How many helpers copies of one plug-in may load in side by side (rec 1, Leo 2026-12-05): o11 Spot's 11 Omnisphere
// were made one after another on one helper's main thread (each wakes its view there), the last 8.7 s after the
// first. DAW_BRIDGE_PLUGIN_SPREAD sets it (1: one helper a plug-in, as before).
int spreadHelpers() { return limitMs("DAW_BRIDGE_PLUGIN_SPREAD", 4); }

// One helper process: its socket, the requests waiting for answers, the
// instances living in it.
class HelperProcess {
public:
    static std::shared_ptr<HelperProcess> start(const std::string& program, const std::string& format,
                                                const fs::path& dataDir, std::string& error, bool print = false) {
        int sv[2];
        if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) {
            error = "could not start the plug-in's process (socket)";
            return nullptr;
        }
        for (int fd : sv) {
            fcntl(fd, F_SETFD, FD_CLOEXEC);
            Conn c{fd};
            noSigPipe(c);
        }
        posix_spawn_file_actions_t actions;
        posix_spawn_file_actions_init(&actions);
        posix_spawn_file_actions_adddup2(&actions, sv[1], 3);  // the helper's socket is fd 3
        posix_spawnattr_t attr;
        posix_spawnattr_init(&attr);
#ifdef POSIX_SPAWN_CLOEXEC_DEFAULT
        posix_spawnattr_setflags(&attr, POSIX_SPAWN_CLOEXEC_DEFAULT);  // nothing else leaks into it
        posix_spawn_file_actions_addinherit_np(&actions, 1);
        posix_spawn_file_actions_addinherit_np(&actions, 2);
#endif
        const std::string data = dataDir.string();
        const char* argv[] = {program.c_str(), "--plugins", format.c_str(), data.c_str(), nullptr};
        // A print's helper (exports, Commit, Render: recs 18) runs at background priority, never in the device's
        // workgroup: DAW_BRIDGE_RT=background, as the CLI's headless prints.
        std::vector<std::string> envs;
        std::vector<char*> env;
        if (print) {
            for (char** e = environ; *e; ++e)
                if (std::strncmp(*e, "DAW_BRIDGE_RT=", 14) != 0) envs.emplace_back(*e);
            envs.emplace_back("DAW_BRIDGE_RT=background");
            for (auto& e : envs) env.push_back(e.data());
            env.push_back(nullptr);
        }
        pid_t pid = 0;
        const int rc = posix_spawn(&pid, program.c_str(), &actions, &attr, const_cast<char* const*>(argv), print ? env.data() : environ);
        posix_spawn_file_actions_destroy(&actions);
        posix_spawnattr_destroy(&attr);
        ::close(sv[1]);
        if (rc != 0) {
            ::close(sv[0]);
            error = "could not start the plug-in's process";
            return nullptr;
        }
        auto h = std::shared_ptr<HelperProcess>(new HelperProcess(Conn{sv[0]}, pid));
        h->self_ = h;
        h->print_ = print;
        // The reader keeps the process object until the helper has ended and is reaped.
        std::thread([h] { h->read(); }).detach();
        {
            std::lock_guard<std::mutex> lock(gLiveMutex);
            gLive.erase(std::remove_if(gLive.begin(), gLive.end(), [](const auto& w) { return w.expired(); }), gLive.end());
            gLive.push_back(h);
            for (const auto& [name, on] : gSettings) h->tell({{"t", "setting"}, {"name", name}, {"on", on}});
            if (!gKeys.empty()) h->tell({{"t", "keys"}, {"keys", gKeys}});
            if (!print && audio_priority::devicePeriod() > 0) h->tellWorkgroup();
        }
        return h;
    }

    ~HelperProcess() { ::close(conn_.fd); }
    // The last instance is gone (HelperLease): the helper ends when its socket does.
    void close() { ::shutdown(conn_.fd, SHUT_RDWR); }
    void kill() {
        if (!dead()) ::kill(pid_, SIGKILL);
    }

    bool dead() const { return dead_.load(std::memory_order_acquire); }
    bool print() const { return print_; }
    // A live helper fetches the device's workgroup from the app's rendezvous service (Workgroup.h, recs 18).
    void tellWorkgroup() {
        const std::string service = workgroup::serve();
        if (!print_ && !service.empty()) tell({{"t", "workgroup"}, {"service", service}});
    }

    void tell(const json& msg) {
        if (!dead()) sendMessage(conn_, sendMutex_, msg);
    }
    // Answer on the reader thread (or at once, with ok false, when the helper is gone).
    // Its request id, or -1 when it was answered at once (the helper is gone).
    int ask(json msg, std::function<void(const json& reply)> done) {
        const int id = nextId_++;
        msg["id"] = id;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (dead()) return done(json{{"ok", false}, {"error", "the plug-in's process ended"}}), -1;
            waiting_[id] = std::move(done);
        }
        if (!sendMessage(conn_, sendMutex_, msg)) {
            std::function<void(const json&)> d;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                if (auto it = waiting_.find(id); it != waiting_.end()) d = std::move(it->second), waiting_.erase(it);
            }
            if (d) d(json{{"ok", false}, {"error", "the plug-in's process ended"}});
            return -1;
        }
        return id;
    }
    // The same with a time limit (Leo 2026-12-02, recs 23: making, setting up and letting go of a plug-in): no
    // answer within `ms` and the helper is taken as hung on its main thread, where every instance in it waits. It is
    // ended (its instances stop working: "Stopped working · Reload") and `done` gets {ok false, error late,
    // timedOut true}. The window never waits on it for ever.
    void askWithin(json msg, int ms, std::string late, std::function<void(const json& reply)> done) {
        // `done` is held here, not by the watcher: whichever comes first takes it, so an answered ask lets go of what
        // it holds (a helper's lease) at once, not at its deadline.
        struct Once {
            std::mutex m;
            std::function<void(const json&)> done;
        };
        auto once = std::make_shared<Once>();
        once->done = std::move(done);
        auto claim = [once](const json& r) {
            std::function<void(const json&)> d;
            {
                std::lock_guard<std::mutex> l(once->m);
                d.swap(once->done);
            }
            if (d) d(r);
        };
        const int asked = ask(std::move(msg), claim);
        if (asked < 0) return;
        std::weak_ptr<HelperProcess> weak = self_;
        watch(std::chrono::steady_clock::now() + std::chrono::milliseconds(ms), [weak, asked, late, once, claim] {
            auto h = weak.lock();
            if (!h) return;
            {
                std::lock_guard<std::mutex> l(once->m);
                if (!once->done) return;  // answered
            }
            std::function<void(const json&)> d;
            {
                std::lock_guard<std::mutex> lock(h->mutex_);
                if (auto it = h->waiting_.find(asked); it != h->waiting_.end()) d = std::move(it->second), h->waiting_.erase(it);
            }
            if (!d) return;  // answered meanwhile
            h->hung_.store(true, std::memory_order_release);
            h->kill();
            claim(json{{"ok", false}, {"error", late}, {"timedOut", true}});
        });
    }
    // Ended because something in it took longer than its time limit (askWithin).
    bool hung() const { return hung_.load(std::memory_order_acquire); }
    // Waits up to timeoutMs (main thread: parameters, state, presets).
    json askNow(const json& msg, int timeoutMs) {
        struct Wait {
            std::mutex m;
            std::condition_variable cv;
            bool done = false;
            json reply;
        };
        auto w = std::make_shared<Wait>();
        ask(msg, [w](const json& r) {
            std::lock_guard<std::mutex> lock(w->m);
            w->reply = r;
            w->done = true;
            w->cv.notify_all();
        });
        std::unique_lock<std::mutex> lock(w->m);
        if (!w->cv.wait_for(lock, std::chrono::milliseconds(timeoutMs), [&] { return w->done; }))
            return json{{"ok", false}, {"error", "the plug-in's process didn't answer"}};
        return w->reply;
    }

    void attach(int inst, RemotePlugin* p) {
        std::lock_guard<std::mutex> lock(mutex_);
        instances_[inst] = p;
    }
    void detach(int inst) {
        std::lock_guard<std::mutex> lock(mutex_);
        instances_.erase(inst);
    }
    size_t instances() {
        std::lock_guard<std::mutex> lock(mutex_);
        return instances_.size();
    }

private:
    HelperProcess(Conn c, pid_t pid) : conn_(c), pid_(pid) {}
    Conn conn_;
    pid_t pid_;
    void read();
    void ended();

    std::mutex sendMutex_;
    std::mutex mutex_;  // waiting_, instances_; held while an event reaches an instance
    std::map<int, std::function<void(const json&)>> waiting_;
    std::map<int, RemotePlugin*> instances_;
    std::atomic<int> nextId_{1};
    std::atomic<bool> dead_{false};
    std::atomic<bool> hung_{false};
    std::weak_ptr<HelperProcess> self_;  // for the time limits' watch
    bool print_ = false;                 // an export's own helper: background priority, no workgroup
};

// Each time NativeOut publishes a device (or takes it away), live helpers fetch it again (recs 18).
void deviceChanged() {
    std::vector<std::shared_ptr<HelperProcess>> live;
    {
        std::lock_guard<std::mutex> lock(gLiveMutex);
        for (const auto& w : gLive)
            if (auto h = w.lock(); h && !h->print()) live.push_back(std::move(h));
    }
    for (const auto& h : live) h->tellWorkgroup();
}

// Who still needs a helper: its instances and a create on the way. When the
// last lease goes, the helper is told to end (its socket closes).
struct HelperLease {
    std::shared_ptr<HelperProcess> p;
    std::atomic<int> making{0};  // creates sent to it and not answered yet
    explicit HelperLease(std::shared_ptr<HelperProcess> h) : p(std::move(h)) {}
    ~HelperLease() { p->close(); }
};

// Stands in for a plug-in in a helper: audio through shared memory, the rest over the socket.
class RemotePlugin final : public Plugin {
public:
    RemotePlugin(std::shared_ptr<HelperLease> lease, int inst, ShmMap shm, const json& info)
        : lease_(std::move(lease)), helper_(lease_->p), inst_(inst), shm_(std::move(shm)) {
        latency_ = int(num(info, "latency"));
        tail_ = num(info, "tail");
        editor_ = info.value("editor", false);
        instrument_ = info.value("instrument", false);
        helper_->attach(inst_, this);
    }
    ~RemotePlugin() override {
        helper_->detach(inst_);
        // Let go of within a time limit (recs 23): a plug-in that hangs in its teardown ends its helper, so the other
        // instances there stop working (Reload) instead of waiting behind it for ever.
        helper_->askWithin({{"t", "destroy"}, {"inst", inst_}}, stopLimitMs(), "it didn't let go in time", [](const json&) {});
    }

    int latency() override { return latency_.load(); }
    double tailSeconds() override { return tail_; }
    void reset() override { reset_ = true; }
    bool instrument() const override { return instrument_; }
    // MIDI and automation are kept here and copied into the shared block when it's sent: while a block the output
    // gave up on (late) is still with the helper, the shared block is the helper's, and what this block got goes
    // with the next one sent (nothing lost, a note off least of all).
    // Events held from blocks that never went are already late: they play at frame 0 of the block they go with,
    // ahead of its own (still in order). When the holding fills up, controller moves give way to note ons and offs:
    // a held controller with a newer value for the same controller is dropped.
    // Still full, a note off, pedal or mode message makes the oldest replaceable controller give way, and a newer
    // controller value takes its own older value's place (else the oldest replaceable one's).
    void midi(const MidiEvent* e, int n) override {
        for (int i = 0; i < n; ++i) {
            if (nEvents_ == kMaxEvents && !squeeze()) {
                const int k = replaceKey(e[i]);
                if (!(k >= 0 ? evictOne(k) || evictOne() : mustGo(e[i]) && evictOne())) continue;  // this one drops, the rest still try
            }
            events_[nEvents_++] = e[i];
        }
    }

    bool process(float* left, float* right, int frames, const BlockTime& t) override {
        ShmBlock* b = shm_.block;
        if (dead_.load(std::memory_order_acquire) || helper_->dead()) {
            std::snprintf(failure_, sizeof failure_, "%s",
                          helper_->hung() ? "its process was ended: a plug-in in it stopped answering"
                                          : "its process ended (the plug-in crashed)");
            return false;
        }
        if (hung_) {
            std::snprintf(failure_, sizeof failure_, "it stopped answering");
            return false;
        }
        frames = std::min(frames, b->maxFrames);
        // A block given up on (past an output deadline) is still the helper's: its answer first, thrown away.
        if (late_) {
            const Wait w = await(late_, t.deadlineNs);
            if (w == Wait::failed) return false;
            if (w == Wait::late) {
                for (int i = 0; i < nEvents_; ++i) events_[i].frame = 0;  // this block's events wait with the rest
                return silence(left, right, frames);
            }
            late_ = 0;
        }
        std::memcpy(b->left(), left, sizeof(float) * size_t(frames));
        std::memcpy(b->right(), right, sizeof(float) * size_t(frames));
        b->frames = frames;
        b->reset = reset_ ? 1 : 0;
        reset_ = false;
        b->time = {t.sample, t.bpm, t.rate, t.sigNum, t.sigDen, uint8_t(t.playing), uint8_t(t.looping), {}, t.beat, t.beatAt, t.bar};
        std::memcpy(b->auto_, autos_, sizeof(autos_[0]) * size_t(nAutos_));
        b->autos = nAutos_;
        std::memcpy(b->event_, events_, sizeof(MidiEvent) * size_t(nEvents_));
        b->events = nEvents_;
        nAutos_ = nEvents_ = 0;
        squeezed_ = false;
        const uint32_t n = ++seq_;
        sentAt_ = std::chrono::steady_clock::now();
        b->in.store(n, std::memory_order_release);
        shm_.ringIn();
        const Wait w = await(n, t.deadlineNs);
        if (w == Wait::failed) return false;
        if (w == Wait::late) {
            // The output can't wait (playLive on its own thread): silence for this block, and the answer, whenever
            // it comes, is dropped before the next block goes. Still a hang after kHangMs from sending.
            late_ = n;
            return silence(left, right, frames);
        }
        std::memcpy(left, b->left(), sizeof(float) * size_t(frames));
        std::memcpy(right, b->right(), sizeof(float) * size_t(frames));
        if (!b->ok) {
            std::memcpy(failure_, b->failure, sizeof failure_);
            failure_[sizeof failure_ - 1] = 0;
            return false;
        }
        return true;
    }
    bool meter(float& raw) override {
        if (late_ || !shm_.block->hasMeter) return false;
        raw = shm_.block->meter;
        return true;
    }
    float meterDb(float raw) override {
        const json r = helper_->askNow({{"t", "meterDb"}, {"inst", inst_}, {"raw", raw}}, 500);
        return r.value("ok", false) ? float(num(r, "db", NAN)) : NAN;
    }

    std::vector<ParamInfo> params() override {
        std::vector<ParamInfo> out;
        const json r = helper_->askNow({{"t", "params"}, {"inst", inst_}}, kAskMs);
        if (!r.value("ok", false) || !r.contains("params") || !r["params"].is_array()) return out;
        for (const auto& p : r["params"]) {
            ParamInfo i;
            i.index = int(num(p, "index"));
            i.id = str(p, "id");
            i.name = str(p, "name");
            i.unit = str(p, "unit");
            i.value = float(num(p, "value"));
            i.text = str(p, "text");
            i.steps = int(num(p, "steps"));
            i.def = float(num(p, "def", -1));
            out.push_back(std::move(i));
        }
        return out;
    }
    void setParam(int index, float v) override { helper_->tell({{"t", "setParam"}, {"inst", inst_}, {"index", index}, {"value", v}}); }
    // Automation goes with the next block, in its shared memory (the chain
    // thread owns it between blocks); past kAutos a block, as setParam.
    void automate(int index, float v) override {
        for (int i = 0; i < nAutos_; ++i)
            if (autos_[i].index == index) { autos_[i].v = v; return; }
        if (nAutos_ < ShmBlock::kAutos) autos_[nAutos_++] = {index, v};
        else setParam(index, v);
    }
    bool paramValue(int index, float& v, std::string& text) override {
        const json r = helper_->askNow({{"t", "paramValue"}, {"inst", inst_}, {"index", index}}, kAskMs);
        if (!r.value("ok", false)) return false;
        v = float(num(r, "value"));
        text = str(r, "text");
        return true;
    }
    std::vector<uint8_t> state() override {
        const json r = helper_->askNow({{"t", "state"}, {"inst", inst_}}, kStateMs);
        std::vector<uint8_t> out;
        if (r.value("ok", false)) base64Decode(str(r, "data"), out);
        return out;
    }
    bool setState(const std::vector<uint8_t>& data) override {
        const json r = helper_->askNow({{"t", "setState"}, {"inst", inst_}, {"data", base64Encode(data)}}, kStateMs);
        return r.value("ok", false);
    }
    std::vector<PresetInfo> presets() override {
        std::vector<PresetInfo> out;
        const json r = helper_->askNow({{"t", "presets"}, {"inst", inst_}}, kAskMs);
        if (!r.value("ok", false) || !r.contains("presets") || !r["presets"].is_array()) return out;
        for (const auto& p : r["presets"]) out.push_back({str(p, "name"), str(p, "folder"), p.value("file", false)});
        return out;
    }
    bool loadPreset(int index) override {
        return helper_->askNow({{"t", "loadPreset"}, {"inst", inst_}, {"index", index}}, kStateMs).value("ok", false);
    }
    bool hasEditor() override { return editor_; }
    bool setUpAnyThread() const override { return true; }
    void openEditor(const std::string& title) override { helper_->tell({{"t", "openEditor"}, {"inst", inst_}, {"title", title}}); }
    void closeEditor() override { helper_->tell({{"t", "closeEditor"}, {"inst", inst_}}); }

    // HelperProcess's reader thread, under its mutex.
    void event(const json& e) {
        const std::string t = str(e, "t");
        if (t == "param") {
            if (onParamChanged) onParamChanged(int(num(e, "index")));
        } else if (t == "latency") {
            latency_ = int(num(e, "latency"));
            if (onLatencyChanged) onLatencyChanged();
        } else if (t == "editorClosed") {
            if (onEditorClosed) onEditorClosed();
        }
    }
    void helperEnded() {
        dead_.store(true, std::memory_order_release);
        shm_.ringOut();  // a chain thread waiting for this block hears it now
    }

private:
    enum class Wait { ok, late, failed };
    // Block n's answer: usually within the plug-in's own time. A helper that dies wakes this
    // (HelperProcess::ended); one that hangs is given kHangMs from sending; deadlineNs (steady_clock, 0 for none)
    // gives up earlier without blaming the plug-in (late).
    Wait await(uint32_t n, int64_t deadlineNs) {
        ShmBlock* b = shm_.block;
        using clock = std::chrono::steady_clock;
        const auto until = sentAt_ + std::chrono::milliseconds(kHangMs);
        const auto deadline = deadlineNs ? clock::time_point(std::chrono::duration_cast<clock::duration>(std::chrono::nanoseconds(deadlineNs)))
                                         : clock::time_point::max();
        for (;;) {
            const uint32_t out = b->out.load(std::memory_order_acquire);
            if (out == n) return Wait::ok;
            if (dead_.load(std::memory_order_acquire) || helper_->dead()) {
                std::snprintf(failure_, sizeof failure_, "%s",
                              helper_->hung() ? "its process was ended: a plug-in in it stopped answering"
                                              : "its process ended (the plug-in crashed)");
                return Wait::failed;
            }
            const auto now = clock::now();
            if (now >= until) {
                hung_ = true;
                helper_->kill();
                std::snprintf(failure_, sizeof failure_, "it stopped answering");
                return Wait::failed;
            }
            if (now >= deadline) return Wait::late;
            const auto left_ = std::min(until, deadline) - now;
            // At least 1 us: a wait of 0 would wait for ever.
            shm_.waitOut(out, uint32_t(std::clamp<long long>(std::chrono::duration_cast<std::chrono::microseconds>(left_).count(), 1, 50000)));
        }
    }
    static bool silence(float* left, float* right, int frames) {
        std::fill(left, left + frames, 0.0f);
        std::fill(right, right + frames, 0.0f);
        return true;
    }
    static constexpr int kHangMs = 2000;   // a block that takes this long: the helper is stuck
    static constexpr int kAskMs = 3000;    // parameters, presets
    static constexpr int kStateMs = 15000; // state (some plug-ins are slow to save)
    std::shared_ptr<HelperLease> lease_;
    std::shared_ptr<HelperProcess> helper_;
    int inst_;
    ShmMap shm_;
    std::atomic<int> latency_{0};
    double tail_ = 0;
    bool editor_ = false;
    bool instrument_ = false;
    bool reset_ = false;   // chain thread
    bool hung_ = false;    // chain thread
    uint32_t seq_ = 0;     // chain thread
    uint32_t late_ = 0;    // chain thread: a block sent but given up on, its answer not taken yet
    std::chrono::steady_clock::time_point sentAt_{};  // chain thread: when the last block went
    // Chain thread: what goes with the next block sent (copied into the shared block then).
    // A held event a newer one of the same key replaces: controllers other than pedals, mode messages, bank select
    // (CC 0, 32: its program change follows) and RPN/NRPN (ordered commands: CC 6, 38, 96-101), pressure and pitch
    // bend; -1 for what always stays.
    static bool ordered(const MidiEvent& m) {
        const int cc = m.data1;
        return (m.status & 0xF0) == 0xB0 && (cc == 0 || cc == 32 || cc == 6 || cc == 38 || (cc >= 96 && cc <= 101));
    }
    static int replaceKey(const MidiEvent& m) {
        const int kind = m.status & 0xF0, cc = m.data1;
        if (shapesNotes(m) || ordered(m)) return -1;
        if (kind == 0xB0 || kind == 0xA0) return (m.status << 8) | cc;
        if (kind == 0xD0 || kind == 0xE0) return m.status << 8;
        return -1;
    }
    // Takes a replaceable event's place in a full holding: note offs, pedals, mode messages and ordered commands.
    static bool mustGo(const MidiEvent& m) {
        const int kind = m.status & 0xF0;
        return kind == 0x80 || (kind == 0x90 && m.data2 == 0) || shapesNotes(m) || ordered(m);
    }
    // Drops held events a later one of the same key replaces; false when nothing could go. Once nothing could, nothing
    // can until the holding is sent (what comes in meanwhile takes a replaceable event's place and replaces nothing),
    // so it isn't scanned again for every event (squeezed_).
    bool squeeze() {
        if (squeezed_) return false;
        int out = 0;
        for (int i = 0; i < nEvents_; ++i) {
            const int k = replaceKey(events_[i]);
            bool replaced = false;
            if (k >= 0)
                for (int j = i + 1; j < nEvents_ && !replaced; ++j) replaced = replaceKey(events_[j]) == k;
            if (!replaced) events_[out++] = events_[i];
        }
        const bool freed = out < nEvents_;
        nEvents_ = out;
        squeezed_ = !freed;
        return freed;
    }
    // Drops the oldest replaceable event (of key `key`, or any); false when there is none.
    bool evictOne(int key = -1) {
        for (int i = 0; i < nEvents_; ++i)
            if (const int k = replaceKey(events_[i]); k >= 0 && (key < 0 || k == key)) {
                std::copy(events_ + i + 1, events_ + nEvents_, events_ + i);
                --nEvents_;
                return true;
            }
        return false;
    }

    ShmBlock::Auto autos_[ShmBlock::kAutos] = {};
    int nAutos_ = 0;
    MidiEvent events_[kMaxEvents] = {};
    int nEvents_ = 0;
    bool squeezed_ = false;  // chain thread: a squeeze freed nothing since the holding was last sent
    std::atomic<bool> dead_{false};
};

void HelperProcess::read() {
    json msg;
    while (readMessage(conn_, msg)) {
        if (msg.contains("id") && msg["id"].is_number_integer()) {
            std::function<void(const json&)> done;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                if (auto it = waiting_.find(msg["id"].get<int>()); it != waiting_.end())
                    done = std::move(it->second), waiting_.erase(it);
            }
            if (done) done(msg);
            continue;
        }
        if (!msg.contains("inst") && str(msg, "t") == "key") {  // a key in one of its plug-in windows (setPluginHelperKeys)
            std::function<void(const std::string&, bool)> hook;
            {
                std::lock_guard<std::mutex> lock(gKeyHookMutex);
                hook = gKeyHook;
            }
            if (hook) hook(str(msg, "combo"), msg.value("repeat", false));
            continue;
        }
        const int inst = int(num(msg, "inst", -1));
        std::lock_guard<std::mutex> lock(mutex_);
        if (auto it = instances_.find(inst); it != instances_.end()) it->second->event(msg);
    }
    ended();
}

void HelperProcess::ended() {
    dead_.store(true, std::memory_order_release);
    std::map<int, std::function<void(const json&)>> waiting;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        waiting.swap(waiting_);
        for (auto& [i, p] : instances_) p->helperEnded();
    }
    for (auto& [id, done] : waiting) done(json{{"ok", false}, {"error", "the plug-in's process ended"}});
    // Reaped here: it ends once its socket does; a stuck one is killed.
    for (int i = 0; i < 40; ++i) {
        int status = 0;
        if (waitpid(pid_, &status, WNOHANG) != 0) return;
        std::this_thread::sleep_for(std::chrono::milliseconds(50));
    }
    ::kill(pid_, SIGKILL);
    waitpid(pid_, nullptr, 0);
}

std::atomic<int> gNextInst{1};
std::atomic<int> gNextShm{1};

// ---------- Plug-ins that didn't load ----------
//
// Leo 2026-12-03: a stack of "Fatal Error - SSL Bus Compressor 2 could not be loaded" dialogs, one for every run
// of an agent's tests that loaded his plug-ins: SSL's activation can't start from a background process, and each
// new run opened the plug-in again. A plug-in whose load failed in a helper (an error from the plug-in, it didn't
// start in time, its process ended) is kept in load-failed.json beside the computer's shared scans (Scan.h), by id.
// Runs with nobody at the app (the headless host, togeda-play, tests) don't open it again: it fails at once with a
// line saying so. The app (setPluginsAttended) still tries it, once for all the slots that want it at the same
// moment, and a load that works or a Rescan takes it off the list.
std::atomic<bool> gAttended{false};
std::mutex gFailedMutex;

fs::path loadFailedFile() {
    if (const char* v = std::getenv("DAW_BRIDGE_LOAD_FAILED"); v && *v)
        return std::string(v) == "off" ? fs::path() : fs::u8path(v);
    return sharedCachePath("load-failed.json");
}
// User devices run in the app's process. The test plug-ins fail on purpose in tests: kept only in a file a test names.
bool keepsLoadFailures(const std::string& id) {
    if (id.rfind("Togeda:", 0) == 0) return false;
    const char* v = std::getenv("DAW_BRIDGE_LOAD_FAILED");
    return id.rfind("Test:", 0) != 0 || (v && *v && std::string(v) != "off");
}

json readLoadFailed(const fs::path& f) {
    try {
        json j = json::parse(readFile(f));
        if (j.is_object() && j.contains("failed") && j["failed"].is_object()) return j;
    } catch (...) {
    }
    return json{{"failed", json::object()}};
}
void writeLoadFailed(const fs::path& f, const json& j) {
    std::error_code e;
    fs::create_directories(f.parent_path(), e);
    fs::path tmp = f;
    tmp += "." + std::to_string(getpid()) + ".tmp";  // several Togedas may write at once: the last rename wins
    if (writeFile(tmp, j.dump(1))) fs::rename(tmp, f, e);
    if (e) fs::remove(tmp, e);
}
// Why `id` didn't load last time, or "".
std::string loadFailure(const std::string& id) {
    const fs::path f = loadFailedFile();
    if (f.empty() || !keepsLoadFailures(id)) return {};
    std::lock_guard<std::mutex> lock(gFailedMutex);
    const json j = readLoadFailed(f);
    const auto it = j["failed"].find(id);
    return it != j["failed"].end() && it->is_object() ? it->value("error", std::string("it didn't load")) : std::string();
}
// Several Togedas (the app, agents' runs) change the file: each change holds a lock file beside it, so one never
// writes over what another just added.
struct FileLock {
    int fd = -1;
    explicit FileLock(const fs::path& f) {
        std::error_code e;
        fs::create_directories(f.parent_path(), e);
        fd = ::open((f.string() + ".lock").c_str(), O_RDWR | O_CREAT | O_CLOEXEC, 0644);
        while (fd >= 0 && ::flock(fd, LOCK_EX) != 0 && errno == EINTR) {
        }
    }
    ~FileLock() {
        if (fd >= 0) ::close(fd);  // closing lets go of the lock
    }
};
void noteLoad(const std::string& id, const std::string& error) {
    const fs::path f = loadFailedFile();
    if (f.empty() || !keepsLoadFailures(id)) return;
    std::lock_guard<std::mutex> lock(gFailedMutex);
    const FileLock held(f);
    json j = readLoadFailed(f);
    if (error.empty()) {
        if (!j["failed"].contains(id)) return;
        j["failed"].erase(id);
    } else {
        j["failed"][id] = {{"error", error},
                           {"at", std::chrono::duration_cast<std::chrono::seconds>(std::chrono::system_clock::now().time_since_epoch()).count()}};
    }
    writeLoadFailed(f, j);
}
void forgetLoadFailures(const std::string& format) {
    const fs::path f = loadFailedFile();
    if (f.empty()) return;
    std::lock_guard<std::mutex> lock(gFailedMutex);
    const FileLock held(f);
    json j = readLoadFailed(f);
    bool changed = false;
    for (auto it = j["failed"].begin(); it != j["failed"].end();)
        if (it.key().rfind(format + ":", 0) == 0) it = j["failed"].erase(it), changed = true;
        else ++it;
    if (changed) writeLoadFailed(f, j);
}
std::string skippedLine(const std::string& error) {
    return "it didn't load on this computer before (" + error + "), so runs with nobody at Togeda don't open it again; "
           "open it in the Togeda app to try it";
}

class RemoteHost final : public Host {
public:
    RemoteHost(std::unique_ptr<Host> inner, std::string program, fs::path dataDir)
        : inner_(std::move(inner)), program_(std::move(program)), dataDir_(std::move(dataDir)) {
        audio_priority::setDeviceListener(&deviceChanged);  // live helpers follow the output's workgroup (recs 18)
    }
    ~RemoteHost() override {
        std::lock_guard<std::recursive_mutex> lock(alive_->m);  // waits for a load's completion running now
        alive_->on = false;
    }

    std::string format() const override { return inner_->format(); }
    std::vector<PluginDesc> list(const std::atomic<bool>& cancel) override { return inner_->list(cancel); }
    std::vector<std::string> skipped() const override { return inner_->skipped(); }
    std::vector<std::string> hung() const override { return inner_->hung(); }
    // User devices (format "Togeda", DeviceHost) run in the app's own process: their VM opens no file, takes no lock,
    // allocates nothing and holds its output, so a helper adds no safety, and the chain's calls a helper doesn't carry
    // (modulation, a MIDI device's notes, what a modulator hears, displays, a sidechain) reach them.
    bool inProcess() const { return inner_->format() == "Togeda"; }
    void retrySkipped() override {  // Rescan: plug-ins that didn't load get another go too
        inner_->retrySkipped();
        forgetLoadFailures(inner_->format());
    }
    std::string recipe(const std::string& id) override { return inner_->recipe(id); }
    void learn(const std::string& id, const std::string& recipe) override { inner_->learn(id, recipe); }  // the last list (Bridge::loadKnownPlugins)

    void create(const std::string& id, double rate, int maxFrames,
                std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        if (pluginProcess() == PluginProcess::Off || inProcess()) return inner_->create(id, rate, maxFrames, std::move(done));
        make(id, rate, maxFrames, json(), {}, [done = std::move(done)](std::unique_ptr<Plugin> p, std::string e, const json&) { done(std::move(p), std::move(e)); });
    }
    // In the helper, right after it's made: its settings, values, and parameter list come back with it.
    void createStarted(const std::string& id, double rate, int maxFrames, Start start, StartedDone done) override {
        if (pluginProcess() == PluginProcess::Off || inProcess()) return inner_->createStarted(id, rate, maxFrames, std::move(start), std::move(done));
        json values = json::object();
        for (const auto& [k, v] : start.values) values[k] = v;
        const json extra = {{"state", base64Encode(start.state)}, {"values", values}};
        make(id, rate, maxFrames, extra, start.group, [done = std::move(done)](std::unique_ptr<Plugin> p, std::string e, const json& r) {
            std::shared_ptr<Started> started;
            if (p && r.contains("params") && r["params"].is_array()) {
                started = std::make_shared<Started>();
                started->stateOk = r.value("stateOk", true);
                for (const auto& x : r["params"]) {
                    ParamInfo i;
                    i.index = int(num(x, "index"));
                    i.id = str(x, "id");
                    i.name = str(x, "name");
                    i.unit = str(x, "unit");
                    i.value = float(num(x, "value"));
                    i.text = str(x, "text");
                    i.steps = int(num(x, "steps"));
                    i.def = float(num(x, "def", -1));
                    started->params.push_back(std::move(i));
                }
            }
            done(std::move(p), std::move(e), std::move(started));
        });
    }

private:
    using Made = std::function<void(std::unique_ptr<Plugin>, std::string, const json&)>;
    struct Waiting {
        double rate;
        int maxFrames;
        json extra;
        std::string group;
        Made done;
    };

    // Load failures (above): skipped with nobody at the app; in the app, the slots that want a plug-in while it is
    // being made wait for that one, so a plug-in that fails shows its own message once, not once a slot.
    void make(const std::string& id, double rate, int maxFrames, const json& extra, const std::string& group, Made done) {
        if (!keepsLoadFailures(id)) return makeNow(id, rate, maxFrames, extra, group, std::move(done));
        if (!gAttended.load()) {
            if (const std::string e = loadFailure(id); !e.empty()) return done(nullptr, skippedLine(e), json());
            return makeNow(id, rate, maxFrames, extra, group, [id, done = std::move(done)](std::unique_ptr<Plugin> p, std::string e, const json& r) {
                if (p || r.is_object()) noteLoad(id, p ? std::string() : e);  // r null: it never reached the plug-in
                done(std::move(p), std::move(e), r);
            });
        }
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (auto it = loading_.find(id); it != loading_.end()) {
                it->second.push_back({rate, maxFrames, extra, group, std::move(done)});
                return;
            }
            loading_[id];
        }
        makeNow(id, rate, maxFrames, extra, group, [this, alive = alive_, id, done = std::move(done)](std::unique_ptr<Plugin> p, std::string e, const json& r) {
            // The helper may answer after the engine shut down and this host is gone.
            std::lock_guard<std::recursive_mutex> held(alive->m);
            if (!alive->on) return done(std::move(p), std::move(e), r);
            std::vector<Waiting> waiting;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                if (auto it = loading_.find(id); it != loading_.end()) waiting = std::move(it->second), loading_.erase(it);
            }
            const bool ok = p != nullptr, reached = ok || r.is_object();
            if (reached) noteLoad(id, ok ? std::string() : e);
            done(std::move(p), e, r);
            for (auto& w : waiting) {
                if (ok)  // side by side, as before; a copy that fails on its own is kept too
                    makeNow(id, w.rate, w.maxFrames, w.extra, w.group, [id, d = std::move(w.done)](std::unique_ptr<Plugin> p, std::string e, const json& r) {
                        if (p || r.is_object()) noteLoad(id, p ? std::string() : e);
                        d(std::move(p), std::move(e), r);
                    });
                else if (reached) w.done(nullptr, e, json());
                else make(id, w.rate, w.maxFrames, w.extra, w.group, std::move(w.done));  // it never reached the plug-in
            }
        });
    }

    void makeNow(const std::string& id, double rate, int maxFrames, const json& extra, const std::string& group, Made done) {
        const PluginProcess mode = pluginProcess();
        // A group (Start::group: an export's own copies) gets helpers of its own: Omnisphere crashed in its own
        // teardown when an export's 11 copies were disposed, and took the 11 playing in the same helper with it
        // (Leo 2026-11-28, "no audio" after Export). The group's helper ends when its last plug-in goes.
        const std::string key = (mode == PluginProcess::Together ? std::string("all")
                                 : mode == PluginProcess::PerPlugin ? id
                                                                    : std::to_string(gNextInst.load()) + "#") +
                                (group.empty() || mode == PluginProcess::PerInstance ? std::string() : "#" + group);
        std::shared_ptr<HelperLease> lease;
        std::string error;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            // Per plug-in, copies made at once load side by side (rec 1): a helper of this plug-in that isn't making
            // one takes it, else a new helper while there are fewer than spreadHelpers(), else the one making fewest.
            // Each helper still holds only this plug-in: a crash takes the copies in it, as before.
            std::vector<std::shared_ptr<HelperLease>> live;
            if (auto it = helpers_.find(key); it != helpers_.end())
                for (const auto& w : it->second)
                    if (auto l = w.lock(); l && !l->p->dead()) live.push_back(std::move(l));
            const size_t most = mode == PluginProcess::PerPlugin ? size_t(spreadHelpers()) : 1;
            for (const auto& l : live)
                if (l->making.load() == 0) { lease = l; break; }
            if (!lease && !live.empty() && live.size() >= most)
                lease = *std::min_element(live.begin(), live.end(), [](const auto& a, const auto& b) { return a->making.load() < b->making.load(); });
            if (!lease) {
                if (auto started = HelperProcess::start(program_, inner_->format(), dataDir_, error, !group.empty())) {
                    lease = std::make_shared<HelperLease>(std::move(started));
                    live.push_back(lease);
                }
            }
            if (mode != PluginProcess::PerInstance) {
                auto& kept = helpers_[key];
                kept.clear();
                for (const auto& l : live) kept.push_back(l);
            }
            if (lease) lease->making++;
        }
        if (!lease) return done(nullptr, error, json());  // not under mutex_: make's completion takes it
        const std::shared_ptr<HelperProcess> helper = lease->p;
        const int inst = gNextInst++;
        const std::string name = "/tgd" + std::to_string(getpid()) + "-" + std::to_string(gNextShm++);
        ShmMap shm;
        if (!shm.open(name, maxFrames, true)) {
            lease->making--;
            return done(nullptr, "could not share audio with the plug-in's process", json());
        }
        auto box = std::make_shared<ShmMap>(std::move(shm));
        json req = {{"t", "create"}, {"inst", inst}, {"plugin", id}, {"recipe", inner_->recipe(id)}, {"rate", rate},
                    {"maxFrames", maxFrames}, {"shm", name}};
        if (extra.is_object()) req["start"] = extra;
        const int limit = startLimitMs();
        helper->askWithin(req, limit, std::string(kStartTimedOut) + " (" + std::to_string((limit + 500) / 1000) + " s)",
                          [lease, inst, box, name, done = std::move(done)](const json& r) {
            lease->making--;
            ShmMap::unlink(name);  // both sides have it mapped (or never will)
            if (!r.value("ok", false)) {
                const std::string e = str(r, "error");
                return done(nullptr, e.empty() ? "could not load" : e, r);
            }
            done(std::make_unique<RemotePlugin>(lease, inst, std::move(*box), r), {}, r);
        });
    }

    std::unique_ptr<Host> inner_;
    std::string program_;
    fs::path dataDir_;
    std::mutex mutex_;
    std::map<std::string, std::vector<std::weak_ptr<HelperLease>>> helpers_;  // per key, side by side (rec 1)
    std::map<std::string, std::vector<Waiting>> loading_;  // in the app: plug-ins being made, and the makes waiting on them
    struct Alive {
        std::recursive_mutex m;  // recursive: a completion can start the next load, which can complete at once
        bool on = true;
    };
    std::shared_ptr<Alive> alive_ = std::make_shared<Alive>();
};

// ---------- The helper's side ----------

struct Instance {
    std::unique_ptr<Plugin> plugin;
    ShmMap shm;
    std::thread thread;
    double rate = 48000;
};

}  // namespace

std::unique_ptr<Host> makeRemoteHost(std::unique_ptr<Host> inner, std::string helper, fs::path dataDir) {
    return std::make_unique<RemoteHost>(std::move(inner), std::move(helper), std::move(dataDir));
}

void setPluginsAttended(bool on) { gAttended = on; }
void setPluginProcess(PluginProcess p) { gGrouping = int(p); }
PluginProcess pluginProcess() {
    int g = gGrouping.load();
    if (g < 0) {
        g = int(startGrouping());
        int none = -1;
        gGrouping.compare_exchange_strong(none, g);
        g = gGrouping.load();
    }
    return PluginProcess(g);
}
void setPluginHelperSetting(const std::string& name, bool on) {
    std::vector<std::shared_ptr<HelperProcess>> live;
    {
        std::lock_guard<std::mutex> lock(gLiveMutex);
        gSettings[name] = on;
        for (const auto& w : gLive)
            if (auto h = w.lock()) live.push_back(std::move(h));
    }
    for (const auto& h : live) h->tell({{"t", "setting"}, {"name", name}, {"on", on}});
}
void setPluginHelperKeys(const std::vector<std::string>& combos) {
    std::vector<std::shared_ptr<HelperProcess>> live;
    {
        std::lock_guard<std::mutex> lock(gLiveMutex);
        if (gKeys == combos) return;
        gKeys = combos;
        for (const auto& w : gLive)
            if (auto h = w.lock()) live.push_back(std::move(h));
    }
    for (const auto& h : live) h->tell({{"t", "keys"}, {"keys", combos}});
}
void onPluginHelperKey(std::function<void(const std::string& combo, bool repeat)> f) {
    std::lock_guard<std::mutex> lock(gKeyHookMutex);
    gKeyHook = std::move(f);
}
namespace {
std::atomic<bool> gInHelper{false};
std::function<void(const std::string&, bool)> gKeyOut;  // the helper's way back to the app (runPluginHelper)
}
void pluginHelperKey(const std::string& combo, bool repeat) {
    if (gKeyOut) gKeyOut(combo, repeat);
}
bool inPluginHelper() { return gInHelper.load(std::memory_order_relaxed); }
bool runPluginHelper(int argc, const char* const* argv, int& rc, const HelperHooks& hooks) {
    if (argc < 4 || std::strcmp(argv[1], "--plugins") != 0) return false;
    gInHelper.store(true, std::memory_order_relaxed);
    const std::string format = argv[2];
    const fs::path dataDir = fs::u8path(argv[3]);
    Conn fd;
    fd.fd = 3;
    noSigPipe(fd);
    std::unique_ptr<Host> host = hooks.makeHost(format, dataDir);
    if (!host) {
        rc = 2;
        return true;
    }
    std::mutex sendMutex;
    std::map<int, std::unique_ptr<Instance>> instances;  // main thread
    const auto send = [&](const json& j) { sendMessage(fd, sendMutex, j); };
    gKeyOut = [&](const std::string& combo, bool repeat) { send({{"t", "key"}, {"combo", combo}, {"repeat", repeat}}); };
    const auto reply = [&](const json& req, json r) {
        r["id"] = req["id"];
        if (!r.contains("ok")) r["ok"] = true;
        // A reply too big to send (a huge state) becomes a small refusal with the same id: the other instances in
        // this helper stay connected.
        if (!sendMessage(fd, sendMutex, r) && req.contains("id"))
            sendMessage(fd, sendMutex, json{{"id", req["id"]}, {"ok", false}, {"error", "the answer was too large"}});
    };
    const auto stop = [&](int inst) {
        auto it = instances.find(inst);
        if (it == instances.end()) return;
        Instance& in = *it->second;
        in.shm.block->quit.store(1, std::memory_order_release);
        in.shm.block->in.fetch_add(1, std::memory_order_release);
        in.shm.ringIn();
        if (in.thread.joinable()) in.thread.join();
        if (in.plugin) in.plugin->closeEditor();
        instances.erase(it);  // the plug-in goes on the main thread, as in the bridge
    };

    // One thread per instance, at real time like a chain's (Realtime.h).
    const auto run = [](Instance* in) {
        ShmBlock* b = in->shm.block;
        RealtimeThread rt(in->rate);
        // The last block answered, not the last asked: a block can arrive
        // before this thread is up (its work interval takes a moment).
        uint32_t seen = b->out.load(std::memory_order_acquire);
        for (;;) {
            const uint32_t n = b->in.load(std::memory_order_acquire);
            if (n == seen) {
                in->shm.waitIn(seen, 500000);
                continue;
            }
            seen = n;
            if (b->quit.load(std::memory_order_acquire)) return;
            rt.begin(b->frames);
            if (b->reset) in->plugin->reset();
            for (int i = 0; i < std::min<int32_t>(b->autos, ShmBlock::kAutos); ++i) in->plugin->automate(b->auto_[i].index, b->auto_[i].v);
            if (b->events > 0) in->plugin->midi(b->event_, std::min<int32_t>(b->events, kMaxEvents));
            BlockTime t;
            t.sample = b->time.sample;
            t.bpm = b->time.bpm;
            t.rate = b->time.rate;
            t.sigNum = b->time.sigNum;
            t.sigDen = b->time.sigDen;
            t.playing = b->time.playing != 0;
            t.looping = b->time.looping != 0;
            t.beat = b->time.beat;
            t.beatAt = b->time.beatAt;
            t.bar = b->time.bar;
            const bool ok = in->plugin->process(b->left(), b->right(), b->frames, t);
            b->ok = ok ? 1 : 0;
            if (!ok) std::memcpy(b->failure, in->plugin->failure(), sizeof b->failure);
            float raw = 0;
            b->hasMeter = in->plugin->meter(raw) ? 1 : 0;
            b->meter = raw;
            rt.end();
            b->out.store(n, std::memory_order_release);
            in->shm.ringOut();
        }
    };

    // Tests of the time limits (recs 23): DAW_BRIDGE_TEST_HANG=create or destroy hangs this helper's main thread there.
    const auto hangsAt = [](const char* where) {
        const char* v = std::getenv("DAW_BRIDGE_TEST_HANG");
        if (v && std::strcmp(v, where) == 0) std::this_thread::sleep_for(std::chrono::hours(1));
    };
    std::function<void()> quit;
    const auto handle = [&](json req) {
        const std::string t = str(req, "t");
        const int inst = int(num(req, "inst", -1));
        Plugin* p = nullptr;
        if (auto it = instances.find(inst); it != instances.end()) p = it->second->plugin.get();
        if (t == "create") {
            hangsAt("create");
            // Tests of side-by-side loading (rec 1): DAW_BRIDGE_TEST_SLOW_CREATE=ms keeps the main thread that long, as
            // a big instrument does while it is made.
            if (const char* v = std::getenv("DAW_BRIDGE_TEST_SLOW_CREATE"); v && std::atoi(v) > 0)
                std::this_thread::sleep_for(std::chrono::milliseconds(std::atoi(v)));
            const std::string id = str(req, "plugin"), shmName = str(req, "shm");
            const double rate = num(req, "rate", 48000);
            const int maxFrames = int(num(req, "maxFrames", 4096));
            host->learn(id, str(req, "recipe"));
            // With its settings ("start": Host::createStarted): set up here, right after it's made, and back to the
            // bridge at once, not behind the other plug-ins still being made on this main thread (11 Omnisphere:
            // each came back only after the last was made, 6.4 s; Leo 2026-11-28 "do recs" 4).
            const bool withStart = req.contains("start") && req["start"].is_object();
            Host::Start start;
            if (withStart) {
                base64Decode(str(req["start"], "state"), start.state);
                if (req["start"].contains("values") && req["start"]["values"].is_object())
                    for (auto& [k, v] : req["start"]["values"].items())
                        if (v.is_number()) start.values.emplace_back(k, v.get<float>());
            }
            auto finish = [&, req, inst, shmName, rate, maxFrames, withStart, start](std::unique_ptr<Plugin> made, std::string err,
                                                                               std::shared_ptr<const Host::Started> started) {
                if (!made) return reply(req, {{"ok", false}, {"error", err.empty() ? "could not load" : err}});
                auto in = std::make_unique<Instance>();
                if (!in->shm.open(shmName, maxFrames, false))
                    return reply(req, {{"ok", false}, {"error", "could not share audio with the bridge"}});
                in->plugin = std::move(made);
                in->rate = rate;
                Plugin* pl = in->plugin.get();
                if (withStart && !started) started = startPlugin(*pl, start);
                pl->onParamChanged = [&, inst](int index) { send({{"t", "param"}, {"inst", inst}, {"index", index}}); };
                pl->onLatencyChanged = [&, inst, pl] { send({{"t", "latency"}, {"inst", inst}, {"latency", pl->latency()}}); };
                pl->onEditorClosed = [&, inst] { send({{"t", "editorClosed"}, {"inst", inst}}); };
                Instance* raw = in.get();
                in->thread = std::thread([&run, raw] { run(raw); });
                instances[inst] = std::move(in);
                json r = {{"latency", pl->latency()}, {"tail", pl->tailSeconds()}, {"editor", pl->hasEditor()}, {"instrument", pl->instrument()}};
                if (started) {
                    json list = json::array();
                    for (const auto& i : started->params)
                        list.push_back({{"index", i.index}, {"id", i.id}, {"name", i.name}, {"unit", i.unit}, {"value", i.value},
                                        {"text", i.text}, {"steps", i.steps}, {"def", i.def}});
                    r["params"] = std::move(list);
                    r["stateOk"] = started->stateOk;
                }
                reply(req, std::move(r));
            };
            auto made = [&, finish](std::unique_ptr<Plugin> p, std::string err, std::shared_ptr<const Host::Started> started) {
                // Some hosts call back inline, or later on the main thread (AU): finish there at once. From another
                // thread it goes to the main thread's queue.
                if (hooks.onMain && hooks.onMain()) return finish(std::move(p), std::move(err), std::move(started));
                auto holder = std::make_shared<std::unique_ptr<Plugin>>(std::move(p));
                hooks.post([finish, holder, err, started] { finish(std::move(*holder), err, started); });
            };
            if (withStart) host->createStarted(id, rate, maxFrames, start, made);
            else host->create(id, rate, maxFrames, [made](std::unique_ptr<Plugin> p, std::string err) { made(std::move(p), std::move(err), nullptr); });
            return;
        }
        if (t == "destroy") {
            hangsAt("destroy");
            stop(inst);
            if (req.contains("id")) reply(req, {});  // let go of in time (recs 23)
            return;
        }
        if (t == "workgroup") {  // the app's device changed (recs 18): instance threads follow it next block
            if (!RealtimeThread::background()) workgroup::fetch(str(req, "service"));
            return;
        }
        if (t == "setting") {
            if (hooks.setting) hooks.setting(str(req, "name"), req.value("on", false));
            return;
        }
        if (t == "keys") {
            std::vector<std::string> keys;
            if (req.contains("keys") && req["keys"].is_array())
                for (const auto& k : req["keys"])
                    if (k.is_string()) keys.push_back(k.get<std::string>());
            if (hooks.keys) hooks.keys(keys);
            return;
        }
        const bool asks = req.contains("id");
        if (!p) {
            if (asks) reply(req, {{"ok", false}, {"error", "no such plug-in"}});
            return;
        }
        if (t == "setParam") {
            p->setParam(int(num(req, "index")), float(num(req, "value")));
        } else if (t == "paramValue") {
            float v = 0;
            std::string text;
            const bool ok = p->paramValue(int(num(req, "index")), v, text);
            reply(req, {{"ok", ok}, {"value", v}, {"text", text}});
        } else if (t == "params") {
            json list = json::array();
            for (const auto& i : p->params())
                list.push_back({{"index", i.index}, {"id", i.id}, {"name", i.name}, {"unit", i.unit}, {"value", i.value},
                                {"text", i.text}, {"steps", i.steps}, {"def", i.def}});
            reply(req, {{"params", list}});
        } else if (t == "state") {
            reply(req, {{"data", base64Encode(p->state())}});
        } else if (t == "setState") {
            std::vector<uint8_t> data;
            base64Decode(str(req, "data"), data);
            reply(req, {{"ok", p->setState(data)}});
        } else if (t == "meterDb") {
            const float db = p->meterDb(float(num(req, "raw")));
            reply(req, {{"db", std::isnan(db) ? json(nullptr) : json(db)}});
        } else if (t == "presets") {
            json list = json::array();
            for (const auto& i : p->presets()) list.push_back({{"name", i.name}, {"folder", i.folder}, {"file", i.file}});
            reply(req, {{"presets", list}});
        } else if (t == "loadPreset") {
            reply(req, {{"ok", p->loadPreset(int(num(req, "index")))}});
        } else if (t == "openEditor") {
            p->openEditor(str(req, "title"));
        } else if (t == "closeEditor") {
            p->closeEditor();
        } else if (asks) {
            reply(req, {{"ok", false}, {"error", "unknown request"}});
        }
    };

    std::thread reader([&] {
        json msg;
        while (readMessage(fd, msg)) hooks.post([&handle, msg] { handle(msg); });
        hooks.post([&] {
            while (!instances.empty()) stop(instances.begin()->first);
            if (quit) quit();
        });
        // The bridge is gone. A main thread stuck in a plug-in (a copy
        // protection's licence or sign-in window, iLok's) would keep this
        // process, and that window, up forever (Leo 2026-11-28: one stayed
        // four hours): it ends anyway.
        std::this_thread::sleep_for(std::chrono::seconds(3));
        std::_Exit(0);
    });
    hooks.runMain([&quit](std::function<void()> q) { quit = std::move(q); });  // then its loop
    // runMain returned: the bridge is gone. Plug-ins end with the process.
    reader.detach();
    rc = 0;
    return true;
}

}  // namespace bridge
