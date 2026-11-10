#pragma once
// Togeda for Windows updates itself (the Mac app uses Sparkle). A
// thread checks DAW_BRIDGE_WINDOWS_FEED soon after start and then hourly,
// downloads a newer build next to the running .exe and checks its Ed25519
// signature with the key Sparkle uses (core/Update.h). The app then calls
// install() while no audio goes through: the running .exe is renamed to
// "<name>.old.exe" (Windows allows renaming a running program), the new one
// takes its name (an install from before the rename keeps "Togeda
// Bridge.exe") and starts with --updated, and this one quits. No installer;
// a file the bridge downloads itself carries no "from the internet" mark, so
// SmartScreen doesn't ask again.
#include <atomic>
#include <filesystem>
#include <string>
#include <thread>
#include <vector>
#include <cstdint>

namespace bridge {

// HTTPS GET through WinHTTP (the system's TLS and proxy settings): false on
// any failure, a status other than 200 or more than `max` bytes.
bool httpGet(const std::string& url, std::vector<uint8_t>& out, size_t max);

class Updater {
public:
    Updater();
    ~Updater();
    // A verified update is waiting next to the .exe.
    bool ready() const { return ready_.load(); }
    // Its version ("0.1.131"), once ready().
    const std::string& version() const { return version_; }
    // Swaps the files and starts the new version. The caller quits on true.
    bool install();
    // Builds without the update key don't check.
    static bool enabled();

private:
    void run();
    bool check();

    std::filesystem::path exe_, next_, old_;
    std::string version_;
    std::atomic<bool> ready_{false}, quit_{false};
    void* wake_ = nullptr;  // event that ends the hourly wait
    std::thread thread_;
};

}  // namespace bridge
