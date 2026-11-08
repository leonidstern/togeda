#include "RemoteHost.h"

#ifndef _WIN32

#include <fcntl.h>
#include <signal.h>
#include <spawn.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <condition_variable>
#include <cstdio>
#include <cstring>
#include <map>
#include <mutex>
#include <thread>

#include <nlohmann/json.hpp>

#include "Realtime.h"
#include "ShmWait.h"

extern char** environ;

namespace bridge {

using json = nlohmann::json;

namespace {

// ---------- Shared memory: one block per instance ----------

struct ShmTime {
    double sample, bpm, rate;
    int32_t sigNum, sigDen;
    uint8_t playing, looping, pad[6];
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
    float* left() { return reinterpret_cast<float*>(this + 1); }
    float* right() { return left() + maxFrames; }
};
static_assert(std::is_trivially_destructible_v<ShmBlock>, "lives in shared memory");

size_t shmSize(int maxFrames) { return sizeof(ShmBlock) + sizeof(float) * 2 * size_t(maxFrames); }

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

#ifdef MSG_NOSIGNAL
constexpr int kSendFlags = MSG_NOSIGNAL;
#else
constexpr int kSendFlags = 0;  // macOS: SO_NOSIGPIPE on the socket
#endif

bool writeAll(int fd, const void* data, size_t n) {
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
bool readAll(int fd, void* data, size_t n) {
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
constexpr uint32_t kMaxMessage = 64u << 20;  // plug-in states can be big; nothing else is
bool sendMessage(int fd, std::mutex& m, const json& j) {
    const std::string s = j.dump(-1, ' ', false, json::error_handler_t::replace);
    const uint32_t n = uint32_t(s.size());
    std::lock_guard<std::mutex> lock(m);
    return writeAll(fd, &n, 4) && writeAll(fd, s.data(), s.size());
}
bool readMessage(int fd, json& out) {
    uint32_t n = 0;
    if (!readAll(fd, &n, 4) || n > kMaxMessage) return false;
    std::string s(n, '\0');
    if (!readAll(fd, s.data(), n)) return false;
    try {
        out = json::parse(s);
    } catch (...) {
        return false;
    }
    return true;
}
void noSigPipe(int fd) {
#ifdef SO_NOSIGPIPE
    int on = 1;
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
#else
    (void)fd;
#endif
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

// One helper process: its socket, the requests waiting for answers, the
// instances living in it.
class HelperProcess {
public:
    static std::shared_ptr<HelperProcess> start(const std::string& program, const std::string& format,
                                                const fs::path& dataDir, std::string& error) {
        int sv[2];
        if (socketpair(AF_UNIX, SOCK_STREAM, 0, sv) != 0) {
            error = "could not start the plug-in's process (socket)";
            return nullptr;
        }
        for (int fd : sv) {
            fcntl(fd, F_SETFD, FD_CLOEXEC);
            noSigPipe(fd);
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
        pid_t pid = 0;
        const int rc = posix_spawn(&pid, program.c_str(), &actions, &attr, const_cast<char* const*>(argv), environ);
        posix_spawn_file_actions_destroy(&actions);
        posix_spawnattr_destroy(&attr);
        ::close(sv[1]);
        if (rc != 0) {
            ::close(sv[0]);
            error = "could not start the plug-in's process";
            return nullptr;
        }
        auto h = std::shared_ptr<HelperProcess>(new HelperProcess(sv[0], pid));
        // The reader keeps the process object until the helper has ended and is reaped.
        std::thread([h] { h->read(); }).detach();
        {
            std::lock_guard<std::mutex> lock(gLiveMutex);
            gLive.erase(std::remove_if(gLive.begin(), gLive.end(), [](const auto& w) { return w.expired(); }), gLive.end());
            gLive.push_back(h);
            for (const auto& [name, on] : gSettings) h->tell({{"t", "setting"}, {"name", name}, {"on", on}});
        }
        return h;
    }

    ~HelperProcess() { ::close(fd_); }
    // The last instance is gone (HelperLease): the helper ends when its socket does.
    void close() { ::shutdown(fd_, SHUT_RDWR); }

    bool dead() const { return dead_.load(std::memory_order_acquire); }
    void kill() {
        if (!dead()) ::kill(pid_, SIGKILL);
    }

    void tell(const json& msg) {
        if (!dead()) sendMessage(fd_, sendMutex_, msg);
    }
    // Answer on the reader thread (or at once, with ok false, when the helper is gone).
    void ask(json msg, std::function<void(const json& reply)> done) {
        const int id = nextId_++;
        msg["id"] = id;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (dead()) return done(json{{"ok", false}, {"error", "the plug-in's process ended"}});
            waiting_[id] = std::move(done);
        }
        if (!sendMessage(fd_, sendMutex_, msg)) {
            std::function<void(const json&)> d;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                if (auto it = waiting_.find(id); it != waiting_.end()) d = std::move(it->second), waiting_.erase(it);
            }
            if (d) d(json{{"ok", false}, {"error", "the plug-in's process ended"}});
        }
    }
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
    HelperProcess(int fd, pid_t pid) : fd_(fd), pid_(pid) {}
    void read();
    void ended();

    int fd_;
    pid_t pid_;
    std::mutex sendMutex_;
    std::mutex mutex_;  // waiting_, instances_; held while an event reaches an instance
    std::map<int, std::function<void(const json&)>> waiting_;
    std::map<int, RemotePlugin*> instances_;
    std::atomic<int> nextId_{1};
    std::atomic<bool> dead_{false};
};

// Who still needs a helper: its instances and a create on the way. When the
// last lease goes, the helper is told to end (its socket closes).
struct HelperLease {
    std::shared_ptr<HelperProcess> p;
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
        helper_->attach(inst_, this);
    }
    ~RemotePlugin() override {
        helper_->detach(inst_);
        helper_->tell({{"t", "destroy"}, {"inst", inst_}});
    }

    int latency() override { return latency_.load(); }
    double tailSeconds() override { return tail_; }
    void reset() override { reset_ = true; }

    bool process(float* left, float* right, int frames, const BlockTime& t) override {
        ShmBlock* b = shm_.block;
        if (dead_.load(std::memory_order_acquire) || helper_->dead()) {
            std::snprintf(failure_, sizeof failure_, "its process ended (the plug-in crashed)");
            return false;
        }
        if (hung_) {
            std::snprintf(failure_, sizeof failure_, "it stopped answering");
            return false;
        }
        frames = std::min(frames, b->maxFrames);
        std::memcpy(b->left(), left, sizeof(float) * size_t(frames));
        std::memcpy(b->right(), right, sizeof(float) * size_t(frames));
        b->frames = frames;
        b->reset = reset_ ? 1 : 0;
        reset_ = false;
        b->time = {t.sample, t.bpm, t.rate, t.sigNum, t.sigDen, uint8_t(t.playing), uint8_t(t.looping), {}};
        const uint32_t n = ++seq_;
        b->in.store(n, std::memory_order_release);
        shm::wake(&b->in);
        // The answer: usually within the plug-in's own time. A helper that dies
        // wakes this (HelperProcess::ended); one that hangs is given kHangMs.
        const auto until = std::chrono::steady_clock::now() + std::chrono::milliseconds(kHangMs);
        for (;;) {
            const uint32_t out = b->out.load(std::memory_order_acquire);
            if (out == n) break;
            if (dead_.load(std::memory_order_acquire) || helper_->dead()) {
                std::snprintf(failure_, sizeof failure_, "its process ended (the plug-in crashed)");
                return false;
            }
            const auto left_ = until - std::chrono::steady_clock::now();
            if (left_ <= std::chrono::steady_clock::duration::zero()) {
                hung_ = true;
                helper_->kill();
                std::snprintf(failure_, sizeof failure_, "it stopped answering");
                return false;
            }
            shm::wait(&b->out, out,
                      uint32_t(std::min<long long>(50000, std::chrono::duration_cast<std::chrono::microseconds>(left_).count())));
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
        if (!shm_.block->hasMeter) return false;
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
        shm::wake(&shm_.block->out);  // a chain thread waiting for this block hears it now
    }

private:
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
    bool reset_ = false;   // chain thread
    bool hung_ = false;    // chain thread
    uint32_t seq_ = 0;     // chain thread
    std::atomic<bool> dead_{false};
};

void HelperProcess::read() {
    json msg;
    while (readMessage(fd_, msg)) {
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

class RemoteHost final : public Host {
public:
    RemoteHost(std::unique_ptr<Host> inner, std::string program, fs::path dataDir)
        : inner_(std::move(inner)), program_(std::move(program)), dataDir_(std::move(dataDir)) {}

    std::string format() const override { return inner_->format(); }
    std::vector<PluginDesc> list(const std::atomic<bool>& cancel) override { return inner_->list(cancel); }
    std::vector<std::string> skipped() const override { return inner_->skipped(); }
    std::vector<std::string> hung() const override { return inner_->hung(); }
    void retrySkipped() override { inner_->retrySkipped(); }
    std::string recipe(const std::string& id) override { return inner_->recipe(id); }

    void create(const std::string& id, double rate, int maxFrames,
                std::function<void(std::unique_ptr<Plugin>, std::string)> done) override {
        const PluginProcess mode = pluginProcess();
        if (mode == PluginProcess::Off) return inner_->create(id, rate, maxFrames, std::move(done));
        const std::string key = mode == PluginProcess::Together ? std::string("all")
                                : mode == PluginProcess::PerPlugin ? id
                                                                   : std::to_string(gNextInst.load()) + "#";
        std::shared_ptr<HelperLease> lease;
        {
            std::lock_guard<std::mutex> lock(mutex_);
            if (auto it = helpers_.find(key); it != helpers_.end()) lease = it->second.lock();
            if (lease && lease->p->dead()) lease.reset();
            if (!lease) {
                std::string error;
                auto started = HelperProcess::start(program_, inner_->format(), dataDir_, error);
                if (!started) return done(nullptr, error);
                lease = std::make_shared<HelperLease>(std::move(started));
                if (mode != PluginProcess::PerInstance) helpers_[key] = lease;
            }
        }
        const std::shared_ptr<HelperProcess> helper = lease->p;
        const int inst = gNextInst++;
        const std::string name = "/tgd" + std::to_string(getpid()) + "-" + std::to_string(gNextShm++);
        ShmMap shm;
        if (!shm.open(name, maxFrames, true)) return done(nullptr, "could not share audio with the plug-in's process");
        auto box = std::make_shared<ShmMap>(std::move(shm));
        helper->ask({{"t", "create"}, {"inst", inst}, {"plugin", id}, {"recipe", inner_->recipe(id)}, {"rate", rate},
                     {"maxFrames", maxFrames}, {"shm", name}},
                    [lease, inst, box, name, done = std::move(done)](const json& r) {
                        shm_unlink(name.c_str());  // both sides have it mapped (or never will)
                        if (!r.value("ok", false)) {
                            const std::string e = str(r, "error");
                            return done(nullptr, e.empty() ? "could not load" : e);
                        }
                        done(std::make_unique<RemotePlugin>(lease, inst, std::move(*box), r), {});
                    });
    }

private:
    std::unique_ptr<Host> inner_;
    std::string program_;
    fs::path dataDir_;
    std::mutex mutex_;
    std::map<std::string, std::weak_ptr<HelperLease>> helpers_;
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
const char* pluginProcessName(PluginProcess p) {
    switch (p) {
        case PluginProcess::Off: return "off";
        case PluginProcess::PerInstance: return "instance";
        case PluginProcess::PerPlugin: return "plugin";
        case PluginProcess::Together: return "together";
    }
    return "plugin";
}

bool runPluginHelper(int argc, const char* const* argv, int& rc, const HelperHooks& hooks) {
    if (argc < 4 || std::strcmp(argv[1], "--plugins") != 0) return false;
    const std::string format = argv[2];
    const fs::path dataDir = argv[3];
    constexpr int fd = 3;
    noSigPipe(fd);
    std::unique_ptr<Host> host = hooks.makeHost(format, dataDir);
    if (!host) {
        rc = 2;
        return true;
    }
    std::mutex sendMutex;
    std::map<int, std::unique_ptr<Instance>> instances;  // main thread
    const auto send = [&](const json& j) { sendMessage(fd, sendMutex, j); };
    const auto reply = [&](const json& req, json r) {
        r["id"] = req["id"];
        if (!r.contains("ok")) r["ok"] = true;
        send(r);
    };
    const auto stop = [&](int inst) {
        auto it = instances.find(inst);
        if (it == instances.end()) return;
        Instance& in = *it->second;
        in.shm.block->quit.store(1, std::memory_order_release);
        in.shm.block->in.fetch_add(1, std::memory_order_release);
        shm::wake(&in.shm.block->in);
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
                shm::wait(&b->in, seen, 500000);
                continue;
            }
            seen = n;
            if (b->quit.load(std::memory_order_acquire)) return;
            rt.begin(b->frames);
            if (b->reset) in->plugin->reset();
            BlockTime t;
            t.sample = b->time.sample;
            t.bpm = b->time.bpm;
            t.rate = b->time.rate;
            t.sigNum = b->time.sigNum;
            t.sigDen = b->time.sigDen;
            t.playing = b->time.playing != 0;
            t.looping = b->time.looping != 0;
            const bool ok = in->plugin->process(b->left(), b->right(), b->frames, t);
            b->ok = ok ? 1 : 0;
            if (!ok) std::memcpy(b->failure, in->plugin->failure(), sizeof b->failure);
            float raw = 0;
            b->hasMeter = in->plugin->meter(raw) ? 1 : 0;
            b->meter = raw;
            rt.end();
            b->out.store(n, std::memory_order_release);
            shm::wake(&b->out);
        }
    };

    std::function<void()> quit;
    const auto handle = [&](json req) {
        const std::string t = str(req, "t");
        const int inst = int(num(req, "inst", -1));
        Plugin* p = nullptr;
        if (auto it = instances.find(inst); it != instances.end()) p = it->second->plugin.get();
        if (t == "create") {
            const std::string id = str(req, "plugin"), shmName = str(req, "shm");
            const double rate = num(req, "rate", 48000);
            const int maxFrames = int(num(req, "maxFrames", 4096));
            host->learn(id, str(req, "recipe"));
            host->create(id, rate, maxFrames, [&, req, inst, shmName, rate, maxFrames](std::unique_ptr<Plugin> made, std::string err) {
                auto holder = std::make_shared<std::unique_ptr<Plugin>>(std::move(made));
                hooks.post([&, req, inst, shmName, rate, maxFrames, holder, err] {
                    if (!*holder) return reply(req, {{"ok", false}, {"error", err.empty() ? "could not load" : err}});
                    auto in = std::make_unique<Instance>();
                    if (!in->shm.open(shmName, maxFrames, false))
                        return reply(req, {{"ok", false}, {"error", "could not share audio with the bridge"}});
                    in->plugin = std::move(*holder);
                    in->rate = rate;
                    Plugin* pl = in->plugin.get();
                    pl->onParamChanged = [&, inst](int index) { send({{"t", "param"}, {"inst", inst}, {"index", index}}); };
                    pl->onLatencyChanged = [&, inst, pl] { send({{"t", "latency"}, {"inst", inst}, {"latency", pl->latency()}}); };
                    pl->onEditorClosed = [&, inst] { send({{"t", "editorClosed"}, {"inst", inst}}); };
                    Instance* raw = in.get();
                    in->thread = std::thread([&run, raw] { run(raw); });
                    instances[inst] = std::move(in);
                    reply(req, {{"latency", pl->latency()}, {"tail", pl->tailSeconds()}, {"editor", pl->hasEditor()}});
                });
            });
            return;
        }
        if (t == "destroy") return stop(inst);
        if (t == "setting") {
            if (hooks.setting) hooks.setting(str(req, "name"), req.value("on", false));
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
    });
    hooks.runMain([&quit](std::function<void()> q) { quit = std::move(q); });  // then its loop
    // runMain returned: the bridge is gone. Plug-ins end with the process.
    reader.detach();
    rc = 0;
    return true;
}

}  // namespace bridge

#else  // Windows: plug-ins stay in the bridge's process for now.

namespace bridge {
std::unique_ptr<Host> makeRemoteHost(std::unique_ptr<Host> inner, std::string, fs::path) { return inner; }
void setPluginProcess(PluginProcess) {}
void setPluginHelperSetting(const std::string&, bool) {}
PluginProcess pluginProcess() { return PluginProcess::Off; }
const char* pluginProcessName(PluginProcess) { return "off"; }
bool runPluginHelper(int, const char* const*, int&, const HelperHooks&) { return false; }
}  // namespace bridge

#endif
