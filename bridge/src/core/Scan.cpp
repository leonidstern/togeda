#include "Scan.h"

#include <algorithm>
#include <cstdlib>
#include <fstream>
#include <mutex>
#include <set>
#include <sstream>
#include <thread>

#ifdef _WIN32
#include <windows.h>
#include <objbase.h>
#endif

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
// Per file; DAW_BRIDGE_SCAN_TIMEOUT_MS shortens it for tests.
int timeoutMs() {
    const char* v = std::getenv("DAW_BRIDGE_SCAN_TIMEOUT_MS");
    return v && std::atoi(v) > 0 ? std::atoi(v) : 60000;
}

// The app's helper when there is one (macOS: Contents/Helpers/Togeda Bridge
// Helper.app, never in the Dock; mac/Helper.cpp), otherwise this executable.
std::string helperPath() {
    const std::string self = selfPath();
#ifdef __APPLE__
    const fs::path helper = fs::path(self).parent_path().parent_path() / "Helpers" / "Togeda Bridge Helper.app" /
                            "Contents" / "MacOS" / "Togeda Bridge Helper";
    if (std::error_code ec; fs::exists(helper, ec)) return helper.string();
#endif
    return self;
}

std::set<std::string> stringSet(const json& cache, const char* key) {
    std::set<std::string> out;
    if (cache.contains(key) && cache[key].is_array())
        for (const auto& b : cache[key])
            if (b.is_string()) out.insert(b.get<std::string>());
    return out;
}
}  // namespace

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
        ScanResult r{entries, {}};
        r.skipped.assign(blocked.begin(), blocked.end());
        r.skipped.insert(r.skipped.end(), hung.begin(), hung.end());
        return r;
    };
    save();  // also forgets plug-ins that were removed
    if (todo.empty()) return result();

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
                    if (rc == -1) {  // the helper didn't start: try again next time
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
#ifdef _WIN32
    // A plug-in that crashes ends the helper quietly, without Windows' error dialog.
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);  // as on the bridge's main thread
#endif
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
    }
    rc = out ? 0 : 1;
    // Leave without unloading: some plug-ins crash in their own exit code,
    // which would read as a crash during the scan.
    std::_Exit(rc);
}

}  // namespace bridge
