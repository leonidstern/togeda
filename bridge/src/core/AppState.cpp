#include "AppState.h"

#include <nlohmann/json.hpp>

namespace bridge {

AppState::AppState(fs::path file) : file_(std::move(file)) {
    const std::string text = readFile(file_);
    if (text.empty()) return;
    const auto j = nlohmann::json::parse(text, nullptr, false);
    if (!j.is_object()) return;  // unreadable: starts empty, the next write replaces it
    for (const auto& [k, v] : j.items())
        if (validKey(k) && v.is_string()) values_[k] = v.get<std::string>();
}

bool AppState::validKey(const std::string& key) {
    if (key.empty() || key.size() > kAppStateKeyMax) return false;
    for (const unsigned char c : key)
        if (c < 0x20 || c == 0x7f) return false;
    return true;
}

std::string AppState::json() const {
    nlohmann::json j = nlohmann::json::object();
    for (const auto& [k, v] : values_) j[k] = v;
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
    values_[key] = value;
    return save();
}

bool AppState::remove(const std::string& key) {
    if (!values_.erase(key)) return validKey(key);
    return save();
}

bool AppState::merge(const std::map<std::string, std::string>& values) {
    auto next = values_;
    size_t n = 0;
    for (const auto& [k, v] : values)
        if (validKey(k)) next[k] = v;
    for (const auto& [k, v] : next) n += k.size() + v.size();
    if (n > kAppStateMax) return false;
    values_ = std::move(next);
    return save();
}

bool AppState::save() {
    return writeFile(file_, json(), true);  // written next to it and moved over it: never half a file
}

}  // namespace bridge
