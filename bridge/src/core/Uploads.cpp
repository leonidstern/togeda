#include "Uploads.h"

#include <mbedtls/sha256.h>
#include <nlohmann/json.hpp>

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <fstream>

#ifndef _WIN32
#include <cerrno>
#include <netdb.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>
#endif

#ifdef MSG_NOSIGNAL
#define MSG_NOSIGNAL_ MSG_NOSIGNAL
#else
#define MSG_NOSIGNAL_ 0  // macOS: SO_NOSIGPIPE below
#endif

namespace bridge {

using json = nlohmann::json;

namespace {

HttpRequest request(std::string method, std::string url, std::vector<std::pair<std::string, std::string>> headers,
                    std::string body = "") {
    HttpRequest r;
    r.method = std::move(method);
    r.url = std::move(url);
    r.headers = std::move(headers);
    r.body = std::move(body);
    return r;
}

double wallNow() {
    return std::chrono::duration<double>(std::chrono::system_clock::now().time_since_epoch()).count();
}

std::string pct(const std::string& s) {
    static const char* hex = "0123456789ABCDEF";
    std::string o;
    for (unsigned char c : s) {
        if (std::isalnum(c) || c == '-' || c == '_' || c == '.' || c == '~') o += char(c);
        else o += {'%', hex[c >> 4], hex[c & 15]};
    }
    return o;
}

}  // namespace

std::string sha256File(const fs::path& file, const std::atomic<bool>* stop) {
    std::ifstream in(file, std::ios::binary);
    if (!in) return "";
    mbedtls_sha256_context ctx;
    mbedtls_sha256_init(&ctx);
    mbedtls_sha256_starts(&ctx, 0);
    std::vector<char> buf(1 << 20);
    while (in) {
        if (stop && *stop) {
            mbedtls_sha256_free(&ctx);
            return "";
        }
        in.read(buf.data(), std::streamsize(buf.size()));
        if (in.gcount() > 0) mbedtls_sha256_update(&ctx, reinterpret_cast<const unsigned char*>(buf.data()), size_t(in.gcount()));
    }
    unsigned char out[32];
    mbedtls_sha256_finish(&ctx, out);
    mbedtls_sha256_free(&ctx);
    static const char* hex = "0123456789abcdef";
    std::string s;
    for (unsigned char c : out) s += {hex[c >> 4], hex[c & 15]};
    return s;
}

bool uploadBaseOk(const std::string& url) {
    if (url.rfind("https://", 0) == 0) return url.size() > 8;
    for (const char* local : {"http://localhost:", "http://127.0.0.1:", "http://localhost/", "http://127.0.0.1/"})
        if (url.rfind(local, 0) == 0) return true;
    return false;
}

// ---------- plain HTTP ----------

HttpResult plainHttp(const HttpRequest& r) {
    HttpResult res;
#ifdef _WIN32
    res.error = "plain HTTP isn't built on Windows";
    return res;
#else
    if (r.url.rfind("http://", 0) != 0) return res.error = "only http:// here", res;
    const std::string rest = r.url.substr(7);
    const size_t slash = rest.find('/');
    const std::string hostPort = rest.substr(0, slash), path = slash == std::string::npos ? "/" : rest.substr(slash);
    const size_t colon = hostPort.rfind(':');
    const std::string host = colon == std::string::npos ? hostPort : hostPort.substr(0, colon);
    const std::string port = colon == std::string::npos ? "80" : hostPort.substr(colon + 1);
    addrinfo hints{}, *ai = nullptr;
    hints.ai_socktype = SOCK_STREAM;
    if (getaddrinfo(host.c_str(), port.c_str(), &hints, &ai) != 0 || !ai) return res.error = "can't find " + host, res;
    int fd = -1;
    for (addrinfo* a = ai; a && fd < 0; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd >= 0 && connect(fd, a->ai_addr, a->ai_addrlen) != 0) {
            close(fd);
            fd = -1;
        }
    }
    freeaddrinfo(ai);
    if (fd < 0) return res.error = "can't connect to " + hostPort, res;
    // Short waits, so a quitting app isn't held up; 60 s of silence is a dropped connection.
    timeval tv{1, 0};
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof tv);
#ifdef SO_NOSIGPIPE
    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
    const auto cancelled = [&] { return r.cancel && r.cancel->load(); };
    const auto sendAll = [&](const char* p, size_t n) {
        for (int idle = 0; n && idle < 60 && !cancelled();) {
            const ssize_t k = ::send(fd, p, n, MSG_NOSIGNAL_);
            if (k < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) { ++idle; continue; }
            if (k <= 0) return false;
            idle = 0;
            p += k;
            n -= size_t(k);
        }
        return n == 0;
    };
    const uint64_t length = r.file.empty() ? r.body.size() : r.length;
    std::string head = r.method + " " + path + " HTTP/1.1\r\nHost: " + hostPort + "\r\nConnection: close\r\nContent-Length: " +
                       std::to_string(length) + "\r\n";
    for (const auto& [k, v] : r.headers) head += k + ": " + v + "\r\n";
    head += "\r\n";
    bool ok = sendAll(head.data(), head.size());
    if (ok && r.file.empty()) {
        ok = sendAll(r.body.data(), r.body.size());
        if (ok && r.progress) r.progress(r.body.size());
    } else if (ok) {
        std::ifstream in(r.file, std::ios::binary);
        in.seekg(std::streamoff(r.offset));
        std::vector<char> buf(256 << 10);
        uint64_t sent = 0;
        while (ok && sent < length && in) {
            in.read(buf.data(), std::streamsize(std::min<uint64_t>(buf.size(), length - sent)));
            const auto n = size_t(in.gcount());
            if (!n) break;
            ok = sendAll(buf.data(), n);
            sent += n;
            if (ok && r.progress) r.progress(sent);
        }
        ok = ok && sent == length;
    }
    std::string got;
    char buf[16384];
    for (int idle = 0; ok && idle < 60 && !cancelled();) {
        const ssize_t n = recv(fd, buf, sizeof buf, 0);
        if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) { ++idle; continue; }
        if (n <= 0) break;
        idle = 0;
        got.append(buf, size_t(n));
    }
    close(fd);
    if (!ok) return res.error = "the connection dropped", res;
    const size_t end = got.find("\r\n\r\n");
    if (got.rfind("HTTP/1.", 0) != 0 || end == std::string::npos) return res.error = "no answer", res;
    res.status = std::atoi(got.c_str() + 9);
    res.body = got.substr(end + 4);
    std::string lower = got.substr(0, end);
    std::transform(lower.begin(), lower.end(), lower.begin(), [](unsigned char c) { return char(std::tolower(c)); });
    // An answer cut short (the server hung up before the body ended) is a network failure, never a status.
    const auto cut = [&] {
        HttpResult bad;
        bad.error = "the answer was cut short";
        return bad;
    };
    if (lower.find("transfer-encoding: chunked") != std::string::npos) {
        std::string body;
        bool whole = false;
        for (size_t at = 0; at < res.body.size();) {
            const size_t eol = res.body.find("\r\n", at);
            if (eol == std::string::npos) break;
            const size_t n = std::strtoul(res.body.c_str() + at, nullptr, 16);
            if (!n) {
                whole = true;
                break;
            }
            if (eol + 2 + n > res.body.size()) break;
            body += res.body.substr(eol + 2, n);
            at = eol + 2 + n + 2;
        }
        if (!whole) return cut();
        res.body = body;
    } else {
        const size_t cl = lower.find("\r\ncontent-length:");
        if (cl != std::string::npos && res.body.size() < std::strtoull(lower.c_str() + cl + 17, nullptr, 10)) return cut();
    }
    return res;
#endif
}

// ---------- the queue ----------

Uploads::Uploads(fs::path store, HttpFn http, std::function<fs::path(const std::string&, const std::string&)> fileOf,
                 std::function<void()> changed)
    : store_(std::move(store)), http_(std::move(http)), fileOf_(std::move(fileOf)), changed_(std::move(changed)) {
    now = wallNow;
    load();
    thread_ = std::thread([this] { run(); });
}

Uploads::~Uploads() {
    {
        std::lock_guard lock(mu_);  // set under the lock the worker waits with, so the wake-up can't be lost
        stop_ = true;
        cancel_ = true;
    }
    cv_.notify_all();
    if (thread_.joinable()) thread_.join();
}

void Uploads::add(UploadJob job) {
    {
        std::lock_guard lock(mu_);
        const auto it = std::find_if(jobs_.begin(), jobs_.end(), [&](const UploadJob& j) { return j.upload == job.upload; });
        if (it != jobs_.end() && it->state != "failed") return;  // already queued, going or sent
        job.state = "waiting";
        job.sent = 0;
        job.error.clear();
        job.retryAt = 0;
        job.tries = 0;
        if (it != jobs_.end()) {
            job.mpu = it->mpu;
            job.parts = it->parts;
            *it = std::move(job);
        } else {
            jobs_.push_back(std::move(job));
        }
        save();
    }
    cv_.notify_all();
    if (changed_) changed_();
}

std::vector<UploadJob> Uploads::list() const {
    std::lock_guard lock(mu_);
    return jobs_;
}

int Uploads::pending() const {
    std::lock_guard lock(mu_);
    return int(std::count_if(jobs_.begin(), jobs_.end(), [](const UploadJob& j) { return j.state == "waiting" || j.state == "sending"; }));
}

void Uploads::setPaused(bool paused) {
    {
        std::lock_guard lock(mu_);
        paused_ = paused;
        cancel_ = paused || stop_;  // an upload in the air stops sending; its accepted parts stay
    }
    cv_.notify_all();
}

void Uploads::run() {
    while (!stop_) {
        UploadJob job;
        {
            std::unique_lock lock(mu_);
            if (stop_) return;
            const double t = now();
            auto it = paused_ ? jobs_.end()
                              : std::find_if(jobs_.begin(), jobs_.end(), [&](const UploadJob& j) { return j.state == "waiting" && j.retryAt <= t; });
            if (it == jobs_.end()) {
                double next = 0;
                for (const auto& j : jobs_)
                    if (j.state == "waiting" && (!next || j.retryAt < next)) next = j.retryAt;
                const double wait = paused_ || !next ? 60 : std::clamp(next - t, 0.05, 60.0);
                cv_.wait_for(lock, std::chrono::duration<double>(wait));
                continue;
            }
            it->state = "sending";
            job = *it;
        }
        if (changed_) changed_();
        const fs::path file = fileOf_ ? fileOf_(job.project, job.hash) : fs::path();
        const bool done = sendOne(job, file);
        {
            std::lock_guard lock(mu_);
            auto it = std::find_if(jobs_.begin(), jobs_.end(), [&](const UploadJob& j) { return j.upload == job.upload; });
            if (it != jobs_.end()) {
                if (!done && job.state == "sending") {
                    job.state = "waiting";
                    // The network: again later, 2 s, 4 s, ... up to 5 minutes apart. A pause isn't a failure:
                    // the job waits, with its parts, until Uploads resumes.
                    if (!paused_) {
                        job.tries++;
                        job.retryAt = now() + std::min(300.0, 2.0 * (1 << std::min(job.tries, 8)));
                    }
                }
                *it = job;
            }
            save();
        }
        if (changed_) changed_();
    }
}

// Sends one file; true when it's all done. A refusal sets `failed`; a
// network failure leaves `sending` (the caller tries again later).
bool Uploads::sendOne(UploadJob& job, const fs::path& file) {
    const auto http = [&](HttpRequest r) {
        r.cancel = &cancel_;
        auto res = http_(r);
        // Headers came, then the transfer failed: no answer to act on, try again later.
        if (!res.error.empty()) res.status = 0;
        return res;
    };
    const auto fail = [&](const std::string& why) {
        job.state = "failed";
        job.error = why;
        return false;
    };
    const auto offline = [&](const HttpResult& r) {
        job.error = r.status ? "the server answered " + std::to_string(r.status) : r.error;
        return false;
    };
    // A claim the server turned down (403: the token ran out) isn't tried again: the window claims it anew.
    const auto refused = [&](const HttpResult& r) { return r.status >= 400 && r.status < 500 && r.status != 409 && r.status != 408 && r.status != 429; };
    std::error_code ec;
    if (file.empty() || !fs::is_regular_file(file, ec)) return fail("The file isn't in the project's Audio Files.");
    if (fs::file_size(file, ec) != job.size) return fail("The file in Audio Files changed.");
    if (sha256File(file, &cancel_) != job.hash) return cancel_ ? false : fail("The file in Audio Files changed.");
    const std::string base = job.edge + "/upload/" + job.upload;
    const std::vector<std::pair<std::string, std::string>> token = {{"X-Upload-Token", job.token}};
    auto headers = token;
    headers.push_back({"Content-Type", "application/octet-stream"});
    bool staged = false;
    if (!job.multipart) {
        HttpRequest put = request("PUT", base, headers);
        put.file = file;
        put.length = job.size;
        put.progress = [&](uint64_t n) {
            {
                std::lock_guard lock(mu_);
                for (auto& j : jobs_)
                    if (j.upload == job.upload) j.sent = n;
            }
            if (changed_) changed_();
        };
        const auto r = http(put);
        if (refused(r)) return fail("The server didn't take the file (" + std::to_string(r.status) + ").");
        if (r.status != 200 && r.status != 201 && r.status != 204 && r.status != 409) return offline(r);
        job.sent = job.size;
        staged = true;
    } else {
        if (job.mpu.empty()) {
            const auto r = http(request("POST", base + "/mpu", headers));
            if (r.status == 409) staged = true;  // finished before
            else if (refused(r)) return fail("The server didn't take the file (" + std::to_string(r.status) + ").");
            else if (r.status != 200) return offline(r);
            else {
                const auto j = json::parse(r.body, nullptr, false);
                if (!j.is_object() || !j.contains("mpu") || !j["mpu"].is_string()) return offline(r);
                job.mpu = j["mpu"].get<std::string>();
                std::lock_guard lock(mu_);
                for (auto& x : jobs_)
                    if (x.upload == job.upload) x.mpu = job.mpu;
                save();
            }
        }
        const uint64_t part = std::max<uint64_t>(job.partSize, 5u << 20);
        const int count = int((job.size + part - 1) / part);
        for (int n = 1; !staged && n <= count && !cancel_; ++n) {
            if (job.parts.count(n)) continue;
            HttpRequest put = request("PUT", base + "/mpu/" + pct(job.mpu) + "/" + std::to_string(n), headers);
            put.file = file;
            put.offset = uint64_t(n - 1) * part;
            put.length = std::min(part, job.size - put.offset);
            uint64_t before = 0;
            for (const auto& [k, v] : job.parts) before += std::min(part, job.size - uint64_t(k - 1) * part);
            put.progress = [&, before](uint64_t sent) {
                {
                    std::lock_guard lock(mu_);
                    for (auto& j : jobs_)
                        if (j.upload == job.upload) j.sent = before + sent;
                }
                if (changed_) changed_();
            };
            const auto r = http(put);
            if (refused(r)) return fail("The server didn't take the file (" + std::to_string(r.status) + ").");
            const auto j = json::parse(r.body, nullptr, false);
            if (r.status != 200 || !j.is_object() || !j.contains("etag") || !j["etag"].is_string()) return offline(r);
            job.parts[n] = j["etag"].get<std::string>();
            job.sent = before + put.length;
            std::lock_guard lock(mu_);
            for (auto& x : jobs_)
                if (x.upload == job.upload) x.parts = job.parts, x.sent = job.sent;
            save();
        }
        if (cancel_) return false;
        if (!staged) {
            json parts = json::array();
            for (const auto& [n, etag] : job.parts) parts.push_back({{"part", n}, {"etag", etag}});
            auto jh = token;
            jh.push_back({"Content-Type", "application/json"});
            const auto r = http(request("POST", base + "/mpu/" + pct(job.mpu) + "/complete", jh, json{{"parts", parts}}.dump()));
            if (refused(r)) return fail("The server didn't take the file (" + std::to_string(r.status) + ").");
            if (r.status != 200 && r.status != 409) return offline(r);
        }
        job.sent = job.size;
    }
    // The bytes are staged: the api queues the check (the upload token is the proof).
    auto jh = token;
    jh.push_back({"Content-Type", "application/json"});
    const auto r = http(request("POST", job.api + "/v1/blobs/" + job.hash + "/complete", jh, json{{"upload", job.upload}}.dump()));
    if (refused(r)) return fail("The server didn't take the file (" + std::to_string(r.status) + ").");
    if (r.status != 202 && r.status != 200) return offline(r);
    job.state = "done";
    job.error.clear();
    return true;
}

void Uploads::save() const {
    json a = json::array();
    for (const auto& j : jobs_) {
        if (j.state == "done") continue;  // nothing left to do
        json parts = json::object();
        for (const auto& [n, etag] : j.parts) parts[std::to_string(n)] = etag;
        a.push_back({{"project", j.project}, {"hash", j.hash}, {"upload", j.upload}, {"token", j.token}, {"edge", j.edge},
                     {"api", j.api}, {"size", j.size}, {"partSize", j.partSize}, {"multipart", j.multipart},
                     {"state", j.state == "failed" ? "failed" : "waiting"}, {"error", j.error}, {"mpu", j.mpu}, {"parts", parts}});
    }
    writeFile(store_, a.dump(), true);
}

void Uploads::load() {
    const auto a = json::parse(readFile(store_), nullptr, false);
    if (!a.is_array()) return;
    for (const auto& x : a) {
        if (!x.is_object()) continue;
        try {
            UploadJob j;
            j.project = x.value("project", "");
            j.hash = x.value("hash", "");
            j.upload = x.value("upload", "");
            j.token = x.value("token", "");
            j.edge = x.value("edge", "");
            j.api = x.value("api", "");
            j.size = x.value("size", uint64_t(0));
            j.partSize = x.value("partSize", uint64_t(0));
            j.multipart = x.value("multipart", false);
            j.state = x.value("state", "waiting") == "failed" ? "failed" : "waiting";
            j.error = x.value("error", "");
            j.mpu = x.value("mpu", "");
            if (x.contains("parts") && x["parts"].is_object())
                for (const auto& [k, v] : x["parts"].items())
                    if (v.is_string()) j.parts[std::atoi(k.c_str())] = v.get<std::string>();
            if (j.upload.empty() || !uploadBaseOk(j.edge) || !uploadBaseOk(j.api)) continue;
            jobs_.push_back(std::move(j));
        } catch (const json::exception&) {
            // A record with a field of the wrong type is skipped; the jobs after it still load.
        }
    }
}

}  // namespace bridge
