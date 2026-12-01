#include "AppServer.h"
#include "AudioPriority.h"

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

#include <algorithm>
#include <cctype>
#include <cerrno>
#include <cstring>
#include <fstream>
#include <map>
#include <memory>

namespace bridge {

namespace {

#ifdef _WIN32
// Winsock (the Togeda window on Windows, 2026-11-10): the same server.
constexpr int MSG_NOSIGNAL_FLAG = 0;
int pollOne(Sock s, short events, int ms) {
    WSAPOLLFD p{s, events, 0};
    return WSAPoll(&p, 1, ms);
}
void closeSock(Sock s) { ::closesocket(s); }
void shutSock(Sock s) { ::shutdown(s, SD_BOTH); }
bool retry() { return WSAGetLastError() == WSAEINTR; }
bool blocked() { return WSAGetLastError() == WSAEWOULDBLOCK; }
using ioret = int;
#else
#ifdef MSG_NOSIGNAL
constexpr int MSG_NOSIGNAL_FLAG = MSG_NOSIGNAL;  // Linux
#else
constexpr int MSG_NOSIGNAL_FLAG = 0;  // macOS: SO_NOSIGPIPE on the socket
#endif
int pollOne(Sock s, short events, int ms) {
    pollfd p{s, events, 0};
    return ::poll(&p, 1, ms);
}
void closeSock(Sock s) { ::close(s); }
void shutSock(Sock s) { ::shutdown(s, SHUT_RDWR); }
bool retry() { return errno == EINTR; }
bool blocked() { return errno == EAGAIN || errno == EWOULDBLOCK; }
using ioret = ssize_t;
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

bool sendAll(Sock fd, const char* data, size_t n) {
    while (n > 0) {
        const ioret w = ::send(fd, data, int(std::min<size_t>(n, 1 << 20)), MSG_NOSIGNAL_FLAG);
        if (w < 0) {
            if (retry()) continue;
            if (blocked()) {
                if (pollOne(fd, POLLOUT, kIdleMs) <= 0) return false;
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

fs::path AppServer::resolve(const std::string& target) const { return resolveIn(root(), target); }

fs::path AppServer::resolveIn(const fs::path& base, const std::string& target) {
    const std::string path = cleanPath(target);
    if (path.empty()) return {};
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
#ifdef _WIN32
    static const bool wsa = [] {
        WSADATA d;
        return WSAStartup(MAKEWORD(2, 2), &d) == 0;
    }();
    if (!wsa) return false;
#endif
    listenFd_ = ::socket(AF_INET, SOCK_STREAM, 0);
    if (listenFd_ == kNoSocket) return false;
    int on = 1;
#ifdef _WIN32
    // Windows' SO_REUSEADDR would let another program take the port too (wire/Server.cpp does the same).
    ::setsockopt(listenFd_, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, reinterpret_cast<const char*>(&on), sizeof on);
#else
    ::setsockopt(listenFd_, SOL_SOCKET, SO_REUSEADDR, &on, sizeof on);
#endif
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(uint16_t(port_));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (::bind(listenFd_, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0 || ::listen(listenFd_, 32) != 0) {
        closeSock(listenFd_);
        listenFd_ = kNoSocket;
        return false;
    }
    running_ = true;
    acceptThread_ = std::thread([this] { acceptLoop(); });
    return true;
}

void AppServer::stop() {
    if (!running_.exchange(false)) return;
    shutSock(listenFd_);
    closeSock(listenFd_);
    if (acceptThread_.joinable()) acceptThread_.join();
    std::vector<Worker> workers;
    {
        std::lock_guard<std::mutex> l(mutex_);
        for (Sock fd : open_) shutSock(fd);
        workers.swap(workers_);
    }
    for (auto& w : workers)
        if (w.thread.joinable()) w.thread.join();
    listenFd_ = kNoSocket;
}

void AppServer::acceptLoop() {
    while (running_) {
        if (pollOne(listenFd_, POLLIN, 500) <= 0) continue;
        const Sock fd = ::accept(listenFd_, nullptr, nullptr);
        if (fd == kNoSocket) continue;
#ifdef SO_NOSIGPIPE
        int on = 1;
        ::setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, sizeof on);
#endif
        // A client that stops reading must not hold a send (and the file) past the idle time.
#ifdef _WIN32
        DWORD sndMs = kIdleMs;
        ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, reinterpret_cast<const char*>(&sndMs), sizeof sndMs);
#else
        timeval snd{kIdleMs / 1000, 0};
        ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &snd, sizeof snd);
#endif
        int nodelay = 1;
        ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, reinterpret_cast<const char*>(&nodelay), sizeof nodelay);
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
                                closeSock(fd);
                                *done = true;
                            }),
                            done});
        for (auto& w : finished) w.thread.join();  // already returned
    }
}

void AppServer::serve(Sock fd) {
    std::string buf;
    char chunk[8192];
    while (running_) {
        // One request head.
        size_t end;
        while ((end = buf.find("\r\n\r\n")) == std::string::npos) {
            if (buf.size() > kMaxHead) return;
            if (pollOne(fd, POLLIN, kIdleMs) <= 0) return;
            const ioret r = ::recv(fd, chunk, sizeof chunk, 0);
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
        // One build for the file and the policy it is sent with (setRoot may run between).
        fs::path base;
        std::string policy;
        {
            std::lock_guard<std::mutex> l(rootMutex_);
            base = root_;
            policy = csp_;
        }
        const std::string port = ":" + std::to_string(port_);
        if (host != "127.0.0.1" + port && host != "localhost" + port) {
            status = "421 Misdirected Request";
            body = "Not here.\n";
        } else if (method != "GET" && method != "HEAD") {
            status = "405 Method Not Allowed";
            body = "Only GET.\n";
        } else if ((file = resolveIn(base, target)).empty()) {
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
        std::string res = "HTTP/1.1 " + status + "\r\nContent-Type: " + type +
                          "\r\nContent-Length: " + std::to_string(out.size()) +
                          "\r\nCross-Origin-Opener-Policy: same-origin"
                          "\r\nCross-Origin-Embedder-Policy: require-corp"
                          // The picture's code frame (web/src/arrange/codePicture.ts) is sandboxed, so another origin:
                          // its one script must say it may be read there.
                          "\r\nCross-Origin-Resource-Policy: " + std::string(path == "/picture-frame.js" ? "cross-origin" : "same-origin") +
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
