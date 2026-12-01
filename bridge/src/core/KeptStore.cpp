#include "KeptStore.h"

#include <algorithm>
#include <cctype>
#include <cstdio>

#include <nlohmann/json.hpp>

namespace bridge {

namespace {
int hexVal(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    return -1;
}

// "voice%3Aab.json" -> "voice:ab"; "" for anything else.
std::string keyOf(const std::string& file) {
    if (file.size() < 6 || file.compare(file.size() - 5, 5, ".json") != 0) return "";
    std::string out;
    for (size_t i = 0; i + 5 < file.size(); i++) {
        if (file[i] != '%') {
            out += file[i];
            continue;
        }
        if (i + 2 >= file.size() - 5) return "";
        const int a = hexVal(file[i + 1]), b = hexVal(file[i + 2]);
        if (a < 0 || b < 0) return "";
        out += char(a * 16 + b);
        i += 2;
    }
    return out;
}
}  // namespace

KeptStore::KeptStore(fs::path dir) : dir_(std::move(dir)) {}

bool KeptStore::validKey(const std::string& key) {
    if (key.empty() || key.size() > 300) return false;
    for (const char c : key)
        if ((unsigned char)c < 0x20 || c == 0x7f) return false;
    return true;
}

std::string KeptStore::fileName(const std::string& key) {
    std::string out;
    for (const char c : key) {
        if (std::isalnum((unsigned char)c) || c == '-' || c == '_' || (c == '.' && !out.empty())) {
            out += c;
            continue;
        }
        char b[4];
        std::snprintf(b, sizeof b, "%%%02X", (unsigned char)c);
        out += b;
    }
    return out + ".json";
}

std::string KeptStore::get(const std::string& key) const {
    if (!validKey(key)) return "";
    return readFile(dir_ / fileName(key));
}

bool KeptStore::put(const std::string& key, const std::string& value) {
    if (!validKey(key)) return false;
    std::error_code ec;
    if (value.empty()) {
        fs::remove(dir_ / fileName(key), ec);
        return true;
    }
    if (!nlohmann::json::accept(value)) return false;
    fs::create_directories(dir_, ec);
    return writeFile(dir_ / fileName(key), value, true);
}

std::vector<std::pair<std::string, std::string>> KeptStore::list(const std::string& prefix) const {
    std::vector<std::pair<std::string, std::string>> out;
    std::error_code ec;
    for (const auto& e : fs::directory_iterator(dir_, ec)) {
        const std::string key = keyOf(e.path().filename().string());
        if (key.empty() || key.compare(0, prefix.size(), prefix) != 0) continue;
        out.emplace_back(key, readFile(e.path()));
    }
    std::sort(out.begin(), out.end());
    return out;
}

}  // namespace bridge
