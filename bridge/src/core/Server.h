// WebSocket server on 127.0.0.1 only (security critique 5). One port takes
// both wss (TLS, first byte 0x16) and plain ws, so Safari can use TLS and
// Chrome either. It answers nothing but:
//   GET /v1 + WebSocket upgrade, from an allowed Origin, with Host 127.0.0.1 or localhost
//   GET /   over TLS, a one-line page (lets Safari show and accept the certificate)
// Each connection has one I/O thread that does all its reads and writes (an
// Mbed TLS context must not be used by two threads at once). Sends from other
// threads are queued and wake that thread.
#pragma once

#include <atomic>
#include <cstdint>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Cert.h"

namespace bridge {

// A socket: Winsock's SOCKET or a POSIX descriptor.
#ifdef _WIN32
using Sock = std::uintptr_t;
constexpr Sock kNoSocket = ~Sock(0);
#else
using Sock = int;
constexpr Sock kNoSocket = -1;
#endif

class Connection {
public:
    using Ptr = std::shared_ptr<Connection>;
    virtual ~Connection() = default;
    virtual void sendText(const std::string& text) = 0;
    virtual void sendBinary(std::vector<uint8_t> data) = 0;
    virtual void close() = 0;
    // Bytes queued but not yet written: a stalled tab shows up here.
    virtual size_t queued() const = 0;
    int id = 0;
    std::string origin;
    std::string userAgent;  // names the browser before it pairs ("Chrome wants to use…")
    bool tls = false;
};

struct ServerHandlers {
    std::function<bool(const std::string& origin)> originAllowed;
    std::function<void(Connection::Ptr)> onOpen;
    std::function<void(Connection::Ptr, std::string&&)> onText;
    std::function<void(Connection::Ptr, std::vector<uint8_t>&&)> onBinary;
    std::function<void(Connection::Ptr)> onClose;
};

class Server {
public:
    Server(ServerHandlers handlers, const TlsIdentity* tls);
    ~Server();
    // Binds 127.0.0.1:port. False when the port is taken.
    bool start(int port);
    void stop();
    int port() const { return port_; }

private:
    void acceptLoop();
    void reap();  // joins the threads of connections that ended
    struct ConnThread {
        std::thread thread;
        std::shared_ptr<std::atomic<bool>> done;
    };
    ServerHandlers handlers_;
    const TlsIdentity* tls_;
    Sock listenFd_ = kNoSocket;
    int port_ = 0;
    std::atomic<bool> running_{false};
    std::thread acceptThread_;
    std::mutex mutex_;
    std::vector<ConnThread> connThreads_;
    std::vector<std::weak_ptr<Connection>> conns_;
    std::atomic<int> nextId_{1};
};

}  // namespace bridge
