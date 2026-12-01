// The app's uploader (services/Uploads.h) against a fake network: a small file
// goes in one PUT and is completed with its token; a big one in parts, and
// after a dropped connection and a restart only the missing parts go; a file
// changed since the claim and a refused token stop it (failed); nothing done
// stays in uploads.json.
#include <chrono>
#include <cstdio>
#include <fstream>
#include <mutex>
#include <random>
#include <thread>

#include <nlohmann/json.hpp>

#include "Uploads.h"

using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}

struct Net {
    std::mutex mu;
    std::vector<std::string> seen;  // "PUT /upload/u1", ...
    int dropPart = 0;               // the first PUT of this part number drops
    int refuse = 0;                 // answer this status to every request
    HttpResult operator()(const HttpRequest& r) {
        std::lock_guard lock(mu);
        const std::string path = r.url.substr(r.url.find('/', 8));
        seen.push_back(r.method + " " + path);
        if (refuse) return {refuse, "", ""};
        if (r.progress) r.progress(r.file.empty() ? r.body.size() : r.length);
        if (path.find("/mpu/") != std::string::npos && r.method == "PUT") {
            const int n = std::atoi(path.substr(path.rfind('/') + 1).c_str());
            if (n == dropPart) {
                dropPart = 0;
                return {0, "", "the connection dropped"};
            }
            return {200, nlohmann::json{{"etag", "e" + std::to_string(n)}}.dump(), ""};
        }
        if (path.size() > 4 && path.substr(path.size() - 4) == "/mpu") return {200, R"({"mpu":"m/1"})", ""};
        if (path.find("/complete") != std::string::npos && path.find("/v1/") != std::string::npos) return {202, "{}", ""};
        return {200, "{}", ""};
    }
    int count(const std::string& s) {
        std::lock_guard lock(mu);
        int n = 0;
        for (const auto& x : seen) n += x == s;
        return n;
    }
};

std::string writeRandom(const fs::path& p, size_t n) {
    std::mt19937 rng{uint32_t(n)};
    std::string bytes(n, '\0');
    for (auto& c : bytes) c = char(rng());
    std::ofstream(p, std::ios::binary).write(bytes.data(), std::streamsize(n));
    return sha256File(p);
}

template <class F>
bool until(F f, int ms = 15000) {
    for (int i = 0; i < ms / 20; ++i) {
        if (f()) return true;
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
    return false;
}
std::string stateOf(Uploads& u, const std::string& upload) {
    for (const auto& j : u.list())
        if (j.upload == upload) return j.state;
    return "";
}
}  // namespace

int main() {
    const fs::path dir = fs::temp_directory_path() / ("uploads-test-" + std::to_string(std::random_device{}()));
    fs::create_directories(dir);
    const fs::path store = dir / "uploads.json";
    const fs::path small = dir / "small.wav", big = dir / "big.wav", other = dir / "other.wav";
    const std::string hSmall = writeRandom(small, 3000), hBig = writeRandom(big, (20u << 20) + 7), hOther = writeRandom(other, 500);
    std::map<std::string, fs::path> files = {{hSmall, small}, {hBig, big}, {hOther, other}};
    const auto fileOf = [&](const std::string&, const std::string& hash) { return files.count(hash) ? files[hash] : fs::path(); };
    auto net = std::make_shared<Net>();
    const auto http = [net](const HttpRequest& r) { return (*net)(r); };
    const auto job = [](std::string upload, std::string hash, uint64_t size, bool multipart) {
        UploadJob j;
        j.project = "p";
        j.hash = std::move(hash);
        j.upload = std::move(upload);
        j.token = "t";
        j.edge = "http://127.0.0.1:1";
        j.api = "http://127.0.0.1:2";
        j.size = size;
        j.multipart = multipart;
        j.partSize = 8u << 20;
        return j;
    };

    {
        Uploads u(store, http, fileOf, {});
        u.add(job("u1", hSmall, 3000, false));
        check(until([&] { return stateOf(u, "u1") == "done"; }), "a small file goes in one PUT");
        check(net->count("PUT /upload/u1") == 1 && net->count("POST /v1/blobs/" + hSmall + "/complete") == 1,
              "…and is completed at the api with its token");

        net->dropPart = 2;
        u.add(job("u2", hBig, (20u << 20) + 7, true));
        check(until([&] {
                  for (const auto& j : u.list())
                      if (j.upload == "u2" && j.state == "waiting" && !j.error.empty()) return true;
                  return false;
              }),
              "a dropped connection in a big file's parts: it waits to try again");
    }  // the app quits
    {
        Uploads u(store, http, fileOf, {});
        check(until([&] { return stateOf(u, "u2") == "done"; }), "after a restart the big file goes on");
        check(net->count("POST /upload/u2/mpu") == 1, "…in the same multipart upload");
        check(net->count("PUT /upload/u2/mpu/m%2F1/1") == 1 && net->count("PUT /upload/u2/mpu/m%2F1/3") == 1,
              "…sending only the parts it hadn't");
        check(net->count("POST /upload/u2/mpu/m%2F1/complete") == 1, "…then finishing them");

        // Changed since the claim: the hash isn't the claim's.
        u.add(job("u3", hSmall, 500, false));
        files[hSmall] = other;
        check(until([&] { return stateOf(u, "u3") == "failed"; }), "a file changed since the claim doesn't go");
        files[hSmall] = small;

        net->refuse = 403;
        u.add(job("u4", hOther, 500, false));
        check(until([&] { return stateOf(u, "u4") == "failed"; }), "a refused token: failed, for the window to claim again");
        net->refuse = 0;
        check(u.pending() == 0, "nothing pending");
    }
    const auto saved = nlohmann::json::parse(readFile(store), nullptr, false);
    bool noDone = saved.is_array();
    for (const auto& j : saved) noDone = noDone && j.value("state", "") != "done" && j.value("upload", "") != "u1";
    check(noDone && saved.size() == 2, "uploads.json keeps only what failed");
    check(!uploadBaseOk("http://example.com") && uploadBaseOk("https://media.togeda.app") && uploadBaseOk("http://localhost:8787"),
          "only https, or http on this computer");
    fs::remove_all(dir);
    std::printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
