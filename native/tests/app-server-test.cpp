// The Togeda window's page server (old_app/core/AppServer.h): pages and clean URLs as
// Cloudflare Pages serves them, the isolation headers on everything, and
// nothing outside the folder or for another Host.
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

#include <cstdio>
#include <string>

#include "AppServer.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}

// One request on a fresh connection; the whole reply.
std::string get(int port, const std::string& path, const std::string& host = "", const std::string& method = "GET") {
    const int fd = ::socket(AF_INET, SOCK_STREAM, 0);
    // A deadline on every read and write: a server that never answers or closes fails the test, not hangs it.
    const timeval deadline{5, 0};
    ::setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &deadline, sizeof deadline);
    ::setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &deadline, sizeof deadline);
    sockaddr_in a{};
    a.sin_family = AF_INET;
    a.sin_port = htons(uint16_t(port));
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (::connect(fd, reinterpret_cast<sockaddr*>(&a), sizeof a) != 0) return ::close(fd), "";
    const std::string req = method + " " + path + " HTTP/1.1\r\nHost: " +
                            (host.empty() ? "127.0.0.1:" + std::to_string(port) : host) + "\r\nConnection: close\r\n\r\n";
    ::send(fd, req.data(), req.size(), 0);
    std::string out;
    char buf[4096];
    for (ssize_t n; (n = ::recv(fd, buf, sizeof buf, 0)) > 0;) out.append(buf, size_t(n));
    ::close(fd);
    return out;
}

bool has(const std::string& s, const std::string& part) { return s.find(part) != std::string::npos; }

}  // namespace

int main() {
    const fs::path root = fs::temp_directory_path() / ("app-server-test-" + std::to_string(::getpid()));
    fs::create_directories(root / "assets");
    fs::create_directories(root / "engine" / "abc123");
    writeFile(root / "index.html", "<p>home</p>");
    writeFile(root / "app-csp.txt", "default-src 'self'; connect-src 'self' https://api.example");
    writeFile(root / "arrange.html", "<p>arrange</p>");
    writeFile(root / "review.html", "<p>review</p>");
    writeFile(root / "assets" / "app-1.js", "console.log(1)");
    writeFile(root / "engine" / "abc123" / "daw_engine.wasm", std::string("\0asm", 4));
    writeFile(root.parent_path() / "app-server-secret.txt", "secret");

    const int port = 47891;
    AppServer s(root, port);
    const bool started = s.start();
    expect(started, "starts on 127.0.0.1:" + std::to_string(port));
    if (!started) {  // whatever listens on that port isn't this server: nothing below means anything
        fs::remove_all(root);
        fs::remove(root.parent_path() / "app-server-secret.txt");
        std::printf("%d failed\n", bad);
        return 1;
    }

    std::string r = get(port, "/");
    expect(has(r, "200 OK") && has(r, "<p>home</p>"), "/ is index.html");
    expect(has(r, "Cross-Origin-Opener-Policy: same-origin") && has(r, "Cross-Origin-Embedder-Policy: require-corp"),
           "isolation headers");
    expect(has(r, "Content-Security-Policy: default-src 'self'; connect-src 'self' https://api.example"), "the build's content security policy");
    expect(has(r, "Cache-Control: no-cache"), "pages are asked for again");
    expect(has(get(port, "/arrange"), "<p>arrange</p>"), "/arrange is arrange.html (clean URL)");
    expect(has(get(port, "/p/night-drive/AbCdEfGhIjKlMnOp?x=1"), "<p>arrange</p>"), "/p/* is the project page");
    expect(has(get(port, "/r/night-drive-v2/AbCdEfGhIjKlMnOp"), "<p>review</p>"), "/r/* is the review page");
    r = get(port, "/assets/app-1.js");
    expect(has(r, "text/javascript") && has(r, "immutable"), "hashed assets: JavaScript, cached for good");
    expect(has(get(port, "/engine/abc123/daw_engine.wasm"), "application/wasm"), "Wasm type (streaming compile)");
    r = get(port, "/", "", "HEAD");
    expect(has(r, "200 OK") && !has(r, "<p>home</p>"), "HEAD has no body");
    expect(has(get(port, "/", "evil.example:" + std::to_string(port)), "421"), "another Host is refused (DNS rebinding)");
    expect(has(get(port, "/", "", "POST"), "405"), "only GET and HEAD");
    expect(has(get(port, "/../app-server-secret.txt"), "404"), ".. is refused");
    expect(has(get(port, "/%2e%2e/app-server-secret.txt"), "404"), "encoded .. is refused");
    expect(has(get(port, "/assets/../../app-server-secret.txt"), "404"), "nested .. is refused");
    expect(has(get(port, "/missing.js"), "404"), "a missing file is 404");

    s.stop();
    expect(get(port, "/").empty(), "stops");
    fs::remove_all(root);
    fs::remove(root.parent_path() / "app-server-secret.txt");
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
