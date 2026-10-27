#include "Update.h"

#include <nlohmann/json.hpp>

#include "Util.h"

extern "C" {
#include "monocypher-ed25519.h"
}

namespace bridge {

bool parseUpdateFeed(const std::string& text, UpdateInfo& out) {
    const auto j = nlohmann::json::parse(text, nullptr, false);
    if (!j.is_object()) return false;
    const auto num = [&](const char* k) { return j.contains(k) && j[k].is_number_integer(); };
    const auto str = [&](const char* k) { return j.contains(k) && j[k].is_string(); };
    if (!num("build") || !num("size") || !str("url") || !str("sig") || !str("version")) return false;
    out.build = j["build"].get<int>();
    out.size = j["size"].get<int64_t>();
    out.url = j["url"].get<std::string>();
    out.sig = j["sig"].get<std::string>();
    out.version = j["version"].get<std::string>();
    return out.url.rfind("https://", 0) == 0 && out.size > 0;
}

bool verifyEd25519(const uint8_t* message, size_t size, const uint8_t* sig, const uint8_t* key) {
    return crypto_ed25519_check(sig, key, message, size) == 0;
}

bool verifyUpdate(const std::vector<uint8_t>& data, const std::string& sigBase64, const std::string& keyBase64) {
    std::vector<uint8_t> sig, key;
    if (!base64Decode(sigBase64, sig) || !base64Decode(keyBase64, key) || sig.size() != 64 || key.size() != 32)
        return false;
    return verifyEd25519(data.data(), data.size(), sig.data(), key.data());
}

}  // namespace bridge
