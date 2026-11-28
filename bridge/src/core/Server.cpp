#include "Server.h"
#include "Util.h"

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#else
#include <arpa/inet.h>
#include <cerrno>
#include <fcntl.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>
#include <unistd.h>
#endif

#include <mbedtls/base64.h>
#include <mbedtls/net_sockets.h>
#include <mbedtls/sha1.h>
#include <mbedtls/ssl.h>

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstring>
#include <map>

#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0  // macOS: SO_NOSIGPIPE on the socket instead; Windows has no SIGPIPE
#endif

namespace bridge {

namespace {

// The few socket calls that differ between Winsock and POSIX.
#ifdef _WIN32
using pollfd_t = WSAPOLLFD;
int pollSockets(pollfd_t* fds, unsigned n, int ms) { return WSAPoll(fds, ULONG(n), ms); }
void closeSocket(Sock s) { ::closesocket(s); }
bool wouldBlock() {
    const int e = WSAGetLastError();
    return e == WSAEWOULDBLOCK || e == WSAEINTR;
}
void setNonBlocking(Sock s) {
    u_long one = 1;
    ::ioctlsocket(s, FIONBIO, &one);
}
constexpr int kShutBoth = SD_BOTH;
#else
using pollfd_t = pollfd;
int pollSockets(pollfd_t* fds, unsigned n, int ms) { return ::poll(fds, nfds_t(n), ms); }
void closeSocket(Sock s) { ::close(s); }
bool wouldBlock() { return errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR; }
void setNonBlocking(Sock s) { fcntl(s, F_SETFL, fcntl(s, F_GETFL) | O_NONBLOCK); }
constexpr int kShutBoth = SHUT_RDWR;
#endif

// Wakes a connection's poll from other threads: a loopback UDP socket
// connected to itself (Windows can't poll pipes, so both platforms use it).
class Waker {
public:
    Waker() {
        s_ = ::socket(AF_INET, SOCK_DGRAM, 0);
        if (s_ == kNoSocket) return;
        sockaddr_in a{};
        a.sin_family = AF_INET;
        a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        socklen_t len = sizeof a;
        if (::bind(s_, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0 ||
            ::getsockname(s_, reinterpret_cast<sockaddr*>(&a), &len) != 0 ||
            ::connect(s_, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0) {
            closeSocket(s_);
            s_ = kNoSocket;
            return;
        }
        setNonBlocking(s_);
    }
    ~Waker() {
        if (s_ != kNoSocket) closeSocket(s_);
    }
    Sock socket() const { return s_; }
    void wake() {
        const char c = 1;
        if (s_ != kNoSocket) ::send(s_, &c, 1, 0);
    }
    void drain() {
        char buf[256];
        while (s_ != kNoSocket && ::recv(s_, buf, sizeof buf, 0) > 0) {}
    }

private:
    Sock s_ = kNoSocket;
};

constexpr size_t kMaxMessage = 32u << 20;
constexpr size_t kReadBudget = 1u << 20;  // bytes taken from one connection per pass, so writes and shutdown get their turn
constexpr int kHandshakeMs = 10000;       // the whole opening (TLS and the HTTP head), not each wait
constexpr size_t kMaxQueued = 64u << 20;  // a tab that stops reading gets dropped

std::string lower(std::string s) {
    for (auto& c : s) c = char(std::tolower(static_cast<unsigned char>(c)));
    return s;
}

std::string trim(const std::string& s) {
    size_t a = s.find_first_not_of(" \t"), b = s.find_last_not_of(" \t\r");
    return a == std::string::npos ? std::string() : s.substr(a, b - a + 1);
}

std::vector<uint8_t> frame(int opcode, const void* data, size_t n) {
    std::vector<uint8_t> f;
    f.reserve(n + 10);
    f.push_back(uint8_t(0x80 | opcode));
    if (n < 126) {
        f.push_back(uint8_t(n));
    } else if (n < 65536) {
        f.push_back(126);
        f.push_back(uint8_t(n >> 8));
        f.push_back(uint8_t(n));
    } else {
        f.push_back(127);
        for (int i = 7; i >= 0; --i) f.push_back(uint8_t(uint64_t(n) >> (8 * i)));
    }
    const auto* p = static_cast<const uint8_t*>(data);
    f.insert(f.end(), p, p + n);
    return f;
}

std::string acceptKey(const std::string& key) {
    const std::string s = key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    unsigned char sha[20];
    mbedtls_sha1(reinterpret_cast<const unsigned char*>(s.data()), s.size(), sha);
    unsigned char out[64];
    size_t n = 0;
    mbedtls_base64_encode(out, sizeof out, &n, sha, sizeof sha);
    return std::string(reinterpret_cast<char*>(out), n);
}

int sendSome(Sock fd, const void* buf, size_t len) {
    return int(::send(fd, static_cast<const char*>(buf), int(len), MSG_NOSIGNAL));
}
int recvSome(Sock fd, void* buf, size_t len, int flags = 0) {
    return int(::recv(fd, static_cast<char*>(buf), int(len), flags));
}

int bioSend(void* ctx, const unsigned char* buf, size_t len) {
    const int n = sendSome(*static_cast<Sock*>(ctx), buf, len);
    if (n >= 0) return n;
    return wouldBlock() ? MBEDTLS_ERR_SSL_WANT_WRITE : MBEDTLS_ERR_NET_SEND_FAILED;
}
int bioRecv(void* ctx, unsigned char* buf, size_t len) {
    const int n = recvSome(*static_cast<Sock*>(ctx), buf, len);
    if (n > 0) return n;
    if (n == 0) return MBEDTLS_ERR_NET_CONN_RESET;
    return wouldBlock() ? MBEDTLS_ERR_SSL_WANT_READ : MBEDTLS_ERR_NET_RECV_FAILED;
}
int rngCb(void* p, unsigned char* out, size_t n) {
    return static_cast<Random*>(p)->fill(out, n) ? 0 : MBEDTLS_ERR_CTR_DRBG_ENTROPY_SOURCE_FAILED;
}

class Conn final : public Connection, public std::enable_shared_from_this<Conn> {
public:
    Conn(Sock fd, int port) : fd_(fd), port_(port) {
        mbedtls_ssl_init(&ssl_);
        mbedtls_ssl_config_init(&conf_);
    }
    ~Conn() override {
        mbedtls_ssl_free(&ssl_);
        mbedtls_ssl_config_free(&conf_);
        if (fd_ != kNoSocket) closeSocket(fd_);
    }

    void sendText(const std::string& text) override { push(frame(1, text.data(), text.size())); }
    void sendBinary(std::vector<uint8_t> data) override { push(frame(2, data.data(), data.size())); }
    void close() override {
        if (closing_.exchange(true)) return;
        push(frame(8, "\x03\xe8", 2), true);
    }
    size_t queued() const override { return queuedBytes_.load(std::memory_order_relaxed); }

    void run(const ServerHandlers& h, const TlsIdentity* tlsId) {
        setNonBlocking(fd_);
        handshakeEnd_ = std::chrono::steady_clock::now() + std::chrono::milliseconds(kHandshakeMs);
        handshaking_ = true;
        const bool opened = handshake(h, tlsId);
        handshaking_ = false;
        if (!opened || dead_) return;  // (dead_: the server is stopping; nothing is published now)
        open_ = true;
        auto self = shared_from_this();
        if (h.onOpen) h.onOpen(self);
        loop(h);
        open_ = false;
        if (h.onClose) h.onClose(self);
    }

    void shutdownNow() {
        closing_ = true;
        dead_ = true;
        wake();
    }

private:
    void push(std::vector<uint8_t> f, bool force = false) {
        if (!open_ || (closing_ && !force) || dead_) return;
        {
            std::lock_guard<std::mutex> lock(qm_);
            queuedBytes_ += f.size();
            out_.push_back(std::move(f));
        }
        if (queuedBytes_ > kMaxQueued) dead_ = true;
        wake();
    }
    void wake() { waker_.wake(); }

    // >0 bytes, 0 would block, <0 closed or error.
    int readSome(uint8_t* buf, size_t n) {
        if (tls) {
            const int r = mbedtls_ssl_read(&ssl_, buf, n);
            if (r > 0) return r;
            if (r == MBEDTLS_ERR_SSL_WANT_READ || r == MBEDTLS_ERR_SSL_WANT_WRITE) return 0;
            return -1;
        }
        const int r = recvSome(fd_, buf, n);
        if (r > 0) return r;
        if (r < 0 && wouldBlock()) return 0;
        return -1;
    }
    int writeSome(const uint8_t* buf, size_t n) {
        if (tls) {
            const int r = mbedtls_ssl_write(&ssl_, buf, n);
            if (r >= 0) return r;
            if (r == MBEDTLS_ERR_SSL_WANT_READ || r == MBEDTLS_ERR_SSL_WANT_WRITE) return 0;
            return -1;
        }
        const int r = sendSome(fd_, buf, n);
        if (r >= 0) return r;
        if (wouldBlock()) return 0;
        return -1;
    }
    // True when the socket is ready. During the opening a stop wakes it (false), and the wait never
    // runs past the opening's own deadline, however the peer drips its bytes.
    bool waitFd(short events, int ms) {
        if (!handshaking_) {
            pollfd_t p{fd_, events, 0};
            return pollSockets(&p, 1, ms) > 0;
        }
        const auto end = std::min(std::chrono::steady_clock::now() + std::chrono::milliseconds(ms), handshakeEnd_);
        for (;;) {
            const auto left = std::chrono::duration_cast<std::chrono::milliseconds>(end - std::chrono::steady_clock::now()).count();
            if (dead_ || left <= 0) return false;
            pollfd_t p[2] = {{fd_, events, 0}, {waker_.socket(), POLLIN, 0}};
            const int n = pollSockets(p, waker_.socket() == kNoSocket ? 1 : 2, int(std::min<long long>(left, 200)));
            if (n > 0 && (p[0].revents & (events | POLLERR | POLLHUP))) return true;
            if (n > 0 && waker_.socket() != kNoSocket && (p[1].revents & POLLIN)) waker_.drain();
        }
    }
    bool writeAll(const std::string& s) {
        size_t off = 0;
        for (int tries = 0; off < s.size() && tries < 1000; ++tries) {
            const int w = writeSome(reinterpret_cast<const uint8_t*>(s.data()) + off, s.size() - off);
            if (w < 0) return false;
            if (w == 0) waitFd(POLLOUT, 10);
            off += size_t(w);
        }
        return off == s.size();
    }

    bool handshake(const ServerHandlers& h, const TlsIdentity* tlsId) {
        // TLS or plain: a TLS ClientHello starts with 0x16.
        if (!waitFd(POLLIN, 10000)) return false;
        uint8_t first = 0;
        if (recvSome(fd_, &first, 1, MSG_PEEK) != 1) return false;
        tls = first == 0x16;
        if (tls) {
            if (!tlsId) return false;
            mbedtls_ssl_config_defaults(&conf_, MBEDTLS_SSL_IS_SERVER, MBEDTLS_SSL_TRANSPORT_STREAM,
                                        MBEDTLS_SSL_PRESET_DEFAULT);
            mbedtls_ssl_conf_rng(&conf_, rngCb, &random());
            mbedtls_ssl_conf_own_cert(&conf_, const_cast<mbedtls_x509_crt*>(&tlsId->chain),
                                      const_cast<mbedtls_pk_context*>(&tlsId->key));
            static const char* alpn[] = {"http/1.1", nullptr};
            mbedtls_ssl_conf_alpn_protocols(&conf_, alpn);
            if (mbedtls_ssl_setup(&ssl_, &conf_) != 0) return false;
            mbedtls_ssl_set_bio(&ssl_, &fd_, bioSend, bioRecv, nullptr);
            for (int i = 0; i < 1000; ++i) {
                const int r = mbedtls_ssl_handshake(&ssl_);
                if (r == 0) break;
                if (r == MBEDTLS_ERR_SSL_WANT_READ) { if (!waitFd(POLLIN, 10000)) return false; continue; }
                if (r == MBEDTLS_ERR_SSL_WANT_WRITE) { waitFd(POLLOUT, 1000); continue; }
                return false;  // e.g. the browser does not trust the certificate yet
            }
        }

        // HTTP request head.
        std::string head;
        uint8_t buf[2048];
        while (head.find("\r\n\r\n") == std::string::npos) {
            if (head.size() > 8192) return false;
            const int n = readSome(buf, sizeof buf);
            if (n < 0) return false;
            if (n == 0) {
                if (!waitFd(POLLIN, 10000)) return false;
                continue;
            }
            head.append(reinterpret_cast<char*>(buf), size_t(n));
        }
        const size_t end = head.find("\r\n\r\n");
        rest_.assign(head.begin() + long(end + 4), head.end());
        head.resize(end);

        std::map<std::string, std::string> hdr;
        size_t pos = head.find("\r\n");
        const std::string requestLine = head.substr(0, pos);
        while (pos != std::string::npos && pos < head.size()) {
            const size_t next = head.find("\r\n", pos + 2);
            const std::string line = head.substr(pos + 2, next == std::string::npos ? std::string::npos : next - pos - 2);
            const size_t colon = line.find(':');
            if (colon != std::string::npos) hdr[lower(trim(line.substr(0, colon)))] = trim(line.substr(colon + 1));
            pos = next;
        }
        const auto sp1 = requestLine.find(' '), sp2 = requestLine.rfind(' ');
        if (sp1 == std::string::npos || sp2 <= sp1) return false;
        const std::string method = requestLine.substr(0, sp1);
        std::string path = requestLine.substr(sp1 + 1, sp2 - sp1 - 1);
        if (const auto q = path.find('?'); q != std::string::npos) path.resize(q);

        // DNS rebinding: only our own host names (security critique 5).
        const std::string host = lower(hdr["host"]);
        const std::string p = std::to_string(port_);
        if (host != "127.0.0.1:" + p && host != "localhost:" + p) return reply("421 Misdirected Request");
        if (method != "GET") return reply("405 Method Not Allowed");
        if (path == "/" && tls && hdr.count("upgrade") == 0)
#ifdef __APPLE__
            return reply("200 OK", "Togeda is running. You can close this tab.\n");
#else
            return reply("200 OK", "Togeda is running. You can close this tab.\n");
#endif
        if (path != "/v1" || lower(hdr["upgrade"]) != "websocket" || hdr["sec-websocket-key"].empty())
            return reply("404 Not Found");
        origin = hdr["origin"];
        userAgent = hdr["user-agent"];
        if (origin.empty() || !h.originAllowed || !h.originAllowed(origin)) return reply("403 Forbidden");
        return writeAll("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                        "Sec-WebSocket-Accept: " + acceptKey(hdr["sec-websocket-key"]) + "\r\n\r\n");
    }
    bool reply(const std::string& status, const std::string& body = {}) {
        writeAll("HTTP/1.1 " + status + "\r\nContent-Type: text/plain\r\nContent-Length: " +
                 std::to_string(body.size()) + "\r\nConnection: close\r\n\r\n" + body);
        if (tls) mbedtls_ssl_close_notify(&ssl_);
        return false;
    }

    void loop(const ServerHandlers& h) {
        auto self = shared_from_this();
        std::vector<uint8_t> in(rest_.begin(), rest_.end());
        std::vector<uint8_t> message;
        int messageOp = 0;
        std::vector<uint8_t> pending;
        size_t pendingOff = 0;
        uint8_t buf[65536];
        bool sentClose = false;
        double cpu = threadCpuMs();
        bool backlog = false;  // the last pass stopped at its read budget: more is waiting

        while (!dead_) {
            const double now = threadCpuMs();
            addNetCpuMs(now - cpu);
            cpu = now;
            const bool wantWrite = pendingOff < pending.size();
            pollfd_t fds[2] = {{fd_, short(POLLIN | (wantWrite ? POLLOUT : 0)), 0}, {waker_.socket(), POLLIN, 0}};
            pollSockets(fds, waker_.socket() == kNoSocket ? 1 : 2, backlog ? 0 : waker_.socket() == kNoSocket ? 20 : 500);
            if (fds[1].revents & POLLIN) waker_.drain();
            if (fds[0].revents & (POLLERR | POLLHUP)) break;

            // Read what is available, up to the budget (TLS may hold decrypted bytes poll can't see: a pass
            // that ran out of budget comes straight back). What is kept is bounded: a frame over
            // kMaxMessage ends the connection, so `in` holds at most the budget and one partial frame.
            backlog = false;
            for (size_t taken = 0;;) {
                if (taken >= kReadBudget) { backlog = true; break; }
                const int n = readSome(buf, sizeof buf);
                if (n < 0) { dead_ = true; break; }
                if (n == 0) break;
                in.insert(in.end(), buf, buf + n);
                taken += size_t(n);
            }
            // Parse complete frames.
            size_t off = 0;
            while (!dead_) {
                const size_t avail = in.size() - off;
                if (avail < 2) break;
                const uint8_t* f = in.data() + off;
                const bool fin = f[0] & 0x80;
                const int op = f[0] & 0x0f;
                const bool masked = f[1] & 0x80;
                uint64_t len = f[1] & 0x7f;
                size_t hl = 2;
                if (len == 126) {
                    if (avail < 4) break;
                    len = (uint64_t(f[2]) << 8) | f[3];
                    hl = 4;
                } else if (len == 127) {
                    if (avail < 10) break;
                    len = 0;
                    for (int i = 0; i < 8; ++i) len = (len << 8) | f[2 + i];
                    hl = 10;
                }
                if (!masked || len > kMaxMessage) { dead_ = true; break; }
                if (avail < hl + 4 + len) break;
                const uint8_t* mask = f + hl;
                uint8_t* data = const_cast<uint8_t*>(f + hl + 4);
                for (uint64_t i = 0; i < len; ++i) data[i] ^= mask[i & 3];
                off += hl + 4 + size_t(len);

                if (op == 8) {  // close
                    if (!sentClose) push(frame(8, data, std::min<size_t>(len, 2)), true);
                    closing_ = true;
                    dead_ = pending.empty();
                    continue;
                }
                if (op == 9) { push(frame(10, data, size_t(len))); continue; }
                if (op == 10) continue;
                if (op == 1 || op == 2) { message.clear(); messageOp = op; }
                else if (op != 0 || messageOp == 0) { dead_ = true; break; }
                message.insert(message.end(), data, data + len);
                if (message.size() > kMaxMessage) { dead_ = true; break; }
                if (fin) {
                    if (messageOp == 1) {
                        if (h.onText) h.onText(self, std::string(message.begin(), message.end()));
                    } else if (h.onBinary) {
                        h.onBinary(self, std::move(message));
                    }
                    message = {};
                    messageOp = 0;
                }
            }
            in.erase(in.begin(), in.begin() + long(off));

            // Write what is queued.
            for (int guard = 0; guard < 4096 && !dead_; ++guard) {
                if (pendingOff >= pending.size()) {
                    std::lock_guard<std::mutex> lock(qm_);
                    if (out_.empty()) break;
                    pending = std::move(out_.front());
                    out_.pop_front();
                    pendingOff = 0;
                    if (pending.size() >= 1 && (pending[0] & 0x0f) == 8) sentClose = true;
                }
                const int w = writeSome(pending.data() + pendingOff, pending.size() - pendingOff);
                if (w < 0) { dead_ = true; break; }
                if (w == 0) break;
                pendingOff += size_t(w);
                queuedBytes_ -= size_t(w);
            }
            if (closing_ && sentClose && pendingOff >= pending.size()) {
                std::lock_guard<std::mutex> lock(qm_);
                if (out_.empty()) break;
            }
        }
        if (tls) mbedtls_ssl_close_notify(&ssl_);
        ::shutdown(fd_, kShutBoth);
    }

    Sock fd_;
    int port_;
    Waker waker_;
    mbedtls_ssl_context ssl_;
    mbedtls_ssl_config conf_;
    std::string rest_;
    std::mutex qm_;
    std::deque<std::vector<uint8_t>> out_;
    std::atomic<size_t> queuedBytes_{0};
    std::atomic<bool> open_{false}, closing_{false}, dead_{false};
    std::atomic<bool> handshaking_{false};
    std::chrono::steady_clock::time_point handshakeEnd_;
};

}  // namespace

Server::Server(ServerHandlers handlers, const TlsIdentity* tls)
    : handlers_(std::move(handlers)), tls_(tls) {}

Server::~Server() { stop(); }

bool Server::start(int port) {
#ifdef _WIN32
    static const bool wsa = [] {
        WSADATA d;
        return WSAStartup(MAKEWORD(2, 2), &d) == 0;
    }();
    if (!wsa) return false;
#endif
    listenFd_ = ::socket(AF_INET, SOCK_STREAM, 0);
    if (listenFd_ == kNoSocket) return false;
    int one = 1;
#ifdef _WIN32
    // Windows' SO_REUSEADDR would let a second bridge take the port; this refuses it.
    ::setsockopt(listenFd_, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, reinterpret_cast<const char*>(&one), sizeof one);
#else
    ::setsockopt(listenFd_, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
#endif
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(uint16_t(port));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);  // never 0.0.0.0
    if (::bind(listenFd_, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0 || ::listen(listenFd_, 16) != 0) {
        closeSocket(listenFd_);
        listenFd_ = kNoSocket;
        return false;
    }
    port_ = port;
    running_ = true;
    acceptThread_ = std::thread([this] { acceptLoop(); });
    return true;
}

void Server::acceptLoop() {
    while (running_) {
        reap();
        pollfd_t p{listenFd_, POLLIN, 0};
        if (pollSockets(&p, 1, 300) <= 0) continue;
        const Sock fd = ::accept(listenFd_, nullptr, nullptr);
        if (fd == kNoSocket) continue;
        int one = 1;
        ::setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, reinterpret_cast<const char*>(&one), sizeof one);
#ifdef SO_NOSIGPIPE
        ::setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
        auto c = std::make_shared<Conn>(fd, port_);
        c->id = nextId_++;
        std::lock_guard<std::mutex> lock(mutex_);
        conns_.erase(std::remove_if(conns_.begin(), conns_.end(), [](auto& w) { return w.expired(); }),
                     conns_.end());
        conns_.push_back(c);
        auto done = std::make_shared<std::atomic<bool>>(false);
        connThreads_.push_back({std::thread([this, c, done] {
                                    c->run(handlers_, tls_);
                                    *done = true;
                                }),
                                done});
    }
}

// Threads of connections that have ended are joined as the server runs (each reconnect is a thread),
// outside the lock: a join waits for the thread's last steps.
void Server::reap() {
    std::vector<ConnThread> finished;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        for (auto it = connThreads_.begin(); it != connThreads_.end();) {
            if (it->done->load()) {
                finished.push_back(std::move(*it));
                it = connThreads_.erase(it);
            } else {
                ++it;
            }
        }
    }
    for (auto& t : finished)
        if (t.thread.joinable()) t.thread.join();
}

void Server::stop() {
    if (!running_.exchange(false)) return;
    if (acceptThread_.joinable()) acceptThread_.join();
    closeSocket(listenFd_);
    listenFd_ = kNoSocket;
    std::vector<ConnThread> threads;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        for (auto& w : conns_)
            if (auto c = w.lock()) static_cast<Conn*>(c.get())->shutdownNow();
        threads.swap(connThreads_);
    }
    for (auto& t : threads)
        if (t.thread.joinable()) t.thread.join();
}

}  // namespace bridge
