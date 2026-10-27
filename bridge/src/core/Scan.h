// Reading what plug-in files hold, in helper processes. Opening a VST3 or
// CLAP file runs the plug-in's own code (copy protection, licence checks),
// which can take seconds per file or crash. On the main thread that froze the
// window for minutes (Leo, 2026-10-27), and a force quit lost the whole scan.
//
// So each file is opened by `<this executable> --scan <format> <path> <out>`,
// at most four at a time, from the bridge's scan thread. Results are cached by
// path and modification time and the cache is saved after every file, so a
// quit keeps what was scanned. A helper that crashes or fails blocks its path
// from then on; one that times out (a licence dialog, say) is tried again at
// the next scan.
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
};

// Entries (path -> what the format's scan returned) for every path that isn't
// blocked, scanning in helpers only the new or changed ones.
nlohmann::json scanInHelpers(const ScanSpec& spec, const std::vector<std::string>& paths,
                             const std::atomic<bool>& cancel);

// For main(): runs `--scan <format> <path> <out>` here, before anything else
// starts. Returns false when the arguments aren't a scan; then rc is unset.
bool runScanHelper(int argc, const char* const* argv, int& rc);

}  // namespace bridge
