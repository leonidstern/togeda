#include "Scan.h"

#include <cstdlib>
#include <mutex>
#include <set>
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
constexpr int kHelpers = 4;
constexpr int kTimeoutMs = 60000;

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
}  // namespace

json scanInHelpers(const ScanSpec& spec, const std::vector<std::string>& paths, const std::atomic<bool>& cancel) {
    json cache;
    try {
        cache = json::parse(readFile(spec.cacheFile));
    } catch (...) {
        cache = json::object();
    }
    std::set<std::string> blocked;
    if (cache.contains("blocked") && cache["blocked"].is_array())
        for (const auto& b : cache["blocked"])
            if (b.is_string()) blocked.insert(b.get<std::string>());
    const json old = cache.contains(spec.key) && cache[spec.key].is_object() ? cache[spec.key] : json::object();

    json entries = json::object();
    std::vector<std::pair<std::string, int64_t>> todo;
    for (const auto& path : paths) {
        if (blocked.count(path)) continue;
        std::error_code ec;
        const int64_t stamp = fs::last_write_time(path, ec).time_since_epoch().count();
        if (old.contains(path) && old[path].value("stamp", int64_t(0)) == stamp && old[path].value("tags", false))
            entries[path] = old[path];
        else
            todo.emplace_back(path, stamp);
    }

    std::mutex mutex;
    const auto save = [&] {
        writeFile(spec.cacheFile, json{{spec.key, entries}, {"blocked", blocked}}.dump(1));
    };
    save();  // also forgets plug-ins that were removed
    if (todo.empty()) return entries;

    const std::string self = helperPath();
    const fs::path outDir = spec.cacheFile.parent_path() / "scan";
    std::error_code ec;
    fs::create_directories(outDir, ec);
    std::atomic<size_t> next{0};
    const auto helper = [&](int n) {
        const fs::path out = outDir / (spec.format + "-" + std::to_string(n) + ".json");
        for (size_t i; !cancel && (i = next++) < todo.size();) {
            const auto& [path, stamp] = todo[i];
            std::error_code e;
            fs::remove(out, e);
            const int rc = runProcess({self, "--scan", spec.format, path, out.string()}, kTimeoutMs, &cancel);
            if (cancel) return;
            json entry;
            if (rc == 0) {
                try {
                    entry = json::parse(readFile(out));
                } catch (...) {
                }
            }
            std::lock_guard<std::mutex> lock(mutex);
            if (entry.is_object()) {
                entry["stamp"] = stamp;
                entry["tags"] = true;  // scanned by this version: keeps tags (and errors) until the file changes
                entries[path] = entry;
            } else if (rc != -1) {
                blocked.insert(path);  // crashed or failed; -1 (timed out) is tried again next time
            }
            save();
        }
    };
    std::vector<std::thread> threads;
    for (int n = 0; n < kHelpers && n < int(todo.size()); ++n) threads.emplace_back(helper, n);
    for (auto& t : threads) t.join();
    return entries;
}

bool runScanHelper(int argc, const char* const* argv, int& rc) {
    if (argc != 5 || std::string(argv[1]) != "--scan") return false;
#ifdef _WIN32
    // A plug-in that crashes ends the helper quietly, without Windows' error dialog.
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);  // as on the bridge's main thread
#endif
    const std::string format = argv[2], path = argv[3];
    json entry;
#ifdef DAW_BRIDGE_VST3
    if (format == "VST3") entry = vst3ScanFile(path);
#endif
#ifdef DAW_BRIDGE_CLAP
    if (format == "CLAP") entry = clapScanFile(path);
#endif
    rc = entry.is_object() && writeFile(argv[4], entry.dump()) ? 0 : 1;
    // Leave without unloading: some plug-ins crash in their own exit code,
    // which would read as a crash during the scan.
    std::_Exit(rc);
}

}  // namespace bridge
