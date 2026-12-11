// Linux's shell services (capi/EngineLinux.cpp): HTTP through curl against a small server on this computer (a PUT
// with a body and with a file's part, its progress, a GET, the caller's cancel, nobody listening, downloads only
// over https) and the keyring through libsecret (write, read, overwrite, delete; skipped without a keyring).
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <fstream>
#include <string>
#include <thread>

#include "HttpCurl.h"
#include "SecretService.h"

using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) failures++;
}

// Answers each request with 201 and "<method> <path> <body bytes> <first body bytes>"; a path of /slow never answers.
struct Server {
    int fd = -1;
    int port = 0;
    std::thread t;
    std::atomic<bool> stop{false};
    Server() {
        fd = socket(AF_INET, SOCK_STREAM, 0);
        sockaddr_in a{};
        a.sin_family = AF_INET;
        a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
        bind(fd, reinterpret_cast<sockaddr*>(&a), sizeof a);
        socklen_t n = sizeof a;
        getsockname(fd, reinterpret_cast<sockaddr*>(&a), &n);
        port = ntohs(a.sin_port);
        listen(fd, 8);
        t = std::thread([this] {
            while (!stop) {
                const int c = accept(fd, nullptr, nullptr);
                if (c < 0) return;
                std::thread([c] { serve(c); }).detach();
            }
        });
    }
    ~Server() {
        stop = true;
        shutdown(fd, SHUT_RDWR);
        close(fd);
        t.join();
    }
    static void serve(int c) {
        std::string in;
        char buf[65536];
        size_t headEnd = std::string::npos;
        while (headEnd == std::string::npos) {
            const ssize_t n = read(c, buf, sizeof buf);
            if (n <= 0) return void(close(c));
            in.append(buf, size_t(n));
            headEnd = in.find("\r\n\r\n");
        }
        size_t length = 0;
        const auto cl = in.find("Content-Length: ");
        if (cl != std::string::npos && cl < headEnd) length = std::stoul(in.substr(cl + 16));
        while (in.size() < headEnd + 4 + length) {
            const ssize_t n = read(c, buf, sizeof buf);
            if (n <= 0) break;
            in.append(buf, size_t(n));
        }
        const std::string method = in.substr(0, in.find(' '));
        const std::string path = in.substr(method.size() + 1, in.find(' ', method.size() + 1) - method.size() - 1);
        if (path == "/slow") {
            std::this_thread::sleep_for(std::chrono::seconds(5));
            return void(close(c));
        }
        const std::string body = in.substr(headEnd + 4);
        const std::string answer = method + " " + path + " " + std::to_string(body.size()) + " " + body.substr(0, 8);
        const std::string out = "HTTP/1.1 201 Created\r\nContent-Length: " + std::to_string(answer.size()) +
                                "\r\nConnection: close\r\n\r\n" + answer;
        (void)!write(c, out.data(), out.size());
        close(c);
    }
};

void http() {
    Server s;
    const std::string base = "http://127.0.0.1:" + std::to_string(s.port);
    HttpRequest put;
    put.method = "PUT";
    put.url = base + "/upload/u1";
    put.headers = {{"Content-Type", "application/octet-stream"}};
    put.body = "hello there";
    uint64_t sent = 0;
    put.progress = [&](uint64_t n) { sent = n; };
    HttpResult r = curlHttp(put);
    check(r.status == 201 && r.body == "PUT /upload/u1 11 hello th" && r.error.empty(), "PUT a body: " + r.body + r.error);
    check(sent == 11, "progress counts the body: " + std::to_string(sent));

    // A part of a file: bytes 3..9 of it.
    const fs::path file = fs::temp_directory_path() / ("linux-shell-test-" + std::to_string(getpid()));
    std::ofstream(file, std::ios::binary) << "0123456789abcdef";
    HttpRequest part;
    part.method = "PUT";
    part.url = base + "/mpu/2";
    part.file = file;
    part.offset = 3;
    part.length = 7;
    r = curlHttp(part);
    check(r.status == 201 && r.body == "PUT /mpu/2 7 3456789", "PUT a file's part: " + r.body + r.error);
    part.length = 100;
    r = curlHttp(part);
    check(r.status == 0 && r.error == "the file can't be read", "a part past the file's end isn't sent");
    fs::remove(file);

    HttpRequest get;
    get.method = "GET";
    get.url = base + "/v1/x?y=1";
    r = curlHttp(get);
    check(r.status == 201 && r.body == "GET /v1/x?y=1 0 ", "GET: " + r.body + r.error);
    HttpRequest post;
    post.method = "POST";
    post.url = base + "/v1/blobs/check";
    post.body = R"({"a":1})";
    r = curlHttp(post);
    check(r.status == 201 && r.body == R"(POST /v1/blobs/check 7 {"a":1})", "POST: " + r.body + r.error);

    std::atomic<bool> cancel{false};
    HttpRequest slow;
    slow.method = "GET";
    slow.url = base + "/slow";
    slow.cancel = &cancel;
    std::thread([&] {
        std::this_thread::sleep_for(std::chrono::milliseconds(300));
        cancel = true;
    }).detach();
    const auto t0 = std::chrono::steady_clock::now();
    r = curlHttp(slow);
    const double took = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
    check(r.status == 0 && r.error == "cancelled" && took < 2.5, "cancel stops a request in " + std::to_string(took) + " s");

    // Nobody listening there.
    HttpRequest none;
    none.method = "GET";
    none.url = "http://127.0.0.1:1/x";
    r = curlHttp(none);
    check(r.status == 0 && !r.error.empty(), "no server: an error (" + r.error + ")");
    check(curlDownload(base + "/file", "/tmp/never") == "not an https address", "downloads only over https");
}

void keyring() {
    SecretStore s = secretService("Togeda Test");
    if (!s.read || !s.write) return void(std::printf("skip keyring: no libsecret\n"));
    const std::string key = "sb-test-auth-token-" + std::to_string(getpid());
    const std::string v1 = R"({"access_token":"a.b.c","user":"Zoë"})";
    if (!s.write(key, &v1)) return void(std::printf("skip keyring: no keyring answers (no Secret Service)\n"));
    check(s.read(key) == v1, "keyring: read back");
    const std::string v2 = "second";
    check(s.write(key, &v2) && s.read(key) == v2, "keyring: overwrite");
    const std::string bad("a\0b", 3);
    check(!s.write(key, &bad) && s.read(key) == v2, "keyring: a value with a NUL byte stays in the file");
    check(s.write(key, nullptr) && !s.read(key), "keyring: delete");
    check(s.write(key, nullptr), "keyring: delete what isn't there");
}
}  // namespace

int main() {
    http();
    keyring();
    std::printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
