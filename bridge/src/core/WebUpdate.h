// Keeps the Togeda window's Togeda up to date on Windows (the Mac app does the
// same in mac/WebUpdate.mm; Leo 2026-11-08, "what's next" rec 2): the app
// ships with the web build of its own release, and while online it downloads
// the newest one from studio.togeda.app, so web changes don't wait for an app
// release.
//
// A build lists every file with its size and SHA-256 in /app-files.json
// (web/vite.config.ts). Files the build being served already has are copied
// from it; the rest are downloaded and checked. A build is used only once all
// its files are in: <data>/Web/<build>/, named in <data>/Web/current.json.
// The newest by its build time wins against the app's own copy, so an app
// update with a newer page never runs an older download.
#pragma once

#include <atomic>
#include <condition_variable>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>

#include "Util.h"

namespace bridge {

// GET url into body; false on any failure or a status other than 200. At most `max` bytes.
using HttpGet = std::function<bool(const std::string& url, std::string& body, size_t max)>;

class WebUpdater {
public:
    // `source` is the site's address ("https://studio.togeda.app/"); `postMain` runs onReady on the main thread.
    WebUpdater(fs::path bundled, fs::path store, std::string source, HttpGet get,
               std::function<void(std::function<void()>)> postMain);
    ~WebUpdater();
    // The folder to serve: the app's own build or a newer complete download.
    fs::path bestRoot() const;
    // Checks a little after start, then every hour; a newer complete build calls onReady (main thread).
    void start(const fs::path& serving);
    void checkNow();
    // The build now served changed (it switched to onReady's folder). Main thread.
    void serving(const fs::path& root);
    std::function<void(const fs::path& root)> onReady;

    // One check, on this thread (tests): the new build's folder, or "".
    fs::path fetchOnce(const fs::path& serving, const fs::path& best);

    static std::string timeOf(const fs::path& dir);

private:
    void run();
    void prune();
    fs::path downloaded() const;

    fs::path bundled_, store_;
    std::string source_;
    HttpGet get_;
    std::function<void(std::function<void()>)> postMain_;
    std::mutex mutex_;
    std::condition_variable wake_;
    fs::path serving_, ready_;
    bool check_ = false, quit_ = false;
    std::thread thread_;
    std::shared_ptr<std::atomic<bool>> alive_ = std::make_shared<std::atomic<bool>>(true);  // read by queued notifications
};

// SHA-256 of `data` in lowercase hex.
std::string sha256Hex(const std::string& data);

}  // namespace bridge
