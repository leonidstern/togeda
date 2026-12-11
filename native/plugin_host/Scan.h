// Reading what plug-in files hold, in helper processes. Opening a VST3 or
// CLAP file runs the plug-in's own code (copy protection, licence checks),
// which can take seconds per file or crash. On the main thread that froze the
// window for minutes (Leo, 2026-10-27), and a force quit lost the whole scan.
//
// So files are opened by `<this executable> --scan <format> <list> <out>`,
// four helpers at a time from the bridge's scan thread, each reading a batch
// of files at below normal priority. A format can describe a file without
// opening it (VST3's moduleinfo.json); only the rest go to helpers. Results
// are cached by path and modification time and the cache is saved as they
// come in, so a quit keeps what was scanned. A file whose helper crashes, or
// that doesn't finish loading within a minute (a licence dialog, say), is
// skipped until Rescan, as DAWs do; the window lists them.
#pragma once

#include <atomic>
#include <functional>
#include <string>
#include <vector>

#include <nlohmann/json.hpp>

#include "Util.h"

namespace bridge {

// Opens one file in this process and describes it (the format's scan).
using ScanFile = std::function<nlohmann::json(const std::string& path)>;

// One format's scanner: `format` names it on the helper's command line,
// `cacheFile` keeps results under `key` ("bundles", "files") plus "blocked".
struct ScanSpec {
    std::string format;
    fs::path cacheFile;
    std::string key;
    // Describes a file without running its code, or returns null to have a
    // helper open it. Optional.
    std::function<nlohmann::json(const std::string& path)> quick;
    bool retry = false;  // Rescan: try the skipped files again
};

struct ScanResult {
    nlohmann::json entries;            // path -> what the format's scan returned
    std::vector<std::string> skipped;  // paths whose helper crashed
    std::vector<std::string> hung;     // paths that didn't finish loading in time
};

// Entries for every path that isn't skipped, scanning only the new or
// changed ones.
ScanResult scanInHelpers(const ScanSpec& spec, const std::vector<std::string>& paths, const std::atomic<bool>& cancel);

// A skipped file's name for the window: "Overstayer Saturator.vst3" -> "Overstayer Saturator".
std::vector<std::string> fileNames(const std::vector<std::string>& paths);

// A file kept for the whole computer beside the shared plug-in scans (~/Library/Caches/Togeda/<name> in the
// person's real home, whatever HOME says): what every Togeda on it learned about its plug-ins. Empty when
// DAW_BRIDGE_SCAN_SHARED is "off"; another file named there puts these beside it.
fs::path sharedCachePath(const std::string& name);

// The app's helper when there is one (macOS: Contents/Helpers/Togeda
// Helper.app), otherwise this executable: scans and plug-ins in their own
// process (RemoteHost.h) run in it.
std::string helperPath();
// The program plug-in scans run in: helperPath(), or on Linux togeda-helper when it's installed beside this one.
std::string scanHelperPath();

// For main(): runs `--scan <format> <list> <out>` here, before anything else
// starts: each path in the list file (NUL-separated: a path may hold a
// newline) is described as a line of JSON in out, {"i": n, "entry": {...}},
// as soon as it's read. Returns false when the arguments aren't a scan; then
// rc is unset.
bool runScanHelper(int argc, const char* const* argv, int& rc);

}  // namespace bridge
