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

// This executable's full path.
std::string selfPath();

std::string base64Encode(const uint8_t* data, size_t n);
inline std::string base64Encode(const std::vector<uint8_t>& v) { return base64Encode(v.data(), v.size()); }
bool base64Decode(const std::string& s, std::vector<uint8_t>& out);
std::string hex(const uint8_t* data, size_t n);

// Seconds since the epoch, and a monotonic clock in milliseconds.
double nowMs();

}  // namespace bridge
