// The app uploads a shared project's audio from its folder (cloud upload pick
// 6, Leo 2026-11-09): the Togeda window claims each file with the api (it has
// the account) and hands the claim to the app, which sends the file from the
// project's Audio Files, so uploads go on with the window closed and come
// back after a restart, a sleep or a Wi-Fi change. Each file is hashed again
// before it goes; the edge takes it with the claim's upload token alone, and
// so does the api's complete (X-Upload-Token), so no account is kept here.
//
// One file at a time, in the order the window sent them (quick copies first,
// then originals in the order the project plays them). The queue is kept in
// uploads.json in Bridge's data folder, with a multipart upload's parts, so a
// big file goes on where it stopped. A network failure tries again later (up
// to 5 minutes apart); a refused claim (an expired token) is `failed`, and
// the window claims it again when it next opens the project.
#pragma once

#include <condition_variable>
#include <cstdint>
#include <functional>
#include <map>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Util.h"

namespace bridge {

struct HttpRequest {
    std::string method, url;
    std::vector<std::pair<std::string, std::string>> headers;
    std::string body;        // or a piece of a file:
    fs::path file;
    uint64_t offset = 0, length = 0;
    std::function<void(uint64_t sent)> progress;  // bytes of the body sent so far
    const std::atomic<bool>* cancel = nullptr;    // set: give up soon (the app quits)
};
struct HttpResult {
    int status = 0;      // 0: no answer (the network), with error
    std::string body, error;
};
using HttpFn = std::function<HttpResult(const HttpRequest&)>;

// HTTP/1.1 over a plain socket, for http:// only (local stacks and tests);
// the Mac app sends through NSURLSession (services/Http.mm).
HttpResult plainHttp(const HttpRequest& r);

// The SHA-256 of a file as lowercase hex; "" when it can't be read.
std::string sha256File(const fs::path& file, const std::atomic<bool>* stop = nullptr);

// An edge or api base the app may send to: https, or http on this computer.
bool uploadBaseOk(const std::string& url);

struct UploadJob {
    std::string project, hash, upload, token;  // the claim (POST /v1/blobs/check)
    std::string edge, api;                     // where to: the media edge and the api
    uint64_t size = 0, partSize = 0;
    bool multipart = false;
    // While it goes:
    std::string state = "waiting";  // waiting, sending, done, failed
    uint64_t sent = 0;
    std::string error;
    std::string mpu;                         // the multipart upload, once started
    std::map<int, std::string> parts;        // part number -> etag, sent so far
    double retryAt = 0;                      // seconds since 1970: not before then
    int tries = 0;
};

class Uploads {
public:
    // `fileOf` finds a project's sound by hash in its Audio Files (empty when
    // it isn't there); `changed` runs on the uploader's thread after any change.
    Uploads(fs::path store, HttpFn http, std::function<fs::path(const std::string&, const std::string&)> fileOf,
            std::function<void()> changed);
    ~Uploads();

    // Queues a claim (a second one for the same upload replaces a failed one, else is kept).
    void add(UploadJob job);
    // What's queued, going, or finished since the app started.
    std::vector<UploadJob> list() const;
    // Waiting or going (Quit says these pause).
    int pending() const;
    // While the app records or exports nothing goes (it resumes after).
    void setPaused(bool paused);

    std::function<double()> now;  // seconds since 1970; tests set their own

private:
    void run();
    bool sendOne(UploadJob& job, const fs::path& file);
    void save() const;  // with mu_ held
    void load();

    fs::path store_;
    HttpFn http_;
    std::function<fs::path(const std::string&, const std::string&)> fileOf_;
    std::function<void()> changed_;
    mutable std::mutex mu_;
    std::condition_variable cv_;
    std::vector<UploadJob> jobs_;
    bool paused_ = false;
    std::atomic<bool> stop_{false};
    std::atomic<bool> cancel_{false};  // stop_ or paused_: what an upload in the air watches
    std::thread thread_;
};

}  // namespace bridge
