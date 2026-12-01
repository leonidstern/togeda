// The Togeda window's page server (Leo 2026-11-08: the offline main DAW is a
// window in Togeda Bridge). It serves the web build that ships inside the app
// (Contents/Resources/web) over plain HTTP on 127.0.0.1:47801, the way
// Cloudflare Pages serves studio.togeda.app: clean page URLs, /p/* and /r/*
// to their pages (web/public/_redirects) and the headers of web/public/_headers,
// so the page is cross-origin isolated (the engine needs SharedArrayBuffer;
// WebKit gives a custom URL scheme no SharedArrayBuffer, a loopback address
// does). A fixed port keeps one origin, so the page's storage stays put.
//
// It answers only GET and HEAD for files under the folder, and only with Host
// 127.0.0.1:<port> or localhost:<port> (a DNS rebinding page gets 421).
#pragma once

#include <atomic>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Server.h"  // Sock
#include "Util.h"

namespace bridge {

constexpr int kAppPort = 47801;

class AppServer {
public:
    explicit AppServer(fs::path root, int port = kAppPort);
    ~AppServer() { stop(); }
    // Binds 127.0.0.1:port. False when the port is taken or the folder has no index.html.
    bool start();
    void stop();
    std::string origin() const { return "http://127.0.0.1:" + std::to_string(port_); }
    // Serves another build from now on (a newer Togeda the app downloaded,
    // old_app/mac/WebUpdate.h); the page picks it up when it loads again.
    void setRoot(fs::path root);
    fs::path root() const;
    int port() const { return port_; }

    // The file a request path is served from, "" for none (exposed for tests).
    fs::path resolve(const std::string& path) const;

private:
    static fs::path resolveIn(const fs::path& base, const std::string& target);
    void acceptLoop();
    void serve(Sock fd);
    mutable std::mutex rootMutex_;
    fs::path root_;
    // The build's Content-Security-Policy (app-csp.txt, written by
    // web/vite.config.ts with the services it was built for); "" sends none.
    std::string csp_;
    std::string csp() const;
    int port_;
    Sock listenFd_ = kNoSocket;
    std::atomic<bool> running_{false};
    std::thread acceptThread_;
    std::mutex mutex_;
    struct Worker {
        std::thread thread;
        std::shared_ptr<std::atomic<bool>> done;
    };
    std::vector<Worker> workers_;
    std::vector<Sock> open_;  // connection sockets, shut down by stop()
};

}  // namespace bridge
