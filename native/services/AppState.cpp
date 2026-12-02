#include "AppState.h"

#include <nlohmann/json.hpp>

namespace bridge {

AppState::AppState(fs::path file, SecretStore secrets) : file_(std::move(file)), secrets_(std::move(secrets)) {
    const std::string text = readFile(file_);
    if (text.empty()) return;
    const auto j = nlohmann::json::parse(text, nullptr, false);
    if (!j.is_object()) return;  // unreadable: starts empty, the next write replaces it
    for (const auto& [k, v] : j.items()) {
        if (!validKey(k)) continue;
        if (v.is_string()) {
            values_[k] = v.get<std::string>();
            // A session an app without the Keychain left in the file: into the Keychain now, so the next save's
            // marker has something behind it. If that fails it stays in the file.
            // What the store already holds is the newer one (a save that didn't finish left the file behind).
            if (secretKey(k) && secrets_.write) {
                if (auto kept = secrets_.read ? secrets_.read(k) : std::nullopt) values_[k] = *kept;
                else if (!secrets_.write(k, &values_[k])) plain_.insert(k);
            }
        } else if (v.is_object() && secrets_.read) {
            // Nothing read: signed out, or the Keychain can't answer now (locked, no interaction allowed). The
            // marker stays in the file either way, so a later launch that can read it is still signed in.
            if (auto s = secrets_.read(k)) values_[k] = *s;
            else unread_.insert(k);
        }
    }
}

bool AppState::secretKey(const std::string& key) {
    return key.rfind("sb-", 0) == 0 && key.find("-auth-token") != std::string::npos;
}

bool AppState::keepSecret(const std::string& key, const std::string* value) {
    if (!secretKey(key) || !secrets_.write) return true;
    if (!secrets_.write(key, value)) return false;
    plain_.erase(key);
    unread_.erase(key);
    return true;
}

bool AppState::validKey(const std::string& key) {
    if (key.empty() || key.size() > kAppStateKeyMax) return false;
    for (const unsigned char c : key)
        if (c < 0x20 || c == 0x7f) return false;
    return true;
}

std::string AppState::json() const {
    nlohmann::json j = nlohmann::json::object();
    for (const auto& [k, v] : values_) j[k] = v;  // the page's copy has the session: it's the page's client that uses it
    // Bad UTF-8 (a value cut by an older page) is replaced, never a throw.
    return j.dump(-1, ' ', false, nlohmann::json::error_handler_t::replace);
}

const std::string* AppState::get(const std::string& key) const {
    const auto it = values_.find(key);
    return it == values_.end() ? nullptr : &it->second;
}

size_t AppState::size() const {
    size_t n = 0;
    for (const auto& [k, v] : values_) n += k.size() + v.size();
    return n;
}

bool AppState::set(const std::string& key, const std::string& value) {
    if (!validKey(key)) return false;
    const auto it = values_.find(key);
    const size_t old = it == values_.end() ? 0 : key.size() + it->second.size();
    if (size() - old + key.size() + value.size() > kAppStateMax) return false;
    if (it != values_.end() && it->second == value) return true;
    if (!keepSecret(key, &value)) return false;
    values_[key] = value;
    return save();
}

bool AppState::remove(const std::string& key) {
    if (!values_.count(key) && !unread_.count(key)) return validKey(key);
    // Signing out always works: if the store won't delete its copy, the file still loses the session and its
    // marker, and a copy with no marker is never read again.
    keepSecret(key, nullptr);
    plain_.erase(key);
    unread_.erase(key);
    values_.erase(key);
    return save();
}

bool AppState::merge(const std::map<std::string, std::string>& values) {
    auto next = values_;
    size_t n = 0;
    for (const auto& [k, v] : values)
        if (validKey(k)) next[k] = v;
    for (const auto& [k, v] : next) n += k.size() + v.size();
    if (n > kAppStateMax) return false;
    for (const auto& [k, v] : values)
        if (validKey(k) && !keepSecret(k, &v)) return false;
    values_ = std::move(next);
    return save();
}

bool AppState::save() {
    nlohmann::json j = nlohmann::json::object();
    for (const auto& [k, v] : values_)
        j[k] = secretKey(k) && secrets_.write && !plain_.count(k) ? nlohmann::json{{"keychain", true}} : nlohmann::json(v);
    for (const auto& k : unread_)
        if (!values_.count(k)) j[k] = nlohmann::json{{"keychain", true}};
    // Written next to it and moved over it: never half a file.
    return writeFile(file_, j.dump(-1, ' ', false, nlohmann::json::error_handler_t::replace), true);
}

}  // namespace bridge
