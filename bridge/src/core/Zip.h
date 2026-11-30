// Stored (uncompressed) ZIP files, as web/src/arrange/zipwrite.ts writes them and web/src/arrange/dawproject/zip.ts
// reads them: the .togeda file the app now writes itself (SongFolders::assemble, Leo 2026-11-30, rec 21). No ZIP64,
// no compression: entries are copied in and read out as they are.
#pragma once

#include <cstdint>
#include <string>
#include <vector>

#include "Util.h"

namespace bridge {

uint32_t crc32(const uint8_t* data, size_t size, uint32_t prev = 0);

struct ZipEntry {
    std::string name;
    uint64_t at = 0, size = 0;  // where its bytes start in the file, and how many (stored entries only)
    uint32_t crc = 0;
};
// The stored entries of a ZIP (compressed ones are left out). False when it isn't a ZIP this can read.
bool zipList(const fs::path& file, std::vector<ZipEntry>& out);
// A stored entry's bytes, from an open file.
bool zipRead(const fs::path& file, const ZipEntry& e, std::vector<uint8_t>& out);

// Writes a stored ZIP an entry at a time; each entry's bytes are copied straight to the file.
class ZipWriter {
public:
    explicit ZipWriter(const fs::path& file);
    ~ZipWriter();
    bool add(const std::string& name, const std::vector<uint8_t>& data);
    // `size` bytes of `from` starting at `at` (a whole file: at 0, its size).
    bool addFile(const std::string& name, const fs::path& from, uint64_t at, uint64_t size);
    bool finish();  // the central directory; false when anything failed (the file is then incomplete)

private:
    struct Central { std::string name; uint32_t crc; uint32_t size; uint32_t offset; };
    bool header(const std::string& name, uint32_t crc, uint64_t size);
    std::FILE* f_ = nullptr;
    uint64_t offset_ = 0;
    uint16_t time_ = 0, date_ = 0;
    bool ok_ = true;
    std::vector<Central> central_;
};

}  // namespace bridge
