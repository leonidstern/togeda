#pragma once
// Updates for the Windows app (the Mac app uses Sparkle): the feed the
// Bridge workflow publishes next to Sparkle's appcast, and the Ed25519
// signature check with the same key (Sparkle's SUPublicEDKey).
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace bridge {

// windows.json: {"build": 77, "version": "0.1.77", "url": "...exe", "size": 123, "sig": "<base64>"}
struct UpdateInfo {
    int build = 0;
    std::string version, url, sig;
    int64_t size = 0;
};
bool parseUpdateFeed(const std::string& json, UpdateInfo& out);

// True when `sig` (64 bytes) is `key`'s (32 bytes) Ed25519 signature of the message.
bool verifyEd25519(const uint8_t* message, size_t size, const uint8_t* sig, const uint8_t* key);
// The same with the signature and key in base64, as the feed and Info.plist have them.
bool verifyUpdate(const std::vector<uint8_t>& data, const std::string& sigBase64, const std::string& keyBase64);

}  // namespace bridge
