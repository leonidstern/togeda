#include "Bridge.h"
#include "Decode.h"
#include "Library.h"
#include "NativeExport.h"
#include "Analyze.h"

#include <mbedtls/md.h>

#include <algorithm>
#include <cctype>
#include <deque>
#include <map>
#include <set>
#include <mutex>
#include <thread>
#include <fstream>
#include <future>
#include <stdexcept>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#ifndef _WIN32
#include <unistd.h>
#endif

#include "AudioPriority.h"
#include "Protocol.h"
#include "Random.h"
#include "RemoteHost.h"
#include "Scan.h"
#include "VendorPresets.h"
#include "daw/media.h"
#include "daw/snapshot_io.h"

using nlohmann::json;

namespace bridge {

namespace {
// AUSampler: a Togeda drum kit plays through it (web/src/arrange/sampler.ts (deleted with the web editor), Bridge::localKit).
constexpr const char* kKitPlugin = "AU:aumu:samp:appl";

const char* kVersion = DAW_BRIDGE_VERSION;

// What the app is called in its messages (Leo 2026-11-09, "rename app to just
// Togeda, without bridge"): the Togeda app on a Mac and on Windows.
const std::string kApp = "the Togeda app", kAppStart = "The Togeda app";

// A plug-in's built-in presets (AU factory presets, VST3 programs: `file` false), kept for the computer in
// builtin-presets.json beside the shared scans by plug-in id, so the browser lists them for a plug-in that isn't
// playing (Leo 2026-12-03, "show all plug-in presets in the browser"; editor_core plugin_filters::builtin_presets).
// Written whenever something asks a plug-in for its presets: a card, the browser's look, `togeda fx … presets`.
// Several Togedas may write at once: the last rename wins, and a lost entry is read again next time.
void keepBuiltinPresets(const std::string& pluginId, const std::vector<PresetInfo>& all) {
    if (pluginId.empty() || (pluginId.rfind("Test:", 0) == 0 && !std::getenv("DAW_BRIDGE_SCAN_SHARED"))) return;
    const fs::path f = sharedCachePath("builtin-presets.json");
    if (f.empty()) return;
    static std::mutex m;
    std::lock_guard<std::mutex> lock(m);
    json j = json::object();
    try {
        j = json::parse(readFile(f));
    } catch (...) {
    }
    if (!j.is_object() || !j.contains("plugins") || !j["plugins"].is_object()) j = json{{"plugins", json::object()}};
    json list = json::array();
    for (const auto& pr : all)
        if (!pr.file && list.size() < 2000) list.push_back({{"name", pr.name}, {"folder", pr.folder}});
    if (j["plugins"].contains(pluginId) && j["plugins"][pluginId] == list) return;
    j["plugins"][pluginId] = list;
    std::error_code e;
    fs::create_directories(f.parent_path(), e);
    fs::path tmp = f;
    tmp += "." + std::to_string(getpid()) + ".tmp";
    if (writeFile(tmp, j.dump(-1, ' ', false, json::error_handler_t::replace))) fs::rename(tmp, f, e);
    if (e) fs::remove(tmp, e);
}

constexpr int64_t kMaxFrames53 = int64_t(1) << 50;  // far past any project, well inside a double's whole numbers

// Where the app uploads a project's audio (Uploads.h): Togeda's own media
// edge and api only, so a page gone wrong can't send a project's files
// anywhere else (security review 2026-11-09, C1). New addresses go here too;
// DAW_BRIDGE_UPLOAD_HOSTS adds others (local stacks, tests).
const std::vector<std::string> kUploadHosts = {
    "https://daw-staging-media.stern-54b.workers.dev",  // the media edge (edge/media)
    "https://api-production-ba8b.up.railway.app",       // the api (services/api)
};
// Local builds (no CI run number) also let the vite dev server and preview
// in. Released builds don't: any Vite project runs on these ports.
// DAW_BRIDGE_ORIGINS adds others in any build.
const std::vector<std::string> kDevOrigins = {
    "http://localhost:5173",  // vite dev
    "http://localhost:4173",  // vite preview
};

std::string randomHex(size_t bytes) {
    std::vector<uint8_t> b(bytes);
    if (!random().fill(b.data(), b.size())) throw std::runtime_error("no random numbers");  // never a token of zeros
    return hex(b.data(), b.size());
}

int paramIndex(const Slot& slot, const std::string& id) {
    if (id.empty()) return -1;
    for (size_t i = 0; i < slot.paramIds.size(); i++)
        if (slot.paramIds[i] == id) return int(i);
    return -1;
}

// What a new plug-in needs before it goes in a slot: its saved settings, the
// values the project keeps per parameter id on top (the state blob can be older),
// and its parameter list. For an instrument that loads its samples in setState
// (Omnisphere: about a second each) this is the slow part of opening a song.
struct SetUp {
    bool stateFailed = false;
    std::vector<ParamInfo> params;
};
void setUpPlugin(Plugin& p, const std::vector<uint8_t>& state, const json& values, SetUp& out) {
    if (!state.empty() && !p.setState(state)) out.stateFailed = true;  // default settings; the page is told
    out.params = p.params();
    std::map<std::string, int> byId;
    for (const auto& pi : out.params)
        if (!pi.id.empty()) byId.emplace(pi.id, pi.index);
    for (auto& [id, v] : values.items()) {
        auto i = byId.find(id);
        if (v.is_number() && i != byId.end()) p.setParam(i->second, std::clamp(v.get<float>(), 0.0f, 1.0f));
    }
}

// Sets up new plug-ins that allow it (Plugin::setUpAnyThread: each in its own
// process) off the main thread, so a song with many heavy instruments opens
// with the window still answering (Leo 2026-11-28: 11 Omnisphere held it for
// 3 s). kSetUps at a time: each helper loads its own samples, and more at once
// only fight over the disk. Threads end when the queue is empty.
class SetUps {
public:
    static constexpr int kSetUps = 4;
    static SetUps& shared() {
        static auto* s = new SetUps;  // never destroyed: a set-up may still finish while the app quits
        return *s;
    }
    void post(std::function<void()> job) {
        std::lock_guard<std::mutex> lock(mutex_);
        queue_.push_back(std::move(job));
        if (threads_ >= kSetUps) return;
        ++threads_;
        std::thread([this] { run(); }).detach();
    }

private:
    void run() {
        audio_priority::userInitiated();  // the person waits for it, but it never takes time from sound
        for (;;) {
            std::function<void()> job;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                if (queue_.empty()) {
                    --threads_;
                    return;
                }
                job = std::move(queue_.front());
                queue_.pop_front();
            }
            job();
        }
    }
    std::mutex mutex_;
    std::deque<std::function<void()>> queue_;
    int threads_ = 0;
};

// The page's asks of one plug-in in its own process, one after another on a thread of their own (it ends when
// there's nothing to do): a helper still making other plug-ins (the demo score's 11 Omnisphere, 0.5 s each)
// answers a parameter list or the settings only after them, and on the main thread the window waited.
class AskQueue : public std::enable_shared_from_this<AskQueue> {
public:
    void post(std::function<void()> job) {
        std::lock_guard<std::mutex> lock(mutex_);
        queue_.push_back(std::move(job));
        if (running_) return;
        running_ = true;
        std::thread([self = shared_from_this()] { self->run(); }).detach();
    }

private:
    void run() {
        audio_priority::userInitiated();
        for (;;) {
            std::function<void()> job;
            {
                std::lock_guard<std::mutex> lock(mutex_);
                if (queue_.empty()) {
                    running_ = false;
                    return;
                }
                job = std::move(queue_.front());
                queue_.pop_front();
            }
            job();
        }
    }
    std::mutex mutex_;
    std::deque<std::function<void()>> queue_;
    bool running_ = false;
};

// A slot's automation from the page (Leo 2026-11-28): {"<param id>": [[timeline frame, 0..1], ...]},
// points in time order, frames at 48 kHz; the chain plays timeline frames at its own rate (the engine's), so they
// are scaled to `rate`. Parameters it doesn't have are left out.
std::vector<Slot::AutoLane> autoLanes(const Slot& slot, const json& a, double rate) {
    const double k = rate > 0 ? rate / 48000.0 : 1.0;
    std::vector<Slot::AutoLane> out;
    if (!a.is_object()) return out;
    for (auto& [id, pts] : a.items()) {
        if (out.size() >= 256 || !pts.is_array()) break;
        Slot::AutoLane l;
        l.index = paramIndex(slot, id);
        if (l.index < 0) continue;
        for (const auto& p : pts) {
            if (l.pts.size() >= 10000) break;
            if (!p.is_array() || p.size() < 2 || !p[0].is_number() || !p[1].is_number()) continue;
            const double f = p[0].get<double>() * k;
            if (!l.pts.empty() && f < l.pts.back().first) continue;
            l.pts.emplace_back(f, std::clamp(p[1].get<float>(), 0.0f, 1.0f));
        }
        if (!l.pts.empty()) out.push_back(std::move(l));
    }
    return out;
}

std::vector<uint8_t> unhex(const std::string& s) {
    std::vector<uint8_t> out;
    for (size_t i = 0; i + 1 < s.size(); i += 2) out.push_back(uint8_t(std::stoi(s.substr(i, 2), nullptr, 16)));
    return out;
}

std::string hmacHex(const std::string& tokenHex, const std::string& text) {
    const auto key = unhex(tokenHex);
    uint8_t mac[32];
    mbedtls_md_hmac(mbedtls_md_info_from_type(MBEDTLS_MD_SHA256), key.data(), key.size(),
                    reinterpret_cast<const unsigned char*>(text.data()), text.size(), mac);
    return hex(mac, sizeof mac);
}

bool sameText(const std::string& a, const std::string& b) {
    if (a.size() != b.size()) return false;
    unsigned char d = 0;
    for (size_t i = 0; i < a.size(); ++i) d |= static_cast<unsigned char>(a[i] ^ b[i]);
    return d == 0;
}

double cpuMs() { return processCpuMs(); }

// Fields from pages: a missing field or one of the wrong type reads as the
// default (nlohmann's value() throws on a wrong type, which ended the process).
std::string str(const json& j, const char* key, size_t max = 200) {
    auto it = j.find(key);
    if (it == j.end() || !it->is_string()) return {};
    std::string s = it->get<std::string>();
    if (s.size() > max) {
        // Cut between characters: half of one is not valid UTF-8, and dump() refuses it.
        size_t cut = max;
        while (cut > 0 && (static_cast<unsigned char>(s[cut]) & 0xC0) == 0x80) --cut;
        s.resize(cut);
    }
    return s;
}

double num(const json& j, const char* key, double def) {
    auto it = j.find(key);
    return it != j.end() && it->is_number() ? it->get<double>() : def;
}

// A whole number field kept inside [lo, hi] (|lo|, |hi| below 2^53), so the conversion can't overflow:
// converting a double that doesn't fit is undefined behavior, not an exception. Not a number: `def`.
int64_t whole(const json& j, const char* key, int64_t def, int64_t lo, int64_t hi) {
    const double d = num(j, key, double(def));
    if (!(d == d)) return def;
    return int64_t(std::clamp(d, double(lo), double(hi)));
}

bool flag(const json& j, const char* key) {
    auto it = j.find(key);
    return it != j.end() && it->is_boolean() && it->get<bool>();
}

// A parameter index, -1 when missing or out of range.
int indexField(const json& j, const char* key) {
    const double d = num(j, key, -1);
    return d >= 0 && d < 1e6 ? int(d) : -1;
}

// Warped clips' renders a page names ({renders: [{key, blob, map, mode, transpose, formants}]},
// crates/snapshot/src/warp.rs RenderSpec): made in the app from the song's files with the same code.
std::map<std::string, NativeEngine::Render> warpRenders(const json& msg) {
    std::map<std::string, NativeEngine::Render> renders;
    if (msg.contains("renders") && msg["renders"].is_array())
        for (const auto& r : msg["renders"]) {
            if (!r.is_object() || renders.size() >= 512) continue;
            const std::string key = str(r, "key", 200), blob = str(r, "blob", 64);
            if (key.rfind("warp:", 0) != 0 || blob.size() != 64 || !r.contains("map") || !r["map"].is_array()) continue;
            const json& m = r["map"];
            if (m.size() < 4 || m.size() > 200000 || m.size() % 2) continue;
            NativeEngine::Render spec;
            spec.blob = blob;
            bool good = true;
            for (size_t i = 0; i + 1 < m.size() && good; i += 2) {
                good = m[i].is_number() && m[i + 1].is_number();
                if (good) spec.map.push_back({m[i].get<double>(), m[i + 1].get<double>()});
            }
            if (!good) continue;
            const int mode = int(whole(r, "mode", 0, 0, 2));
            spec.settings.mode = mode == 1 ? daw::media::WarpMode::Repitch : mode == 2 ? daw::media::WarpMode::Beats : daw::media::WarpMode::Complex;
            spec.settings.transpose = std::clamp(num(r, "transpose", 0), -48.0, 48.0);
            spec.settings.formants = flag(r, "formants");
            renders[key] = std::move(spec);
        }
    return renders;
}

}  // namespace

struct Bridge::TrackState {
    std::shared_ptr<Chain> chain;
    json spec;
    std::map<std::string, std::shared_ptr<Slot>> ready;  // created, not yet placed
    // A plug-in being made for a slot key. Only the answer to the request that is still here counts: the page
    // may have replaced the plug-in, or the chain's rate changed, while it loaded.
    struct Request {
        uint64_t id = 0;
        std::string plugin;
        double rate = 0;
    };
    std::map<std::string, Request> creating;             // slot key -> request
    std::map<std::string, std::string> errors;           // slot key -> error
    std::map<std::string, std::string> errorPlugin;      // slot key -> the plug-in that failed
    std::set<std::string> stateFailed;                   // slot keys
    std::set<std::string> reload;                        // slot keys: Reload asked, a new one replaces it
    std::map<std::string, json> pendingState;            // slot key -> a setState that came while it loaded
};

struct Bridge::Session {
    Connection::Ptr conn;
    bool authed = false;
    double openedMs = 0;
    std::string nonce;
    std::map<std::string, TrackState> tracks;
    int nextStream = 1;
    std::mutex paramMutex;         // parameter changes come from any thread
    // (track, slot key, slot serial) -> parameter indices: a change belongs to the plug-in that made it
    std::map<std::tuple<std::string, std::string, uint64_t>, std::set<int>> changed;
    bool midi = false;             // the page takes MIDI controllers ("midiOn")
    std::string thru;              // the track whose instrument plays what the controllers play ("midiThru")
    std::string heard;             // a piano roll preview's track Native plays live while stopped, in thru's place
    std::set<std::string> surfaces;  // ports a controller file drives ("midiSurface"): never played on `thru`
    bool hardware = false;         // the page asked about outboard gear ("hwStatus"): changes go to it
    bool media = false;            // a window page's media connection (MediaStore.h): only "media" requests
};

Bridge::Bridge(BridgeOptions options, Platform platform)
    : options_(std::move(options)), platform_(std::move(platform)) {
    if (!options_.songsDir.empty() && !options_.appOrigin.empty()) {
        songs_ = std::make_unique<SongFolders>(options_.songsDir, options_.dataDir / "song-folders.json");
        state_ = std::make_unique<AppState>(options_.dataDir / "app-state.json", platform_.secrets);
        media_ = std::make_unique<MediaStore>(options_.dataDir / "Media");
        // A project's sound in its Audio Files: asked on the main thread (SongFolders is the main thread's).
        media_->locate = [this](const std::string& project, const std::string& hash) {
            auto done = std::make_shared<std::promise<fs::path>>();
            auto f = done->get_future();
            onMain_([this, done, project, hash] { done->set_value(songs_ ? songs_->audioFile(project, hash) : fs::path()); });
            if (f.wait_for(std::chrono::seconds(5)) != std::future_status::ready) return fs::path();
            return f.get();
        };
    }
    loadState();
    auto post = std::make_shared<std::function<void(std::function<void()>)>>(platform_.postMain);
    std::weak_ptr<std::atomic<bool>> alive = alive_;
    onMain_ = [post, alive](std::function<void()> fn) {
        if (!*post) return;
        (*post)([alive, fn = std::move(fn)] {
            if (auto a = alive.lock(); a && *a) fn();
        });
    };
    if (state_) {
        signInWork_ = std::make_unique<SongWorker>();
        signIn_ = std::make_unique<SignIn>(
            *state_, platform_.http ? platform_.http : HttpFn(plainHttp), platform_.openUrl,
            [this](std::function<void()> job) { signInWork_->post(std::move(job)); }, onMain_,
            [](size_t bytes) {
                std::vector<uint8_t> b(bytes);
                return random().fill(b.data(), b.size()) ? base64Url(b.data(), b.size()) : std::string();
            });
        signIn_->changed = [this](const std::string& key, const std::string* value) {
            appStateTold(key, value);
            if (platform_.appStateChanged) platform_.appStateChanged(key, value);
        };
    }
}

Bridge::~Bridge() {
    stop();
    *alive_ = false;
}

void Bridge::addHost(std::unique_ptr<Host> host) { hosts_.push_back(std::move(host)); }

bool Bridge::start() {
    // Try Again in the window calls this again after the port was taken.
    if (server_) return true;
    error_.clear();
    const auto onMain = onMain_;
    startUploads();
    ServerHandlers h;
    h.originAllowed = [this](const std::string& o) { return originAllowed(o); };
    h.onOpen = [this, onMain](Connection::Ptr c) { onMain([this, c] { onOpen(c); }); };
    h.onText = [this, onMain](Connection::Ptr c, std::string&& t) {
        onMain([this, c, t = std::move(t)] { onText(c, t); });
    };
    h.onClose = [this, onMain](Connection::Ptr c) { onMain([this, c] { onClose(c); }); };
    h.onBinary = [this](Connection::Ptr c, std::vector<uint8_t>&& data) {
        {
            std::unique_lock<std::mutex> lock(ioMutex_);
            if (mediaConns_.count(c->id)) {
                lock.unlock();
                media_->body(c->id, data);  // a request's bytes, in order before its text
                return;
            }
        }
        if (data.size() < sizeof(BlockHeader)) return;
        BlockHeader hd;
        std::memcpy(&hd, data.data(), sizeof hd);
        std::shared_ptr<Chain> chain;
        {
            std::lock_guard<std::mutex> lock(ioMutex_);
            auto conn = streams_.find(c->id);  // only authenticated sessions have streams
            if (conn == streams_.end()) return;
            auto it = conn->second.find(hd.stream);
            if (it == conn->second.end()) return;
            chain = it->second;
        }
        chain->push(std::move(data));
    };
    handlers_ = h;
    server_ = std::make_unique<Server>(std::move(h));
    if (!server_->start(options_.port)) {
        error_ = "Port " + std::to_string(options_.port) +
                 " is in use, maybe by a second copy of " + kApp + ". Quit it, then choose Try Again.";
        server_.reset();
        if (platform_.changed) platform_.changed();
        return false;
    }
    publishAppLink();
    startScan();
    if (midi_) {
        MidiPorts::Callbacks cb;
        cb.changed = [onMain, this] { onMain([this] { refreshMidi(); }); };
        cb.message = [onMain, this](const std::string& port, const uint8_t* d, size_t n) {
            std::lock_guard<std::mutex> lock(midiMutex_);
            if (midiQueue_.size() >= 4096) return;  // the page is far behind: drop, don't grow
            midiQueue_.emplace_back(port, std::vector<uint8_t>(d, d + n));
            midiAt_.push_back(nowMs());
            if (midiFlushing_) return;
            midiFlushing_ = true;
            onMain([this] { flushMidi(); });
        };
        cb.sent = [onMain, this](const std::string& port, const uint8_t* d, size_t n) {
            onMain([this, m = json{{"t", "midiSent"}, {"port", port}, {"d", std::vector<uint8_t>(d, d + n)}}] {
                for (const auto& [id, s] : sessions_)
                    if (s->authed) send(*s, m);
            });
        };
        midi_->start(std::move(cb));
    }
    lastCpuMs_ = cpuMs();
    lastCpuWall_ = nowMs();
    quit_ = false;  // stop() set it: a bridge started again needs its ticker
    ticker_ = std::thread([this, onMain] {
        int n = 0;
        while (!quit_) {
            std::this_thread::sleep_for(std::chrono::milliseconds(50));
            onMain([this] {
                flushParams();
                flushLevels();
                flushStops();
                flushNative();
            });
            if (++n % 20 == 0) onMain([this] { tick(); });
        }
    });
    if (platform_.changed) platform_.changed();
    return true;
}

void Bridge::stop() {
    nativeOff();
    uploads_.reset();  // what's left goes on at the next start (uploads.json)
    quit_ = true;
    scanCancel_ = true;  // helpers are killed; the scan thread ends within ~20 ms
    if (scanner_.joinable()) scanner_.join();
    // A cancelled scan never posted its last result, and results posted before are from it: forget them.
    scanning_ = false;
    ++scanGen_;
    if (ticker_.joinable()) ticker_.join();
    if (midi_) {
        for (const auto& [name, err] : midiIn_)
            if (err.empty()) midi_->close(true, name);
        for (const auto& [name, err] : midiOut_)
            if (err.empty()) midi_->close(false, name);
        midi_.reset();  // no more callbacks
    }
    midiIn_.clear();
    midiOut_.clear();
    if (server_) server_->stop();
    server_.reset();
    {
        std::lock_guard<std::mutex> lock(ioMutex_);
        streams_.clear();
    }
    sessions_.clear();
}

// ---------- Pairing, origins ----------

std::pair<std::string, std::string> Bridge::appPairing() {
    if (options_.appOrigin.empty()) return {};
    for (const auto& p : pairings_)
        if (p.origin == options_.appOrigin) return {p.id, p.token};
    Pairing p{randomHex(8), randomHex(32), options_.appOrigin, "Togeda window",
              double(std::chrono::duration_cast<std::chrono::seconds>(
                         std::chrono::system_clock::now().time_since_epoch()).count())};
    pairings_.push_back(p);
    saveState();
    if (platform_.changed) platform_.changed();
    return {p.id, p.token};
}

// A native editor (the GPUI app, editor/applink) is not a web page and has no pairing in a browser's storage. It
// is the window all the same: it connects with the window's origin and takes the window's own pairing from this
// file, which only this user can read (like pairings.json it sits in the data folder, mode 0600). A web page
// can't read it, so the pairing stays the only trust step.
void Bridge::publishAppLink() {
    if (options_.appOrigin.empty()) return;
    const auto [id, token] = appPairing();
    if (id.empty()) return;
    const json link = {{"port", options_.port}, {"origin", options_.appOrigin}, {"id", id}, {"token", token}};
    writeFile(options_.dataDir / "app-link.json", link.dump(2), true);
}

void Bridge::setPluginWindowsInFront(bool on) {
    if (on == pluginWindowsInFront_) return;
    pluginWindowsInFront_ = on;
    saveState();
    if (platform_.changed) platform_.changed();
}

void Bridge::rescan() {
    for (auto& h : hosts_) h->retrySkipped();
    startScan();
    if (platform_.changed) platform_.changed();
}

std::vector<std::string> Bridge::formats() const {
    std::vector<std::string> out;
    for (const auto& h : hosts_) out.push_back(h->format());
    return out;
}

void Bridge::setFormatShown(const std::string& format, bool shown) {
    if (shown == formatShown(format)) return;
    if (shown) hiddenFormats_.erase(format);
    else hiddenFormats_.insert(format);
    saveState();
    for (auto& [id, s] : sessions_)
        if (s->authed) sendPlugins(*s);
    if (platform_.changed) platform_.changed();
}

void Bridge::sendPlugins(const Session& s) {
    // list: what the page offers (the formats shown in Settings › Plug-ins). hidden: the ids of
    // plug-ins this computer has in a hidden format. Hiding a format only shortens the picker: a
    // project's slot in that format still loads and plays, so the page must not call it missing.
    json list = json::array(), hidden = json::array();
    for (const auto& d : catalog())
        if (formatShown(d.format))
            list.push_back({{"id", d.id}, {"format", d.format}, {"name", d.name}, {"vendor", d.vendor},
                            {"version", d.version}, {"category", d.category}, {"tags", d.tags}});
        else
            hidden.push_back(d.id);
    send(s, {{"t", "plugins"}, {"list", list}, {"hidden", hidden}, {"scanning", scanning_}});
}

bool Bridge::originAllowed(const std::string& origin) const {
    const auto in = [&](const std::vector<std::string>& list) {
        return std::find(list.begin(), list.end(), origin) != list.end();
    };
    return in(options_.extraOrigins) || (!options_.appOrigin.empty() && origin == options_.appOrigin) ||
           (DAW_BRIDGE_BUILD_NUMBER == 0 && in(kDevOrigins));
}

namespace {
std::string u8(const fs::path& p) {
    const auto u = p.u8string();
    return std::string(u.begin(), u.end());
}
}  // namespace

fs::path Bridge::soundFile(const std::string& project, const std::string& hash) const {
    fs::path f = songs_ ? songs_->audioFile(project, hash) : fs::path();
    return f.empty() && media_ ? media_->original(hash) : f;  // not in Audio Files yet: the window's media store
}

void Bridge::loadState() {
    try {
        const auto p = json::parse(readFile(options_.dataDir / "pairings.json"));
        for (const auto& e : p)
            pairings_.push_back({e.value("id", ""), e.value("token", ""), e.value("origin", ""),
                                 e.value("name", ""), e.value("created", 0.0)});
    } catch (...) {
    }
    try {
        const auto st = json::parse(readFile(options_.dataDir / "settings.json"));
        for (const auto& f : st.value("hiddenFormats", json::array())) hiddenFormats_.insert(f.get<std::string>());
        pluginWindowsInFront_ = st.value("pluginWindowsInFront", true);
        for (const auto& p : st.value("places", json::array()))
            places_.push_back({p.value("id", ""), p.value("name", ""), fs::path(p.value("path", ""))});
        const json off = st.value("midiOff", json::object());
        for (const auto& n : off.value("in", json::array())) midiOffIn_.insert(n.get<std::string>());
        for (const auto& n : off.value("out", json::array())) midiOffOut_.insert(n.get<std::string>());
    } catch (...) {
    }
}

void Bridge::saveState() const {
    json p = json::array();
    for (const auto& e : pairings_)
        p.push_back({{"id", e.id}, {"token", e.token}, {"origin", e.origin}, {"name", e.name}, {"created", e.created}});
    writeFile(options_.dataDir / "pairings.json", p.dump(2), true);
    json places = json::array();
    for (const auto& p : places_) places.push_back({{"id", p.id}, {"name", p.name}, {"path", p.path.string()}});
    writeFile(options_.dataDir / "settings.json",
              json{{"hiddenFormats", hiddenFormats_}, {"pluginWindowsInFront", pluginWindowsInFront_}, {"places", places},
                   {"midiOff", {{"in", midiOffIn_}, {"out", midiOffOut_}}}}
                  .dump(2, ' ', false, json::error_handler_t::replace));
}

// ---------- Plug-ins ----------

void Bridge::startScan() {
    if (scanning_ || hosts_.empty()) return;
    if (scanner_.joinable()) scanner_.join();  // the last scan has finished
    if (catalog_.empty()) loadKnownPlugins();  // nothing listed yet: what the last scan found, until this one ends
    scanning_ = true;
    scanCancel_ = false;
    const uint64_t gen = ++scanGen_;
    // The first scan is what a project opened at launch waits for (a plug-in the last list doesn't have); a Rescan
    // or a page's "scan" never takes time from sound. Nothing is opened just to list it either way (Scan.cpp).
    const bool first = !scannedOnce_;
    scannedOnce_ = true;
    auto left = std::make_shared<size_t>(hosts_.size());  // main thread: formats still listing
    std::weak_ptr<std::atomic<bool>> alive = alive_;
    scanner_ = std::thread([this, alive, gen, first, left] {
        const auto priority = [first] { first ? audio_priority::userInitiated() : audio_priority::background(); };
        priority();
        // The formats side by side: each lists its own files with its own helpers and cache.
        std::vector<std::thread> each;
        for (size_t i = 0; i < hosts_.size(); ++i)
            each.emplace_back([this, alive, gen, left, priority, i] {
                priority();
                auto list = hosts_[i]->list(scanCancel_);
                if (scanCancel_) return;
                platform_.postMain([this, alive, gen, left, format = hosts_[i]->format(), list = std::move(list)] {
                    if (auto a = alive.lock(); !a || !*a || gen != scanGen_) return;
                    catalog_.erase(std::remove_if(catalog_.begin(), catalog_.end(),
                                                  [&](const PluginDesc& d) { return d.format == format; }),
                                   catalog_.end());
                    catalog_.insert(catalog_.end(), list.begin(), list.end());
                    std::sort(catalog_.begin(), catalog_.end(), [](const PluginDesc& a, const PluginDesc& b) {
                        return a.vendor != b.vendor ? a.vendor < b.vendor : a.name < b.name;
                    });
                    if (--*left == 0) scanning_ = false;
                    saveKnownPlugins();
                    // Made from the last list while this format was being scanned and failed (moved, updated since):
                    // tried again now from what the scan found.
                    for (auto& [id, sp] : sessions_)
                        for (auto& entry : sp->tracks) {  // no structured binding: MSVC won't capture it (C3493)
                            auto& ts = entry.second;
                            for (auto e = ts.errorPlugin.begin(); e != ts.errorPlugin.end();) {
                                if (e->second.rfind(format + ":", 0) != 0) { ++e; continue; }
                                ts.errors.erase(e->first);
                                e = ts.errorPlugin.erase(e);
                            }
                        }
                    publishCatalog();
                });
            });
        for (auto& t : each) t.join();
    });
}

void Bridge::loadKnownPlugins() {
    const json all = json::parse(readFile(options_.dataDir / "plugin-list.json"), nullptr, false);
    if (!all.is_object() || !all.contains("plugins") || !all["plugins"].is_array()) return;
    for (const auto& e : all["plugins"]) {
        if (!e.is_object()) continue;
        PluginDesc d{str(e, "id", 1000), str(e, "format", 20), str(e, "name", 500), str(e, "vendor", 500),
                     str(e, "version", 100), str(e, "category", 200), str(e, "tags", 1000)};
        Host* h = hostFor(d.id);
        if (d.id.empty() || !h || h->format() != d.format) continue;  // a format this build or run doesn't host
        // How to make it without its scan (VST3's bundle, CLAP's file): the scan sets it again when it ends.
        if (const std::string r = str(e, "recipe", 4000); !r.empty()) h->learn(d.id, r);
        catalog_.push_back(std::move(d));
    }
}

void Bridge::saveKnownPlugins() const {
    json list = json::array();
    for (const auto& d : catalog_) {
        std::string recipe;
        for (const auto& h : hosts_)
            if (h->format() == d.format) recipe = h->recipe(d.id);
        list.push_back({{"id", d.id}, {"format", d.format}, {"name", d.name}, {"vendor", d.vendor}, {"version", d.version},
                        {"category", d.category}, {"tags", d.tags}, {"recipe", recipe}});
    }
    writeFile(options_.dataDir / "plugin-list.json", json{{"plugins", list}}.dump(-1, ' ', false, json::error_handler_t::replace));
}

void Bridge::publishCatalog() {
    for (auto& [id, s] : sessions_) {
        if (!s->authed) continue;
        sendPlugins(*s);
        std::vector<std::string> tracks;
        for (const auto& [track, t] : s->tracks) tracks.push_back(track);
        for (const auto& track : tracks) applyChain(s, track);  // slots that waited for the scan
    }
    if (platform_.changed) platform_.changed();
}

const PluginDesc* Bridge::findPlugin(const std::string& id) {
    for (const auto& d : catalog_)
        if (d.id == id) return &d;
    // User devices (issue #631) are never scanned (DeviceHost lists nothing: they come from projects and My Devices),
    // so the one id they share is known without a scan wherever the "Togeda" format is hosted.
    static const PluginDesc device{"Togeda:Device", "Togeda", "Device", "Togeda", "1", "Effect", "Device"};
    if (id == device.id && hostFor(id)) return &device;
    return nullptr;
}

std::string Bridge::chainPrintKey(const json& spec) {
    if (!spec.contains("slots") || !spec["slots"].is_array()) return "";
    json what = {{"v", 1}, {"rate", num(spec, "rate", 48000)}, {"slots", json::array()}};
    for (const auto& sl : spec["slots"]) {
        if (!sl.is_object()) return "";
        const std::string plugin = str(sl, "plugin", 300);
        const PluginDesc* d = findPlugin(plugin);
        // The same settings in another version of the plug-in may sound otherwise; one not scanned isn't kept.
        if (!d) return "";
        what["slots"].push_back({{"plugin", plugin}, {"version", d->version}, {"bypass", sl.value("bypass", false)},
                                 {"state", sl.contains("state") ? sl["state"] : json()}, {"params", sl.contains("params") ? sl["params"] : json()},
                                 {"auto", sl.contains("auto") ? sl["auto"] : json()}});
        if (sl.contains("mods") && sl["mods"].is_array() && !sl["mods"].empty()) what["slots"].back()["mods"] = sl["mods"];
    }
    // A device's modulation (DEV-13) names slots by key: only then do keys count, so other chains' keys stay as they were.
    bool mods = false;
    for (const auto& sl : what["slots"]) mods = mods || sl.contains("mods");
    if (mods)
        for (size_t i = 0; i < what["slots"].size(); ++i) what["slots"][i]["key"] = str(spec["slots"][i], "key", 100);
    return sha256Hex("print-chain|" + what.dump());  // objects dump with their keys sorted
}

Host* Bridge::hostFor(const std::string& id) {
    const auto colon = id.find(':');
    const std::string format = id.substr(0, colon);
    for (auto& h : hosts_)
        if (h->format() == format) return h.get();
    return nullptr;
}

// ---------- Connections ----------

void Bridge::send(const Session& s, const json& msg) const {
    s.conn->sendText(msg.dump(-1, ' ', false, json::error_handler_t::replace));  // file names needn't be UTF-8
}

void Bridge::openLocal(const Connection::Ptr& c) {
    c->id = nextLocalId_++;
    if (handlers_.onOpen) handlers_.onOpen(c);
}
void Bridge::localText(const Connection::Ptr& c, std::string text) {
    if (handlers_.onText) handlers_.onText(c, std::move(text));
}
void Bridge::localBinary(const Connection::Ptr& c, std::vector<uint8_t> data) {
    if (handlers_.onBinary) handlers_.onBinary(c, std::move(data));
}
void Bridge::closeLocal(const Connection::Ptr& c) {
    if (handlers_.onClose) handlers_.onClose(c);
}

void Bridge::onOpen(Connection::Ptr c) {
    auto s = std::make_shared<Session>();
    s->conn = c;
    s->nonce = randomHex(16);
    s->openedMs = nowMs();
    sessions_[c->id] = s;
    json formats = json::array();
    for (auto& h : hosts_) formats.push_back(h->format());
    send(*s, {{"t", "hello"}, {"v", 1}, {"app", "Togeda"}, {"version", kVersion}, {"nonce", s->nonce},
              {"formats", formats},
              // What this app does that older ones don't, for the page to check.
              {"can", [this] {
                   json can = json::array({"setState", "liveTrack"});
#ifdef __APPLE__
                   can.push_back("library");  // Spectrasonics patches from the library files (services/Library.h)
#endif
                   if (platform_.download) can.push_back("songDownload");
                   if (songs_) can.push_back("exportRun");  // mixes and stems made here (NativeExport.h)
                   if (songs_ && platform_.m4a) can.push_back("exportM4a");
                   if (songs_ && platform_.shareVideo) can.push_back("exportVideo");
                   if (songs_ && platform_.cutVideo) can.push_back("exportCut");  // a cut list's picture (ShareVideo.h cutPlan)
                   if (songs_ && platform_.cutVideo && platform_.cutListPlan) can.push_back("exportCutList");  // ... from its own text (the native editor)
                   if (songs_) can.push_back("exportAudio");  // Commit, Consolidate, Render with Plug-in made here
                   if (songs_ && platform_.pictureCells) can.push_back("pictureRead");  // cuts, prints, guide (PictureRead.h)
                   if (songs_) can.push_back("pictureProxy");  // songPicture {proxy}: Picture/Proxies (agent video rec 3)
                   if (songs_) can.push_back("exportMeasure");  // Measure Loudness made here, nothing written (rec 13)
                   if (songs_) can.push_back("analyze");        // beats, hits and levels of the project's files (rec 11)
                   if (songs_ && platform_.decodeAudio) can.push_back("audioConvert");  // Apple's decoders (rec 9)
                   if (songs_ && platform_.voiceStart) can.push_back("voiceRecord");    // voice notes by the app (rec 16)
                   if (media_) can.push_back("media");        // the window's media made here, no WebAssembly (MediaStore.h)
                   if (mic_ && native_) can.push_back("nativeMic");  // the microphone recorded in Native (rec 18)
                   return can;
               }()}});
    if (c->local && !options_.appOrigin.empty() && c->origin == options_.appOrigin) {
        // The editor in this process: nothing to prove (no socket, no other program), so it is the window at once.
        s->authed = true;
        send(*s, {{"t", "ready"}});
        send(*s, placesMessage());
    }
    if (platform_.changed) platform_.changed();
}

void Bridge::onClose(Connection::Ptr c) {
    {
        std::lock_guard<std::mutex> lock(ioMutex_);
        streams_.erase(c->id);
        if (mediaConns_.erase(c->id) && media_) media_->closed(c->id);
    }
    sessions_.erase(c->id);  // chains and plug-ins go with it, on this thread
    if (voiceConn_ == c->id && !voiceFile_.empty()) {  // its voice note never stopped: thrown away (rec 16)
        if (platform_.voiceStop) platform_.voiceStop();
        std::error_code ec;
        fs::remove_all(voiceFile_.parent_path(), ec);
        voiceFile_.clear();
    }
    for (auto it = converts_.begin(); it != converts_.end();) {  // files it was sending for Apple's decoders (rec 9)
        if (it->second.conn != c->id) { ++it; continue; }
        std::error_code ec;
        fs::remove_all(it->second.dir, ec);
        it = converts_.erase(it);
    }
    songEnd(c->id);
    if (nativeConn_ == c->id) nativeOff();  // the window closed: the native engine stops
    for (auto& [id, e] : exports_)          // ... and so do its exports
        if (e.conn == c->id) e.cancel->store(true);
    if (uploadsPausedBy_ == c->id) {         // ... and uploads go on without it
        uploadsPausedBy_ = 0;
        if (uploads_) uploads_->setPaused(false);
    }
    if (midiOwner_ == c->id) {
        midiOwner_ = 0;
        for (const auto& [id, s] : sessions_)
            if (s->midi) midiOwner_ = id;  // the newest page that takes MIDI
        sendMidiOwner();
    }
    refreshMidi();  // the last page gone: ports close
    if (platform_.changed) platform_.changed();
}

void Bridge::onText(Connection::Ptr c, const std::string& text) {
    auto it = sessions_.find(c->id);
    if (it == sessions_.end()) return;
    json msg;
    try {
        msg = json::parse(text);
    } catch (...) {
        send(*it->second, {{"t", "error"}, {"code", "bad-json"}});
        return;
    }
    if (!msg.is_object()) return;
    try {
        handle(it->second, msg);
    } catch (const std::exception&) {  // a message no field check foresaw: refused, never fatal
        send(*it->second, {{"t", "error"}, {"code", "bad-request"}, {"for", str(msg, "t")}});
    }
}

void Bridge::handle(const SessionPtr& sp, const json& msg) {
    Session& s = *sp;
    const std::string t = str(msg, "t");
    const auto fail = [&](const std::string& code, const std::string& text = {}) {
        json e = {{"t", "error"}, {"code", code}, {"for", t}};
        if (!text.empty()) e["message"] = text;
        if (t == "setState") e["track"] = str(msg, "track", 100), e["key"] = str(msg, "key", 100);
        if (msg.contains("req") && msg["req"].is_number_integer()) e["req"] = msg["req"];
        send(s, e);
    };

    // Only the CLI's host and the tests pair with a code: the fixed one they start with (DAW_BRIDGE_CODE). The app's
    // own window takes its pairing from app-link.json.
    if (t == "pair") {
        if (options_.fixedCode.empty() || !sameText(str(msg, "code", 12), options_.fixedCode))
            return fail("bad-code", "That code doesn't match the one " + kApp + " shows.");
        Pairing p{randomHex(8), randomHex(32), s.conn->origin, str(msg, "name", 60),
                  double(std::chrono::duration_cast<std::chrono::seconds>(
                             std::chrono::system_clock::now().time_since_epoch()).count())};
        pairings_.push_back(p);
        try {
            saveState();
        } catch (...) {
            pairings_.pop_back();  // not kept: a record that can't be saved would break every later save
            throw;
        }
        s.authed = true;
        send(s, {{"t", "paired"}, {"id", p.id}, {"token", p.token}});
        send(s, {{"t", "ready"}});
        send(s, placesMessage());
        if (platform_.changed) platform_.changed();
        return;
    }
    if (t == "auth") {
        const std::string id = str(msg, "id"), nonce = str(msg, "nonce", 64), mac = str(msg, "mac", 64);
        for (const auto& p : pairings_) {
            if (p.id != id || p.origin != s.conn->origin || nonce.size() < 16) continue;
            if (!sameText(mac, hmacHex(p.token, "client|" + s.nonce + "|" + nonce))) break;
            s.authed = true;
            // The page checks this to know it reached our bridge, not a squatter (critique 9).
            send(s, {{"t", "ready"}, {"mac", hmacHex(p.token, "bridge|" + nonce + "|" + s.nonce)}});
            send(s, placesMessage());
            if (platform_.changed) platform_.changed();
            return;
        }
        return fail("unpaired", "Pair this browser again: " + kApp + " doesn't know it.");
    }
    // The window page's media connection (MediaStore.h): it says the key its window got, then only asks for media.
    if (t == "mediaAuth") {
        if (!media_ || mediaKey_.empty() || s.conn->origin != options_.appOrigin || !sameText(str(msg, "key", 64), mediaKey_))
            return fail("unauthenticated");
        s.media = true;
        {
            std::lock_guard<std::mutex> lock(ioMutex_);
            mediaConns_.insert(s.conn->id);
        }
        return send(s, {{"t", "mediaReady"}});
    }
    if (s.media) {
        if (t == "media") media_->request(s.conn, msg);
        return;
    }
    if (!s.authed) return fail("unauthenticated");
    if (t == "mediaKey") {
        if (!media_ || s.conn->origin != options_.appOrigin) return fail("unsupported", "Only the Togeda window keeps media in the app.");
        if (mediaKey_.empty()) mediaKey_ = randomHex(32);
        json r = {{"t", "mediaKey"}, {"key", mediaKey_}};
        if (msg.contains("req") && msg["req"].is_number_integer()) r["req"] = msg["req"];
        return send(s, r);
    }
    // The page's Audio menu: whether plug-ins with silence in and out skip processing (Chain::sleepSilent).
    if (t == "sleep") {
        Chain::sleepSilent.store(!(msg.contains("on") && msg["on"].is_boolean()) || msg["on"].get<bool>());
        return;
    }

    if (t == "plugins" || t == "scan") {
        if (t == "scan") rescan();  // Rescan: skipped plug-ins get another try; lists follow as each format is done
        sendPlugins(s);
        if (platform_.changed) platform_.changed();
        return;
    }

    // Settings › Plug-ins in the native editor: the formats listed and plug-in windows in front.
    if (t == "settings" || t == "setFormat" || t == "setInFront") {
        const bool on = !(msg.contains("on") && msg["on"].is_boolean()) || msg["on"].get<bool>();
        if (t == "setFormat") setFormatShown(str(msg, "format", 20), on);
        if (t == "setInFront") setPluginWindowsInFront(on);
        send(s, {{"t", "settings"}, {"formats", formats()}, {"hidden", hiddenFormats_}, {"inFront", pluginWindowsInFront_}});
        return;
    }

    if (handlePlaces(sp, t, msg)) return;
    if (handleSongs(sp, t, msg)) return;
    if (handleAppState(sp, t, msg)) return;
    if (handleOpens(sp, t, msg)) return;
    if (handleQuick(sp, t, msg)) return;
    if (handleUploads(sp, t, msg)) return;
    if (handleExport(sp, t, msg)) return;
    if (handleNative(sp, t, msg)) return;
    if (handleMidi(sp, t, msg)) return;
    if (handleHardware(sp, t, msg)) return;

    // A Spectrasonics library's patches, read from the person's own library files (preset surfing on a card, Leo
    // 2026-11-30; services/Library.h): folder and name of each, read once on a thread and kept.
    if (t == "library") {
        const std::string product = str(msg, "product", 40);
        if (!library::known(product)) return fail("no-library", product + " has no library Togeda reads.");
        const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json();
        std::weak_ptr<Session> weak = sp;
        std::thread([this, weak, onMain = onMain_, product, req] {
            auto all = library::patches(product);
            auto m = std::make_shared<json>(json{{"t", "library"}, {"product", product}});
            json list = json::array();
            for (const auto& p : *all) list.push_back(json::array({p.folder, p.name}));
            (*m)["list"] = std::move(list);
            if (!req.is_null()) (*m)["req"] = req;
            onMain([this, weak, m] {
                if (auto s2 = weak.lock()) send(*s2, *m);
            });
        }).detach();
        return;
    }

    if (t == "panic") {
        // Panic (recs 28; Pro Tools' All MIDI Notes Off): every chain this page plays (prints aside) lets go of every
        // note and cuts every tail with its next block. No answer.
        for (auto& [id, tr] : s.tracks)
            if (tr.chain && id.rfind("render:", 0) != 0) tr.chain->panic();
        return;
    }

    const std::string track = str(msg, "track", 100);
    if (track.empty()) return fail("bad-request", "missing track");

    if (t == "chain") {
        const double rate = num(msg, "rate", 48000);
        if (!msg.contains("slots") || !msg["slots"].is_array() || rate < 8000 || rate > 384000)
            return fail("bad-request");
        s.tracks[track].spec = msg;
        return applyChain(sp, track);
    }
    if (t == "renderLate") {
        // After a render: how many of its blocks missed their moment (outboard gear, Leo 2026-11-28 pick 13).
        auto it = s.tracks.find(track);
        const int n = it != s.tracks.end() && it->second.chain ? it->second.chain->lateForRender() : 0;
        send(s, {{"t", "renderLate"}, {"track", track}, {"count", n}});
        return;
    }
    if (t == "unchain") {
        auto it = s.tracks.find(track);
        if (it == s.tracks.end()) return;
        if (it->second.chain) {
            std::lock_guard<std::mutex> lock(ioMutex_);
            streams_[s.conn->id].erase(it->second.chain->stream());
        }
        s.tracks.erase(it);
        if (platform_.changed) platform_.changed();
        return;
    }

    if (t == "reload") {
        // Reload on a card whose plug-in stopped working: a new one is made
        // from the chain's settings (the page sends the project's first);
        // the stopped one plays on, lined up, until it is ready.
        auto it = s.tracks.find(track);
        if (it == s.tracks.end()) return fail("no-chain");
        const std::string key = str(msg, "key", 100);
        it->second.reload.insert(key);
        it->second.errors.erase(key);
        it->second.stateFailed.erase(key);
        return applyChain(sp, track);
    }

    if (t == "meter") {
        // A device's meters on the page are on screen (or not any more): its
        // levels go out with "levels". Quiet when the slot has gone.
        auto it = s.tracks.find(track);
        if (it == s.tracks.end() || !it->second.chain) return;
        const std::string key = str(msg, "key", 100);
        const bool on = flag(msg, "on"), spectrum = on && flag(msg, "spectrum");
        for (auto& x : it->second.chain->slots()) {
            if (x->key != key) continue;
            if (spectrum && !x->spectrum) {
                x->spectrum = std::make_unique<Spectrum>(it->second.chain->rate());
                x->analyser = x->spectrum.get();
            }
            x->spectrumOn = spectrum;
            x->stereoOn = on && flag(msg, "stereo");
            x->metered = on;
        }
        return;
    }

    if (t == "inside") {
        // A device's Inside window (Leo 2026-12-08): Listen Here, Bypass Block and the taps it draws, on the playing
        // slot only (an export's or Commit's copies never hear it). Block indices; -1 none. Quiet when the slot has gone.
        auto it = s.tracks.find(track);
        if (it == s.tracks.end() || !it->second.chain) return;
        const std::string key = str(msg, "key", 100);
        const auto idx = [&](const char* k) { return msg.contains(k) && msg[k].is_number_integer() ? int(std::clamp<int64_t>(msg[k].get<int64_t>(), -1, 255)) : -1; };
        const bool tap = flag(msg, "tap");
        for (auto& x : it->second.chain->slots()) {
            if (x->key != key || !x->plugin) continue;
            x->plugin->setInside(idx("listen"), idx("bypass"), idx("through"), idx("pick"), tap);
            // Its taps ride the levels: metered while the window is open (the card's meters, if shown, keep theirs).
            if (tap) x->metered = true;
        }
        return;
    }

    // Commands on one slot.
    auto ts = s.tracks.find(track);
    if (ts == s.tracks.end() || !ts->second.chain) return fail("no-chain");
    const std::string key = str(msg, "key", 100);
    std::shared_ptr<Slot> slot;
    for (auto& x : ts->second.chain->slots())
        if (x->key == key) slot = x;
    // New settings for a plug-in still loading: it takes them as soon as it's in the chain.
    if (!slot && t == "setState" && ts->second.creating.count(key)) {
        ts->second.pendingState[key] = msg;
        return;
    }
    if (!slot) return fail("no-slot");
    Plugin& p = *slot->plugin;
    // An ask that waits for the plug-in's answer: for one in its own process, on the slot's AskQueue, its
    // message sent from the main thread once it's there (in order with its other asks); for others, here.
    std::weak_ptr<Session> weakSession = sp;
    const auto answer = [&, weakSession](std::function<json()> ask, std::function<void(json&)> onMainFirst = {}) {
        if (!p.setUpAnyThread()) {
            json m = ask();
            if (onMainFirst) onMainFirst(m);
            if (!m.is_null()) send(s, m);
            return;
        }
        if (!slot->asks) slot->asks = std::make_shared<AskQueue>();
        std::static_pointer_cast<AskQueue>(slot->asks)->post([this, weakSession, onMain = onMain_, ask, onMainFirst, keep = slot] {
            auto m = std::make_shared<json>(ask());
            onMain([this, weakSession, onMainFirst, m, keep] {
                auto s2 = weakSession.lock();
                if (!s2) return;
                if (onMainFirst) onMainFirst(*m);
                if (!m->is_null()) send(*s2, *m);
            });
        });
    };

    if (t == "params") {
        auto ids = std::make_shared<std::vector<std::string>>();
        return answer([&p, track, key, ids] {
            json list = json::array();
            const auto all = p.params();
            ids->assign(all.size(), "");
            for (const auto& pi : all) {
                if (pi.index >= int(ids->size())) ids->resize(size_t(pi.index) + 1);
                (*ids)[size_t(pi.index)] = pi.id;
            }
            for (const auto& pi : all) {
                if (list.size() >= 2000) break;
                json item = {{"i", pi.index}, {"id", pi.id}, {"name", pi.name}, {"unit", pi.unit},
                             {"v", pi.value}, {"text", pi.text}, {"steps", pi.steps}};
                if (pi.def >= 0) item["def"] = pi.def;
                list.push_back(item);
            }
            return json{{"t", "params"}, {"track", track}, {"key", key}, {"list", list}};
        }, [slot, ids](json&) { slot->paramIds = *ids; });
    }
    if (t == "set") {
        // By index (this page's parameter list) or by id (values from the project).
        const int i = msg.contains("id") ? paramIndex(*slot, str(msg, "id", 200)) : indexField(msg, "i");
        const float v = float(std::clamp(num(msg, "v", 0), 0.0, 1.0));
        if (i < 0 || i >= int(slot->paramIds.size())) return;
        p.setParam(i, v);
        // The plug-in's own text for the new value, so a knob reads right while
        // it moves (VST3 and CLAP don't report changes the host makes).
        // "echo" keeps the page from writing it into the project a second time.
        const std::string pid = slot->paramIds[size_t(i)];
        return answer([&p, track, key, i, pid] {
            float now;
            std::string text;
            if (!p.paramValue(i, now, text)) return json();
            return json{{"t", "param"}, {"track", track}, {"key", key}, {"i", i}, {"id", pid}, {"v", now}, {"text", text}, {"echo", true}};
        });
    }
    // The plug-in's settings now, with its parameters' names and shown
    // values, so the page can show them to people without the plug-in. A
    // request's number ("req") comes back with them.
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json();
    const auto stateMessage = [&p, track, key, req, pluginId = slot->pluginId](const std::string& type) {
        const auto st = p.state();
        json info = json::array();
        for (const auto& pi : p.params()) {
            if (info.size() >= kMaxSavedParams) break;
            info.push_back({{"id", pi.id}, {"name", pi.name}, {"unit", pi.unit}, {"v", pi.value}, {"text", pi.text}});
        }
        json m = {{"t", type}, {"track", track}, {"key", key}, {"plugin", pluginId}, {"data", base64Encode(st)}, {"params", info}};
        if (!req.is_null()) m["req"] = req;
        return m;
    };
    if (t == "state") return answer([stateMessage] { return stateMessage("state"); });
    // Presets the plug-in offers (its own and preset files), and loading one:
    // its settings come back as with "state", for the project.
    // The maker's own preset files (VendorPresets.h: FabFilter, Valhalla, SSL) come after the plug-in's own list.
    std::string vendor, plugName = slot->name;
    if (t == "presets" || t == "loadPreset")
        if (const PluginDesc* d = findPlugin(slot->pluginId)) vendor = d->vendor, plugName = d->name;
    if (t == "presets") {
        return answer([&p, track, key, req, pluginId = slot->pluginId, vendor, plugName] {
            json list = json::array();
            const auto all = p.presets();
            for (const auto& pr : all) {
                if (list.size() >= 2000) break;
                list.push_back({{"name", pr.name}, {"folder", pr.folder}, {"file", pr.file}});
            }
            for (const auto& f : vendorPresetFiles(vendorRoots(), vendor, plugName)) {
                if (list.size() >= 4000) break;
                list.push_back({{"name", f.name}, {"folder", f.folder}, {"file", true}});
            }
            keepBuiltinPresets(pluginId, all);
            json m = {{"t", "presets"}, {"track", track}, {"key", key}, {"list", list}};
            if (!req.is_null()) m["req"] = req;
            return m;
        });
    }
    // A patch from the person's Spectrasonics library into the plug-in that plays (part 1, the others as they were):
    // its settings come back as with Load Preset. The page keeps them only when the person keeps the sound.
    if (t == "libraryPatch") {
        const std::string product = str(msg, "product", 40), folder = str(msg, "folder", 1000), name = str(msg, "name", 300);
        const int part = int(whole(msg, "part", 1, 1, 8));
        return answer([&p, stateMessage, req, product, folder, name, part, slotName = slot->name] {
            const auto fails = [&](const std::string& why) {
                json e = {{"t", "error"}, {"code", "preset"}, {"for", "libraryPatch"}, {"message", why}};
                if (!req.is_null()) e["req"] = req;
                return e;
            };
            const std::string eng = library::engine(product, folder, name);
            if (eng.empty()) return fails(name + " isn't in " + product + "'s library on this computer.");
            auto st = p.state();
            if (!library::editAuState(st, [&](const std::string& xml) { return library::withPatch(xml, part, eng); }) || !p.setState(st))
                return fails(slotName + " didn't take " + name + ".");
            return stateMessage("presetLoaded");
        });
    }
    if (t == "loadPreset") {
        const int i = indexField(msg, "i");
        return answer([&p, stateMessage, i, req, name = slot->name, vendor, plugName] {
            // Past the plug-in's own list: one of its maker's files, in the order "presets" listed them.
            const int own = int(std::min<size_t>(p.presets().size(), 2000));
            if (i >= 0 && i < own ? p.loadPreset(i) : [&] {
                    const auto files = vendorPresetFiles(vendorRoots(), vendor, plugName);
                    VendorPreset v;
                    return i >= own && size_t(i - own) < files.size() && readVendorPreset(files[size_t(i - own)].path, v) && applyVendorPreset(p, v);
                }())
                return stateMessage("presetLoaded");
            json e = {{"t", "error"}, {"code", "preset"}, {"for", "loadPreset"}, {"message", name + " didn't load that preset."}};
            if (!req.is_null()) e["req"] = req;
            return e;
        });
    }
    // New settings for the plug-in that plays (Load Preset, Compare, Undo, preset surfing; Leo 2026-11-29, live
    // edits): the same plug-in takes them, no new copy and no gap. Also the sound map's kept chains (a new Omnisphere
    // patch between prints, web/scripts/headless/printChain.mjs (deleted with the web editor)), which wait for "stateSet" and its latency.
    if (t == "setState") {
        std::vector<uint8_t> data;
        if (msg.contains("data") && msg["data"].is_string()) {
            const auto& b64 = msg["data"].get_ref<const std::string&>();
            if (b64.size() <= kMaxState * 4 / 3 + 4) base64Decode(b64, data);
        }
        if (data.empty()) return fail("bad-state", "Those settings are empty.");
        if (localKit(str(ts->second.spec, "project", 100), slot->pluginId, data) > 0)
            return fail("preset", slot->name + "'s sounds aren't on this computer yet.");
        std::vector<std::pair<int, float>> values;
        if (msg.contains("params") && msg["params"].is_object())
            for (auto& [id, v] : msg["params"].items())
                if (v.is_number())
                    for (size_t i = 0; i < slot->paramIds.size(); ++i)
                        if (slot->paramIds[i] == id) values.emplace_back(int(i), std::clamp(v.get<float>(), 0.0f, 1.0f));
        return answer([&p, data = std::move(data), values = std::move(values), track, key, name = slot->name] {
            if (!p.setState(data))
                return json{{"t", "error"}, {"code", "preset"}, {"for", "setState"}, {"track", track}, {"key", key},
                            {"message", name + " didn't take those settings."}};
            for (const auto& [i, v] : values) p.setParam(i, v);
            return json{{"t", "stateSet"}, {"track", track}, {"key", key}, {"ok", true}, {"latency", p.latency()}};
        });
    }
    if (t == "editor") {
        // A second click on what opened it closes it (Leo 2026-12-03, "plugin window one click open second should close").
        if (flag(msg, "close")) {
            p.closeEditor();
            // As a window the person closes (onEditorClosed): "dirty" too, so settings only the window holds are saved.
            send(s, {{"t", "editor"}, {"track", track}, {"key", key}, {"open", false}});
            return send(s, {{"t", "dirty"}, {"track", track}, {"key", key}});
        }
        if (!p.hasEditor()) return fail("no-editor", slot->name + " has no editor window.");
        std::string title = slot->name;
        if (auto tn = str(ts->second.spec, "trackName", 80); !tn.empty()) title = tn + " · " + title;
        p.openEditor(title);
        return send(s, {{"t", "editor"}, {"track", track}, {"key", key}, {"open", true}});
    }
    // A hardware plug-in's own controls (Hardware.h): what it is, its MIDI
    // port, Use on This Mac, and Ping. Each answers with "hw"; a change also
    // with "dirty", so the page saves the plug-in's settings.
    if (t == "hw") {
        auto* hw = dynamic_cast<HardwareControl*>(slot->plugin.get());
        if (!hw) return fail("not-hardware");
        const std::string op = str(msg, "op", 20);
        const auto info = [&, hw] {
            std::string mac, port;
            for (const auto& pi : p.params()) {
                if (pi.id == "mac") mac = pi.text;
                if (pi.id == "port") port = pi.text == "None" ? "" : pi.text;
            }
            return json{{"t", "hw"}, {"track", track}, {"key", key}, {"here", hw->here()}, {"mac", mac},
                        {"instrument", hw->instrument()}, {"port", port}};
        };
        if (op == "here") {
            hw->useHere();
            send(s, info());
            return send(s, {{"t", "dirty"}, {"track", track}, {"key", key}});
        }
        if (op == "port") {
            hw->setPort(str(msg, "port", 300));
            send(s, info());
            return send(s, {{"t", "dirty"}, {"track", track}, {"key", key}});
        }
        if (op == "ping") {
            std::weak_ptr<Session> weak = sp;
            hw->ping([this, weak, onMain = onMain_, track, key](bool ok, int frames, std::string error) {
                onMain([this, weak, track, key, ok, frames, error] {
                    auto s2 = weak.lock();
                    if (!s2) return;
                    json m = {{"t", "hwPing"}, {"track", track}, {"key", key}, {"ok", ok}, {"frames", frames}};
                    if (!ok) m["error"] = error;
                    send(*s2, m);
                    if (ok) send(*s2, {{"t", "dirty"}, {"track", track}, {"key", key}});
                });
            });
            return;
        }
        return send(s, info());
    }
    fail("unknown");
}

// ---------- Outboard gear ----------

void Bridge::setHardware(std::shared_ptr<HardwareHub> hub) {
    hardware_ = std::move(hub);
    if (!hardware_) return;
    addHost(makeHardwareHost(hardware_));
    hardware_->onChanged([this, onMain = onMain_] {
        onMain([this] {
            const json m = hardwareStatus();
            for (const auto& [id, s] : sessions_)
                if (s->authed && s->hardware) send(*s, m);
        });
    });
}

json Bridge::hardwareStatus() {
    const HardwareHub::Status st = hardware_->status();
    json devices = json::array();
    for (const auto& d : st.devices) devices.push_back({{"id", d.id}, {"name", d.name}, {"ins", d.ins}, {"outs", d.outs}});
    json m = {{"t", "hwStatus"}, {"devices", devices}, {"picked", st.picked}, {"open", st.open},
              {"mac", hardware_->machineName()}, {"midi", st.midi}};
    if (st.open) {
        m["device"] = {{"id", st.info.id}, {"name", st.info.name}, {"ins", st.info.ins}, {"outs", st.info.outs},
                       {"buffer", st.info.buffer}};
        bool measured = false;
        m["roundTrip"] = hardware_->roundTrip(&measured);  // takes from its inputs in Native move back by it
        m["measured"] = measured;
    }
    if (!st.error.empty()) m["error"] = st.error;
    return m;
}

bool Bridge::handleHardware(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "hwStatus" && t != "hwPick" && t != "hwCalibrate") return false;
    Session& s = *sp;
    if (!hardware_) return send(s, {{"t", "error"}, {"code", "unsupported"}, {"for", t}}), true;
    s.hardware = true;
    if (t == "hwPick") hardware_->pick(str(msg, "id", 300));
    if (t == "hwCalibrate") {
        // Recording in Native (rec 4 there): the interface's round trip, a click
        // out of `out` into `in` through a cable, kept for this interface and buffer.
        const int out = int(whole(msg, "out", 0, 0, 4096)), in = int(whole(msg, "in", 0, 0, 4096));
        std::weak_ptr<Session> weak = sp;
        auto hub = hardware_;
        hub->retain();
        // The thread holds the hub and the dispatcher, never the bridge: it can outlive it.
        std::thread([weak, onMain = onMain_, hub, out, in, this] {
            int frames = 0;
            std::string error;
            const int at = hub->rate();
            bool ok = hub->ping(out, "", 0, in, frames, error);
            if (ok && !hub->setRoundTrip(frames, at)) ok = false, error = "The engine rate changed while calibrating: calibrate again.";
            hub->release();
            onMain([this, weak, ok, frames, error] {
                auto s2 = weak.lock();
                if (!s2) return;
                json m = {{"t", "hwCalibrated"}, {"ok", ok}, {"frames", frames}};
                if (!ok) m["error"] = error;
                send(*s2, m);
                send(*s2, hardwareStatus());
            });
        }).detach();
        return true;
    }
    send(s, hardwareStatus());
    return true;
}

// ---------- Places ----------

std::string Bridge::addPlace(const fs::path& folder) {
    std::error_code ec;
    const fs::path real = fs::canonical(folder, ec);
    if (ec || !fs::is_directory(real, ec)) return {};
    for (const auto& p : places_)
        if (p.path == real) return p.id;
    std::string name = real.filename().string();
    if (name.empty()) name = real.string();
    const std::string id = randomHex(6);
    places_.push_back({id, name, real});
    std::sort(places_.begin(), places_.end(), [](const Place& a, const Place& b) { return a.name < b.name; });
    saveState();
    sendPlaces();
    return id;
}

void Bridge::removePlace(const std::string& id) {
    const auto n = places_.size();
    places_.erase(std::remove_if(places_.begin(), places_.end(), [&](const Place& p) { return p.id == id; }), places_.end());
    if (places_.size() == n) return;
    saveState();
    sendPlaces();
}

json Bridge::placesMessage() const {
    json list = json::array();
    for (const auto& p : places_) list.push_back({{"id", p.id}, {"name", p.name}});
    return {{"t", "places"}, {"list", list}, {"canAdd", bool(platform_.pickFolder)}};
}

void Bridge::sendPlaces() {
    const json m = placesMessage();
    for (const auto& [id, s] : sessions_)
        if (s->authed) send(*s, m);
}

// "places", "addPlace", "removePlace", "list" and "read"; false for anything else.
bool Bridge::handlePlaces(const SessionPtr& sp, const std::string& t, const json& msg) {
    Session& s = *sp;
    const auto fail = [&](const std::string& code, const std::string& text) {
        json e = {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}};
        if (msg.contains("req") && msg["req"].is_number_integer()) e["req"] = msg["req"];
        send(s, e);
        return true;
    };
    if (t == "places") return send(s, placesMessage()), true;
    if (t == "addPlace") {
        if (!platform_.pickFolder) return fail("unsupported", "This version of " + kApp + " can't show a folder dialog.");
        std::weak_ptr<Session> weak = sp;
        std::weak_ptr<std::atomic<bool>> alive = alive_;
        platform_.pickFolder([this, weak, alive](std::string path) {
            if (auto a = alive.lock(); !a || !*a) return;
            json m = placesMessage();
            if (!path.empty()) {
                const std::string id = addPlace(path);
                m = placesMessage();
                if (!id.empty()) m["added"] = id;
            }
            if (auto s = weak.lock()) send(*s, m);  // also answers a cancel
        });
        return true;
    }
    if (t == "removePlace") return removePlace(str(msg, "place", 40)), true;
    if (t != "list" && t != "read") return false;

    const std::string id = str(msg, "place", 40), rel = str(msg, "path", 4096);
    const auto place = std::find_if(places_.begin(), places_.end(), [&](const Place& p) { return p.id == id; });
    if (place == places_.end()) return fail("no-place", "That folder isn't in " + kApp + "'s Places any more.");
    const fs::path real = resolveInPlace(place->path, rel);
    if (real.empty()) return fail("not-found", kAppStart + " can't find that in " + place->name + ".");
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);

    if (t == "list") {
        std::vector<PlaceEntry> entries;
        if (!listPlace(place->path, real, entries)) return fail("unreadable", kAppStart + " can't open that folder.");
        json list = json::array();
        for (const auto& e : entries) {
            json j = {{"name", e.name}};
            if (e.dir) j["dir"] = true;
            else j["size"] = e.size;
            list.push_back(std::move(j));
        }
        return send(s, {{"t", "listing"}, {"req", req}, {"place", id}, {"path", rel}, {"entries", list}}), true;
    }
    // One chunk per request, so a big file never piles up in the socket.
    const double offset = num(msg, "offset", 0);
    std::vector<uint8_t> data;
    uint64_t size = 0;
    if (offset < 0 || offset > double(kMaxPlaceFile) || !readPlaceChunk(real, uint64_t(offset), kPlaceChunk, data, size))
        return fail("unreadable", kAppStart + " can't read that file.");
    return send(s, {{"t", "file"}, {"req", req}, {"offset", uint64_t(offset)}, {"size", size}, {"data", base64Encode(data)}}),
           true;
}

// ---------- Songs in a folder (SongFolders.h) ----------

// ---------- The native engine (NativeEngine.h) ----------
//
// The Togeda window's Playback Engine switch (Mac, phase 1): the page sends the
// engine snapshot and transport here instead of to its own Wasm engine, and
// gets the playhead, meters and missing files back 20 times a second.
//   nativeOn {project, buffer, device}  starts the output (buffer: frames per cycle, 256 when not said;
//                                 device: an output's UID, "" the system's);
//                                 answers native {on, rate, out}
//   nativeOff                     stops it
//   nativeBuffer {frames}         Buffer Size (Leo 2026-11-09): answers nativeOut {out}
//   nativeDevice {uid}            Output Device (Leo 2026-12-02): "" follows System Settings; answers nativeOut {out}
//   nativeCue {pair, preview, click}  Cue Out (Leo 2026-12-04, G1 + G3 of the cue options): the output pair the cue
//                                 bus plays on (1 = outputs 3/4, 0 off; nativeOn's cue the same), and whether previews and
//                                 the Click go there instead of Main; answers nativeOut {out}
//   out: {buffer, min, max, rate, deviceMs, device, note, devices: [{uid, name}], uid,
//   picked, channels, cuePair, wireless}, sent again as
//   nativeOut when another output is picked
//   nativeSong {snap (base64 ESN1), sources: [[engine source id, sha256], ...]}
//   nativePlay {from}, nativeStop, nativeLoop {on, start, end}
//   nativeLive {i, what, v}       a fader (0), pan (1) or send (2 + r) dragged; i -1 Main
// to the page: nativeState {playing, pos, peaks: [tracks..., Main], missing: [sha256...],
//   drops: {over, plugins, disk, who?}}: dropouts heard since the last state while playing: the Mac's
//   overloads (cycles out of time), plug-in blocks back late, frames of long files not read in time; who
//   [{cause "plugins"|"over", track, name, plugin, ms}] names the plug-in behind them (DropBlame.h, recs 19)
//   recFull: true once when a take ended because the disk filled up (recs 17; nativeTake then has full and file)

bool Bridge::handleNative(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t.rfind("native", 0) != 0) return false;
    Session& s = *sp;
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}});
        return true;
    };
    // Only the Togeda window plays through the app: never a browser, whatever it pairs as.
    if (options_.appOrigin.empty() || s.conn->origin != options_.appOrigin || !songs_)
        return fail("unsupported", "Only the Togeda window plays in the app's own engine.");
    if (t == "nativeOn") {
        const std::string project = str(msg, "project", 100);
        if (project.empty() || safeName(project, "") != project) return fail("native", "That isn't a project Togeda knows.");
        nativeOff();
        nativeProject_ = project;
        // The engine's rate (Leo 2026-12-02, Ableton's way): the person's Audio menu pick, not the project's.
        const double askedRate = num(msg, "rate", NativeEngine::kDefaultRate);
        const int rate = NativeEngine::validRate(askedRate) ? int(askedRate) : NativeEngine::kDefaultRate;
        native_ = std::make_unique<NativeEngine>([this](const std::string& hash) {
            fs::path f = songs_ ? songs_->audioFile(nativeProject_, hash) : fs::path();
            if (!f.empty() || !media_) return f;
            f = media_->original(hash);  // not in Audio Files yet: the window's own copy
            return f.empty() ? media_->quickCopy(hash) : f;  // only its quick copy here: that plays meanwhile
        }, options_.dataDir / "Native Cache", rate);  // long files play from their decoded copy there
        native_->setTakeFolder(options_.dataDir / "Takes");  // takes written as they record (recs 17)
        nativeOut_ = NativeOut::make(options_.nativeNullOut, rate);
        // The interface and the microphone run at the engine's rate too (a change reopens them).
        if (hardware_) hardware_->setRate(rate);
        if (mic_) mic_->setRate(rate);
        nativeOut_->setBuffer(int(std::clamp(num(msg, "buffer", NativeOut::kDefaultBuffer), 16.0, 8192.0)));
        nativeOut_->setDevice(str(msg, "device", 256));
        std::string error;
        NativeEngine* engine = native_.get();
        // Tests: the loop gear's interface is also the output (its Out 1-2), so a take from its inputs comes back in time.
        if (options_.nativeNullOut && hardware_) {
            auto hub = hardware_;
            hub->retain();
            nativeSpeaker_ = hub;
            // One cycle after another, as a device's: a cursor of io frames, set again only when it drifts.
            auto at = std::make_shared<std::atomic<int64_t>>(0);
            nativeOut_->setTestSpeaker(
                [hub, at] {
                    const int64_t now = hub->now(), b = hub->buffer();
                    if (*at < now + 2 * b || *at > now + 12 * b) *at = now + 3 * b;
                    return hub->hostAt(*at);
                },
                [hub, at](const float* l, const float* r, int n, uint64_t) {
                    static const int who = 0;
                    hub->write(0, *at, l, r, n, &who, false);
                    *at += n;
                });
        }
        native_->setHostRate(nativeOut_->hostRate());
        {  // recs 24: an output unplugged, another plugged in, sleep and wake; said once each, on the main thread
            const int gen = ++nativeOutGen_;
            auto onMain = onMain_;
            nativeOut_->setEvents([this, onMain, gen](NativeOut::Event e) { onMain([this, e, gen] { nativeOutEvent(int(e), gen); }); });
        }
        nativeOut_->setCue([engine](float* l, float* r, int n) { engine->takeCue(l, r, n); });
        nativeCue(msg.contains("cue") ? msg["cue"] : json::object());  // before start: the output opens with the cue pair's channels
        if (!nativeOut_->start([engine](float* l, float* r, int n, uint64_t host) { engine->render(l, r, n, host); }, error)) {
            nativeOff();
            return fail("native", "The Togeda app couldn't open the sound output: " + error + ".");
        }
        nativeConn_ = s.conn->id;
        nativeOutVersion_ = nativeOut_->infoVersion();
        latencyNative();
        nativeOver_ = nativeOut_->overloads();
        nativeLate_ = native_->dropouts();
        (void)daw::Player::takeDiskMisses();
        return send(s, {{"t", "native"}, {"on", true}, {"rate", native_->rate()}, {"out", nativeOutJson()}}), true;
    }
    if (t == "nativeOff") {
        if (nativeConn_ == s.conn->id) nativeOff();
        return send(s, {{"t", "native"}, {"on", false}, {"rate", NativeEngine::kDefaultRate}}), true;
    }
    if (!native_ || nativeConn_ != s.conn->id) return fail("native", "Native playback isn't on.");
    if (t == "nativeBuffer") {
        nativeOut_->setBuffer(int(std::clamp(num(msg, "frames", NativeOut::kDefaultBuffer), 16.0, 8192.0)));
        nativeOutVersion_ = nativeOut_->infoVersion();
        latencyNative();
        return send(s, {{"t", "nativeOut"}, {"out", nativeOutJson()}}), true;
    }
    if (t == "nativeDevice") {
        if (!nativeOut_->setDevice(str(msg, "uid", 256)))
            return fail("output", "Neither that output nor the system's output would start.");
        nativeOutVersion_ = nativeOut_->infoVersion();
        latencyNative();
        return send(s, {{"t", "nativeOut"}, {"out", nativeOutJson()}}), true;
    }
    if (t == "nativeCue") {
        nativeCue(msg);
        nativeOutVersion_ = nativeOut_->infoVersion();
        return send(s, {{"t", "nativeOut"}, {"out", nativeOutJson()}}), true;
    }
    if (t == "nativeSong") {
        std::vector<uint8_t> bytes;
        if (!base64Decode(str(msg, "snap", 64u << 20), bytes)) return fail("native", "The project didn't arrive whole.");
        // Warped clips' renders: made in the app from the song's files (crates/snapshot/src/warp.rs RenderSpec).
        const std::map<std::string, NativeEngine::Render> renders = warpRenders(msg);
        std::vector<std::pair<int, std::string>> sources;
        if (msg.contains("sources") && msg["sources"].is_array())
            for (const auto& e : msg["sources"]) {
                if (!e.is_array() || e.size() != 2 || !e[0].is_number_integer() || !e[1].is_string()) continue;
                const int64_t id = e[0].get<int64_t>();  // (not int: a wide number would wrap into range)
                const std::string key = e[1].get<std::string>();
                if (id < 0 || id >= 4096 || (key.size() != 64 && !renders.count(key))) continue;
                sources.emplace_back(int(id), key);
            }
        if (!native_->setSong(bytes, sources, renders)) return fail("native", "The project didn't arrive whole.");
        // Which chain each engine link plays through: {track id: link}, the tracks this window runs plug-ins for.
        nativeLinks_.clear();
        if (msg.contains("links") && msg["links"].is_object())
            for (const auto& [track, k] : msg["links"].items())
                if (k.is_number_integer() && k.get<int64_t>() >= 0 && k.get<int64_t>() < daw::kBridgeLinks && track.size() <= 100)
                    nativeLinks_[track] = int(k.get<int64_t>());
        wireNative(s);
        return true;
    }
    if (t == "nativePlay") {
        native_->setTempo(num(msg, "bpm", 120), int(whole(msg, "num", 4, 1, 64)), int(whole(msg, "den", 4, 1, 64)));
        return native_->play(whole(msg, "from", 0, 0, kMaxFrames53), int(whole(msg, "count", 0, 0, 8))), true;
    }
    if (t == "nativeStop") return native_->stop(), true;
    if (t == "nativeLoop") {
        const bool on = msg.contains("on") && msg["on"].is_boolean() && msg["on"].get<bool>();
        native_->setLoop(on, whole(msg, "start", 0, -kMaxFrames53, kMaxFrames53), whole(msg, "end", 0, -kMaxFrames53, kMaxFrames53));
        return true;
    }
    if (t == "nativeLive") {
        native_->live(int(whole(msg, "i", -1, -1, 1 << 20)), int(whole(msg, "what", 0, 0, 1 << 20)),
                      float(std::clamp(num(msg, "v", 0), -1e9, 1e9)));
        return true;
    }
    if (t == "nativeTempo") {  // the song's tempo map, for the plug-ins' beat, tempo and bar block by block
        daw::TempoMap map;
        const auto at = [](const json& a, std::size_t i, double def) {
            return i < a.size() && a[i].is_number() && std::isfinite(a[i].get<double>()) ? a[i].get<double>() : def;
        };
        if (msg.contains("segs") && msg["segs"].is_array())
            for (const auto& g : msg["segs"]) {
                if (!g.is_array() || map.segs.size() >= 4096) continue;
                daw::TempoMap::Seg seg{at(g, 0, 0), at(g, 1, 0), at(g, 2, INFINITY), at(g, 3, 120), at(g, 4, 120)};
                if (seg.b0 < 1 || seg.b0 > 2000 || seg.b1 < 1 || seg.b1 > 2000 || seg.frame < 0) continue;
                if (!map.segs.empty() && (seg.frame < map.segs.back().frame || seg.q0 < map.segs.back().q0)) continue;
                map.segs.push_back(seg);
            }
        if (msg.contains("sigs") && msg["sigs"].is_array())
            for (const auto& g : msg["sigs"]) {
                if (!g.is_array() || map.sigs.size() >= 4096) continue;
                const daw::TempoMap::Sig sig{at(g, 0, 0), int(std::clamp(at(g, 1, 4), 1.0, 64.0)), int(std::clamp(at(g, 2, 4), 1.0, 64.0))};
                if (!map.sigs.empty() && sig.q < map.sigs.back().q) continue;
                map.sigs.push_back(sig);
            }
        if (!map.segs.empty() && map.segs.front().frame != 0) map.segs.clear();  // a map starts at the song's start
        native_->setTempoMap(std::move(map));
        return true;
    }
    if (t == "nativeFocus") {  // the tracks the person is touching: a short lead (Leo 2026-11-29, live edits)
        nativeFocus_.clear();
        if (msg.contains("tracks") && msg["tracks"].is_array())
            for (const auto& id : msg["tracks"])
                if (id.is_string() && nativeFocus_.size() < 64) nativeFocus_.insert(id.get<std::string>().substr(0, 100));
        focusNative();
        return true;
    }
    if (t == "nativeMono") return native_->setMono(flag(msg, "on")), true;
    // Click and Countoff (recs 1, 2): the click's settings; `nativePlay` takes `count` (bars).
    if (t == "nativeClick") {
        native_->setClick(flag(msg, "on"), flag(msg, "onlyRec"), float(std::clamp(num(msg, "gain", 0.5), 0.0, 2.0)),
                          int(whole(msg, "sound", 0, 0, 1)));
        return true;
    }
    // Low Latency Monitoring (rec 4): {on, max (frames), tracks: [ids]} -> {off: [plug-in names switched off]}.
    if (t == "nativeLowLatency") {
        lowOn_ = flag(msg, "on");
        lowMax_ = int(whole(msg, "max", 240, 0, 1 << 20));
        lowTracks_.clear();
        if (msg.contains("tracks") && msg["tracks"].is_array())
            for (const auto& id : msg["tracks"])
                if (id.is_string() && lowTracks_.size() < 64) lowTracks_.insert(id.get<std::string>().substr(0, 100));
        return send(s, {{"t", "nativeLowLatency"}, {"off", lowLatencyNative(s)}}), true;
    }
    // Recording (recs 1 and 2): from a track's output (its engine index) or an interface input pair.
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    if (t == "nativeRec") {
        const int track = int(whole(msg, "track", -1, -1, 1 << 20)), pair = int(whole(msg, "pair", -1, -1, 1 << 20));
        std::string error;
        // The microphone (rec 18): the Mac's input, its first channel the take (the page keeps it mono).
        if (flag(msg, "mic")) {
            if (!mic_) return fail("native", "This version of the app can't record the microphone."), true;
            if (!native_->recordStart(-1, 0, mic_, mic_->roundTrip(), error))
                return send(s, {{"t", "error"}, {"code", "native"}, {"for", t}, {"message", error}, {"req", req}}), true;
            return send(s, {{"t", "nativeRec"}, {"on", true}, {"req", req}}), true;
        }
        if (track < 0 && !hardware_) return fail("native", "Recording from the interface needs its Hardware Interface (Audio menu)."), true;
        if (!native_->recordStart(track, pair, track < 0 ? hardware_ : nullptr, hardware_ ? hardware_->roundTrip() : 0, error))
            return send(s, {{"t", "error"}, {"code", "native"}, {"for", t}, {"message", error}, {"req", req}}), true;
        return send(s, {{"t", "nativeRec"}, {"on", true}, {"req", req}}), true;
    }
    if (t == "nativeRecStop") {
        nativeTake_ = native_->recordStop();
        const int64_t frames = int64_t(nativeTake_.pcm.size() / 2);
        // `file`: the take on disk as it recorded (recs 17), whole even when the disk filled up (`full`).
        return send(s, {{"t", "nativeTake"}, {"start", double(nativeTake_.start)}, {"frames", double(frames)},
                        {"lost", nativeTake_.lost}, {"full", nativeTake_.full}, {"file", u8(nativeTake_.file)}, {"req", req}}), true;
    }
    if (t == "nativeTakeRead") {
        // The take as float32 little-endian stereo, interleaved, a piece at a time.
        const size_t size = nativeTake_.pcm.size() * sizeof(float);
        const double want = num(msg, "offset", 0);
        if (!(want >= 0) || want > double(size)) return fail("native", "That is past the end of the take.");
        const size_t offset = size_t(want);  // the end itself reads as an empty piece
        const size_t n = std::min<size_t>(1u << 20, size - offset);
        const auto* bytes = reinterpret_cast<const uint8_t*>(nativeTake_.pcm.data());
        return send(s, {{"t", "nativeTakeData"}, {"offset", double(offset)}, {"size", double(size)},
                        {"data", base64Encode(bytes + offset, n)}, {"req", req}}), true;
    }
    if (t == "nativeTakeDone") return nativeTake_ = NativeEngine::Take{}, true;
    if (t == "nativeMonitor") {  // input monitoring (rec 8): pair into Main at track's fader; track -1: off
        const int track = int(whole(msg, "track", -1, -1, 1 << 20)), pair = int(whole(msg, "pair", -1, -1, 1 << 20));
        native_->monitor(track, pair, track >= 0 ? hardware_ : nullptr);
        return true;
    }
    if (t == "nativeLoudReset") return native_->resetLoudness(), true;
    // The browser panel's preview (web arrange/browser.ts Preview), heard only here: a project's or the app's file
    // by `hash`, or a file in Places (`place`, `path`), decoded off the main thread, from `delay` frames on.
    //   nativePreview {req, hash | place+path, delay, at?}  ->  nativePreview {req, frames, rate, peaks}
    //   nativePreviewStop
    //   nativePreviewSeek {at}
    // `at` (0..1) is where in the file it plays from, and where a seek jumps to (a click or drag on the preview bar's
    // line, as in Live's browser); `peaks` the bar's waveform (NativeEngine::previewPeaks).
    if (t == "nativePreviewStop") return native_->preview(nullptr), true;
    if (t == "nativePreviewSeek") return native_->previewSeek(std::clamp(num(msg, "at", 0), 0.0, 1.0)), true;
    if (t == "nativePreview") {
        const auto refuse = [&](const std::string& text) {
            return send(s, {{"t", "error"}, {"code", "preview"}, {"for", t}, {"message", text}, {"req", req}}), true;
        };
        fs::path file;
        const std::string hash = str(msg, "hash", 64), placeId = str(msg, "place", 40);
        if (!hash.empty()) {
            file = songs_->audioFile(nativeProject_, hash);
            if (file.empty() && media_) file = media_->original(hash);
        } else {
            const auto place = std::find_if(places_.begin(), places_.end(), [&](const Place& p) { return p.id == placeId; });
            if (place == places_.end()) return refuse("That folder isn't in " + kApp + "'s Places any more.");
            file = resolveInPlace(place->path, str(msg, "path", 4096));
            if (!file.empty() && (fs::is_directory(file) || !isAudioFile(file))) file.clear();
        }
        if (file.empty()) return refuse(kAppStart + " can't find that file.");
        const int64_t delay = int64_t(std::clamp(num(msg, "delay", 0), 0.0, double(native_ ? native_->rate() : NativeEngine::kDefaultRate) * 10));
        std::weak_ptr<Session> weak = sp;
        const int previewRate = native_ ? native_->rate() : NativeEngine::kDefaultRate;
        const double at = std::clamp(num(msg, "at", 0), 0.0, 1.0);
        std::thread([weak, onMain = onMain_, file, delay, at, req, previewRate, this] {
            std::string error;
            auto p = NativeEngine::decodePreview(file, previewRate, error);
            if (p) {
                p->delay = delay;
                p->from = std::min(int64_t(std::llround(at * double(p->l.size()))), std::max<int64_t>(0, int64_t(p->l.size()) - 1));
            }
            auto peaks = p ? NativeEngine::previewPeaks(*p, NativeEngine::kPreviewPeaks) : std::vector<int>{};
            onMain([this, weak, p, error, req, peaks = std::move(peaks)] {
                auto s2 = weak.lock();
                if (!s2) return;
                if (!p || !native_)
                    return send(*s2, {{"t", "error"}, {"code", "preview"}, {"for", "nativePreview"}, {"message", p ? "Native playback isn't on." : kAppStart + " can't play that file (" + error + ")."}, {"req", req}});
                const double frames = double(p->l.size());
                native_->preview(p);
                send(*s2, {{"t", "nativePreview"}, {"req", req}, {"frames", frames}, {"rate", native_->rate()}, {"peaks", peaks}});
            });
        }).detach();
        return true;
    }
    // Calibrate for the microphone in Native (rec 18): a beep out of the Mac's output (Native plays it) into the
    // microphone, its round trip kept for that input and buffer size, as Calibrate keeps the interface's.
    //   nativeMicCalibrate  ->  nativeMicCalibrated {ok, frames, error?}
    if (t == "nativeMicCalibrate") {
        if (!mic_) return fail("native", "This version of the app can't record the microphone."), true;
        auto mic = mic_;
        mic->retain();
        std::weak_ptr<Session> weak = sp;
        std::thread([weak, onMain = onMain_, mic, req, this] {
            int frames = 0;
            std::string error;
            for (int i = 0; i < 150 && !mic->running(); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
            if (!mic->running()) error = "The microphone didn't open.";
            else {
                const int kRate = mic->rate(), quiet = kRate / 20, span = kRate;
                std::this_thread::sleep_for(std::chrono::milliseconds(100));  // a little of the room first
                auto heard = std::make_shared<std::atomic<uint64_t>>(0);
                onMain([this, heard] {
                    if (native_) native_->click(heard);
                });
                uint64_t host = 0;
                for (int i = 0; i < 100 && !(host = heard->load()); ++i) std::this_thread::sleep_for(std::chrono::milliseconds(10));
                if (!host) error = "Native isn't playing: Audio menu › Try Native.";
                else {
                    const int64_t x = mic->frameAt(host);
                    if (!mic->waitUntil(x + span, 3000)) error = "The microphone stopped.";
                    else {
                        std::vector<float> l(size_t(span + quiet)), r(size_t(span + quiet));
                        mic->read(0, x - quiet, l.data(), r.data(), span + quiet);
                        float noise = 0, peak = 0;
                        for (int i = 0; i < quiet; ++i) noise = std::max(noise, std::fabs(l[size_t(i)]));
                        for (int i = quiet; i < span + quiet; ++i) peak = std::max(peak, std::fabs(l[size_t(i)]));
                        if (peak < std::max(0.003f, noise * 4)) error = "The microphone didn't hear the beep. Turn the speakers up, or connect the output to the input with a cable.";
                        else {
                            const float threshold = std::max(noise * 3, peak * 0.25f);
                            int first = quiet;
                            while (first < span + quiet && std::fabs(l[size_t(first)]) < threshold) ++first;
                            // To the sample: where the beep (NativeEngine::click) lines up best around that crossing.
                            constexpr int kBeep = NativeEngine::kClickFrames;
                            float beep[kBeep];
                            for (int i = 0; i < kBeep; ++i)
                                beep[i] = (1.0f - float(i) / kBeep) * std::sin(6.2831853f * 1000.0f * float(i) / float(kRate));
                            double best = -1;
                            frames = first - quiet;
                            for (int at = std::max(0, first - 2 * kBeep); at <= first && at + kBeep <= span + quiet; ++at) {
                                double c = 0;
                                for (int i = 0; i < kBeep; ++i) c += double(beep[i]) * l[size_t(at + i)];
                                if (std::fabs(c) > best) best = std::fabs(c), frames = at - quiet;
                            }
                            if (!mic->setRoundTrip(std::max(0, frames), kRate)) error = "The engine rate changed while calibrating: calibrate again.";
                        }
                    }
                }
            }
            mic->release();
            onMain([this, weak, frames, error, req] {
                auto s2 = weak.lock();
                if (!s2) return;
                json m = {{"t", "nativeMicCalibrated"}, {"ok", error.empty()}, {"frames", frames}, {"req", req}};
                if (!error.empty()) m["error"] = error;
                send(*s2, m);
            });
        }).detach();
        return true;
    }
    return fail("unsupported", kAppStart + " doesn't know " + t + ".");
}

// The window's chains for the links the page named (its own TrackState's,
// the ones its plug-in windows and parameter moves already reach).
void Bridge::wireNative(const Session& s) {
    if (!native_ || nativeConn_ != s.conn->id) return;
    std::vector<std::pair<int, std::shared_ptr<Chain>>> links;
    for (const auto& [track, k] : nativeLinks_) {
        const auto it = s.tracks.find(track);
        if (it != s.tracks.end() && it->second.chain) links.emplace_back(k, it->second.chain);
    }
    native_->setLinks(links);
    focusNative();
    thruNative(s);
    lowLatencyNative(s);
}

std::vector<std::string> Bridge::lowLatencyNative(const Session& s) {
    std::vector<std::string> off;
    for (const auto& [track, ts] : s.tracks)
        if (ts.chain)
            for (auto& name : ts.chain->setLowLatency(lowOn_ && lowTracks_.count(track) > 0, lowMax_)) off.push_back(std::move(name));
    return off;
}

// The track the controllers play, for Native's live instrument while stopped (live edits 5), or a piano roll
// preview's track while it has that place (`heard`).
void Bridge::thruNative(const Session& s) {
    if (!native_ || nativeConn_ != s.conn->id) return;
    const std::string& id = s.heard.empty() ? s.thru : s.heard;
    const auto k = nativeLinks_.find(id);
    const auto tr = s.tracks.find(id);
    if (id.empty() || k == nativeLinks_.end() || tr == s.tracks.end() || !tr->second.chain) return native_->setThru(-1, nullptr);
    native_->setThru(k->second, tr->second.chain);
    tr->second.chain->wakeLive();  // what's played next isn't dropped while it starts running
}

// What is heard lags what the engine renders by the output's buffer and the device's own latency (heardAt).
void Bridge::latencyNative() {
    if (!native_ || !nativeOut_) return;
    const NativeOut::Info i = nativeOut_->info();
    native_->setOutLatency(i.buffer + int(std::lround(std::max(0.0, i.deviceMs) * native_->rate() / 1000.0)));
}

void Bridge::focusNative() {
    if (!native_) return;
    uint64_t mask = 0;
    for (const auto& [track, k] : nativeLinks_)
        if (k >= 0 && k < daw::kBridgeLinks && nativeFocus_.count(track)) mask |= uint64_t(1) << k;
    native_->setFocus(mask);
}

// What the output does now, for the Audio menu: frames per cycle, the range the device allows, its rate, its own
// latency past the buffer and its name.
// Cue Out from nativeOn or nativeCue: {pair, preview, click} (pair 0 or missing: off). The engine makes the cue
// pair only while the output plays one.
void Bridge::nativeCue(const json& msg) {
    if (!native_ || !nativeOut_) return;
    const int pair = int(std::clamp(num(msg, "pair", 0), 0.0, 15.0));
    const bool live = nativeOut_->setCuePair(pair) && pair > 0;
    const auto flag = [&](const char* k) { return msg.contains(k) && msg[k].is_boolean() && msg[k].get<bool>(); };
    native_->setCue(live, flag("preview"), flag("click"));
}

json Bridge::nativeOutJson() const {
    const NativeOut::Info i = nativeOut_ ? nativeOut_->info() : NativeOut::Info{};
    json devices = json::array();
    for (const auto& d : i.devices) devices.push_back({{"uid", d.uid}, {"name", d.name}});
    json out = {{"buffer", i.buffer}, {"min", i.min}, {"max", i.max}, {"rate", i.rate}, {"deviceMs", i.deviceMs}, {"device", i.device},
                {"devices", devices},
                {"uid", i.uid}, {"picked", i.picked}, {"channels", i.channels}, {"cuePair", i.cuePair},
                {"wireless", i.wireless}};
    if (!i.systems.empty()) {  // Linux: the Sound System picker (io/LinuxAudio.h)
        json systems = json::array();
        for (const auto& s : i.systems) systems.push_back({{"uid", s.uid}, {"name", s.name}});
        out["systems"] = systems;
        out["system"] = i.system;
    }
    return out;
}

void Bridge::nativeOff() {
    if (nativeOut_) nativeOut_->stop();  // nothing renders after this
    if (nativeSpeaker_) nativeSpeaker_->release();
    nativeSpeaker_.reset();
    nativeTake_ = NativeEngine::Take{};
    nativeLinks_.clear();
    nativeBlame_.clear();
    std::fill(std::begin(nativeLinkLate_), std::end(nativeLinkLate_), 0);
    nativeOut_.reset();
    native_.reset();
    nativeConn_ = 0;
    nativeProject_.clear();
    nativeMissing_.clear();
}

// The engine just waits while its output is gone or the Mac sleeps (the output stops pulling it): the playhead, the song
// and a take recording stay where they were, and exports never touch the output. The page is told in one line, and
// what it plays through once an output is back.
void Bridge::nativeOutEvent(int event, int generation) {
    if (!native_ || !nativeOut_ || generation != nativeOutGen_) return;  // a stopped output's late word
    const auto it = sessions_.find(nativeConn_);
    if (it == sessions_.end()) return;
    switch (NativeOut::Event(event)) {
        case NativeOut::Event::Lost:
            send(*it->second, {{"t", "error"}, {"code", "native"}, {"for", "nativeOut"},
                               {"message", std::string("The sound output went away. Togeda waits where it was") +
                                               (native_->recording() ? ", the take still recording" : "") + "."}});
            break;
        case NativeOut::Event::Back:
        case NativeOut::Event::Wake:
            nativeOutVersion_ = nativeOut_->infoVersion();
            latencyNative();
            send(*it->second, {{"t", "nativeOut"}, {"out", nativeOutJson()}});
            break;
        case NativeOut::Event::Sleep:
            break;  // nothing to say: everything waits, and Wake says where it plays
    }
}

void Bridge::flushNative() {
    if (!native_) return;
    auto st = native_->take();
    const auto it = sessions_.find(nativeConn_);
    if (it == sessions_.end()) return;
    // Another output picked in System Settings: its buffer size, range and latency.
    if (nativeOut_ && nativeOut_->infoVersion() != nativeOutVersion_) {
        nativeOutVersion_ = nativeOut_->infoVersion();
        latencyNative();
        send(*it->second, {{"t", "nativeOut"}, {"out", nativeOutJson()}});
    }
    json missing = json::array();
    for (auto& h : st.missing)
        if (nativeMissing_.insert(h).second) missing.push_back(h);
    bool sounding = false;
    for (float p : st.peaks) sounding = sounding || p > 1e-5f;
    // Dropouts since the last look: while playing, and while stopped when anything sounds (an instrument played
    // live crackles too, live edits 5). The output's overloads with nothing sounding aren't heard: not counted.
    const long over = nativeOut_ ? nativeOut_->overloads() : 0;
    const int late = native_->dropouts();
    const uint32_t disk = daw::Player::takeDiskMisses();
    json drops = nullptr;
    const bool heard = st.playing || sounding || nativeSounded_;
    // Which plug-in (recs 19): each played chain's slowest slot since the last look, and the links that were late.
    static_assert(sizeof nativeLinkLate_ / sizeof nativeLinkLate_[0] == daw::kBridgeLinks, "one per engine link");
    json who = json::array();
    {
        std::vector<std::string> played;
        std::vector<std::string> lateTracks;
        std::map<std::string, std::string> blameNames;  // track id -> its name, as the editor sent it
        const auto named = [&](const std::string& track) { const auto n = blameNames.find(track); return n == blameNames.end() ? track : n->second; };
        for (const auto& [track, k] : nativeLinks_) {
            const auto tr = it->second->tracks.find(track);
            if (tr == it->second->tracks.end() || !tr->second.chain || k < 0 || k >= daw::kBridgeLinks) continue;
            played.push_back(track);
            if (const std::string tn = str(tr->second.spec, "trackName", 80); !tn.empty()) blameNames[track] = tn;
            const auto [plugin, ms] = tr->second.chain->slowest();
            nativeBlame_.look(track, plugin, ms);
            const int n = native_->linkDropouts(k);
            if (n < nativeLinkLate_[k]) nativeLinkLate_[k] = 0;  // the link's count started again with play
            if (n > nativeLinkLate_[k]) lateTracks.push_back(track);
            nativeLinkLate_[k] = n;
        }
        nativeBlame_.keepOnly(played);
        for (const auto& track : lateTracks)
            if (const DropBlame::Who w = nativeBlame_.of(track); !w.plugin.empty())
                who.push_back({{"cause", "plugins"}, {"track", w.track}, {"name", named(w.track)}, {"plugin", w.plugin}, {"ms", std::round(w.ms * 10) / 10}});
        if (over > nativeOver_ && nativeOut_) {
            const NativeOut::Info oi = nativeOut_->info();
            const double cycleMs = oi.buffer > 0 && oi.rate > 0 ? 1000.0 * oi.buffer / oi.rate : 1000.0 * 256 / native_->rate();
            if (const DropBlame::Who w = nativeBlame_.overload(cycleMs); !w.plugin.empty())
                who.push_back({{"cause", "over"}, {"track", w.track}, {"name", named(w.track)}, {"plugin", w.plugin}, {"ms", std::round(w.ms * 10) / 10}});
        }
    }
    if (heard && (over > nativeOver_ || late != nativeLate_ || disk)) {
        drops = {{"over", std::max(0L, over - nativeOver_)}, {"plugins", late >= nativeLate_ ? late - nativeLate_ : late}, {"disk", disk}};
        if (!who.empty()) drops["who"] = who;
    }
    nativeOver_ = over;
    nativeLate_ = late;
    // Quiet while stopped: one state when it stops, then only news, and the meters while an instrument plays
    // live (live edits 5) and once more when it went quiet.
    const bool recFull = native_->takeFull();
    if (!st.playing && !nativePlayed_ && !sounding && !nativeSounded_ && missing.empty() && drops.is_null() && !recFull) return;
    nativePlayed_ = st.playing;
    nativeSounded_ = sounding;
    json loud = json::array();  // null for -inf (none yet)
    for (double v : st.loud) loud.push_back(std::isfinite(v) ? json(v) : json(nullptr));
    json state = {{"t", "nativeState"}, {"playing", st.playing}, {"pos", double(st.position)}, {"peaks", st.peaks},
                  {"missing", missing}, {"loud", loud}};
    if (st.cue > 0.0f) state["cue"] = st.cue;  // the Cue meter (Main's strip), only while something is cued
    // The frame heard now (pos is where rendering got to, ahead of it by the output's latency and more): the
    // playhead draws from it and moves on by the clock until the next state.
    double heardFrame = 0;
    if (native_->heardAt(nowMs(), heardFrame) && st.playing) state["heard"] = heardFrame;
    if (!drops.is_null()) state["drops"] = drops;
    if (recFull) state["recFull"] = true;  // the disk filled up: the take ended there (recs 17)
    if (!st.rec.empty()) state["rec"] = st.rec;  // the take's newest peaks, 20 ms each (motion rec 26)
    send(*it->second, state);
}

namespace {
// A file directly in `dir`, neither of them a symbolic link: a .togeda from
// someone else (a zip, a shared drive) could carry "Audio Files/take.wav" ->
// ~/.ssh/id_ed25519, and the page reads what it names, and may upload it
// (security review 2026-11-09).
bool directlyIn(const fs::path& dir, const fs::path& file) {
    std::error_code ec;
    if (!fs::is_directory(fs::symlink_status(dir, ec)) || !fs::is_regular_file(fs::symlink_status(file, ec))) return false;
    const fs::path real = fs::canonical(file, ec);
    if (ec) return false;
    const fs::path home = fs::canonical(dir, ec);
    return !ec && real.parent_path() == home;
}
// A place to write into under `root` (the project folder) with no symbolic link on the way, the place
// itself included when it's there: an adopted project could hold "Bounced Files" -> somewhere else, and an
// export writing through it would replace files outside the project (review of #395).
bool unlinked(const fs::path& root, const fs::path& place) {
    std::error_code ec;
    fs::path at = root;
    if (fs::is_symlink(fs::symlink_status(at, ec))) return false;
    for (const auto& part : place.lexically_relative(root)) {
        if (part == ".." || part == ".") return false;
        at /= part;
        if (fs::is_symlink(fs::symlink_status(at, ec))) return false;
    }
    return true;
}
// A file's own name: no folders, nothing hidden.
bool plainName(const std::string& n) {
    return !n.empty() && n.find('/') == std::string::npos && n.find('\\') == std::string::npos && n[0] != '.';
}
}  // namespace

bool Bridge::handleSongs(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "songOpen" && t != "songLock" && t != "songPicture" && t != "songDownload") return false;
    Session& s = *sp;
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}, {"req", req}});
        return true;
    };
    // Only the Togeda window writes songs: never a browser, whatever it pairs as.
    if (!songs_ || options_.appOrigin.empty() || s.conn->origin != options_.appOrigin)
        return fail("unsupported", "Only the Togeda app keeps projects in a folder.");
    const std::string project = str(msg, "project", 100);
    if (t == "songLock") {
        const bool on = msg.contains("on") && msg["on"].is_boolean() && msg["on"].get<bool>();
        if (songs_->folder(project).empty()) return fail("song-folder", "The project has no folder on this Mac.");
        songs_->setLocked(project, on);
        return send(s, {{"t", "songLocked"}, {"req", req}, {"locked", songs_->locked(project)}}), true;
    }
    // The project's picture from its folder's Picture (Leo 2026-11-28, "build it"): an agent's
    // `togeda picture <video> --to <song> --attach` puts the video there, and the window links it
    // without asking (a Link Video click). The window reads it as an opened file (openRead with the token).
    //   songPicture {project, name}  ->  songPictured {token?, size?}  (none when it isn't there)
    if (t == "songPicture") {
        const std::string name = str(msg, "name", 500);
        const fs::path folder = songFolderOf(s.conn->id, project);
        json r = {{"t", "songPictured"}, {"req", req}};
        if (folder.empty() || !plainName(name)) return send(s, r), true;
        // {proxy: true}: the small copy `togeda cut` made in Picture/Proxies/<name's stem>.mp4 (agent video rec 3),
        // none when there isn't one (the window then plays the file itself).
        const bool proxy = msg.contains("proxy") && msg["proxy"].is_boolean() && msg["proxy"].get<bool>();
        const fs::path dir = proxy ? folder / "Picture" / "Proxies" : folder / "Picture";
        fs::path file = dir / (proxy ? fs::path(name).stem().string() + ".mp4" : name);
        std::error_code ec;
        if (proxy) {
            if (!directlyIn(dir, file) || !fs::is_regular_file(file, ec)) return send(s, r), true;
            Offer o{randomHex(12), "picture", file.stem().string(), file};
            offers_[o.token] = o;
            r["token"] = o.token;
            r["size"] = uint64_t(fs::file_size(file, ec));
            return send(s, r), true;
        }
        if (!directlyIn(dir, file)) return send(s, r), true;
        Offer o{randomHex(12), "picture", file.stem().string(), file};
        offers_[o.token] = o;
        r["token"] = o.token;
        r["size"] = uint64_t(fs::file_size(file, ec));
        return send(s, r), true;
    }
    // A video from a link into the folder's Picture (Leo 2026-11-29, rec 12 of the picture pins page): the app
    // downloads it (the page's own requests may reach only Togeda's services), then the window reads it as
    // songPicture's file. Answers when it's there, however long that takes.
    //   songDownload {project, url, name}  ->  songDownloaded {token?, size?, error?}
    if (t == "songDownload") {
        const std::string url = str(msg, "url", 2000), name = str(msg, "name", 500);
        const fs::path folder = songFolderOf(s.conn->id, project);
        json r = {{"t", "songDownloaded"}, {"req", req}};
        if (!platform_.download) return r["error"] = "this version of the app can't download", send(s, r), true;
        if (folder.empty()) return r["error"] = "the project has no folder on this Mac yet", send(s, r), true;
        if (!plainName(name) || url.rfind("https://", 0) != 0) return r["error"] = "not an https address", send(s, r), true;
        const fs::path dir = folder / "Picture", file = dir / name;
        // The file is new: check its folder (made here, no symbolic links) and that nothing but a plain
        // file already has the name; the name has no folders in it (plainName).
        {
            std::error_code ec;
            fs::create_directories(dir, ec);
            const auto fst = fs::symlink_status(file, ec);
            const fs::path real = fs::canonical(dir, ec), home = fs::canonical(folder, ec);
            if (real.empty() || home.empty() || !fs::is_directory(fs::symlink_status(dir, ec)) || real.parent_path() != home ||
                fs::exists(fst))
                return r["error"] = fs::exists(fst) ? "a file by that name is already in the project's Picture folder" : "not a file name", send(s, r), true;
        }
        std::weak_ptr<Session> weak = sp;
        auto download = platform_.download;
        // Its own staging name (made here: the random source is the main thread's), so two downloads of one
        // name never share or remove each other's bytes.
        const fs::path part = dir / ("." + randomHex(8) + ".part");
        std::thread([this, weak, onMain = onMain_, download, url, dir, file, part, req] {
            std::error_code ec;
            fs::create_directories(dir, ec);
            std::string err = download(url, part.string());
            if (err.empty()) {
                // Never half a file under the name the window looks for, and never over a file that came meanwhile.
                // A hard link fails when the name exists, so two downloads of one name can't replace each other.
                fs::create_hard_link(part, file, ec);
                if (ec) err = fs::exists(fs::symlink_status(file)) ? "a file by that name came into the Picture folder meanwhile" : ec.message();
                fs::remove(part, ec);
            } else fs::remove(part, ec);
            onMain([this, weak, err, file, req] {
                json m = {{"t", "songDownloaded"}, {"req", req}};
                if (!err.empty()) m["error"] = err.substr(0, 300);
                else {
                    std::error_code e2;
                    Offer o{randomHex(12), "picture", file.stem().string(), file};
                    offers_[o.token] = o;
                    m["token"] = o.token;
                    m["size"] = uint64_t(fs::file_size(file, e2));
                }
                if (auto s2 = weak.lock()) send(*s2, m);
            });
        }).detach();
        return true;
    }
    if (t == "songOpen") {
        std::string error;
        const std::string named = str(msg, "name", 500);
        // The native app opens a .togeda in place (`dir`, its folder): that folder is the project's, wherever it is,
        // so exports, commits and sounds land beside the file it reads (Leo 2026-12-02, "fix and look for more").
        fs::path inPlace;
        if (const std::string in = str(msg, "dir", 4096); !in.empty()) {
            const fs::path dir(in);
            std::error_code ec;
            if (dir.is_absolute() && fs::is_directory(dir, ec) && !fs::is_symlink(fs::symlink_status(dir, ec)))
                for (const auto& e : fs::directory_iterator(dir, ec))
                    if (e.path().extension() == ".togeda" && e.path().filename().string()[0] != '.' && e.is_regular_file(ec)) {
                        inPlace = fs::weakly_canonical(dir, ec);
                        if (ec) inPlace = dir.lexically_normal();
                        break;
                    }
        }
        if (const std::string in = str(msg, "dir", 4096); !in.empty()) {
            const fs::path dir(in);
            std::error_code ec;
            if (dir.is_absolute() && fs::is_directory(dir, ec) && fs::is_regular_file(dir / (dir.filename().string() + ".togeda"), ec)) {
                const fs::path now = songs_->folder(project);
                const bool same = !now.empty() && fs::equivalent(songs_->songDir(project), dir, ec) && !ec;
                if (!same && songs_->projectAt(dir).empty()) {
                    now.empty() ? songs_->adopt(project, dir, named, true) : songs_->relink(project, dir, true);
                }
            }
        }
        // An alternative (Leo 2026-11-30, version control recs): kept in its song's folder, Alternatives/<name>/.
        const fs::path dir = songs_->open(project, str(msg, "name", 500), error, str(msg, "altOf", 100));
        if (dir.empty()) return fail("song-folder", error);
        // Sounds put in Audio Files by someone else (a project `togeda new` made, an agent's import): known by their
        // hash before the engine looks for them, else they play silent as "not in its folder yet". The native window
        // sends no songCheck, which did this for the web page.
        songs_->adoptAudio(project);
        if (const auto o = openSongs_.find(s.conn->id); o != openSongs_.end() && o->second.project != project) songEnd(s.conn->id);
        openSongs_[s.conn->id] = OpenSong{project, {}};
        // Opened in place: this page writes beside its file (exports, prints), even when another tab
        // opens a copy of the project from another folder later and the folder kept by id moves there.
        if (!inPlace.empty() && songs_->altOf(project).empty()) openSongs_[s.conn->id].dir = inPlace;
        // A page opening a project is the one in front (the window shows the tab it opens in).
        songFront_ = s.conn->id;
        const fs::path mine = openSongs_[s.conn->id].dir.empty() ? dir : openSongs_[s.conn->id].dir;
        if (platform_.songFolder) platform_.songFolder(mine.string());
        return send(s, {{"t", "song"}, {"req", req}, {"project", project}, {"folder", mine.string()}, {"have", songs_->have(project)},
                        {"locked", songs_->locked(project)}, {"altOf", songs_->altOf(project)}}),
               true;
    }
    return false;
}

// ---------- Files offered by token ----------
//
//   openRead {token, offset}   one piece of the file a token names (a picture, an export, a converted sound):
//                              openFile {offset, size, data}
// Only the window's own connection; only a file this app offered is ever read.

namespace {
// One piece of an offered file.
bool readOpenedChunk(const fs::path& file, uint64_t offset, std::vector<uint8_t>& out, uint64_t& size) {
    return readFileChunk(file, offset, kSongChunk, kMaxSongFile, out, size);
}
// A file the song's own Audio Files folder holds (directlyIn, above).
bool inAudioFiles(const fs::path& dir, const fs::path& file) { return directlyIn(dir, file); }
}  // namespace

bool Bridge::handleOpens(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "openRead") return false;
    Session& s = *sp;
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}, {"req", req}});
        return true;
    };
    if (options_.appOrigin.empty() || s.conn->origin != options_.appOrigin)
        return fail("unsupported", "Only the Togeda app opens project files.");
    const auto it = offers_.find(str(msg, "token", 64));
    if (it == offers_.end()) return fail("unknown", "That file isn't open any more. Open it again.");
    const fs::path file = it->second.file;
    const double offset = num(msg, "offset", 0);
    std::vector<uint8_t> data;
    uint64_t size = 0;
    if (offset < 0 || offset > double(kMaxSongFile) || !readOpenedChunk(file, uint64_t(offset), data, size))
        return fail("unreadable", "Togeda can't read that file.");
    return send(s, {{"t", "openFile"}, {"req", req}, {"offset", uint64_t(offset)}, {"size", size}, {"data", base64Encode(data)}}),
           true;
}

// ---------- Quick copies (cloud upload pick 5) ----------
//
//   songQuick {project, hash, offset}   one piece of the quick copy of a sound
//                                       in the song's Audio Files: songQuick
//                                       {offset, size, data}
// When a song goes online, the window uploads each file's quick copy (opus-v1,
// as media-jobs makes, 160 kbps stereo) before the originals, so collaborators
// hear the song in minutes. Made here the first time, on a thread of its own,
// and kept in quick/<hash>.opx in the data folder. Only the window's own
// connection; only a sound of the song's Audio Files (not a symbolic link).

namespace {
class QuickReader : public daw::media::Reader {
public:
    explicit QuickReader(std::FILE* f) : f_(f) {}
    size_t read(void* dst, size_t n) override { return std::fread(dst, 1, n, f_); }
    bool seek(int64_t off, int origin) override {
        return seekFile(f_, off, origin == 0 ? SEEK_SET : origin == 1 ? SEEK_CUR : SEEK_END);
    }
    int64_t tell() override { return tellFile(f_); }

private:
    std::FILE* f_;
};

// The sound's opus-v1 at `out` (written beside it, then moved in place); "" or why not.
std::string makeQuick(const fs::path& file, const fs::path& out) {
    std::FILE* f = openFile(file, "rb");
    if (!f) return "That audio file can't be read.";
    QuickReader reader(f);
    std::string error;
    auto dec = daw::media::Decoder::open(reader, error);
    if (!dec) {
        std::fclose(f);
        return "That audio file can't be read: " + error + ".";
    }
    const auto info = dec->info();
    daw::media::ProxyEncoder enc(info.rate, info.channels);
    if (!enc.ok()) {
        std::fclose(f);
        return "The quick copy couldn't be made.";
    }
    std::vector<float> buf(size_t(16384) * info.channels);
    for (size_t n; (n = dec->read(buf.data(), 16384)) > 0;) enc.add(buf.data(), n);
    std::fclose(f);
    const auto bytes = enc.finish();
    if (bytes.empty()) return "The quick copy couldn't be made.";
    std::error_code ec;
    fs::create_directories(out.parent_path(), ec);
    const fs::path tmp = out.string() + ".part";
    {
        std::ofstream o(tmp, std::ios::binary | std::ios::trunc);
        o.write(reinterpret_cast<const char*>(bytes.data()), std::streamsize(bytes.size()));
        o.close();  // buffered bytes reach the disk here: a failure shows only now
        if (!o) {
            fs::remove(tmp, ec);
            return "The quick copy couldn't be saved.";
        }
    }
    fs::rename(tmp, out, ec);
    if (ec) fs::remove(tmp, ec);
    return ec ? "The quick copy couldn't be saved." : "";
}
bool isHash(const std::string& h) {
    return h.size() == 64 && std::all_of(h.begin(), h.end(), [](char c) { return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'); });
}
}  // namespace

bool Bridge::handleQuick(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "songQuick") return false;
    Session& s = *sp;
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}, {"req", req}});
        return true;
    };
    if (!songs_ || options_.appOrigin.empty() || s.conn->origin != options_.appOrigin)
        return fail("unsupported", "Only the Togeda app makes quick copies.");
    const std::string project = str(msg, "project", 100), hash = str(msg, "hash", 64);
    if (!isHash(hash)) return fail("bad-request", "That isn't a file of the song.");
    if (songs_->locked(project)) return fail("locked", "The project is locked to this Mac.");
    const fs::path file = soundFile(project, hash);
    if (file.empty() || !inAudioFiles(file.parent_path(), file)) return fail("missing", "That audio file isn't in the song's folder.");
    const fs::path out = options_.dataDir / "quick" / (hash + ".opx");
    const double offset = num(msg, "offset", 0);
    std::error_code ec;
    if (fs::is_regular_file(out, ec)) {
        std::vector<uint8_t> data;
        uint64_t size = 0;
        if (offset < 0 || offset > double(kMaxSongFile) || !readOpenedChunk(out, uint64_t(offset), data, size))
            return fail("unreadable", "The quick copy can't be read.");
        return send(s, {{"t", "songQuick"}, {"req", req}, {"offset", uint64_t(offset)}, {"size", size}, {"data", base64Encode(data)}}),
               true;
    }
    if (offset != 0) return fail("unreadable", "The quick copy isn't there any more.");
    auto& waiting = quickWaiting_[hash];
    waiting.push_back({s.conn->id, req});
    if (waiting.size() > 1) return true;  // being made: it answers them all
    // The thread holds the dispatcher, never the bridge: onMain checks on the main thread that it still exists.
    auto onMain = onMain_;
    std::thread([this, onMain, file, out, hash] {
        const std::string error = makeQuick(file, out);
        onMain([this, out, hash, error] {
            const auto them = std::move(quickWaiting_[hash]);
            quickWaiting_.erase(hash);
            for (const auto& [conn, req] : them) {
                const auto it = sessions_.find(conn);
                if (it == sessions_.end()) continue;
                std::vector<uint8_t> data;
                uint64_t size = 0;
                if (!error.empty() || !readOpenedChunk(out, 0, data, size))
                    send(*it->second, {{"t", "error"}, {"code", "quick"}, {"for", "songQuick"}, {"req", req},
                                       {"message", error.empty() ? "The quick copy can't be read." : error}});
                else
                    send(*it->second, {{"t", "songQuick"}, {"req", req}, {"offset", 0}, {"size", size}, {"data", base64Encode(data)}});
            }
        });
    }).detach();
    return true;
}

// ---------- Exports made in the app (NativeExport.h; Leo 2026-11-30, "do 1 and 3 do more native") ----------
//
//   exportRun {project, snap (base64 ESN1 from Engine.prepareExport), sources: [[engine source id, sha256 or
//              render key]], renders (as nativeSong), start, end, tail, untilSilent, prints: [[engine track index
//              (-1 Main), render chain's track id]], bpm, num, den, passes: [{key, name, track, channels, measure,
//              gain, description}], heard, master, format (0 24-bit, 1 float, 2 16-bit), rate, bext, stampAt,
//              folder (stems: a folder of their own in Bounced Files), m4a (an AAC copy of the mix),
//              video (To Share: {picture: songPicture's token, name, first, count, fps, w, h, bitrate,
//                     tc?: {start, df, top, size}}; the mix goes into it, not into Bounced Files)}
//     -> exportStarted {req, job}, exportProgress {job, p} a few times a second, then
//        exportDone {job, error?, dir, files: [{key, name, token, channels, peakDb, overs, size}], tail, frames,
//                    loudness: {lufs, truePeak, lra, samplePeak}, missing: [sha256], m4a?: {name, token, size},
//                    video?: {name, token, size, overs}}
//   exportCancel {job}               stops it soon after: exportDone {error: "cancelled"}
//   exportNote {project, folder?, name, text}   a text file beside the export (Session info.txt)
//   exportReveal {token, folder?}               Show in Finder: the file written, or its folder
//   exportDiscard {tokens}                      deletes files it wrote that weren't kept (a clip warning's)
//
// The page loads the render chains (render:<n>:<track>) first, as for its own prints, and lets them go after
// exportDone. Only the Togeda window, into its project's Bounced Files; outboard gear stays on the page's path.

namespace {
// A file or folder name not taken in dir yet (nor in `taken`): "Name.wav", else "Name 2.wav", "Name 3.wav"...
// Any entry counts as taken, a dangling link too. "" when there is none up to 9999.
// A name as a case-insensitive disk (APFS, NTFS) compares it: "Bass.wav" and "bass.wav" are one file. ASCII only;
// other letters are left as they are.
std::string foldCase(std::string s) {
    for (auto& c : s) c = char(std::tolower(static_cast<unsigned char>(c)));
    return s;
}
// `name`, or "name 2", "name 3"... free in dir and not in `taken` (names already given out, as foldCase has them).
std::string freeName(const fs::path& dir, const std::string& name, const std::set<std::string>* taken = nullptr) {
    const fs::path n = fs::u8path(name);
    const std::string stem = n.has_extension() ? u8(n.stem()) : name, ext = n.has_extension() ? u8(n.extension()) : "";
    const auto used = [&](const std::string& o) {
        std::error_code ec;
        return fs::exists(fs::symlink_status(dir / fs::u8path(o), ec)) || (taken && taken->count(foldCase(o)));
    };
    std::string out = name;
    for (int k = 2; used(out); ++k) {
        if (k >= 10000) return "";
        out = stem + " " + std::to_string(k) + ext;
    }
    return out;
}
double finite(double v, double def) { return std::isfinite(v) ? v : def; }
// A placed cut list's stretches, as crates/cli/src/cut_list.rs segments: cut at every shot's start (on whole frames)
// and at the end; each keyed by what it draws (its shots, the layers over it, the music under those that follow it),
// so an export after a small edit renders only the stretches it changed. The files' sizes and times are added later.
json cutSegments(const json& plan) {
    const auto num = [](const json& o, const char* k, double d) { return o.is_object() && o.contains(k) && o[k].is_number() ? o[k].get<double>() : d; };
    const auto r6 = [](double x) { return std::round(x * 1e6) / 1e6; };
    const double fps = std::max(1.0, num(plan, "fps", 25)), fd = 1 / fps;
    const auto snap = [&](double t) { return std::round(t * fps) * fd; };
    const json none = json::array();
    const json& shots = plan.contains("shots") && plan["shots"].is_array() ? plan["shots"] : none;
    const json& layers = plan.contains("layers") && plan["layers"].is_array() ? plan["layers"] : none;
    const json env = plan.contains("env") && plan["env"].is_object() ? plan["env"] : json::object();
    const double len = snap(num(plan, "dur", 0));
    std::set<double> cuts{0.0, len};
    for (const json& p : shots)
        if (const double t = snap(num(p, "start", 0)); t <= len) cuts.insert(t);
    const std::vector<double> bounds(cuts.begin(), cuts.end());
    json out = json::array();
    for (size_t j = 0; j + 1 < bounds.size(); ++j) {
        const double from = bounds[j], to = bounds[j + 1];
        if (to - from < fd / 2) continue;
        json in = json::array(), over = json::array(), envs = json::array();
        for (const json& p : shots)
            if (num(p, "start", 0) < to && num(p, "end", 0) > from) in.push_back(p);
        std::set<std::string> by;
        for (const json& l : layers)
            if (num(l, "from", 0) < to && num(l, "to", 0) > from) {
                over.push_back(l);
                if (l.contains("follow") && l["follow"].is_array())
                    for (const json& f : l["follow"])
                        if (f.is_object() && f.contains("by") && f["by"].is_string()) by.insert(f["by"].get<std::string>());
            }
        for (const std::string& k : by) {
            if (!env.contains(k) || !env[k].is_object()) continue;
            const json& e = env[k];
            const double rate = num(e, "rate", 30);
            const json v = e.contains("v") && e["v"].is_array() ? e["v"] : json::array();
            const long a = std::max(0L, long(std::floor(from * rate))), b = std::min(long(v.size()), long(std::ceil(to * rate)) + 1);
            json part = json::array();
            for (long i = a; i < b; ++i) part.push_back(v[size_t(i)]);
            envs.push_back({k, rate, part});
        }
        const json what = {{"v", 1}, {"w", num(plan, "w", 1920)}, {"h", num(plan, "h", 1080)}, {"fps", fps}, {"from", r6(from)}, {"to", r6(to)},
                           {"shots", in}, {"layers", over}, {"envs", envs}};
        out.push_back({{"from", r6(from)}, {"to", r6(to)}, {"key", sha256Hex(what.dump()).substr(0, 32)}});
    }
    return out;
}
}  // namespace

bool Bridge::handleExport(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "exportRun" && t != "exportCancel" && t != "exportNote" && t != "exportReveal" && t != "exportDiscard" && t != "processRun" &&
        t != "pictureRead" && t != "analyze" && t != "audioConvert" && t != "voiceStart" && t != "voiceLevel" && t != "voiceStop")
        return false;
    Session& s = *sp;
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}, {"req", req}});
        return true;
    };
    if (!songs_ || options_.appOrigin.empty() || s.conn->origin != options_.appOrigin)
        return fail("unsupported", "Only the Togeda app exports into a project's folder.");
    if (t == "exportCancel") {
        const auto it = exports_.find(int(whole(msg, "job", 0, 0, 1 << 30)));
        if (it != exports_.end() && it->second.conn == s.conn->id) it->second.cancel->store(true);
        return true;
    }
    // Files an export wrote that the person didn't keep (they'd clip, and Turn Down makes them again): gone, and
    // a stems folder with them when nothing else is left in it.
    if (t == "exportDiscard") {
        if (msg.contains("tokens") && msg["tokens"].is_array())
            for (const auto& tok : msg["tokens"]) {
                if (!tok.is_string()) continue;
                const auto it = offers_.find(tok.get<std::string>());
                if (it == offers_.end() || (it->second.kind != "bounce" && it->second.kind != "temp")) continue;
                std::error_code ec;
                const fs::path file = it->second.file, dir = file.parent_path();
                const bool temp = it->second.kind == "temp";
                offers_.erase(it);
                if (temp) {  // a picture read's fingerprints, read by now: its folder in export-tmp goes too
                    fs::remove_all(dir, ec);
                    continue;
                }
                if (!fs::is_regular_file(fs::symlink_status(file, ec))) continue;
                fs::remove(file, ec);
                if (dir.filename() != "Bounced Files") {
                    fs::remove(dir / "Session info.txt", ec);
                    if (fs::is_empty(dir, ec) && !ec) fs::remove(dir, ec);
                }
            }
        return true;
    }
    // Show in Finder: a file this app's export wrote (its token), or with `folder` the folder it's in.
    if (t == "exportReveal") {
        const auto it = offers_.find(str(msg, "token", 64));
        if (it == offers_.end() || it->second.kind != "bounce") return fail("unknown", "That file isn't there any more.");
        if (platform_.reveal) platform_.reveal(u8(flag(msg, "folder") ? it->second.file.parent_path() : it->second.file));
        return true;
    }
    // Voice notes recorded by the app (rec 16), any project, one at a time:
    //   voiceStart {} -> voiceStarted, or an error (no microphone, not allowed, already recording)
    //   voiceLevel {} -> voiceLevel {level 0..1, secs}
    //   voiceStop {keep} -> voiceStopped {token? (openRead, then exportDiscard), secs}: keep false throws it away
    if (t == "voiceStart" || t == "voiceLevel" || t == "voiceStop") {
        if (!platform_.voiceStart || !platform_.voiceLevel || !platform_.voiceStop) return fail("unsupported", "This version of the app can't record voice notes.");
        if (t == "voiceStart") {
            if (!voiceFile_.empty()) {
                if (voiceConn_ != s.conn->id) return fail("busy", "Another window is recording a voice note.");
                platform_.voiceStop();  // this window's last one, never stopped: thrown away
                std::error_code ec;
                fs::remove_all(voiceFile_.parent_path(), ec);
            }
            const fs::path dir = options_.dataDir / "export-tmp" / ("voice" + std::to_string(nextExport_++));
            std::error_code ec;
            fs::remove_all(dir, ec);
            fs::create_directories(dir, ec);
            voiceFile_ = dir / "voice.m4a";
            voiceConn_ = s.conn->id;
            const int conn = s.conn->id;
            platform_.voiceStart(u8(voiceFile_), std::clamp(finite(num(msg, "most", 60), 60), 1.0, 600.0), [this, conn, req, dir](std::string why) {
                const auto it = sessions_.find(conn);
                if (!why.empty()) {
                    if (voiceFile_.parent_path() == dir) voiceFile_.clear();
                    std::error_code e2;
                    fs::remove_all(dir, e2);
                    if (it != sessions_.end()) send(*it->second, {{"t", "error"}, {"code", "voice"}, {"for", "voiceStart"}, {"message", why}, {"req", req}});
                    return;
                }
                if (it != sessions_.end()) send(*it->second, {{"t", "voiceStarted"}, {"req", req}});
            });
            return true;
        }
        if (voiceFile_.empty() || voiceConn_ != s.conn->id) return fail("unknown", "Nothing is recording.");
        if (t == "voiceLevel") {
            const auto [level, secs] = platform_.voiceLevel();
            return send(s, {{"t", "voiceLevel"}, {"req", req}, {"level", std::clamp(double(level), 0.0, 1.0)}, {"secs", std::max(0.0, secs)}}), true;
        }
        const double secs = platform_.voiceStop();
        const fs::path file = voiceFile_;
        voiceFile_.clear();
        std::error_code ec;
        json m = {{"t", "voiceStopped"}, {"req", req}, {"secs", std::max(0.0, secs)}};
        if (flag(msg, "keep") && secs > 0 && fs::is_regular_file(fs::symlink_status(file, ec))) {
            Offer o{randomHex(12), "temp", u8(file.filename()), file};  // exportDiscard removes its folder
            offers_[o.token] = o;
            m["token"] = o.token;
            m["size"] = uint64_t(fs::file_size(file, ec));
        } else {
            fs::remove_all(file.parent_path(), ec);
        }
        return send(s, m), true;
    }
    const std::string project = str(msg, "project", 100), folder = str(msg, "folder", 200);
    const fs::path song = songFolderOf(s.conn->id, project);
    if (song.empty()) return fail("song-folder", "The project has no folder on this Mac yet.");
    if (!folder.empty() && !plainName(folder)) return fail("bad-request", "That folder name can't be used.");
    const fs::path bounced = song / "Bounced Files";
    if (t == "exportNote") {
        const std::string name = str(msg, "name", 200), text = str(msg, "text", 1u << 20);
        if (!plainName(name)) return fail("bad-request", "That file name can't be used.");
        std::error_code ec;
        const fs::path dir = folder.empty() ? bounced : bounced / fs::u8path(folder);
        if (!unlinked(song, dir / fs::u8path(name))) return fail("write", "Bounced Files is a link to somewhere else.");
        fs::create_directories(dir, ec);
        std::ofstream f(dir / fs::u8path(name), std::ios::binary | std::ios::trunc);
        f << text;
        f.close();  // a flush that fails shows here
        if (!f) return fail("write", "Couldn't write " + name + ".");
        return send(s, {{"t", "exportNoted"}, {"req", req}}), true;
    }
    if (t == "pictureRead") return pictureRead(sp, msg, req, project);
    // A file the page can't decode, converted with Apple's decoders (rec 9), sent a piece at a time:
    //   audioConvert {project, job (0 first), name, offset, size, data} -> audioConverted {job}, and after the last
    //   piece audioConverted {job, token, size}: a 24-bit FLAC read with openRead, then exportDiscard. An error
    //   "unreadable" when Apple's decoders can't read it either.
    if (t == "audioConvert") {
        if (!platform_.decodeAudio) return fail("unsupported", "This version of the app can't convert audio.");
        std::vector<uint8_t> data;
        const auto d = msg.find("data");
        if (d == msg.end() || !d->is_string() || d->get_ref<const std::string&>().size() > kSongChunk / 3 * 4 + 8 || !base64Decode(d->get<std::string>(), data))
            return fail("bad-request", "A piece of the file is missing.");
        const uint64_t size = uint64_t(whole(msg, "size", 0, 0, 2000000000));
        const uint64_t offset = uint64_t(whole(msg, "offset", 0, 0, 2000000000));
        int job = int(whole(msg, "job", 0, 0, 1 << 30));
        if (job == 0) {
            if (offset != 0 || size == 0) return fail("bad-request", "The file has to start at its beginning.");
            for (auto it = converts_.begin(); it != converts_.end();)  // an earlier one this window gave up on
                if (it->second.conn == s.conn->id) {
                    std::error_code e2;
                    fs::remove_all(it->second.dir, e2);
                    it = converts_.erase(it);
                } else {
                    ++it;
                }
            job = nextExport_++;
            std::string ext;
            for (char c : u8(fs::u8path(str(msg, "name", 200)).extension()))
                if (std::isalnum(uint8_t(c)) && ext.size() < 8) ext += char(std::tolower(uint8_t(c)));
            Convert c;
            c.conn = s.conn->id;
            c.dir = options_.dataDir / "export-tmp" / ("convert" + std::to_string(job));
            c.file = c.dir / ("in." + (ext.empty() ? std::string("audio") : ext));
            c.size = size;
            std::error_code ec;
            fs::remove_all(c.dir, ec);
            fs::create_directories(c.dir, ec);
            if (ec) return fail("write", "Couldn't make room for the file.");
            converts_[job] = c;
        }
        const auto it = converts_.find(job);
        if (it == converts_.end() || it->second.conn != s.conn->id || offset != it->second.got || it->second.got + data.size() > it->second.size)
            return fail("bad-request", "That piece doesn't follow the last one.");
        {
            std::ofstream f(it->second.file, std::ios::binary | std::ios::app);
            f.write(reinterpret_cast<const char*>(data.data()), std::streamsize(data.size()));
            f.close();
            if (!f) {
                std::error_code ec;
                fs::remove_all(it->second.dir, ec);
                converts_.erase(it);
                return fail("write", "Couldn't keep the file. Is the disk full?");
            }
        }
        it->second.got += data.size();
        if (it->second.got < it->second.size) return send(s, {{"t", "audioConverted"}, {"req", req}, {"job", job}}), true;
        const Convert c = it->second;
        converts_.erase(it);
        const int conn = s.conn->id;
        std::thread([this, onMain = onMain_, conn, req, job, c, decodeAudio = platform_.decodeAudio] {
            audio_priority::userInitiated();
            std::vector<float> pcm;
            int rate = 0, channels = 0;
            std::string why = decodeAudio(u8(c.file), pcm, rate, channels);
            const fs::path out = c.dir / "converted.flac";
            if (why.empty() && (channels < 1 || channels > 8 || rate < 8000 || rate > 384000 || pcm.empty())) why = "it has no sound Togeda can use";
            if (why.empty()) {
                daw::media::FlacEncoder enc{uint32_t(rate), uint32_t(channels)};
                std::string error;
                std::vector<uint8_t> flac;
                if (enc.add(pcm.data(), pcm.size() / size_t(channels))) flac = enc.finish(error);
                pcm = {};
                std::ofstream f(out, std::ios::binary | std::ios::trunc);
                if (flac.empty()) why = error.empty() ? "it couldn't be converted" : error;
                else if (!f.write(reinterpret_cast<const char*>(flac.data()), std::streamsize(flac.size()))) why = "the disk is full";
            }
            std::error_code ec;
            fs::remove(c.file, ec);
            onMain([this, conn, req, job, c, out, why] {
                std::error_code e2;
                json m;
                if (!why.empty()) {
                    fs::remove_all(c.dir, e2);
                    m = {{"t", "error"}, {"code", "unreadable"}, {"for", "audioConvert"}, {"message", "Togeda can't read that file: " + why + "."}, {"req", req}};
                } else {
                    Offer o{randomHex(12), "temp", u8(out.filename()), out};  // exportDiscard removes its folder
                    offers_[o.token] = o;
                    m = {{"t", "audioConverted"}, {"req", req}, {"job", job}, {"token", o.token}, {"size", uint64_t(fs::file_size(out, e2))}};
                }
                if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, m);
            });
        }).detach();
        return true;
    }
    // Audio analysis of a file in the project's Audio Files (Analyze.h, rec 11), beside anything else:
    //   analyze {project, hash, what: "beats" | "hits" | "levels", ch?}
    //     -> analyzed {frames, at?: [frames], bpm?, downbeat?, confidence?, levels?: base64 float32}, or an error
    //        ("missing": not in the folder yet, the page finds it itself)
    if (t == "analyze") {
        const std::string what = str(msg, "what", 10), hash = str(msg, "hash", 64);
        if (what != "beats" && what != "hits" && what != "levels") return fail("bad-request", "Unknown analysis.");
        fs::path file = hash.size() == 64 ? soundFile(project, hash) : fs::path();
        if (!file.empty() && !inAudioFiles(file.parent_path(), file)) file.clear();  // a link out: as if missing
        if (file.empty()) return fail("missing", "That audio file isn't in the project's folder yet.");
        const int ch = int(whole(msg, "ch", -1, -1, 64));
        const int conn = s.conn->id;
        std::thread([this, onMain = onMain_, conn, req, file, what, ch] {
            audio_priority::userInitiated();  // the person waits for it, but it never takes time from sound
            const AnalyzeOut out = analyzeFile(file, what, ch);
            json m = {{"t", "analyzed"}, {"req", req}, {"frames", out.frames}};
            if (!out.error.empty()) m = {{"t", "error"}, {"code", "unreadable"}, {"for", "analyze"}, {"message", out.error}, {"req", req}};
            else if (what == "levels")
                m["levels"] = base64Encode(reinterpret_cast<const uint8_t*>(out.levels.data()), out.levels.size() * sizeof(float));
            else {
                m["at"] = out.at;
                if (what == "beats") m["bpm"] = out.bpm, m["downbeat"] = out.downbeat, m["confidence"] = out.confidence;
            }
            onMain([this, conn, m] {
                if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, m);
            });
        }).detach();
        return true;
    }
    // `to` "audio": Commit Track and Consolidate, into the project's Audio Files as its own sounds; "measure":
    // Measure Loudness, the mix measured and nothing written.
    const bool toAudio = t == "exportRun" && str(msg, "to", 10) == "audio", measureOnly = str(msg, "to", 10) == "measure";
    {
        // One export at a time; prints into Audio Files (several tracks committed at once) run beside each other.
        int audio = 0;
        bool other = false;
        for (const auto& [id, e] : exports_) {
            if (e.read) continue;
            if (e.audio) audio++;
            else other = true;
        }
        if (other || (audio && !toAudio) || audio >= kAudioAtOnce)
            return fail("busy", "An export is still running. Try again when it's done.");
    }
    if (t == "processRun") return processRun(sp, msg, req, project);
    auto job = std::make_shared<ExportJob>();
    if (!base64Decode(str(msg, "snap", 64u << 20), job->snapshot) || job->snapshot.empty())
        return fail("native", "The project didn't arrive whole.");
    const auto renders = warpRenders(msg);
    // Only the files the export's clips play (the page's engine holds others too).
    std::set<int> used;
    {
        daw::Snapshot snap;
        if (!daw::readSnapshot(job->snapshot.data(), job->snapshot.size(), snap)) return fail("native", "The project didn't arrive whole.");
        for (const auto& c : snap.clips) used.insert(c.source);
    }
    std::vector<std::string> missing;
    if (msg.contains("sources") && msg["sources"].is_array())
        for (const auto& e : msg["sources"]) {
            if (!e.is_array() || e.size() != 2 || !e[0].is_number_integer() || !e[1].is_string()) continue;
            const int64_t id = e[0].get<int64_t>();
            const std::string key = e[1].get<std::string>();
            if (id < 0 || id >= 4096 || !used.count(int(id))) continue;
            ExportJob::Source src;
            src.id = int(id);
            const auto r = renders.find(key);
            if (r != renders.end()) {
                src.hash = r->second.blob;
                src.warp = true;
                src.map = r->second.map;
                src.settings = r->second.settings;
            } else if (key.size() == 64) {
                src.hash = key;
            } else {
                continue;
            }
            src.file = soundFile(project, src.hash);
            if (!src.file.empty() && !inAudioFiles(src.file.parent_path(), src.file)) src.file.clear();  // a link out: as if missing
            if (src.file.empty() && std::find(missing.begin(), missing.end(), src.hash) == missing.end()) missing.push_back(src.hash);
            job->sources.push_back(std::move(src));
        }
    // A file not copied into the folder yet: the page's own export has it (it says so, and goes on in the page).
    if (!missing.empty())
        return send(s, {{"t", "exportDone"}, {"req", req}, {"job", 0}, {"error", "missing"}, {"missing", missing}, {"files", json::array()}}), true;
    job->untilSilent = flag(msg, "untilSilent");
    job->bpm = std::clamp(finite(num(msg, "bpm", 120), 120), 1.0, 999.0);
    job->sigNum = int(whole(msg, "num", 4, 1, 64));
    job->sigDen = int(whole(msg, "den", 4, 1, 64));
    job->heard = flag(msg, "heard");
    job->masterGain = float(std::clamp(finite(num(msg, "master", 1), 1), 0.0, 16.0));
    job->format = int(whole(msg, "format", 0, 0, 2));
    // The snapshot's frames and the chains are at the engine's rate (the window says which, else the engine's now);
    // the files at the rate asked for, converted when it differs.
    {
        const double er = num(msg, "engineRate", native_ ? native_->rate() : NativeEngine::kDefaultRate);
        job->engineRate = NativeEngine::validRate(er) ? int(er) : NativeEngine::kDefaultRate;
        const double r = num(msg, "rate", job->engineRate);
        job->rate = NativeEngine::validRate(r) ? int(r) : job->engineRate;
    }
    // Range and tail come in timeline frames at 48 kHz (the page's and the editor's export bodies); the engine plays
    // them at its own rate.
    {
        const auto at = [&](const char* k, int64_t hi) {
            return int64_t(std::llround(double(whole(msg, k, 0, 0, hi)) * job->engineRate / 48000.0));
        };
        job->start = at("start", kMaxFrames53 / 2);
        job->end = at("end", kMaxFrames53 / 2);
        job->tail = at("tail", 60 * 48000);
    }
    job->bext = flag(msg, "bext");
    job->stampAt = std::max(0.0, finite(num(msg, "stampAt", 0), 0));
    if (msg.contains("acid") && msg["acid"].is_object()) {  // the one tempo over the range (deeper recs 12)
        const auto& a = msg["acid"];
        job->acidBpm = std::clamp(finite(num(a, "bpm", 0), 0), 0.0, 999.0);
        job->acidNum = int(whole(a, "num", 4, 1, 64));
        job->acidDen = int(whole(a, "den", 4, 1, 64));
    }
    job->tempoNote = str(msg, "tempoNote", 200);
    if (msg.contains("prints") && msg["prints"].is_array())
        for (const auto& e : msg["prints"]) {
            // [index, chain, key?]: the key keeps the print in the shared print cache (rec 12, printCacheDir).
            if (!e.is_array() || e.size() < 2 || e.size() > 3 || !e[0].is_number_integer() || !e[1].is_string()) return fail("bad-request", "A print is missing.");
            const std::string key = e.size() == 3 && e[2].is_string() && e[2].get<std::string>().size() == 64 ? e[2].get<std::string>() : "";
            const int64_t index = e[0].get<int64_t>();
            const std::string track = e[1].get<std::string>();
            const auto it = s.tracks.find(track);
            if (index < -1 || index >= daw::kMaxTracks || track.rfind("render:", 0) != 0 || it == s.tracks.end() || !it->second.chain)
                return fail("bad-request", "A plug-in chain to print isn't loaded.");
            if (!it->second.creating.empty()) return fail("plugins", "The plug-ins to print aren't all loaded yet. Try again in a moment.");
            if (!it->second.errors.empty())
                return fail("plugins", "A plug-in to print didn't load (" + it->second.errors.begin()->second + "). Reload it or turn it off.");
            // The print plays the snapshot's frames: a copy loaded at another rate would sound at the wrong speed.
            if (int(std::lround(it->second.chain->rate())) != job->engineRate)
                return fail("plugins", "The plug-ins to print were loaded at another Engine Rate. Export again.");
            for (const auto& slot : it->second.chain->slots()) {
                if (dynamic_cast<HardwareControl*>(slot->plugin.get())) return fail("gear", "Outboard gear prints only in real time, which the Togeda app can't do yet.");
                if (!slot->bypass.load(std::memory_order_acquire) && slot->stopped.load(std::memory_order_acquire)) return fail("plugins", slot->name + " stopped working.");
            }
            // No key from the editor: the chain's own, from what it was loaded with (the cache adds what goes in).
            job->prints.push_back({int(index), it->second.chain, key.empty() ? chainPrintKey(it->second.spec) : key});
        }
    if (msg.contains("passes") && msg["passes"].is_array())
        for (const auto& p : msg["passes"]) {
            if (!p.is_object() || job->passes.size() >= 512) continue;
            ExportJob::Pass pass;
            pass.key = str(p, "key", 100);
            pass.name = str(p, "name", 250);
            pass.track = int(whole(p, "track", -1, -1, daw::kMaxTracks - 1));
            pass.channels = int(whole(p, "channels", 2, 0, 2));
            pass.measure = flag(p, "measure");
            pass.gain = float(std::clamp(finite(num(p, "gain", 1), 1), 0.0, 16.0));
            pass.description = str(p, "description", 256);
            const fs::path n = fs::u8path(pass.name);
            if (!plainName(pass.name) || n.extension() != ".wav") return fail("bad-request", "That file name can't be used.");
            job->passes.push_back(std::move(pass));
        }
    if (job->passes.empty() || job->end <= job->start) return fail("bad-request", "There is no audio to export.");
    std::error_code ec;
    job->cache = printCacheDir();
    if (measureOnly) {
        job->passes.resize(1);  // the mix
        job->passes[0].measure = true;
        job->passes[0].channels = 2;
    } else if (!toAudio) {
        if (!unlinked(song, bounced)) return fail("write", "Bounced Files is a link to somewhere else.");
        fs::create_directories(bounced, ec);
        // Stems go in a folder of their own; one file, straight into Bounced Files. Nothing already there is replaced.
        const std::string into = folder.empty() ? "" : freeName(bounced, folder);
        if (!folder.empty() && into.empty()) return fail("write", "Bounced Files has no free name for " + folder + ".");
        job->dir = folder.empty() ? bounced : bounced / fs::u8path(into);
    }
    const bool m4a = flag(msg, "m4a") && platform_.m4a && !toAudio && !measureOnly;
    // To Share (ShareVideo.h): the mix, 32-bit float with no stamp, goes into the .mp4 and then away.
    std::shared_ptr<ShareVideoJob> video;
    if (msg.contains("video") && msg["video"].is_object()) {
        const json& v = msg["video"];
        const bool cut = v.contains("cut") && v["cut"].is_object();
        if (cut ? !platform_.cutVideo : !platform_.shareVideo) return fail("unsupported", "This version of the app can't make videos.");
        const std::string name = str(v, "name", 250);
        if (!plainName(name) || fs::u8path(name).extension() != (cut ? ".mov" : ".mp4")) return fail("bad-request", "That file name can't be used.");
        video = std::make_shared<ShareVideoJob>();
        if (cut) {
            // The page names each file by its plain name; here they become the project's Picture files. The stretches'
            // keys take in each file's size and time, so a file replaced in Picture renders again.
            json plan = v["cut"].value("plan", json::object());
            json segs = v["cut"].value("segments", json::array());
            const fs::path pic = song / "Picture";
            // The native editor sends the cut list's own text: the app places it (cutListPlan) and cuts it into stretches.
            if (v["cut"].contains("list")) {
                if (!platform_.cutListPlan) return fail("unsupported", "This version of the app can't make videos of a cut list.");
                const std::string list = v["cut"]["list"].is_string() ? v["cut"]["list"].get<std::string>() : "";
                std::string made;
                if (std::string why = platform_.cutListPlan(list, u8(pic), made); !why.empty()) return fail("bad-request", "The cut list can't be read: " + why + ".");
                plan = json::parse(made, nullptr, false);
                if (!plan.is_object()) return fail("bad-request", "The cut list can't be read.");
                segs = cutSegments(plan);
            }
            if (!plan.is_object() || !segs.is_array() || segs.empty() || segs.size() > 100000) return fail("bad-request", "The cut list is empty.");
            std::string stamp, missingFile;
            const std::string inPic = u8(pic) + "/";
            const auto place = [&](json& o) {
                if (!o.is_object() || !o.contains("path")) return;
                std::string n = o["path"].is_string() ? o["path"].get<std::string>() : "";
                // A plan the app placed has full paths in Picture already.
                if (n.rfind(inPic, 0) == 0) n = n.substr(inPic.size());
                const fs::path f = pic / fs::u8path(n);
                std::error_code e2;
                if (!plainName(n) || !fs::is_regular_file(f, e2) || !unlinked(song, f)) { missingFile = n; return; }
                stamp += n + ":" + std::to_string(fs::file_size(f, e2)) + ":" +
                         std::to_string((long long)fs::last_write_time(f, e2).time_since_epoch().count()) + ";";
                o["path"] = u8(f);
            };
            for (auto* list : {&plan["shots"], &plan["layers"]})
                if (list->is_array())
                    for (json& o : *list) {
                        place(o);
                        if (o.contains("fx") && o["fx"].is_array())
                            for (json& f : o["fx"]) place(f);
                    }
            if (!missingFile.empty()) return fail("unknown", missingFile + " isn't in the project's Picture folder.");
            json keyed = json::array();
            for (const json& g : segs) {
                const std::string k = g.is_object() ? g.value("key", std::string()) : "";
                if (k.empty() || k.size() > 64) return fail("bad-request", "A stretch of the cut has no key.");
                keyed.push_back({{"from", g.value("from", 0.0)}, {"to", g.value("to", 0.0)}, {"key", sha256Hex(k + "|" + stamp).substr(0, 32)}});
            }
            if (!unlinked(song, pic)) return fail("write", "Picture is a link to somewhere else.");
            video->cutPlan = plan.dump();
            video->cutSegments = keyed.dump();
            video->cutCache = u8(pic / "Render Cache");
        } else {
            const auto pic = offers_.find(str(v, "picture", 64));
            if (pic == offers_.end() || pic->second.kind != "picture") return fail("unknown", "The picture isn't in the project's folder.");
            video->picture = u8(pic->second.file);
        }
        const std::string free = freeName(bounced, name);
        if (free.empty()) return fail("write", "Bounced Files has no free name for " + name + ".");
        video->out = u8(bounced / fs::u8path(free));
        video->first = whole(v, "first", 0, 0, kMaxFrames53);
        video->count = whole(v, "count", 0, 0, 24 * 3600 * 120);
        video->fps = std::clamp(finite(num(v, "fps", 24), 24), 1.0, 240.0);
        video->w = int(whole(v, "w", 1920, 16, 8192)) & ~1;
        video->h = int(whole(v, "h", 1080, 16, 8192)) & ~1;
        video->bitrate = int(whole(v, "bitrate", 8000000, 100000, 200000000));
        if (v.contains("tc") && v["tc"].is_object()) {
            const json& tc = v["tc"];
            video->burn = true;
            video->tcStart = whole(tc, "start", 0, 0, kMaxFrames53);
            video->df = flag(tc, "df");
            video->top = flag(tc, "top");
            video->size = int(whole(tc, "size", 1, 0, 2));
        }
        if (video->count <= 0) return fail("bad-request", "The stretch of picture is empty.");
        if (toAudio || measureOnly) return fail("bad-request", "A video doesn't go into Audio Files.");
        job->format = 1, job->rate = 48000, job->bext = false, job->tail = 0;  // the video's sound is 48 kHz (ShareVideo)
        job->passes.resize(1);
        job->passes[0].key = "mix";
        job->passes[0].name = "mix.wav";
        job->passes[0].measure = true;
        job->passes[0].channels = 2;
    }

    const int id = nextExport_++;
    if (video || toAudio) {  // made aside, then moved where it goes
        job->dir = options_.dataDir / "export-tmp" / std::to_string(id);
        fs::remove_all(job->dir, ec);
    }
    if (!measureOnly) {  // Each pass its own file: nothing already there is replaced, and two passes never share a name,
        // not even one that differs only in case ("Bass" and "bass" are one file on a Mac's disk).
        std::set<std::string> taken;
        for (auto& p : job->passes) {
            p.name = freeName(job->dir, p.name, &taken);
            if (p.name.empty()) return fail("write", "Bounced Files has no free name for the export.");
            taken.insert(foldCase(p.name));
        }
    }
    // What would fail, said before it starts (recs 14): a plug-in, the folder, the room on the disk.
    if (std::string why = exportPreflight(*job); !why.empty()) {
        fs::remove_all(options_.dataDir / "export-tmp" / std::to_string(id), ec);
        why[0] = char(std::toupper(static_cast<unsigned char>(why[0])));
        return fail("preflight", why + ".");
    }
    auto cancel = std::make_shared<std::atomic<bool>>(false);
    exports_[id] = {s.conn->id, cancel, false, toAudio};
    send(s, {{"t", "exportStarted"}, {"req", req}, {"job", id}, {"dir", u8(job->dir)}});
    auto onMain = onMain_;
    const int conn = s.conn->id;
    auto toM4a = platform_.m4a;
    auto toVideo = video && !video->cutPlan.empty() ? platform_.cutVideo : platform_.shareVideo;
    std::thread([this, onMain, job, cancel, id, conn, m4a, toM4a, video, toVideo, toAudio, measureOnly, project]() mutable {
        auto last = std::make_shared<std::atomic<double>>(0);
        const auto progress = [&, last](double p) {
            const double now = double(nowMs());
            if (now - last->load() < 250 && p < 1) return;
            last->store(now);
            onMain([this, conn, id, p] {
                if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, {{"t", "exportProgress"}, {"job", id}, {"p", p}});
            });
        };
        // With a video the sound is the first fifth of the work.
        ExportOut out = runExport(*job, [&](double p) { progress(video ? p * 0.2 : p); }, *cancel);
        // The tail in 48 kHz frames, as the body's (the files' frames are at their own rate).
        const double tail48 = std::round(double(out.tail) * 48000.0 / double(job->engineRate));
        json done = {{"t", "exportDone"}, {"job", id}, {"dir", u8(job->dir)}, {"tail", tail48}, {"frames", out.frames}};
        const auto dbJson = [](double v) { return std::isfinite(v) ? json(v) : json(nullptr); };  // -inf: null
        if (!out.error.empty()) {
            done["error"] = out.error;
            if (!out.missing.empty()) done["missing"] = out.missing;
        }
        json files = json::array();
        for (const auto& f : out.files) {
            files.push_back({{"key", f.key}, {"name", f.name}, {"path", u8(f.path)}, {"channels", f.channels},
                             {"peakDb", dbJson(f.peakDb)}, {"overs", f.overs}, {"size", f.size}});
            if (toAudio && out.error.empty()) {
                files.back()["hash"] = sha256File(f.path, cancel.get());
                // Its waveform, so the window takes the file without reading it back (rec 1).
                if (const auto pk = peaksOf(f.path); !pk.empty()) files.back()["peaks"] = base64Encode(pk);
            }
        }
        done["files"] = measureOnly ? json::array() : files;  // measured only: no file was written
        done["loudness"] = {{"lufs", dbJson(out.lufs)}, {"truePeak", dbJson(out.truePeak)}, {"lra", out.lra}, {"samplePeak", dbJson(out.samplePeak)}};
        if (video) {
            if (out.error.empty() && !out.files.empty()) {
                video->wav = u8(out.files[0].path);
                const std::string why = toVideo(*video, [&](double p) { progress(0.2 + 0.8 * std::clamp(p, 0.0, 1.0)); }, *cancel);
                std::error_code ec;
                if (why.empty() && cancel->load()) {  // canceled while the movie was finished
                    fs::remove(fs::u8path(video->out), ec);
                    done["error"] = "cancelled";
                } else if (why.empty()) {
                    const fs::path to = fs::u8path(video->out);
                    done["video"] = {{"name", u8(to.filename())}, {"path", video->out}, {"size", uint64_t(fs::file_size(to, ec))}, {"overs", out.files[0].overs}};
                } else {
                    done["error"] = why;
                }
            }
            done["files"] = json::array();  // the mix went into the video
            std::error_code ec;
            fs::remove_all(job->dir, ec);
        }
        // The mix's AAC copy beside it (Apple's encoder on a Mac).
        if (out.error.empty() && m4a && toM4a && !video)
            for (const auto& f : out.files)
                if (f.key == "mix") {
                    const std::string free = freeName(f.path.parent_path(), u8(f.path.stem()) + ".m4a");
                    const fs::path to = f.path.parent_path() / fs::u8path(free);
                    const std::string why = cancel->load() ? "cancelled" : free.empty() ? "no free name" : toM4a(u8(f.path), u8(to));
                    std::error_code ec;
                    if (why.empty()) done["m4a"] = {{"name", u8(to.filename())}, {"path", u8(to)}, {"size", uint64_t(fs::file_size(to, ec))}};
                    else done["m4aError"] = why;
                }
        onMain([this, conn, id, done, toAudio, project, cancel, job = std::move(job)]() mutable {
            exports_.erase(id);
            if (!done.contains("error") && cancel->load()) {  // a Cancel (or a closed window) after the render: nothing is kept
                done["error"] = "cancelled";
                std::error_code ec;
                if (!toAudio) {
                    for (const auto& f : done["files"])
                        if (f.contains("path")) fs::remove(fs::u8path(f["path"].get<std::string>()), ec);
                    if (done.contains("m4a")) fs::remove(fs::u8path(done["m4a"]["path"].get<std::string>()), ec);
                    if (done.contains("video")) fs::remove(fs::u8path(done["video"]["path"].get<std::string>()), ec);
                    if (job->dir.filename() != "Bounced Files") fs::remove(job->dir, ec);  // a stems folder, now empty
                }
                done.erase("m4a");
                done.erase("video");
                done["files"] = json::array();
            }
            if (toAudio) {
                if (!done.contains("error"))
                    for (auto& f : done["files"]) {
                        std::string error;
                        const fs::path at = songs_ ? songs_->placeAudio(project, fs::u8path(f["path"].get<std::string>()), f.value("hash", ""),
                                                                        f["name"].get<std::string>(), error)
                                                   : fs::path();
                        if (at.empty()) {
                            done["error"] = error.empty() ? "the project's folder is closed" : error;
                            break;
                        }
                        f["path"] = u8(at);
                        f["name"] = u8(at.filename());
                    }
                if (done.contains("error")) done["files"] = json::array();
                std::error_code ec;
                fs::remove_all(job->dir, ec);
            }
            // Tokens to read what was written (Add Mix to Project, the page's M4A when the app made none).
            const auto offer = [&](json& f) {
                // A sound in Audio Files is the project's, not an export: read only (no Discard, no Reveal).
                Offer o{randomHex(12), toAudio ? "made" : "bounce", f["name"].get<std::string>(), fs::u8path(f["path"].get<std::string>())};
                offers_[o.token] = o;
                f["token"] = o.token;
                f.erase("path");
            };
            for (auto& f : done["files"]) offer(f);
            if (done.contains("m4a")) offer(done["m4a"]);
            if (done.contains("video")) offer(done["video"]);
            job.reset();  // the render chains' last hold here, on the main thread
            if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, done);
        });
    }).detach();
    return true;
}

// Render with Plug-in made here (NativeExport.h runProcess, rec 4):
//   processRun {project, chain (a render: chain the page loaded for it), hash, ch?, from, to, tail, name,
//               description, stampAt, bpm, num, den}
//     -> exportStarted {job}, exportProgress {job, p}, exportDone {job, files: [{key "process", name, token,
//        hash, channels, frames, size}], error?}: the file goes into the project's Audio Files (exportCancel stops it)
bool Bridge::processRun(const SessionPtr& sp, const json& msg, const json& req, const std::string& project) {
    Session& s = *sp;
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", "processRun"}, {"message", text}, {"req", req}});
        return true;
    };
    auto job = std::make_shared<ProcessJob>();
    const std::string hash = str(msg, "hash", 64);
    job->file = soundFile(project, hash);
    if (!job->file.empty() && !inAudioFiles(job->file.parent_path(), job->file)) job->file.clear();
    if (job->file.empty())
        return send(s, {{"t", "exportDone"}, {"req", req}, {"job", 0}, {"error", "missing"}, {"missing", json::array({hash})}, {"files", json::array()}}), true;
    const std::string track = str(msg, "chain", 200);
    const auto it = s.tracks.find(track);
    if (track.rfind("render:", 0) != 0 || it == s.tracks.end() || !it->second.chain) return fail("bad-request", "The plug-in to render with isn't loaded.");
    if (!it->second.creating.empty() || !it->second.errors.empty()) return fail("plugins", "The plug-in to render with isn't loaded.");
    for (const auto& slot : it->second.chain->slots()) {
        if (dynamic_cast<HardwareControl*>(slot->plugin.get())) return fail("gear", "Outboard gear renders only in real time, which the Togeda app can't do yet.");
        if (!slot->bypass.load(std::memory_order_acquire) && slot->stopped.load(std::memory_order_acquire)) return fail("plugins", slot->name + " stopped working.");
    }
    job->chain = it->second.chain;
    job->ch = int(whole(msg, "ch", -1, -1, 64));
    job->from = whole(msg, "from", 0, 0, kMaxFrames53);
    job->to = whole(msg, "to", 0, 0, kMaxFrames53);
    if (job->to <= job->from) return fail("bad-request", "There is no audio to render.");
    {  // the rate the chain was loaded at (the engine's): the file is decoded and rendered at it
        const double er = job->chain->rate();
        job->engineRate = NativeEngine::validRate(er) ? int(er) : NativeEngine::kDefaultRate;
    }
    job->tail = flag(msg, "tail");
    job->bpm = std::clamp(finite(num(msg, "bpm", 120), 120), 1.0, 999.0);
    job->sigNum = int(whole(msg, "num", 4, 1, 64));
    job->sigDen = int(whole(msg, "den", 4, 1, 64));
    job->description = str(msg, "description", 256);
    job->stampAt = std::max(0.0, finite(num(msg, "stampAt", 0), 0));
    // Kept in the shared print cache (rec 12, printCacheDir), by the editor's key or else the chain's own.
    if (const std::string key = str(msg, "key", 64).size() == 64 ? str(msg, "key", 64) : chainPrintKey(it->second.spec); key.size() == 64) {
        if (!songFolderOf(s.conn->id, project).empty()) job->key = key, job->cache = printCacheDir();
    }
    const std::string name = str(msg, "name", 250);
    if (!plainName(name) || fs::u8path(name).extension() != ".wav") return fail("bad-request", "That file name can't be used.");
    const int id = nextExport_++;
    const fs::path dir = options_.dataDir / "export-tmp" / std::to_string(id);
    std::error_code ec;
    fs::remove_all(dir, ec);
    job->out = dir / fs::u8path(name);
    if (std::string why = processPreflight(*job); !why.empty()) {  // recs 14
        fs::remove_all(dir, ec);
        why[0] = char(std::toupper(static_cast<unsigned char>(why[0])));
        return fail("preflight", why + ".");
    }
    auto cancel = std::make_shared<std::atomic<bool>>(false);
    exports_[id] = {s.conn->id, cancel};
    send(s, {{"t", "exportStarted"}, {"req", req}, {"job", id}, {"dir", u8(dir)}});
    auto onMain = onMain_;
    const int conn = s.conn->id;
    std::thread([this, onMain, job, cancel, id, conn, project, dir]() mutable {
        auto last = std::make_shared<std::atomic<double>>(0);
        const auto progress = [&, last](double p) {
            const double now = double(nowMs());
            if (now - last->load() < 250 && p < 1) return;
            last->store(now);
            onMain([this, conn, id, p] {
                if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, {{"t", "exportProgress"}, {"job", id}, {"p", p}});
            });
        };
        const ProcessOut out = runProcess(*job, progress, *cancel);
        json done = {{"t", "exportDone"}, {"job", id}, {"files", json::array()}};
        std::string hash, peaks;
        if (!out.error.empty()) done["error"] = out.error;
        else {
            hash = sha256File(job->out, cancel.get());
            if (const auto pk = peaksOf(job->out); !pk.empty()) peaks = base64Encode(pk);  // rec 1: no read-back for the waveform
        }
        onMain([this, conn, id, done, project, dir, hash, peaks, out, cancel, job = std::move(job)]() mutable {
            exports_.erase(id);
            if (!done.contains("error") && cancel->load()) done["error"] = "cancelled";
            if (!done.contains("error")) {
                std::string error;
                const fs::path at = songs_ ? songs_->placeAudio(project, job->out, hash, u8(job->out.filename()), error) : fs::path();
                if (at.empty()) {
                    done["error"] = error.empty() ? "the project's folder is closed" : error;
                } else {
                    Offer o{randomHex(12), "made", u8(at.filename()), at};
                    offers_[o.token] = o;
                    done["files"].push_back({{"key", "process"}, {"name", o.name}, {"token", o.token}, {"hash", hash}, {"channels", out.channels},
                                             {"frames", out.frames}, {"size", out.size}, {"peakDb", nullptr}, {"overs", 0}});
                    if (!peaks.empty()) done["files"].back()["peaks"] = peaks;
                }
            }
            std::error_code ec;
            fs::remove_all(dir, ec);
            job.reset();  // the render chain's last hold here, on the main thread
            if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, done);
        });
    }).detach();
    return true;
}

// The picture's cut marks, fingerprints and guide track read here (PictureRead.h, rec 6):
//   pictureRead {project, picture (songPicture's token), read: "cuts" | "prints" | "copy", from?, to? (seconds of
//                the picture, prints only)}
//     -> exportStarted {job}, exportProgress {job, p}, exportDone {job, files, cuts?, error?}: cuts and prints give
//        [{key "prints", name, token, size, frames}] (togeda-picture --prints' file, read with openRead, then
//        exportDiscard). Runs beside an export.
//   read "copy" (Share Copy, rec 19): the 720p copy collaborators play, made with the platform's encoder (ShareVideo.h:
//   the picture only, every frame at its own time, a keyframe each second), {w, h, bitrate, fps} as the page's
//   worker picks them: [{key "copy", name, token, hash, size}] (read with openRead, then exportDiscard).
bool Bridge::pictureRead(const SessionPtr& sp, const json& msg, const json& req, const std::string& project) {
    Session& s = *sp;
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", "pictureRead"}, {"message", text}, {"req", req}});
        return true;
    };
    if (!platform_.pictureCells) return fail("unsupported", "This version of the app can't read pictures.");
    const auto pic = offers_.find(str(msg, "picture", 64));
    if (pic == offers_.end() || pic->second.kind != "picture") return fail("unknown", "The picture isn't in the project's folder.");
    const std::string what = str(msg, "read", 10);
    if (what != "cuts" && what != "prints" && what != "copy") return fail("bad-request", "Read what?");
    if (what == "copy" && !platform_.shareVideo) return fail("unsupported", "This version of the app can't make videos.");
    ShareVideoJob copy;
    if (what == "copy") {
        copy.fps = std::clamp(finite(num(msg, "fps", 24), 24), 1.0, 240.0);
        copy.w = int(whole(msg, "w", 1280, 16, 8192)) & ~1;
        copy.h = int(whole(msg, "h", 720, 16, 8192)) & ~1;
        copy.bitrate = int(whole(msg, "bitrate", 1200000, 100000, 50000000));
        copy.keySecs = 1;
    }
    const double from = what == "prints" ? std::max(0.0, finite(num(msg, "from", 0), 0)) : 0;
    const double to = what == "prints" ? finite(num(msg, "to", 0), 0) : 0;
    if (to > 0 && to <= from) return fail("bad-request", "The stretch of picture is empty.");
    const int id = nextExport_++;
    const fs::path dir = options_.dataDir / "export-tmp" / std::to_string(id);
    std::error_code ec;
    fs::remove_all(dir, ec);
    fs::create_directories(dir, ec);
    if (ec) return fail("write", "Couldn't make a place for the picture's readings.");
    auto cancel = std::make_shared<std::atomic<bool>>(false);
    exports_[id] = {s.conn->id, cancel, true};
    send(s, {{"t", "exportStarted"}, {"req", req}, {"job", id}});
    auto onMain = onMain_;
    const int conn = s.conn->id;
    const std::string movie = u8(pic->second.file);
    std::thread([this, onMain, cancel, id, conn, project, dir, movie, what, from, to, copy, cells = platform_.pictureCells,
                 encode = platform_.shareVideo]() mutable {
        audio_priority::utility();  // never takes time from sound (AudioPriority.h)
        auto last = std::make_shared<std::atomic<double>>(0);
        const auto progress = [&, last](double p) {
            const double now = double(nowMs());
            if (now - last->load() < 250 && p < 1) return;
            last->store(now);
            onMain([this, conn, id, p] {
                if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, {{"t", "exportProgress"}, {"job", id}, {"p", p}});
            });
        };
        json done = {{"t", "exportDone"}, {"job", id}, {"files", json::array()}};
        fs::path file;
        std::string hash;
        if (what == "copy") {
            file = dir / "copy.mp4";
            copy.picture = movie;
            copy.out = u8(file);
            const std::string error = encode(copy, progress, *cancel);
            if (!error.empty()) done["error"] = error;
            else {
                hash = sha256File(file, cancel.get());
                std::error_code fec;
                done["files"].push_back({{"key", "copy"}, {"w", copy.w}, {"h", copy.h}, {"size", uint64_t(fs::file_size(file, fec))},
                                         {"hash", hash}, {"channels", 0}, {"peakDb", nullptr}, {"overs", 0}});
            }
        } else {
            PictureScan scan;
            const std::string error = scanPicture(cells, movie, what == "cuts", from, to, scan, progress, *cancel);
            file = dir / "prints.bin";
            if (!error.empty()) done["error"] = error;
            else if (!writePrints(scan, file)) done["error"] = "couldn't write the picture's fingerprints";
            else {
                if (what == "cuts") done["cuts"] = scan.cuts;
                std::error_code fec;
                done["files"].push_back({{"key", "prints"}, {"frames", scan.at.size()}, {"size", uint64_t(fs::file_size(file, fec))}, {"channels", 0},
                                         {"peakDb", nullptr}, {"overs", 0}});
            }
        }
        onMain([this, conn, id, done, project, dir, file, hash, what, cancel]() mutable {
            exports_.erase(id);
            std::error_code ec;
            if (!done.contains("error") && cancel->load()) done["error"] = "cancelled", done["files"] = json::array();
            if (!done.contains("error")) {
                json& f = done["files"][0];
                Offer o{randomHex(12), "temp", u8(file.filename()), file};
                offers_[o.token] = o;
                f["name"] = o.name, f["token"] = o.token;
                // The native app runs in this process and uploads Share Copy from the file itself.
                if (what == "copy") f["path"] = u8(file);
            }
            if (done.contains("error")) fs::remove_all(dir, ec);  // prints stay until read (exportDiscard)
            if (auto it = sessions_.find(conn); it != sessions_.end()) send(*it->second, done);
            else fs::remove_all(dir, ec);
        });
    }).detach();
    return true;
}

// ---------- Uploads from the project's folder (Uploads.h, cloud upload pick 6) ----------
//
//   songUpload {project, hash, upload, token, size, multipart, partSize, edge, api}
//                     the window claimed a file of the project (POST
//                     /v1/blobs/check): the app sends it from Audio Files;
//                     songUploading, or an error (not in the folder: the
//                     window sends it itself)
//   songUploads {}    uploads {items: [{project, hash, upload, state, sent, size, error}]},
//                     also sent to the window whenever one changes
//   songUploadsPause {on}  nothing goes while the window exports (it ends when
//                     the window says so or closes)
// Only the window's own connection, only to Togeda's own api and edge
// (kUploadHosts), only a sound of the project's own Audio Files.

void Bridge::startUploads() {
    if (!songs_ || uploads_) return;
    auto onMain = onMain_;
    auto queued = uploadsQueued_;
    const auto fileOf = [this, onMain](const std::string& project, const std::string& hash) -> fs::path {
        // SongFolders lives on the main thread: ask there, and wait a little.
        auto promise = std::make_shared<std::promise<fs::path>>();
        auto file = promise->get_future();
        onMain([this, promise, project, hash] {
            fs::path f = songs_ && !songs_->locked(project) ? soundFile(project, hash) : fs::path();
            if (!f.empty() && !inAudioFiles(f.parent_path(), f)) f.clear();
            promise->set_value(f);
        });
        if (file.wait_for(std::chrono::seconds(10)) != std::future_status::ready) return {};
        try {
            return file.get();
        } catch (...) {
            return {};  // the app is quitting
        }
    };
    // Many changes (progress) make one message, sent when the main thread gets to it.
    const auto changed = [this, onMain, queued] {
        if (queued->exchange(true)) return;
        onMain([this, queued] {
            queued->store(false);
            const json m = uploadsMessage();
            for (const auto& [id, s] : sessions_)
                if (s->authed && s->conn->origin == options_.appOrigin) send(*s, m);
        });
    };
    uploads_ = std::make_unique<Uploads>(options_.dataDir / "uploads.json", platform_.http ? platform_.http : HttpFn(plainHttp),
                                         fileOf, changed);
}

// The app's state (AppState.h) for the window's connections (the native editor, editor/applink):
//   appState {req}                      ->  appStateAll {req, values: {key: value}}
//   appStateSet {key, value|null, req}  ->  appStateSaved {req, ok}; every other window connection and the web
//                                           window's pages get appStateChanged {key, value|null}
// Only the window's own origin: a browser never reads the sign-in session or the projects on this Mac.
bool Bridge::handleAppState(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "appState" && t != "appStateSet" && t != "signIn" && t != "signInBack" && t != "sessionRefresh") return false;
    Session& s = *sp;
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    if (!state_ || options_.appOrigin.empty() || s.conn->origin != options_.appOrigin) {
        send(s, {{"t", "error"}, {"code", "unsupported"}, {"for", t}, {"message", "Only the Togeda app keeps its state."}, {"req", req}});
        return true;
    }
    // Sign-in on the web and the session (SignIn.h), for a client with no web view (the native editor):
    //   signIn {supabase, key, landing, req}  ->  signedIn {req, error?} once the browser came back (or canceled)
    //   signInBack {url}                       the togeda-bridge://auth link, when the client got it
    //   sessionRefresh {req}                   ->  sessionRefreshed {req, error?}; the session itself as appStateChanged
    if (t == "signIn" || t == "sessionRefresh") {
        std::weak_ptr<Session> weak = sp;
        auto answer = [this, weak, req, r = t == "signIn" ? "signedIn" : "sessionRefreshed"](const std::string& error) {
            auto s = weak.lock();
            if (!s) return;
            json m = {{"t", r}, {"req", req}};
            if (!error.empty()) m["error"] = error;
            send(*s, m);
        };
        if (t == "sessionRefresh") return signIn_->refresh(answer), true;
        SupabaseSite site{str(msg, "supabase", 300), str(msg, "key", 2000), str(msg, "landing", 300)};
        return signIn(site, answer), true;
    }
    if (t == "signInBack") {
        signInBack(str(msg, "url", 4000));
        return true;
    }
    if (t == "appState") {
        json values = json::object();
        for (const auto& [k, v] : state_->all()) values[k] = v;
        send(s, {{"t", "appStateAll"}, {"req", req}, {"values", values}});
        return true;
    }
    const std::string key = msg.contains("key") && msg["key"].is_string() ? msg["key"].get<std::string>() : "";
    const bool removing = !msg.contains("value") || msg["value"].is_null();
    if (!removing && !msg["value"].is_string()) {
        send(s, {{"t", "error"}, {"code", "bad-request"}, {"for", t}, {"message", "A value is a string."}, {"req", req}});
        return true;
    }
    const std::string value = removing ? "" : msg["value"].get<std::string>();
    const bool ok = removing ? state_->remove(key) : state_->set(key, value);
    send(s, {{"t", "appStateSaved"}, {"req", req}, {"ok", ok}});
    if (!ok) return true;
    const json m = {{"t", "appStateChanged"}, {"key", key}, {"value", removing ? json(nullptr) : json(value)}};
    for (const auto& [id, o] : sessions_)
        if (o.get() != &s && o->authed && !o->media && o->conn->origin == options_.appOrigin) send(*o, m);
    if (platform_.appStateChanged) platform_.appStateChanged(key, removing ? nullptr : &value);
    return true;
}

void Bridge::signIn(const SupabaseSite& site, SignIn::Done done) {
    if (!signIn_) return done("Sign-in needs the Togeda window.");
    signIn_->start(site, std::move(done));
}

bool Bridge::signInBack(const std::string& url) { return signIn_ && signIn_->back(url); }

void Bridge::appStateTold(const std::string& key, const std::string* value) {
    const json m = {{"t", "appStateChanged"}, {"key", key}, {"value", value ? json(*value) : json(nullptr)}};
    for (const auto& [id, o] : sessions_)
        if (o->authed && !o->media && o->conn->origin == options_.appOrigin) send(*o, m);
}

json Bridge::uploadsMessage() const {
    json items = json::array();
    if (uploads_)
        for (const auto& j : uploads_->list())
            items.push_back({{"project", j.project}, {"hash", j.hash}, {"upload", j.upload}, {"state", j.state},
                             {"sent", j.sent}, {"size", j.size}, {"error", j.error}});
    return {{"t", "uploads"}, {"items", items}};
}

bool Bridge::handleUploads(const SessionPtr& sp, const std::string& t, const json& msg) {
    if (t != "songUpload" && t != "songUploads" && t != "songUploadsPause") return false;
    Session& s = *sp;
    const json req = msg.contains("req") && msg["req"].is_number_integer() ? msg["req"] : json(0);
    const auto fail = [&](const std::string& code, const std::string& text) {
        send(s, {{"t", "error"}, {"code", code}, {"for", t}, {"message", text}, {"req", req}});
        return true;
    };
    if (!uploads_ || options_.appOrigin.empty() || s.conn->origin != options_.appOrigin)
        return fail("unsupported", "Only the Togeda app uploads from a project's folder.");
    if (t == "songUploadsPause") {
        const bool on = msg.contains("on") && msg["on"].is_boolean() && msg["on"].get<bool>();
        uploadsPausedBy_ = on ? s.conn->id : 0;
        uploads_->setPaused(on);
        return true;
    }
    if (t == "songUploads") {
        json m = uploadsMessage();
        m["req"] = req;
        return send(s, m), true;
    }
    UploadJob j;
    j.project = str(msg, "project", 100);
    j.hash = str(msg, "hash", 64);
    j.upload = str(msg, "upload", 64);
    j.token = str(msg, "token", 300);
    j.edge = str(msg, "edge", 300);
    j.api = str(msg, "api", 300);
    const double size = num(msg, "size", 0), part = num(msg, "partSize", 0);
    j.size = uint64_t(std::clamp(size, 0.0, double(kMaxSongFile)));  // (checked below; the cast must fit first)
    j.partSize = uint64_t(std::clamp(part, 0.0, double(kMaxSongFile)));
    j.multipart = msg.contains("multipart") && msg["multipart"].is_boolean() && msg["multipart"].get<bool>();
    const bool idOk = !j.upload.empty() && std::all_of(j.upload.begin(), j.upload.end(), [](char c) { return std::isxdigit((unsigned char)c) || c == '-'; });
    if (!isHash(j.hash) || !idOk || j.token.empty() || size <= 0 || size > double(kMaxSongFile) || (j.multipart && part < (5 << 20)))
        return fail("bad-request", "That isn't an upload of the project's audio.");
    while (!j.edge.empty() && j.edge.back() == '/') j.edge.pop_back();
    while (!j.api.empty() && j.api.back() == '/') j.api.pop_back();
    const auto ours = [&](const std::string& url) {
        return uploadBaseOk(url) && (std::find(kUploadHosts.begin(), kUploadHosts.end(), url) != kUploadHosts.end() ||
                                     std::find(options_.uploadHosts.begin(), options_.uploadHosts.end(), url) != options_.uploadHosts.end());
    };
    if (!ours(j.edge) || !ours(j.api)) return fail("bad-request", "Togeda only uploads to its own servers.");
    if (songs_->locked(j.project)) return fail("locked", "The project is locked to this Mac.");
    const fs::path file = soundFile(j.project, j.hash);
    std::error_code ec;
    if (file.empty() || !inAudioFiles(file.parent_path(), file) || fs::file_size(file, ec) != j.size)
        return fail("missing", "That audio file isn't in the project's folder.");
    uploads_->add(std::move(j));
    return send(s, {{"t", "songUploading"}, {"req", req}}), true;
}

// ---------- MIDI controllers ----------

// Opens the ports a paired page wants (all but those switched off) and
// closes the rest; tells pages when what's there changed (true then). Main thread.
bool Bridge::refreshMidi() {
    if (!midi_) return false;
    bool wanted = false;
    for (const auto& [id, s] : sessions_) wanted = wanted || (s->authed && s->midi);
    bool changed = false;
    const auto update = [&](bool input, std::map<std::string, std::string>& state, const std::set<std::string>& off) {
        const auto names = input ? midi_->inputs() : midi_->outputs();
        std::map<std::string, std::string> next;
        for (const auto& n : names) {
            const auto was = state.find(n);
            const bool open = was != state.end() && was->second.empty();
            if (!wanted || off.count(n)) {
                if (open) midi_->close(input, n);
                next[n] = "Off";
            } else if (open) {
                next[n] = "";
            } else {
                std::string error;
                next[n] = midi_->open(input, n, error) ? "" : (error.empty() ? "Didn't open" : error);
            }
        }
        for (const auto& [n, err] : state)  // unplugged
            if (!next.count(n) && err.empty()) midi_->close(input, n);
        if (next != state) changed = true;
        state = std::move(next);
    };
    update(true, midiIn_, midiOffIn_);
    update(false, midiOut_, midiOffOut_);
    if (changed) {
        sendMidiPorts();
        if (platform_.changed) platform_.changed();
    }
    return changed;
}

void Bridge::sendMidiPorts() {
    const auto list = [](const std::map<std::string, std::string>& state, const std::set<std::string>& off) {
        json a = json::array();
        for (const auto& [name, err] : state) {
            json p = {{"name", name}, {"on", !off.count(name)}, {"open", err.empty()}};
            if (!err.empty() && !off.count(name)) p["error"] = err;
            a.push_back(p);
        }
        return a;
    };
    const json m = {{"t", "midiPorts"}, {"ins", list(midiIn_, midiOffIn_)}, {"outs", list(midiOut_, midiOffOut_)}};
    for (const auto& [id, s] : sessions_)
        if (s->authed && s->midi) send(*s, m);
}

void Bridge::sendMidiOwner() {
    for (const auto& [id, s] : sessions_)
        if (s->authed && s->midi) send(*s, {{"t", "midiOwner"}, {"mine", id == midiOwner_}});
}

// Input since the last flush, to the page that owns the controllers.
void Bridge::flushMidi() {
    std::vector<std::pair<std::string, std::vector<uint8_t>>> q;
    std::vector<double> at;
    {
        std::lock_guard<std::mutex> lock(midiMutex_);
        q.swap(midiQueue_);
        at.swap(midiAt_);
        midiFlushing_ = false;
    }
    auto it = sessions_.find(midiOwner_);
    if (q.empty() || it == sessions_.end() || !it->second->authed) return;
    // Played on the armed MIDI track (Leo 2026-11-28, pick 1): its instrument gets notes, controllers and pitch
    // bend straight away, with the next block it plays, while the page records them.
    Session& s = *it->second;
    if (!s.heard.empty()) {  // a piano roll preview had Native's live track: the controllers' track gets it back
        s.heard.clear();
        thruNative(s);
    }
    if (!s.thru.empty()) {
        auto tr = s.tracks.find(s.thru);
        if (tr != s.tracks.end() && tr->second.chain)
            for (auto& [port, d] : q)
                if (!d.empty() && d[0] >= 0x80 && d[0] < 0xF0 && !s.surfaces.count(port)) tr->second.chain->liveMidi(d.data(), d.size());
    }
    json ev = json::array();
    for (auto& [port, d] : q) ev.push_back({port, d});
    // How long ago each came in, ms: the page records it where it was played, not where this message lands.
    const double now = nowMs();
    json age = json::array();
    for (double a : at) age.push_back(std::round((now - a) * 10.0) / 10.0);
    json m = {{"t", "midi"}, {"ev", ev}, {"age", age}};
    // Where each was heard on the timeline (the frame the output played when it came in), while Native plays:
    // a recording places it there, not by the last state's position less its age.
    if (native_ && nativeConn_ == s.conn->id) {
        json pos = json::array();
        for (double a : at) {
            double f = 0;
            pos.push_back(native_->heardAt(a, f) ? json(f) : json(nullptr));
        }
        m["pos"] = pos;
    }
    send(s, m);
}

// "midiOn", "midiNote", "midiFocus", "midiSurface", "midiSet", "midiOut" and "midiTest"; false for anything else.
bool Bridge::handleMidi(const SessionPtr& sp, const std::string& t, const json& msg) {
    Session& s = *sp;
    if (t.rfind("midi", 0) != 0) return false;
    if (t == "midiOn") {
        s.midi = true;
        if (!sessions_.count(midiOwner_) || !sessions_[midiOwner_]->midi) midiOwner_ = s.conn->id;
        if (!refreshMidi()) sendMidiPorts();  // also when nothing changed: this page hasn't seen them
        sendMidiOwner();
        return true;
    }
    if (t == "midiNote") {  // {track, d}: a note on or off on that track's instrument now (the piano roll's clicks)
        const std::string id = str(msg, "track", 200);
        auto tr = s.tracks.find(id);
        auto d = msg.find("d");
        // A project track only: never an export's or render's own chain (render:…), whose prints must hear only their input.
        if (id.rfind("render:", 0) == 0 || tr == s.tracks.end() || !tr->second.chain || d == msg.end() || !d->is_array() || d->size() != 3)
            return true;
        uint8_t b[3];
        for (int i = 0; i < 3; ++i)  // the status byte, then two data bytes (0..127)
            b[i] = (*d)[i].is_number_unsigned() ? uint8_t(std::min<unsigned>((*d)[i].get<unsigned>(), i ? 127 : 255)) : 0;
        if ((b[0] & 0xF0) != 0x80 && (b[0] & 0xF0) != 0x90) return true;
        // Stopped, Native plays only one track's instrument live: a preview on another track takes that place until
        // a controller plays or the controllers' track changes (flushMidi, midiThru put it back).
        const bool on = (b[0] & 0xF0) == 0x90 && b[2] > 0;
        if (on && native_ && nativeConn_ == s.conn->id) {
            const std::string want = id == s.thru || !nativeLinks_.count(id) ? std::string() : id;
            if (want != s.heard) {
                s.heard = want;
                thruNative(s);
            }
        }
        tr->second.chain->liveMidi(b, 3);
        return true;
    }
    if (!s.midi) return send(s, {{"t", "error"}, {"code", "midi-off"}, {"for", t}}), true;
    if (t == "midiThru") {  // {track} or {track: null}: where controllers play live (pick 1)
        auto tr = msg.find("track");
        s.thru = tr != msg.end() && tr->is_string() ? tr->get<std::string>() : std::string();
        s.heard.clear();
        thruNative(s);
        return true;
    }
    if (t == "midiSurface") {  // {ports: [...]}: the window's controller files drive them, so they play nothing
        s.surfaces.clear();
        if (auto ps = msg.find("ports"); ps != msg.end() && ps->is_array())
            for (const auto& p : *ps)
                if (p.is_string() && s.surfaces.size() < 64) s.surfaces.insert(p.get<std::string>().substr(0, 300));
        return true;
    }
    if (t == "midiFocus") {
        if (midiOwner_ != s.conn->id) {
            midiOwner_ = s.conn->id;
            sendMidiOwner();
        }
        return true;
    }
    if (t == "midiSet") {
        const std::string port = str(msg, "port", 300), dir = str(msg, "dir", 8);
        auto& off = dir == "out" ? midiOffOut_ : midiOffIn_;
        if (flag(msg, "on")) off.erase(port);
        else off.insert(port);
        saveState();
        if (!refreshMidi()) sendMidiPorts();
        return true;
    }
    // Bytes: what the page sends to a controller, or (test ports) what a controller sends.
    std::vector<uint8_t> bytes;
    if (auto d = msg.find("d"); d != msg.end() && d->is_array() && d->size() <= 8192)
        for (const auto& b : *d)
            if (b.is_number_integer() && b.get<int>() >= 0 && b.get<int>() <= 255) bytes.push_back(uint8_t(b.get<int>()));
    const std::string port = str(msg, "port", 300);
    if (t == "midiOut") {
        // Only the page that owns the controllers lights them, so two tabs never fight.
        auto it = midiOut_.find(port);
        if (!midi_ || midiOwner_ != s.conn->id || it == midiOut_.end() || !it->second.empty()) return true;
        MidiParser parser;
        parser.feed(bytes.data(), bytes.size(), [&](const uint8_t* d, size_t n) { midi_->send(port, d, n); });
        return true;
    }
    if (t == "midiTest") {
        if (!midi_ || !midi_->inject(port, bytes)) send(s, {{"t", "error"}, {"code", "unsupported"}, {"for", t}});
        return true;
    }
    send(s, {{"t", "error"}, {"code", "unknown"}, {"for", t}});
    return true;
}

int Bridge::localKit(const std::string& project, const std::string& plugin, std::vector<uint8_t>& state) const {
    static const std::string ref = "<string>togeda-audio:";
    if (plugin != kKitPlugin || state.size() < ref.size()) return 0;
    std::string xml(state.begin(), state.end());
    if (xml.find(ref) == std::string::npos) return 0;
    int missing = 0;
    std::string out;
    out.reserve(xml.size() + 4096);
    size_t at = 0;
    for (size_t i; (i = xml.find(ref, at)) != std::string::npos;) {
        const size_t h = i + ref.size(), end = xml.find("</string>", h);
        if (end == std::string::npos) break;
        const std::string hash = xml.substr(h, end - h);
        fs::path file = hash.size() == 64 && songs_ ? soundFile(project, hash) : fs::path();
        out.append(xml, at, i - at);
        if (file.empty()) {
            ++missing;
            out.append(xml, i, end + 9 - i);
        } else {
            std::string p = file.string(), esc;
            for (char c : p) esc += c == '&' ? std::string("&amp;") : c == '<' ? std::string("&lt;") : c == '>' ? std::string("&gt;") : std::string(1, c);
            out += "<string>" + esc + "</string>";
        }
        at = end + 9;
    }
    out.append(xml, at, std::string::npos);
    state.assign(out.begin(), out.end());
    return missing;
}

void Bridge::applyChain(const SessionPtr& sp, const std::string& track) {
    Session& s = *sp;
    auto tsIt = s.tracks.find(track);
    if (tsIt == s.tracks.end()) return;
    TrackState& ts = tsIt->second;
    const json& spec = ts.spec;
    const double rate = num(spec, "rate", 48000);
    std::weak_ptr<Session> weak = sp;
    const auto onMain = onMain_;

    if (!ts.chain || ts.chain->rate() != rate) {
        ts.ready.clear();  // made for the old rate
        if (ts.chain) {
            std::lock_guard<std::mutex> lock(ioMutex_);
            streams_[s.conn->id].erase(ts.chain->stream());
        }
        std::weak_ptr<Connection> wc = s.conn;
        const bool live = track.rfind("render:", 0) != 0;
        ts.chain = std::make_shared<Chain>(s.nextStream++, rate, [wc](std::vector<uint8_t> b) {
            if (auto c = wc.lock()) c->sendBinary(std::move(b));
        }, live);
        {
            std::lock_guard<std::mutex> lock(ioMutex_);
            streams_[s.conn->id][ts.chain->stream()] = ts.chain;
        }
        wireNative(s);  // a new chain for a track the native engine plays through
    }

    int instances = 0;
    for (auto& [id, other] : s.tracks)
        if (id != track) instances += int((other.chain ? other.chain->slots().size() : 0) + other.creating.size());

    std::map<std::string, std::shared_ptr<Slot>> current;
    for (auto& x : ts.chain->slots()) current[x->key] = x;
    // A plug-in the page replaced by another one (a preset of another plug-in, a rack) plays on in its place
    // while the new one loads, so the track doesn't go quiet (Leo 2026-11-29, live edits).
    const Chain::SlotList before = ts.chain->slots();
    std::set<std::string> wanted;
    for (const auto& sl : spec["slots"])
        if (sl.is_object()) wanted.insert(str(sl, "key", 100));

    Chain::SlotList next;
    json statuses = json::array();
    const json& slots = spec["slots"];
    for (size_t i = 0; i < slots.size() && i < size_t(kMaxSlots); ++i) {
        const json& sl = slots[i];
        if (!sl.is_object()) continue;
        const std::string key = str(sl, "key", 100), plugin = str(sl, "plugin", 300);
        const bool bypass = flag(sl, "bypass");
        json st = {{"key", key}, {"plugin", plugin}};
        std::shared_ptr<Slot> slot, stopped;
        if (auto c = current.find(key); c != current.end() && c->second->pluginId == plugin) slot = c->second;
        if (slot && ts.reload.count(key)) {  // Reload: a new one in its place
            stopped = slot;
            slot = nullptr;
        }
        if (auto r = ts.ready.find(key); !slot && r != ts.ready.end() && r->second->pluginId == plugin) {
            slot = r->second;
            ts.ready.erase(r);
            ts.reload.erase(key);
        }
        // What an earlier plug-in under this key left behind says nothing about this one.
        if (auto r = ts.ready.find(key); r != ts.ready.end() && r->second->pluginId != plugin) ts.ready.erase(r);
        if (auto e = ts.errorPlugin.find(key); e != ts.errorPlugin.end() && e->second != plugin) {
            ts.errors.erase(key);
            ts.errorPlugin.erase(e);
        }
        if (auto q = ts.creating.find(key); q != ts.creating.end() && (q->second.plugin != plugin || q->second.rate != rate))
        {
            if (q->second.plugin != plugin) ts.pendingState.erase(key);
            ts.creating.erase(q);  // another plug-in or rate is wanted now: its answer will be dropped
        }
        const PluginDesc* desc = findPlugin(plugin);
        if (desc) st["name"] = desc->name;
        if (slot) {
            slot->bypass = bypass;
            ts.chain->setAutomation(*slot, autoLanes(*slot, sl.contains("auto") ? sl["auto"] : json(), ts.chain->rate()));
            next.push_back(slot);
            st["status"] = "ok";
            st["latency"] = slot->plugin->latency();
            st["editor"] = slot->plugin->hasEditor();
            if (ts.stateFailed.count(key)) st["warning"] = "Saved settings did not load; using defaults.";
            if (slot->stopped.load(std::memory_order_acquire)) {
                st["status"] = "stopped";
                st["error"] = std::string(slot->why);
            }
            // A render (an export, Commit) needs the gear itself: on another
            // Mac a hardware plug-in would only pass the track through.
            if (auto* hw = dynamic_cast<HardwareControl*>(slot->plugin.get()); hw && !hw->here() && track.rfind("render:", 0) == 0) {
                std::string where;
                for (const auto& pi : slot->plugin->params())
                    if (pi.id == "mac") where = pi.text;
                st["status"] = "away";
                st["error"] = "its gear is on " + where + ". Commit the track on that " + std::string(kMachine) + ", or turn it off";
            }
        } else if (!desc) {
            st["status"] = scanning_ ? "loading" : "missing";  // it may not be listed yet
        } else if (auto e = ts.errors.find(key); e != ts.errors.end()) {
            // One that hung while it started (its helper was ended, recs 23) stopped working: Reload tries again.
            st["status"] = startTimedOut(e->second) ? "stopped" : "failed";
            st["error"] = e->second;
        } else if (ts.creating.count(key)) {
            st["status"] = "loading";
        } else if (instances + int(next.size() + ts.creating.size()) >= kMaxInstances) {
            st["status"] = "limit";
        } else if (std::vector<uint8_t> kit; plugin == kKitPlugin && sl.contains("state") && sl["state"].is_string() &&
                   base64Decode(sl["state"].get<std::string>(), kit) && localKit(str(spec, "project", 100), plugin, kit) > 0) {
            // Not with AUSampler's sine in the kit's place: the page sends the chain again once the sounds are here.
            st["status"] = "failed";
            st["error"] = "its sounds aren't on this computer yet";
        } else if (Host* host = hostFor(plugin)) {
            st["status"] = "loading";
            const uint64_t request = ++nextRequest_;
            ts.creating[key] = {request, plugin, rate};
            std::vector<uint8_t> state;
            if (sl.contains("state") && sl["state"].is_string()) {
                const auto& b64 = sl["state"].get_ref<const std::string&>();
                if (b64.size() <= kMaxState * 4 / 3 + 4) base64Decode(b64, state);
            }
            localKit(str(spec, "project", 100), plugin, state);
            // Parameter values the project keeps per id; they go on top of the
            // state blob, which can be older (saved after a quiet moment).
            json values = sl.contains("params") && sl["params"].is_object() ? sl["params"] : json::object();
            const std::string name = desc->name;
            Host::Start start{state, {}, {}};
            if (track.rfind("render:", 0) == 0) start.group = "print";  // an export's copies: a helper apart from the playing ones
            for (auto& [id, v] : values.items())
                if (v.is_number()) start.values.emplace_back(id, std::clamp(v.get<float>(), 0.0f, 1.0f));
            host->createStarted(plugin, rate, kMaxFrames, std::move(start),
                         [this, weak, onMain, track, key, plugin, name, state, values, request](std::unique_ptr<Plugin> p,
                                                                                                  std::string err,
                                                                                                  std::shared_ptr<const Host::Started> started) {
                std::shared_ptr<Plugin> holder(std::move(p));
                auto setUp = std::make_shared<SetUp>();
                // Set up where it was made (a plug-in's helper: Host::createStarted), it goes straight in. Else a
                // plug-in in its own process is set up on a set-up thread first (setUpPlugin), then goes in on the
                // main thread; others are set up there, once they're still wanted.
                if (started) {
                    setUp->stateFailed = !started->stateOk;
                    setUp->params = started->params;
                }
                const bool apart = started || (holder && holder->setUpAnyThread());
                // Always continue on a fresh main-thread turn: some hosts call back inline.
                auto install = [this, weak, onMain, track, key, plugin, name, state, values, request, holder, err, setUp, apart] {
                    auto sess = weak.lock();
                    if (!sess) return;
                    auto it = sess->tracks.find(track);
                    if (it == sess->tracks.end()) return;
                    TrackState& t = it->second;
                    // Only the request still wanted counts; the page has asked for something else since
                    // (applyChain started that one, or will), and this plug-in is let go.
                    const auto q = t.creating.find(key);
                    if (q == t.creating.end() || q->second.id != request) return;
                    t.creating.erase(q);
                    if (!holder) {
                        t.errors[key] = err.empty() ? "could not load" : err;
                        t.errorPlugin[key] = plugin;
                    } else {
                        if (!apart) setUpPlugin(*holder, state, values, *setUp);
                        if (setUp->stateFailed) t.stateFailed.insert(key);
                        auto slot = std::make_shared<Slot>();
                        slot->key = key;
                        slot->pluginId = plugin;
                        slot->name = name;
                        slot->plugin = holder;
                        slot->serial = ++nextSlotSerial_;
                        for (const auto& pi : setUp->params) {
                            if (pi.index >= int(slot->paramIds.size())) slot->paramIds.resize(size_t(pi.index) + 1);
                            slot->paramIds[size_t(pi.index)] = pi.id;
                        }
                        // Any thread: hold the session (not just look at it) while its list is changed.
                        slot->plugin->onParamChanged = [weak, track, key, serial = slot->serial](int index) {
                            const auto live = weak.lock();
                            if (!live) return;
                            std::lock_guard<std::mutex> lock(live->paramMutex);
                            live->changed[{track, key, serial}].insert(index);
                        };
                        slot->plugin->onLatencyChanged = [this, weak, onMain, track] {
                            onMain([this, weak, track] {
                                auto s2 = weak.lock();
                                if (!s2) return;
                                auto it2 = s2->tracks.find(track);
                                if (it2 == s2->tracks.end() || !it2->second.chain) return;
                                send(*s2, {{"t", "latency"}, {"track", track},
                                           {"samples", it2->second.chain->refreshLatency()}, {"realign", true},
                                           {"lead", it2->second.chain->lead()}});
                            });
                        };
                        slot->plugin->onEditorClosed = [this, weak, onMain, track, key] {
                            onMain([this, weak, track, key] {
                                auto s2 = weak.lock();
                                if (!s2) return;
                                send(*s2, {{"t", "editor"}, {"track", track}, {"key", key}, {"open", false}});
                                send(*s2, {{"t", "dirty"}, {"track", track}, {"key", key}});
                            });
                        };
                        t.ready[key] = slot;
                    }
                    applyChain(sess, track);
                    if (auto ps = t.pendingState.find(key); ps != t.pendingState.end()) {
                        const json m = std::move(ps->second);
                        t.pendingState.erase(ps);
                        if (holder) handle(sess, m);
                    }
                };
                if (!apart || started) return onMain(install);
                SetUps::shared().post([holder, state, values, setUp, onMain, install] {
                    setUpPlugin(*holder, state, values, *setUp);
                    onMain(install);
                });
            });
        } else {
            st["status"] = "missing";
        }
        // While a new one loads (or if it doesn't), the stopped one stays in
        // the chain: still the delayed dry signal, so the latency holds.
        if (!slot && stopped) next.push_back(stopped);
        else if (!slot && st["status"] == "loading" && i < before.size() && !wanted.count(before[i]->key))
            next.push_back(before[i]);
        statuses.push_back(st);
    }
    // Plug-ins created for slots the page has since removed.
    for (auto it = ts.ready.begin(); it != ts.ready.end();) {
        bool wanted = false;
        for (const auto& sl : slots)
            if (sl.is_object() && str(sl, "key", 100) == it->first) wanted = true;
        it = wanted ? std::next(it) : ts.ready.erase(it);
    }
    ts.chain->setSlots(std::move(next));
    // Devices' modulation (DEV-13): each slot's `mods`, [{output, to, param, depth, base}].
    std::vector<Chain::ModLink> links;
    for (const auto& sl : slots) {
        if (!sl.is_object() || !sl.contains("mods") || !sl["mods"].is_array()) continue;
        for (const auto& m : sl["mods"]) {
            if (!m.is_object() || links.size() >= 256) continue;
            Chain::ModLink l{str(sl, "key", 100), str(m, "output", 40), str(m, "to", 100), str(m, "param", 200)};
            l.depth = m.contains("depth") && m["depth"].is_number() ? std::clamp(m["depth"].get<float>(), -1.0f, 1.0f) : 0.0f;
            if (m.contains("base") && m["base"].is_number()) l.base = std::clamp(m["base"].get<float>(), 0.0f, 1.0f);
            links.push_back(std::move(l));
        }
    }
    ts.chain->setMods(std::move(links));
    send(s, {{"t", "chain"}, {"track", track}, {"stream", ts.chain->stream()}, {"latency", ts.chain->latency()},
             {"realign", true}, {"lead", ts.chain->lead()}, {"slots", statuses}});
    if (platform_.changed) platform_.changed();
}

// ---------- Periodic work ----------

void Bridge::flushParams() {
    for (auto& [id, sp] : sessions_) {
        decltype(sp->changed) changed;
        {
            std::lock_guard<std::mutex> lock(sp->paramMutex);
            changed.swap(sp->changed);
        }
        for (auto& [tk, indices] : changed) {
            auto ts = sp->tracks.find(std::get<0>(tk));
            if (ts == sp->tracks.end() || !ts->second.chain) continue;
            for (auto& slot : ts->second.chain->slots()) {
                // A change of a plug-in that has been replaced under the same key is not the new one's.
                if (slot->key != std::get<1>(tk) || slot->serial != std::get<2>(tk)) continue;
                // Each changed value with the plug-in's text, then "dirty". For a plug-in in its own process the
                // values are asked on its AskQueue (Leo 2026-11-28: restoring 11 Omnisphere changed their
                // parameters, and these asks waited 5 s on the main thread for a helper still making the rest).
                const std::string track = std::get<0>(tk), key = std::get<1>(tk);
                auto ask = [slot, track, key, indices = std::vector<int>(indices.begin(), indices.end())] {
                    json out = json::array();
                    int n = 0;
                    for (int i : indices) {
                        float v;
                        std::string text;
                        if (++n > 200 || !slot->plugin->paramValue(i, v, text)) continue;
                        out.push_back({{"t", "param"}, {"track", track}, {"key", key}, {"i", i}, {"v", v}, {"text", text}});
                    }
                    out.push_back({{"t", "dirty"}, {"track", track}, {"key", key}});
                    return out;
                };
                std::weak_ptr<Session> weak = sp;
                auto deliver = [this, weak, slot](json out) {
                    auto s2 = weak.lock();
                    if (!s2) return;
                    for (auto& m : out) {
                        if (m.value("t", "") == "param") {
                            const int i = m["i"].get<int>();
                            m["id"] = i < int(slot->paramIds.size()) ? slot->paramIds[size_t(i)] : "";
                        }
                        send(*s2, m);
                    }
                };
                if (!slot->plugin->setUpAnyThread()) {
                    deliver(ask());
                    continue;
                }
                if (!slot->asks) slot->asks = std::make_shared<AskQueue>();
                std::static_pointer_cast<AskQueue>(slot->asks)->post([ask, deliver, onMain = onMain_] {
                    auto out = std::make_shared<json>(ask());
                    onMain([deliver, out] { deliver(std::move(*out)); });
                });
            }
        }
    }
}

// A slot that stopped working (Slot::stopped) since the last call: the page
// gets its chain's status again, now "stopped" with why; a render chain's
// export or Commit fails naming it.
void Bridge::flushStops() {
    for (auto& [id, sp] : sessions_) {
        std::vector<std::string> tracks;
        for (auto& [track, ts] : sp->tracks)
            if (ts.chain && ts.chain->takeStops()) tracks.push_back(track);
        for (const auto& track : tracks) {
            for (const auto& x : sp->tracks[track].chain->slots())
                if (x->stopped) std::fprintf(stderr, "plug-in stopped working on %s: %s (%s)\n", track.c_str(), x->name.c_str(), x->why);
            applyChain(sp, track);
        }
    }
}

// Each metered device's levels since the last call, in dB to 0.1:
// [epoch, stream position, frames, in, out, gain reduction or null]; with
// the spectrum on, "s" has each block's band levels [in[48], out[48]]; with
// stereo on, "c" has each block's output L/R correlation (null when silent);
// a user device with displays (DEV-19), "d" has each block's [lowest, highest]
// a display (an XY pad's two knobs), in the device file's order.
void Bridge::flushLevels() {
    const auto db = [](float lin) { return std::round(20.0 * std::log10(std::max(lin, 1e-6f)) * 10.0) / 10.0; };
    for (auto& [id, sp] : sessions_) {
        if (!sp->authed) continue;
        for (auto& [track, ts] : sp->tracks) {
            if (!ts.chain) continue;
            json slots = json::array();
            for (auto& [slot, levels] : ts.chain->takeLevels()) {
                json w = json::array(), sp = json::array(), c = json::array(), d = json::array(), k_ = json::array();
                bool shows = false, tapped = false;
                for (const auto& l : levels) {
                    const float gr = std::isnan(l.gr) ? NAN : slot->plugin->meterDb(l.gr);
                    json g = std::isnan(gr) ? json(nullptr) : json(std::round(-std::fabs(gr) * 10.0) / 10.0);
                    w.push_back({l.epoch, l.pos, l.frames, db(l.in), db(l.out), g});
                    // Band levels in and out, dB, one pair per block (null without).
                    if (l.spectrum)
                        sp.push_back({std::vector<int>(l.bandsIn, l.bandsIn + Spectrum::kBands),
                                      std::vector<int>(l.bandsOut, l.bandsOut + Spectrum::kBands)});
                    else
                        sp.push_back(nullptr);
                    c.push_back(std::isnan(l.corr) ? json(nullptr) : json(std::round(l.corr * 100.0) / 100.0));
                    // A device's displays (DEV-19): [lowest, highest] each, null for none this block.
                    json one = json::array();
                    for (int k = 0; k + 1 < l.nShown; k += 2)
                        one.push_back(std::isnan(l.shown[k]) ? json(nullptr) : json::array({l.shown[k], l.shown[k + 1]}));
                    shows = shows || l.nShown > 0;
                    d.push_back(one);
                    // A device's Inside window taps (DeviceHost.cpp takeTaps), null for none this block.
                    if (l.nTaps > 0) { json tp = json::array(); for (int k = 0; k < l.nTaps; ++k) tp.push_back(std::isnan(l.taps[k]) ? json(nullptr) : json(l.taps[k])); k_.push_back(tp); }
                    else k_.push_back(nullptr);
                    tapped = tapped || l.nTaps > 0;
                }
                json item = {{"key", slot->key}, {"w", w}};
                if (slot->spectrumOn) item["s"] = sp;
                if (slot->stereoOn) item["c"] = c;
                if (shows) item["d"] = d;
                if (tapped) item["k"] = k_;
                slots.push_back(item);
            }
            if (!slots.empty()) send(*sp, {{"t", "levels"}, {"track", track}, {"slots", slots}});
        }
    }
}

void Bridge::songEnd(int conn) {
    const auto it = openSongs_.find(conn);
    if (it == openSongs_.end()) return;
    openSongs_.erase(it);
    if (songFront_ == conn) {
        songFront_ = 0;
        if (platform_.songFolder) platform_.songFolder("");
    }
}

fs::path Bridge::songFolderOf(int conn, const std::string& project) const {
    if (const auto o = openSongs_.find(conn); o != openSongs_.end() && o->second.project == project && !o->second.dir.empty()) return o->second.dir;
    return songs_ ? songs_->folder(project) : fs::path();
}

void Bridge::tick() {
    const double c = cpuMs(), n = netCpuMs(), w = nowMs();
    if (w > lastCpuWall_) {
        cpu_ = 100.0 * (c - lastCpuMs_) / (w - lastCpuWall_);
        net_ = 100.0 * (n - lastNetMs_) / (w - lastCpuWall_);
    }
    lastCpuMs_ = c;
    lastNetMs_ = n;
    lastCpuWall_ = w;
    sendStats();
    if (midi_) {
        // winmm has no notice when a controller is plugged in; CoreMIDI does. A port that failed to open is tried
        // again every second either way.
        const auto failed = [](const std::map<std::string, std::string>& m) {
            for (const auto& [n, state] : m)
                if (!state.empty() && state != "Off") return true;
            return false;
        };
        if (!midi_->notifies() || failed(midiIn_) || failed(midiOut_)) refreshMidi();
    }
    if (platform_.changed) platform_.changed();
}

void Bridge::sendStats() {
    for (auto& [id, sp] : sessions_) {
        if (!sp->authed) continue;
        json tracks = json::array();
        for (auto& [track, ts] : sp->tracks) {
            if (!ts.chain) continue;
            ts.chain->sweep();  // plug-ins taken out that have faded away
            const Chain::Stats cs = ts.chain->takeStats();
            json slots = json::array();
            for (const auto& sl : cs.slots) slots.push_back({{"key", sl.key}, {"load", sl.load}, {"asleep", sl.asleep}});
            tracks.push_back({{"track", track}, {"load", cs.load}, {"latency", ts.chain->latency()},
                              {"backlog", ts.chain->backlog()}, {"resets", cs.resets}, {"late", cs.late},
                              {"slots", slots}});
        }
        send(*sp, {{"t", "stats"}, {"cpu", cpu_}, {"net", net_}, {"queued", sp->conn->queued()}, {"tracks", tracks}});
    }
}

BridgeStatus Bridge::status() const {
    BridgeStatus st;
    st.port = options_.port;
    st.error = error_;
    return st;
}

}  // namespace bridge
