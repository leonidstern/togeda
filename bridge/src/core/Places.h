// Places: folders the person picked in the app's own folder dialog, which the
// Togeda window's page may list and read audio files from. The window's web
// view (WebKit) can't open local folders itself, so this is how its browser
// panel gets Places; browsers don't reach the app (B3). A page names a file by
// place id and a path relative to the folder; nothing outside a picked folder,
// and nothing but subfolders and audio files inside it, is ever listed or read.
#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "Util.h"

namespace bridge {

struct Place {
    std::string id, name;
    fs::path path;
};

struct PlaceEntry {
    std::string name;
    bool dir = false;
    uint64_t size = 0;
};

constexpr size_t kPlaceChunk = 4u << 20;      // bytes per "file" reply (base64 grows it by a third)
constexpr uint64_t kMaxPlaceFile = 2ull << 30;  // larger files aren't offered
constexpr size_t kMaxListing = 5000;            // entries per folder

bool isAudioFile(const fs::path& p);
// The real path of `rel` inside `root`, or empty when it isn't inside: an
// absolute path, "..", a hidden name, or a symlink that leads out.
fs::path resolveInPlace(const fs::path& root, const std::string& rel);
// A folder's subfolders and audio files (no hidden ones, none that link out
// of `root`), sorted by name.
bool listPlace(const fs::path& root, const fs::path& dir, std::vector<PlaceEntry>& out);
// Up to `max` bytes of a file from `offset`. False when it can't be read.
bool readPlaceChunk(const fs::path& file, uint64_t offset, size_t max, std::vector<uint8_t>& out, uint64_t& size);

}  // namespace bridge
