#include "WebPack.h"

#include <nlohmann/json.hpp>

#include <cstring>

namespace bridge {

namespace {

constexpr char kMagic[6] = {'T', 'G', 'W', 'P', '1', '\0'};

bool safeRel(const std::string& p) {
    if (p.empty() || p.size() > 300 || p[0] == '/' || p.find('\\') != std::string::npos || p.find(':') != std::string::npos ||
        p.find('\0') != std::string::npos)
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

template <typename T>
bool readLE(const uint8_t* data, size_t size, size_t& at, T& out) {
    if (size - at < sizeof(T)) return false;
    out = 0;
    for (size_t i = 0; i < sizeof(T); i++) out |= T(data[at + i]) << (8 * i);
    at += sizeof(T);
    return true;
}

// Calls f(path, bytes, n) for each file; false when the pack is malformed.
template <typename F>
bool eachFile(const uint8_t* data, size_t size, F f) {
    if (size < sizeof kMagic || std::memcmp(data, kMagic, sizeof kMagic) != 0) return false;
    size_t at = sizeof kMagic;
    while (at < size) {
        uint32_t plen = 0;
        uint64_t n = 0;
        if (!readLE(data, size, at, plen) || plen > 300 || size - at < plen) return false;
        const std::string path(reinterpret_cast<const char*>(data + at), plen);
        at += plen;
        if (!readLE(data, size, at, n) || size - at < n || !safeRel(path)) return false;
        if (!f(path, data + at, size_t(n))) return false;
        at += size_t(n);
    }
    return true;
}

}  // namespace

bool unpackWeb(const uint8_t* data, size_t size, const fs::path& dir) {
    std::error_code ec;
    fs::remove_all(dir, ec);
    fs::create_directories(dir, ec);
    const bool ok = eachFile(data, size, [&](const std::string& path, const uint8_t* bytes, size_t n) {
        const fs::path dest = dir / fs::u8path(path);
        std::error_code e2;
        fs::create_directories(dest.parent_path(), e2);
        return writeFile(dest, std::string(reinterpret_cast<const char*>(bytes), n));
    });
    std::error_code e3;
    if (!ok || !fs::is_regular_file(dir / "index.html", e3)) {
        fs::remove_all(dir, ec);
        return false;
    }
    return writeFile(dir / ".complete", "");
}

fs::path ensureWebUnpacked(const uint8_t* data, size_t size, const fs::path& store) {
    std::string manifest;
    if (!eachFile(data, size, [&](const std::string& path, const uint8_t* bytes, size_t n) {
            if (path == "app-files.json") manifest.assign(reinterpret_cast<const char*>(bytes), n);
            return true;
        }))
        return {};
    const auto m = nlohmann::json::parse(manifest, nullptr, false);
    std::string build = m.is_object() && m.contains("build") && m["build"].is_string() ? m["build"].get<std::string>() : "";
    if (!safeRel(build) || build.find('/') != std::string::npos) build = "local";
    const fs::path dir = store / ("app-" + build);
    std::error_code ec;
    if (fs::exists(dir / ".complete", ec)) return dir;
    if (!unpackWeb(data, size, dir)) return {};
    // Older unpacked copies of the app's own build go (a downloaded newer one stays: WebUpdate.h).
    for (const auto& e : fs::directory_iterator(store, ec)) {
        const std::string name = e.path().filename().string();
        if (e.path() != dir && name.rfind("app-", 0) == 0) fs::remove_all(e.path(), ec);
    }
    return dir;
}

}  // namespace bridge
