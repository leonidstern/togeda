#include "Scan.h"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstdlib>
#include <fstream>
#include <mutex>
#include <set>
#include <sstream>
#include <thread>

#include <pwd.h>
#include <unistd.h>

#ifdef DAW_BRIDGE_VST3
#include "Vst3Host.h"
#endif
#ifdef DAW_BRIDGE_CLAP
#include "ClapHost.h"
#endif

namespace bridge {

using json = nlohmann::json;

namespace {
constexpr int kHelpers = 4;      // more chokes copy protection (iLok/PACE) and Waves shells
constexpr size_t kBatch = 16;    // files per helper
constexpr int kScanIoFailed = 75;  // the helper couldn't write its answers (EX_TEMPFAIL): not the plug-in's fault
// Per file; DAW_BRIDGE_SCAN_TIMEOUT_MS shortens it for tests.
int timeoutMs() {
    const char* v = std::getenv("DAW_BRIDGE_SCAN_TIMEOUT_MS");
    return v && std::atoi(v) > 0 ? std::atoi(v) : 60000;
}


// One scan for the whole computer (Leo 2026-11-28, iLok kept asking for a
// licence and a sign-in): every Togeda on it (the app, agents' hidden apps,
// the headless plug-in host, tests) has its own data folder, and each one
// with no cache of its own opened every plug-in again, so iLok's checks ran
// for every protected one, four at a time. A file read anywhere is read
// from here by the others while its date is the same; one that crashed or
// hung on a licence window is skipped by all of them until a Rescan.
// DAW_BRIDGE_SCAN_SHARED: another file for it, or "off".
fs::path sharedCacheFile(const std::string& format) {
    std::string name = format;
    std::transform(name.begin(), name.end(), name.begin(), [](unsigned char c) { return char(std::tolower(c)); });
    return sharedCachePath(name + "-scan.json");
}

json readJson(const fs::path& p) {
    try {
        json j = json::parse(readFile(p));
        return j.is_object() ? j : json::object();
    } catch (...) {
        return json::object();
    }
}

std::set<std::string> stringSet(const json& cache, const char* key) {
    std::set<std::string> out;
    if (cache.contains(key) && cache[key].is_array())
        for (const auto& b : cache[key])
            if (b.is_string()) out.insert(b.get<std::string>());
    return out;
}
}  // namespace

// The person's own home, from the user database, not $HOME (Leo 2026-12-03, SSL's "Fatal Error" pop-ups): tests and
// agents' runs give their commands a made-up HOME, and with it a cache of their own, so every one of them opened every
// plug-in again (each SSL plug-in's activation failing with a dialog). Plug-ins are installed for the computer, so
// what they did is kept for the computer.
static fs::path realHome() {
    if (const passwd* pw = getpwuid(getuid()); pw && pw->pw_dir && *pw->pw_dir) return fs::u8path(pw->pw_dir);
    if (const char* h = std::getenv("HOME"); h && *h) return fs::u8path(h);
    return {};
}

fs::path sharedCachePath(const std::string& name) {
    if (const char* v = std::getenv("DAW_BRIDGE_SCAN_SHARED"); v && *v)
        return std::string(v) == "off" ? fs::path() : fs::u8path(v).parent_path() / name;
    const fs::path home = realHome();
    if (home.empty()) return {};
#if defined(__APPLE__)
    return home / "Library" / "Caches" / "Togeda" / name;
#else
    if (const char* x = std::getenv("XDG_CACHE_HOME"); x && *x) return fs::u8path(x) / "togeda" / name;
    return home / ".cache" / "togeda" / name;
#endif
}

// The app's helper when there is one (macOS: Contents/Helpers/Togeda
// Helper.app, never in the Dock; helpers/Helper.cpp), otherwise this executable.
std::string helperPath() {
    const std::string self = selfPath();
#ifdef __APPLE__
    const fs::path helper = fs::path(self).parent_path().parent_path() / "Helpers" / "Togeda Helper.app" /
                            "Contents" / "MacOS" / "Togeda Helper";
    if (std::error_code ec; fs::exists(helper, ec)) return helper.string();
#endif
    return self;
}

ScanResult scanInHelpers(const ScanSpec& spec, const std::vector<std::string>& paths, const std::atomic<bool>& cancel) {
    json cache;
    try {
        cache = json::parse(readFile(spec.cacheFile));
    } catch (...) {
        cache = json::object();
    }
    // Crashed, and didn't finish loading: both skipped until Rescan.
    std::set<std::string> blocked, hung;
    if (!spec.retry) {
        blocked = stringSet(cache, "blocked");
        hung = stringSet(cache, "hung");
    }
    const json old = cache.contains(spec.key) && cache[spec.key].is_object() ? cache[spec.key] : json::object();
    const fs::path sharedFile = sharedCacheFile(spec.format);
    const json sharedCache = sharedFile.empty() ? json::object() : readJson(sharedFile);
    const json shared = sharedCache.contains(spec.key) && sharedCache[spec.key].is_object() ? sharedCache[spec.key] : json::object();
    // Tests that shorten the timeout don't say what hangs for everyone, but they do skip what crashed or hung for
    // the others: opening it again is what showed a licence window (or SSL's "Fatal Error") once more.
    const bool shareSkips = !std::getenv("DAW_BRIDGE_SCAN_TIMEOUT_MS");
    if (!spec.retry) {
        for (const auto& b : stringSet(sharedCache, "blocked")) blocked.insert(b);
        for (const auto& h : stringSet(sharedCache, "hung")) hung.insert(h);
    }

    const std::set<std::string> installed(paths.begin(), paths.end());
    for (auto* s : {&blocked, &hung})
        for (auto it = s->begin(); it != s->end();) it = installed.count(*it) ? std::next(it) : s->erase(it);

    json entries = json::object();
    std::vector<std::pair<std::string, int64_t>> todo;
    for (const auto& path : paths) {
        if (blocked.count(path) || hung.count(path)) continue;
        std::error_code ec;
        const int64_t stamp = fs::last_write_time(path, ec).time_since_epoch().count();
        if (old.contains(path) && old[path].value("stamp", int64_t(0)) == stamp && old[path].value("tags", false)) {
            entries[path] = old[path];
            continue;
        }
        if (shared.contains(path) && shared[path].is_object() && shared[path].value("stamp", int64_t(0)) == stamp &&
            shared[path].value("tags", false)) {
            entries[path] = shared[path];  // read by another Togeda on this computer
            continue;
        }
        json quick;
        if (spec.quick) {
            try {
                quick = spec.quick(path);
            } catch (...) {
            }
        }
        if (quick.is_object()) {
            quick["stamp"] = stamp;
            quick["tags"] = true;
            entries[path] = quick;
        } else {
            todo.emplace_back(path, stamp);
        }
    }

    std::mutex mutex;
    const auto save = [&] {
        writeFile(spec.cacheFile, json{{spec.key, entries}, {"blocked", blocked}, {"hung", hung}}.dump(1));
    };
    const auto result = [&] {
        ScanResult r{entries, {}, {}};
        r.skipped.assign(blocked.begin(), blocked.end());
        r.hung.assign(hung.begin(), hung.end());
        return r;
    };
    // What this scan knows goes into the computer's cache (read again first:
    // another Togeda may have written it meanwhile). Only when it changes.
    const auto publish = [&] {
        if (sharedFile.empty()) return;
        json now = readJson(sharedFile);
        json all = now.contains(spec.key) && now[spec.key].is_object() ? now[spec.key] : json::object();
        std::set<std::string> b = stringSet(now, "blocked"), h = stringSet(now, "hung");
        for (const auto& [path, entry] : entries.items()) {
            all[path] = entry;
            b.erase(path);  // read fine now (a Rescan)
            h.erase(path);
        }
        if (shareSkips) {
            b.insert(blocked.begin(), blocked.end());
            h.insert(hung.begin(), hung.end());
        }
        const json next = {{spec.key, all}, {"blocked", b}, {"hung", h}};
        if (next == now) return;
        // Its own temporary file: several Togedas may write at once, the last rename wins.
        fs::path tmp = sharedFile;
        tmp += "." + std::to_string(getpid()) + ".tmp";
        std::error_code e;
        if (writeFile(tmp, next.dump(1))) fs::rename(tmp, sharedFile, e);
        if (e) fs::remove(tmp, e);
    };
    save();  // also forgets plug-ins that were removed
    if (todo.empty()) {
        publish();
        return result();
    }

    const std::string self = helperPath();
    const fs::path outDir = spec.cacheFile.parent_path() / "scan";
    std::error_code ec;
    fs::create_directories(outDir, ec);
    std::atomic<size_t> next{0};
    const auto helper = [&](int n) {
        const fs::path list = outDir / (spec.format + "-" + std::to_string(n) + ".txt");
        const fs::path out = outDir / (spec.format + "-" + std::to_string(n) + ".jsonl");
        while (!cancel) {
            std::vector<size_t> batch;
            for (size_t i; batch.size() < kBatch && (i = next++) < todo.size();) batch.push_back(i);
            if (batch.empty()) return;
            // A helper reads the batch from `done` on; after a crash or hang the
            // next one starts after the file that caused it.
            for (size_t done = 0; done < batch.size() && !cancel;) {
                std::string names;
                for (size_t k = done; k < batch.size(); ++k) names += todo[batch[k]].first + '\0';
                writeFile(list, names);
                std::error_code e;
                fs::remove(out, e);
                uintmax_t size = 0;
                ProcessOptions options;
                options.cancel = &cancel;
                options.background = true;
                options.progressed = [&] {  // each file read restarts the timeout
                    std::error_code fe;
                    const uintmax_t s = fs::file_size(out, fe);
                    if (fe || s == size) return false;
                    size = s;
                    return true;
                };
                const int rc = runProcess({self, "--scan", spec.format, list.string(), out.string()}, timeoutMs(), options);
                if (cancel) return;

                std::lock_guard<std::mutex> lock(mutex);
                std::istringstream lines(readFile(out));
                size_t got = 0;
                for (std::string line; done + got < batch.size() && std::getline(lines, line); ++got) {
                    json r;
                    try {
                        r = json::parse(line);
                    } catch (...) {
                        break;  // cut off by a crash
                    }
                    if (r.value("i", -1) != int(got)) break;
                    const auto& [path, stamp] = todo[batch[done + got]];
                    if (r.contains("entry") && r["entry"].is_object()) {
                        json entry = r["entry"];
                        entry["stamp"] = stamp;
                        entry["tags"] = true;  // scanned by this version: keeps tags (and errors) until the file changes
                        entries[path] = entry;
                    } else {
                        blocked.insert(path);  // the format couldn't read it
                    }
                }
                done += got;
                if (done < batch.size()) {
                    if (rc == -1 || rc == kScanIoFailed) {  // the helper didn't start, or couldn't write its answers: not the plug-in's fault, try again next time
                        save();
                        return;
                    }
                    const std::string& path = todo[batch[done]].first;
                    (rc == kProcessTimedOut ? hung : blocked).insert(path);
                    ++done;
                }
                save();
            }
        }
    };
    std::vector<std::thread> threads;
    const size_t helpers = std::min<size_t>(kHelpers, (todo.size() + kBatch - 1) / kBatch);
    for (size_t n = 0; n < helpers; ++n) threads.emplace_back(helper, int(n));
    for (auto& t : threads) t.join();
    publish();
    return result();
}

std::vector<std::string> fileNames(const std::vector<std::string>& paths) {
    std::vector<std::string> out;
    for (const auto& p : paths) out.push_back(fs::path(p).stem().string());
    std::sort(out.begin(), out.end());
    return out;
}

bool runScanHelper(int argc, const char* const* argv, int& rc) {
    if (argc != 5 || std::string(argv[1]) != "--scan") return false;
    // The bridge was killed: stop too. A plug-in's licence window (iLok) would
    // otherwise keep this helper, and the window, up with nobody waiting.
    std::thread([parent = getppid()] {
        while (getppid() == parent) std::this_thread::sleep_for(std::chrono::milliseconds(500));
        std::_Exit(3);
    }).detach();
    const std::string format = argv[2];
    std::istringstream list(readFile(argv[3]));
    std::ofstream out(fs::path(argv[4]), std::ios::app);
    int i = 0;
    for (std::string path; std::getline(list, path, '\0'); ++i) {
        if (path.empty()) continue;
        json entry;
#ifdef DAW_BRIDGE_VST3
        if (format == "VST3") entry = vst3ScanFile(path);
#endif
#ifdef DAW_BRIDGE_CLAP
        if (format == "CLAP") entry = clapScanFile(path);
#endif
        json line = {{"i", i}};
        if (entry.is_object()) line["entry"] = entry;
        out << line.dump() << '\n';
        out.flush();  // the bridge reads it as it comes: progress, and what's done if a later file crashes
        if (!out) break;
    }
    rc = out ? 0 : kScanIoFailed;  // its own code: the bridge keeps the whole records and retries the rest
    // Leave without unloading: some plug-ins crash in their own exit code,
    // which would read as a crash during the scan.
    std::_Exit(rc);
}

}  // namespace bridge
