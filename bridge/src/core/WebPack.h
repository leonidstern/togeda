// The web build inside Togeda.exe (Windows, Leo 2026-11-10 rec 8a: one file
// that installs itself). bridge/tools/pack-web.py packs web/dist into one
// file, the build puts it in the .exe as a resource, and the app unpacks it
// into <data>/Web/app-<build>/ the first time this build starts; that folder
// is the app's own copy (WebUpdate.h's "bundled").
//
// Format: "TGWP1\0", then per file a little-endian u32 path length, the
// path (UTF-8, "/" between folders), a u64 size and the bytes.
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>

#include "Util.h"

namespace bridge {

// Unpacks into `dir` (made fresh) and marks it complete. False on a bad pack
// or a write that failed; nothing half-written is left as complete.
bool unpackWeb(const uint8_t* data, size_t size, const fs::path& dir);

// The folder for this pack under `store` ("app-<build>", the build from its
// app-files.json), unpacked if it isn't yet; "" when the pack can't be read.
fs::path ensureWebUnpacked(const uint8_t* data, size_t size, const fs::path& store);

}  // namespace bridge
