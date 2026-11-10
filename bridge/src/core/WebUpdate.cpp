#include "WebUpdate.h"

#include <mbedtls/sha256.h>
#include <nlohmann/json.hpp>

#include <chrono>
#include <map>

#include "AudioPriority.h"

namespace bridge {

namespace {

constexpr auto kEvery = std::chrono::hours(1);
constexpr auto kFirst = std::chrono::seconds(20);
constexpr int64_t kMaxFile = 256ll << 20;

nlohmann::json readJson(const fs::path& p) {
    std::error_code ec;
    if (!fs::is_regular_file(p, ec)) return {};
    auto j = nlohmann::json::parse(readFile(p), nullptr, false);
    return j.is_object() ? j : nlohmann::json{};
}

std::string str(const nlohmann::json& j, const char* k) {
    const auto it = j.find(k);
    return it != j.end() && it->is_string() ? it->get<std::string>() : std::string();
}

// A file path from a manifest: relative, no "..", nothing odd.
bool safeRel(const std::string& p) {
    if (p.empty() || p.size() > 300 || p[0] == '/' || p.find('\\') != std::string::npos || p.find('\0') != std::string::npos ||
        p.find(':') != std::string::npos)
        return false;
    size_t start = 0;
    while (start <= p.size()) {
        const size_t end = std::min(p.find('/', start), p.size());
        const std::string part = p.substr(start, end - start);
        if (part.empty() || part == "." || part == "..") return false;
        start = end + 1;
    }
    return true;
}

// Each path part percent-encoded where it isn't a plain URL character.
std::string urlPath(const std::string& p) {
    static const char* hex = "0123456789ABCDEF";
    std::string out;
    for (const unsigned char c : p) {
        if (std::isalnum(c) || c == '/' || c == '-' || c == '_' || c == '.' || c == '~') out += char(c);
        else {
            out += '%';
            out += hex[c >> 4];
            out += hex[c & 15];
        }
    }
    return out;
}

}  // namespace

std::string sha256Hex(const std::string& data) {
    unsigned char h[32];
    mbedtls_sha256(reinterpret_cast<const unsigned char*>(data.data()), data.size(), h, 0);
    static const char* hex = "0123456789abcdef";
    std::string s;
    for (const unsigned char c : h) {
        s += hex[c >> 4];
        s += hex[c & 15];
    }
    return s;
}

WebUpdater::WebUpdater(fs::path bundled, fs::path store, std::string source, HttpGet get,
                       std::function<void(std::function<void()>)> postMain)
    : bundled_(std::move(bundled)), store_(std::move(store)), source_(std::move(source)), get_(std::move(get)),
      postMain_(std::move(postMain)) {
    if (source_.empty() || source_.back() != '/') source_ += '/';  // files are fetched relative to it
}

WebUpdater::~WebUpdater() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        quit_ = true;
    }
    wake_.notify_all();
    if (thread_.joinable()) thread_.join();
}

std::string WebUpdater::timeOf(const fs::path& dir) { return str(readJson(dir / "app-files.json"), "time"); }

fs::path WebUpdater::downloaded() const {
    const std::string build = str(readJson(store_ / "current.json"), "build");
    if (!safeRel(build)) return {};
    const fs::path dir = store_ / build;
    std::error_code ec;
    return fs::exists(dir / ".complete", ec) ? dir : fs::path();
}

fs::path WebUpdater::bestRoot() const {
    const fs::path d = downloaded();
    if (!d.empty() && timeOf(d) > timeOf(bundled_)) return d;
    return bundled_;
}

void WebUpdater::start(const fs::path& serving) {
    {
        std::lock_guard<std::mutex> l(mutex_);
        serving_ = serving;
    }
    thread_ = std::thread([this] { run(); });
}

void WebUpdater::checkNow() {
    {
        std::lock_guard<std::mutex> l(mutex_);
        check_ = true;
    }
    wake_.notify_all();
}

void WebUpdater::serving(const fs::path& root) {
    {
        std::lock_guard<std::mutex> l(mutex_);
        serving_ = root;
        if (ready_ == root) ready_.clear();
    }
    prune();
}

// Builds other than the one served and the one waiting go (never the app's own copy).
void WebUpdater::prune() {
    fs::path serving, ready;
    {
        std::lock_guard<std::mutex> l(mutex_);
        serving = serving_;
        ready = ready_;
    }
    std::error_code ec;
    for (const auto& e : fs::directory_iterator(store_, ec)) {
        if (!e.is_directory(ec)) continue;
        const fs::path p = e.path();
        if (p == serving || p == ready || p == bundled_ || p.filename().string().rfind("app-", 0) == 0) continue;
        fs::remove_all(p, ec);
    }
}

void WebUpdater::run() {
    audio_priority::utility();  // never before sound
    auto next = std::chrono::steady_clock::now() + kFirst;
    std::unique_lock<std::mutex> l(mutex_);
    while (!quit_) {
        wake_.wait_until(l, next, [&] { return quit_ || check_; });
        if (quit_) break;
        check_ = false;
        next = std::chrono::steady_clock::now() + kEvery;
        const fs::path serving = serving_, best = ready_.empty() ? serving_ : ready_;
        l.unlock();
        const fs::path dir = fetchOnce(serving, best);
        l.lock();
        if (dir.empty() || quit_) continue;
        ready_ = dir;
        if (postMain_)
            postMain_([this, dir] {
                if (onReady) onReady(dir);
            });
    }
}

fs::path WebUpdater::fetchOnce(const fs::path& serving, const fs::path& best) {
    std::string body;
    if (!get_ || !get_(source_ + "app-files.json", body, 4 << 20)) return {};
    const auto m = nlohmann::json::parse(body, nullptr, false);
    if (!m.is_object()) return {};
    const std::string build = str(m, "build"), time = str(m, "time");
    const auto files = m.find("files");
    if (!safeRel(build) || build[0] == '.' || build.rfind("app-", 0) == 0 || time.empty() || files == m.end() ||
        !files->is_array() || files->empty())
        return {};
    if (time <= timeOf(best)) return {};
    // Every entry checked before anything is fetched.
    for (const auto& f : *files) {
        if (!f.is_object()) return {};
        const auto n = f.find("n");
        if (!safeRel(str(f, "p")) || str(f, "h").size() != 64 || n == f.end() || !n->is_number_integer() || n->get<int64_t>() < 0 ||
            n->get<int64_t>() > kMaxFile)
            return {};
    }

    std::error_code ec;
    fs::create_directories(store_, ec);
    const fs::path tmp = store_ / (".tmp-" + build);
    fs::remove_all(tmp, ec);

    // What the served build already has, by path and hash: copied, not downloaded.
    std::map<std::string, std::string> have;
    const auto served = readJson(serving / "app-files.json");
    if (const auto sf = served.find("files"); sf != served.end() && sf->is_array())
        for (const auto& f : *sf)
            if (f.is_object()) have[str(f, "p")] = str(f, "h");

    for (const auto& f : *files) {
        const std::string p = str(f, "p"), h = str(f, "h");
        const int64_t n = f["n"].get<int64_t>();
        const fs::path dest = tmp / fs::u8path(p);
        fs::create_directories(dest.parent_path(), ec);
        if (const auto it = have.find(p); it != have.end() && it->second == h) {
            std::error_code cec;
            if (fs::copy_file(serving / fs::u8path(p), dest, fs::copy_options::overwrite_existing, cec)) continue;
        }
        std::string data;
        bool good = get_(source_ + urlPath(p), data, size_t(n) + 1) && int64_t(data.size()) == n && sha256Hex(data) == h &&
                    writeFile(dest, data);
        if (!good) {
            fs::remove_all(tmp, ec);
            return {};
        }
        std::lock_guard<std::mutex> l(mutex_);
        if (quit_) {
            fs::remove_all(tmp, ec);
            return {};
        }
    }
    writeFile(tmp / "app-files.json", m.dump());
    writeFile(tmp / ".complete", "");
    const fs::path dir = store_ / build;
    if (dir == serving) {  // already served: nothing new
        fs::remove_all(tmp, ec);
        return {};
    }
    fs::remove_all(dir, ec);
    fs::rename(tmp, dir, ec);
    if (ec) {
        fs::remove_all(tmp, ec);
        return {};
    }
    writeFile(store_ / "current.json", nlohmann::json{{"build", build}, {"time", time}}.dump());
    return dir;
}

}  // namespace bridge
