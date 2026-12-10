// What the Togeda window used to keep in its web view's storage, kept by the
// app instead (Leo 2026-12-01, "removing webview"): the projects on this Mac
// (web/src/localProjects.ts (deleted with the web editor)), the sign-in session, and each person's settings
// (lane heights, key set, panels...). The app owns them, so the web window
// and the native editor (editor/, GPUI) read and write the same things, and
// nothing is lost when the web view goes.
//
// One JSON object of string values in app-state.json in Bridge's data folder,
// readable only by this user (it holds the sign-in session, like pairings.json).
// Keys are the page's old localStorage keys ("togeda.localProjects",
// "sb-<ref>-auth-token"); values are the same strings the page stored there.
//
// Reached by the editor through the window's socket (Bridge: appState, appStateSet, and
// appStateChanged to every other window connection).
#pragma once

#include <functional>
#include <map>
#include <set>
#include <optional>
#include <string>

#include "Util.h"

namespace bridge {

constexpr size_t kAppStateKeyMax = 200;
constexpr size_t kAppStateMax = 16u << 20;  // all values together; localStorage itself stops at 5 MB

// Where the sign-in session goes instead of the file (the Mac's Keychain). Unset: the file.
struct SecretStore {
    std::function<std::optional<std::string>(const std::string& key)> read;
    std::function<bool(const std::string& key, const std::string* value)> write;  // null value: delete
};

class AppState {
public:
    explicit AppState(fs::path file, SecretStore secrets = {});
    // Supabase's session and its PKCE verifier ("sb-<ref>-auth-token…"): kept in the SecretStore when there is one;
    // the file only says the key exists ({"keychain": true}).
    static bool secretKey(const std::string& key);

    // Every key and its value.
    const std::map<std::string, std::string>& all() const { return values_; }
    // As one JSON object, for the page.
    std::string json() const;
    const std::string* get(const std::string& key) const;

    // Sets (value given) or removes (none) a key and writes the file. False,
    // with nothing changed, for a key that isn't one (empty, too long, control
    // characters) or when everything would pass kAppStateMax.
    bool set(const std::string& key, const std::string& value);
    bool remove(const std::string& key);
    // Several at once, one write (the page's first launch copying its old storage).
    bool merge(const std::map<std::string, std::string>& values);

    static bool validKey(const std::string& key);

private:
    bool save();
    size_t size() const;

    bool keepSecret(const std::string& key, const std::string* value);

    fs::path file_;
    SecretStore secrets_;
    std::map<std::string, std::string> values_;
    std::set<std::string> plain_;  // secret keys the SecretStore refused on load: they stay in the file
    std::set<std::string> unread_;  // markers whose secret the SecretStore didn't give on load: kept in the file
};

}  // namespace bridge
