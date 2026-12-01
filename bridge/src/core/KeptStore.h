// What the window's page kept in IndexedDB to work with no network (Leo 2026-12-01, "removing webview"), kept by
// the app instead: the person's presets and their bodies, plug-in settings, voice notes, local versions, files
// waiting to open (web/src/kept.ts) and the api calls waiting to go (web/src/outbox.ts, keys "outbox:<id>").
// The native editor reads and writes the same files.
//
//   <data>/Kept/<key>.json     one value per key, the page's JSON (bytes as {"$bytes": base64}, a Blob as
//                              {"$blob": base64, "type": ..}); a key's characters other than letters, digits,
//                              - _ . are written %XX (":" is %3A)
//
// Readable only by this user. Main thread only.
#pragma once

#include <string>
#include <utility>
#include <vector>

#include "Util.h"

namespace bridge {

class KeptStore {
public:
    explicit KeptStore(fs::path dir);

    static bool validKey(const std::string& key);  // 1-300 bytes, no control characters
    static std::string fileName(const std::string& key);

    // "" when there's nothing.
    std::string get(const std::string& key) const;
    // An empty value removes the key. False for a key that isn't one or a value that isn't JSON.
    bool put(const std::string& key, const std::string& json);
    // Every key that starts with `prefix` and its value, by key.
    std::vector<std::pair<std::string, std::string>> list(const std::string& prefix) const;

private:
    fs::path dir_;
};

}  // namespace bridge
