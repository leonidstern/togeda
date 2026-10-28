// Small helpers shared by the bridge core: files, child processes, encodings.
#pragma once

#include <atomic>
#include <cstdint>
#include <filesystem>
#include <string>
#include <vector>

namespace bridge {

namespace fs = std::filesystem;

std::string readFile(const fs::path& p);
bool writeFile(const fs::path& p, const std::string& data, bool privateFile = false);

// Runs a program (argv[0] is its full path) and waits up to timeoutMs.
// Returns its exit code, or -1 when it could not start, timed out or was
// cancelled (then it is killed); -2 when it died from a signal (a crash).
int runProcess(const std::vector<std::string>& argv, int timeoutMs, const std::atomic<bool>* cancel = nullptr);

// Between folders in a path list variable ($CLAP_PATH, DAW_BRIDGE_VST3_PATH).
#ifdef _WIN32
constexpr char kPathListSeparator = ';';
#else
constexpr char kPathListSeparator = ':';
#endif

// This executable's full path.
std::string selfPath();

#ifdef _WIN32
// UTF-8 (all strings in the bridge) to and from Windows' UTF-16.
std::wstring toWide(const std::string& s);
std::string toUtf8(const std::wstring& w);
#endif

std::string base64Encode(const uint8_t* data, size_t n);
inline std::string base64Encode(const std::vector<uint8_t>& v) { return base64Encode(v.data(), v.size()); }
bool base64Decode(const std::string& s, std::vector<uint8_t>& out);
std::string hex(const uint8_t* data, size_t n);

// Seconds since the epoch, and a monotonic clock in milliseconds.
double nowMs();
// CPU time the calling thread has used, in milliseconds (not time spent waiting).
double threadCpuMs();
// CPU time of the whole process, in ms.
double processCpuMs();
// CPU time the connection threads spent streaming (TLS and WebSocket), in
// milliseconds since start: the part of the bridge's CPU that isn't plug-ins.
void addNetCpuMs(double ms);
double netCpuMs();

}  // namespace bridge
