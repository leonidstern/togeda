#include "AppServer.h"
#include "AudioPriority.h"

#ifndef _WIN32

#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cstring>
#include <fstream>
#include <map>
#include <memory>

namespace bridge {

namespace {

#ifdef MSG_NOSIGNAL
constexpr int MSG_NOSIGNAL_FLAG = MSG_NOSIGNAL;  // Linux
#else
constexpr int MSG_NOSIGNAL_FLAG = 0;  // macOS: SO_NOSIGPIPE on the socket
#endif

// Idle keep-alive connections close after this long.
constexpr int kIdleMs = 15000;
constexpr size_t kMaxHead = 16 * 1024;

std::string lower(std::string s) {
    for (auto& c : s) c = char(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string mimeFor(const fs::path& p) {
    static const std::map<std::string, std::string> types = {
        {".html", "text/html; charset=utf-8"},  {".js", "text/javascript; charset=utf-8"},
        {".mjs", "text/javascript; charset=utf-8"}, {".css", "text/css; charset=utf-8"},
        {".json", "application/json"},          {".wasm", "application/wasm"},
        {".svg", "image/svg+xml"},              {".png", "image/png"},
        {".jpg", "image/jpeg"},                 {".jpeg", "image/jpeg"},
        {".webp", "image/webp"},                {".ico", "image/x-icon"},
        {".woff2", "font/woff2"},               {".woff", "font/woff"},
        {".ttf", "font/ttf"},                   {".otf", "font/otf"},
        {".txt", "text/plain; charset=utf-8"},  {".map", "application/json"},
        {".webmanifest", "application/manifest+json"}, {".xml", "application/xml"},
        {".mp4", "video/mp4"},                  {".webm", "video/webm"},
        {".m4a", "audio/mp4"},                  {".wav", "audio/wav"},
        {".opus", "audio/ogg"},                 {".data", "application/octet-stream"},
    };
    const auto it = types.find(lower(p.extension().string()));
    return it == types.end() ? "application/octet-stream" : it->second;
}

int hexDigit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

// Percent-decoded path without query or fragment; "" when it can't be one of ours.
std::string cleanPath(const std::string& target) {
    std::string raw = target.substr(0, target.find_first_of("?#"));
    if (raw.empty() || raw[0] != '/') return "";
    std::string out;
    for (size_t i = 0; i < raw.size(); i++) {
        if (raw[i] == '%' && i + 2 < raw.size() && hexDigit(raw[i + 1]) >= 0 && hexDigit(raw[i + 2]) >= 0) {
            out += char(hexDigit(raw[i + 1]) * 16 + hexDigit(raw[i + 2]));
            i += 2;
        } else {
            out += raw[i];
        }
    }
    if (out.find('\0') != std::string::npos || out.find('\\') != std::string::npos) return "";
    // No step outside the folder: "..", "." and empty parts are refused.
    size_t start = 1;
    while (start <= out.size()) {
        const size_t end = std::min(out.find('/', start), out.size());
        const std::string part = out.substr(start, end - start);
        if (part == ".." || part == ".") return "";
        start = end + 1;
    }
    return out;
}

bool sendAll(int fd, const char* data, size_t n) {
    while (n > 0) {
        const ssize_t w = ::send(fd, data, n, MSG_NOSIGNAL_FLAG);
        if (w < 0) {
            if (errno == EINTR) continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                pollfd p{fd, POLLOUT, 0};
                if (::poll(&p, 1, kIdleMs) <= 0) return false;
                continue;
            }
            return false;
        }
        data += w;
        n -= size_t(w);
    }
    return true;
}

}  // namespace

namespace {
// One line, no CR/LF (it goes into a header), or nothing.
std::string readCsp(const fs::path& root) {
    std::error_code ec;
    if (!fs::is_regular_file(root / "app-csp.txt", ec)) return "";
    std::string s = readFile(root / "app-csp.txt");
    if (s.size() > 4096 || s.find_first_of("\r\n") != std::string::npos) return "";
    return s;
}
}  // namespace

AppServer::AppServer(fs::path root, int port) : root_(std::move(root)), csp_(readCsp(root_)), port_(port) {}

std::string AppServer::csp() const {
    std::lock_guard<std::mutex> l(rootMutex_);
    return csp_;
}

void AppServer::setRoot(fs::path root) {
    std::string csp = readCsp(root);
    std::lock_guard<std::mutex> l(rootMutex_);
    root_ = std::move(root);
    csp_ = std::move(csp);
}

fs::path AppServer::root() const {
    std::lock_guard<std::mutex> l(rootMutex_);
    return root_;
}

fs::path AppServer::resolve(const std::string& target) const {
    const std::string path = cleanPath(target);
    if (path.empty()) return {};
    const fs::path base = root();
    const auto file = [&](const std::string& rel) -> fs::path {
        std::error_code ec;
        const fs::path p = base / fs::path(rel).relative_path();
        return fs::is_regular_file(p, ec) ? p : fs::path();
    };
    // web/public/_redirects: a project page and a reviewer's link show their pages.
    if (path.rfind("/p/", 0) == 0) return file("arrange.html");
    if (path.rfind("/r/", 0) == 0) return file("review.html");
    if (path == "/") return file("index.html");
    if (path.back() == '/') return file(path + "index.html");
    if (auto f = file(path); !f.empty()) return f;
    return file(path + ".html");  // Pages' clean URLs: /arrange is arrange.html
}

bool AppServer::start() {
    if (running_) return true;
    std::error_code ec;
    if (!fs::is_regular_file(root() / "index.html", ec)) return false;
    listenFd_ = ::socket(AF_INET, SOCK_STREAM, 0);
    if (listenFd_ < 0) return false;
    int on = 1;
    ::setsockopt(listenFd_, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(uint16_t(port_));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (::bind(listenFd_, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0 || ::listen(listenFd_, 32) != 0) {
        ::close(listenFd_);
        listenFd_ = -1;
        return false;
    }
    running_ = true;
    acceptThread_ = std::thread([this] { acceptLoop(); });
    return true;
}

void AppServer::stop() {
    if (!running_.exchange(false)) return;
    ::shutdown(listenFd_, SHUT_RDWR);
    ::close(listenFd_);
    if (acceptThread_.joinable()) acceptThread_.join();
    std::vector<Worker> workers;
    {
        std::lock_guard<std::mutex> l(mutex_);
        for (int fd : open_) ::shutdown(fd, SHUT_RDWR);
        workers.swap(workers_);
    }
    for (auto& w : workers)
        if (w.thread.joinable()) w.thread.join();
    listenFd_ = -1;
}

void AppServer::acceptLoop() {
    while (running_) {
        pollfd p{listenFd_, POLLIN, 0};
        if (::poll(&p, 1, 500) <= 0) continue;
        const int fd = ::accept(listenFd_, nullptr, nullptr);
        if (fd < 0) continue;
#ifdef SO_NOSIGPIPE
        int on = 1;
        ::setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
#endif
        int nodelay = 1;
        ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &nodelay, sizeof nodelay);
        // A web view keeps about six connections; finished ones are joined as new ones come.
        std::vector<Worker> finished;
        std::lock_guard<std::mutex> l(mutex_);
        for (auto it = workers_.begin(); it != workers_.end();) {
            if (*it->done) { finished.push_back(std::move(*it)); it = workers_.erase(it); }
            else ++it;
        }
        open_.push_back(fd);
        auto done = std::make_shared<std::atomic<bool>>(false);
        workers_.push_back({std::thread([this, fd, done] {
                                audio_priority::userInitiated();  // the page's files, never before sound
                                serve(fd);
                                {
                                    std::lock_guard<std::mutex> l2(mutex_);
                                    open_.erase(std::remove(open_.begin(), open_.end(), fd), open_.end());
                                }
                                ::close(fd);
                                *done = true;
                            }),
                            done});
        for (auto& w : finished) w.thread.join();  // already returned
    }
}

void AppServer::serve(int fd) {
    std::string buf;
    char chunk[8192];
    while (running_) {
        // One request head.
        size_t end;
        while ((end = buf.find("\r\n\r\n")) == std::string::npos) {
            if (buf.size() > kMaxHead) return;
            pollfd p{fd, POLLIN, 0};
            if (::poll(&p, 1, kIdleMs) <= 0) return;
            const ssize_t r = ::recv(fd, chunk, sizeof chunk, 0);
            if (r <= 0) return;
            buf.append(chunk, size_t(r));
        }
        const std::string head = buf.substr(0, end);
        buf.erase(0, end + 4);

        const size_t lineEnd = head.find("\r\n");
        const std::string line = head.substr(0, lineEnd);
        const size_t s1 = line.find(' '), s2 = line.find(' ', s1 + 1);
        if (s1 == std::string::npos || s2 == std::string::npos) return;
        const std::string method = line.substr(0, s1), target = line.substr(s1 + 1, s2 - s1 - 1);
        std::string host;
        bool close = line.substr(s2 + 1) == "HTTP/1.0";
        size_t pos = lineEnd == std::string::npos ? head.size() : lineEnd + 2;
        while (pos < head.size()) {
            const size_t e = std::min(head.find("\r\n", pos), head.size());
            const std::string h = head.substr(pos, e - pos);
            const size_t colon = h.find(':');
            if (colon != std::string::npos) {
                const std::string name = lower(h.substr(0, colon));
                std::string value = h.substr(colon + 1);
                value.erase(0, value.find_first_not_of(" \t"));
                if (name == "host") host = lower(value);
                if (name == "connection" && lower(value) == "close") close = true;
                if (name == "content-length" || name == "transfer-encoding") close = true;  // no bodies here
            }
            pos = e + 2;
        }

        std::string status = "200 OK", type = "text/plain; charset=utf-8", body;
        fs::path file;
        const std::string port = ":" + std::to_string(port_);
        if (host != "127.0.0.1" + port && host != "localhost" + port) {
            status = "421 Misdirected Request";
            body = "Not here.\n";
        } else if (method != "GET" && method != "HEAD") {
            status = "405 Method Not Allowed";
            body = "Only GET.\n";
        } else if ((file = resolve(target)).empty()) {
            status = "404 Not Found";
            body = "Not found.\n";
        }

        std::string fileData;
        if (!file.empty()) {
            fileData = readFile(file);
            type = mimeFor(file);
        }
        const std::string& out = file.empty() ? body : fileData;
        const std::string path = cleanPath(target);
        // web/public/_headers: hashed files never change, pages and the rest always ask again.
        const bool immutable = path.rfind("/assets/", 0) == 0 || path.rfind("/engine/", 0) == 0 || path.rfind("/fonts/", 0) == 0;
        // The page may talk only to this build's own files and services (Leo 2026-11-08, best practices).
        const std::string policy = csp();
        std::string res = "HTTP/1.1 " + status + "\r\nContent-Type: " + type +
                          "\r\nContent-Length: " + std::to_string(out.size()) +
                          "\r\nCross-Origin-Opener-Policy: same-origin"
                          "\r\nCross-Origin-Embedder-Policy: require-corp"
                          "\r\nCross-Origin-Resource-Policy: same-origin"
                          "\r\nX-Content-Type-Options: nosniff"
                          "\r\nReferrer-Policy: strict-origin-when-cross-origin" +
                          (policy.empty() ? std::string() : "\r\nContent-Security-Policy: " + policy) +
                          "\r\nCache-Control: " +
                          std::string(immutable ? "public, max-age=31536000, immutable" : "no-cache") +
                          "\r\nConnection: " + (close ? "close" : "keep-alive") + "\r\n\r\n";
        if (!sendAll(fd, res.data(), res.size())) return;
        if (method != "HEAD" && !sendAll(fd, out.data(), out.size())) return;
        if (close) return;
    }
}

}  // namespace bridge

#else  // Windows: the Togeda window is Mac only for now.

namespace bridge {
AppServer::AppServer(fs::path root, int port) : root_(std::move(root)), port_(port) {}
std::string AppServer::csp() const { return csp_; }
void AppServer::setRoot(fs::path root) { root_ = std::move(root); }
fs::path AppServer::root() const { return root_; }
fs::path AppServer::resolve(const std::string&) const { return {}; }
bool AppServer::start() { return false; }
void AppServer::stop() {}
void AppServer::acceptLoop() {}
void AppServer::serve(int) {}
}  // namespace bridge

#endif
