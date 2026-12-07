// Small helpers shared by the bridge core: files, child processes, encodings.
#pragma once

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <functional>
#include <string>
#include <vector>

#include "daw/rt.h"

namespace bridge {

namespace fs = std::filesystem;

std::string readFile(const fs::path& p);
bool writeFile(const fs::path& p, const std::string& data, bool privateFile = false);
// Up to `max` bytes of a file from `offset` (a piece handed out in turns); `size` is the whole file's. False when it
// isn't a plain file, is over `limit` bytes, the offset is past its end, or the read comes back short.
bool readFileChunk(const fs::path& file, uint64_t offset, size_t max, uint64_t limit, std::vector<uint8_t>& out,
                   uint64_t& size);

// fopen for any path (Windows: the UTF-16 name, so non-English names open),
// and 64-bit seeks (Windows' long is 32 bits: files past 2 GB).
std::FILE* openFile(const fs::path& p, const char* mode);
bool seekFile(std::FILE* f, int64_t offset, int origin);  // origin: SEEK_SET, SEEK_CUR, SEEK_END
int64_t tellFile(std::FILE* f);

// How runProcess runs a program besides its arguments.
struct ProcessOptions {
    const std::atomic<bool>* cancel = nullptr;
    // Below normal priority (Mac utility QoS, Windows below normal, nice 10),
    // so plug-in scans can't take time from the audio threads.
    bool background = false;
    // Called while waiting; true means the program made progress, and the
    // timeout starts again from then.
    std::function<bool()> progressed;
};

constexpr int kProcessTimedOut = -3;

// Runs a program (argv[0] is its full path) and waits up to timeoutMs.
// Returns its exit code; -1 when it could not start or was cancelled, and
// kProcessTimedOut when it timed out (both killed); -2 when it died from a
// signal (a crash).
int runProcess(const std::vector<std::string>& argv, int timeoutMs, const ProcessOptions& options = {});

// False with DAW_BRIDGE_SYSTEM_PLUGINS=0: VST3 and CLAP scans then read only the
// extra folders, not the standard ones or $CLAP_PATH (tests on a Mac that has
// plug-ins installed, like CI on the Mac Studio).
inline bool systemPluginFolders() {
    const char* v = std::getenv("DAW_BRIDGE_SYSTEM_PLUGINS");
    return !(v && std::string(v) == "0");
}

// Between folders in a path list variable ($CLAP_PATH, DAW_BRIDGE_VST3_PATH).
constexpr char kPathListSeparator = ':';

// The folders a path list variable names (DAW_BRIDGE_VST3_PATH, DAW_BRIDGE_CLAP_PATH), empty parts skipped.
inline std::vector<std::string> pathListFrom(const char* var) {
    std::vector<std::string> dirs;
    const char* v = std::getenv(var);
    std::string d;
    for (const char* c = v ? v : ""; ; ++c) {
        if (*c == kPathListSeparator || *c == 0) {
            if (!d.empty()) dirs.push_back(d);
            d.clear();
            if (*c == 0) break;
        } else {
            d += *c;
        }
    }
    return dirs;
}

// This executable's full path.
std::string selfPath();


// Preset files for one plug-in in a format's standard folders: files with
// extension `ext` (".vstpreset") under <root>/<vendor>/<plug-in name>/ in
// each root, sorted by sub-folder and name, at most `limit`. `folder` is the
// sub-folder a file lies in, "" at the top.
struct PresetFile {
    fs::path path;
    std::string name;
    std::string folder;
};
std::vector<PresetFile> presetFiles(const std::vector<fs::path>& roots, const std::string& vendor,
                                    const std::string& name, const std::string& ext, size_t limit = 500);
// The folders VST3 preset files go in (VST3 SDK, "Preset Locations"), the user's first.
std::vector<fs::path> vst3PresetRoots();

std::string base64Encode(const uint8_t* data, size_t n);
inline std::string base64Encode(const std::vector<uint8_t>& v) { return base64Encode(v.data(), v.size()); }
bool base64Decode(const std::string& s, std::vector<uint8_t>& out);
std::string hex(const uint8_t* data, size_t n);

// Seconds since the epoch, and a monotonic clock in milliseconds.
double nowMs() DAW_NONBLOCKING;  // the steady clock, in ms (audio threads too)
// CPU time the calling thread has used, in milliseconds (not time spent waiting).
double threadCpuMs();
// CPU time of the whole process, in ms.
double processCpuMs();
// CPU time the connection threads spent streaming (TLS and WebSocket), in
// milliseconds since start: the part of the bridge's CPU that isn't plug-ins.
void addNetCpuMs(double ms);
double netCpuMs();
// SHA-256 of `data` in lowercase hex.
std::string sha256Hex(const std::string& data);

}  // namespace bridge
