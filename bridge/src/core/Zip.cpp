#include "Zip.h"

#include <array>
#include <cstdio>
#include <ctime>
#include <fstream>

namespace bridge {

namespace {
const std::array<uint32_t, 256>& table() {
    static const std::array<uint32_t, 256> t = [] {
        std::array<uint32_t, 256> r{};
        for (uint32_t n = 0; n < 256; n++) {
            uint32_t c = n;
            for (int k = 0; k < 8; k++) c = c & 1 ? 0xedb88320u ^ (c >> 1) : c >> 1;
            r[n] = c;
        }
        return r;
    }();
    return t;
}
uint16_t u16(const uint8_t* p) { return uint16_t(p[0] | (p[1] << 8)); }
uint32_t u32(const uint8_t* p) { return uint32_t(p[0]) | (uint32_t(p[1]) << 8) | (uint32_t(p[2]) << 16) | (uint32_t(p[3]) << 24); }
void put16(std::vector<uint8_t>& b, uint16_t v) { b.push_back(uint8_t(v)), b.push_back(uint8_t(v >> 8)); }
void put32(std::vector<uint8_t>& b, uint32_t v) { put16(b, uint16_t(v)), put16(b, uint16_t(v >> 16)); }
}  // namespace

uint32_t crc32(const uint8_t* data, size_t size, uint32_t prev) {
    const auto& t = table();
    uint32_t c = ~prev;
    for (size_t i = 0; i < size; i++) c = t[(c ^ data[i]) & 0xff] ^ (c >> 8);
    return ~c;
}

bool zipList(const fs::path& file, std::vector<ZipEntry>& out) {
    out.clear();
    std::ifstream in(file, std::ios::binary);
    std::error_code ec;
    const uint64_t size = fs::file_size(file, ec);
    if (!in || ec || size < 22 || size > 0xffffffffull) return false;
    // The end record: in the last 64 KB + 22 bytes (a comment can follow it).
    const uint64_t tail = std::min<uint64_t>(size, 65557);
    std::vector<uint8_t> t(tail);
    in.seekg(std::streamoff(size - tail));
    if (!in.read(reinterpret_cast<char*>(t.data()), std::streamsize(tail))) return false;
    int64_t end = -1;
    for (int64_t i = int64_t(tail) - 22; i >= 0; i--)
        if (u32(&t[size_t(i)]) == 0x06054b50) {
            end = i;
            break;
        }
    if (end < 0) return false;
    const uint8_t* e = &t[size_t(end)];
    const uint32_t count = u16(e + 10), cdSize = u32(e + 12), cdAt = u32(e + 16);
    if (uint64_t(cdAt) + cdSize > size) return false;
    std::vector<uint8_t> cd(cdSize);
    in.seekg(std::streamoff(cdAt));
    if (cdSize && !in.read(reinterpret_cast<char*>(cd.data()), std::streamsize(cdSize))) return false;
    size_t p = 0;
    for (uint32_t i = 0; i < count; i++) {
        if (p + 46 > cd.size() || u32(&cd[p]) != 0x02014b50) return false;
        const uint16_t method = u16(&cd[p + 10]), nameLen = u16(&cd[p + 28]), extra = u16(&cd[p + 30]), comment = u16(&cd[p + 32]);
        const uint32_t crc = u32(&cd[p + 16]), csize = u32(&cd[p + 20]), local = u32(&cd[p + 42]);
        if (p + 46 + nameLen > cd.size()) return false;
        std::string name(reinterpret_cast<const char*>(&cd[p + 46]), nameLen);
        p += 46 + size_t(nameLen) + extra + comment;
        if (method != 0) continue;
        uint8_t lh[30];
        in.seekg(std::streamoff(local));
        if (!in.read(reinterpret_cast<char*>(lh), 30) || u32(lh) != 0x04034b50) return false;
        const uint64_t at = uint64_t(local) + 30 + u16(lh + 26) + u16(lh + 28);
        if (at + csize > size) return false;
        out.push_back({std::move(name), at, csize, crc});
    }
    return true;
}

bool zipRead(const fs::path& file, const ZipEntry& e, std::vector<uint8_t>& out) {
    std::ifstream in(file, std::ios::binary);
    out.resize(size_t(e.size));
    in.seekg(std::streamoff(e.at));
    return in && (!e.size || in.read(reinterpret_cast<char*>(out.data()), std::streamsize(e.size)));
}

ZipWriter::ZipWriter(const fs::path& file) {
#ifdef _WIN32
    f_ = _wfopen(file.c_str(), L"wb");
#else
    f_ = std::fopen(file.c_str(), "wb");
#endif
    ok_ = f_ != nullptr;
    const std::time_t now = std::time(nullptr);
    std::tm tm{};
#ifdef _WIN32
    localtime_s(&tm, &now);
#else
    localtime_r(&now, &tm);
#endif
    time_ = uint16_t((tm.tm_hour << 11) | (tm.tm_min << 5) | (tm.tm_sec >> 1));
    date_ = uint16_t(((tm.tm_year + 1900 - 1980) << 9) | ((tm.tm_mon + 1) << 5) | tm.tm_mday);
}

ZipWriter::~ZipWriter() {
    if (f_) std::fclose(f_);
}

bool ZipWriter::header(const std::string& name, uint32_t crc, uint64_t size) {
    if (!ok_ || central_.size() >= 0xffff || offset_ + 30 + name.size() + size > 0xfffffffeull) return ok_ = false;
    std::vector<uint8_t> h;
    put32(h, 0x04034b50), put16(h, 20), put16(h, 0x0800), put16(h, 0), put16(h, time_), put16(h, date_);
    put32(h, crc), put32(h, uint32_t(size)), put32(h, uint32_t(size)), put16(h, uint16_t(name.size())), put16(h, 0);
    h.insert(h.end(), name.begin(), name.end());
    if (std::fwrite(h.data(), 1, h.size(), f_) != h.size()) return ok_ = false;
    central_.push_back({name, crc, uint32_t(size), uint32_t(offset_)});
    offset_ += h.size() + size;
    return true;
}

bool ZipWriter::add(const std::string& name, const std::vector<uint8_t>& data) {
    if (!header(name, crc32(data.data(), data.size()), data.size())) return false;
    if (!data.empty() && std::fwrite(data.data(), 1, data.size(), f_) != data.size()) return ok_ = false;
    return true;
}

bool ZipWriter::addFile(const std::string& name, const fs::path& from, uint64_t at, uint64_t size) {
    if (!ok_) return false;
    std::ifstream in(from, std::ios::binary);
    if (!in) return ok_ = false;
    // Its crc first (one read), then the header and the bytes (a second): the header comes before the bytes.
    std::vector<char> buf(1 << 20);
    uint32_t crc = 0;
    in.seekg(std::streamoff(at));
    for (uint64_t left = size; left > 0;) {
        const size_t n = size_t(std::min<uint64_t>(left, buf.size()));
        if (!in.read(buf.data(), std::streamsize(n))) return ok_ = false;
        crc = crc32(reinterpret_cast<const uint8_t*>(buf.data()), n, crc);
        left -= n;
    }
    if (!header(name, crc, size)) return false;
    in.clear();
    in.seekg(std::streamoff(at));
    for (uint64_t left = size; left > 0;) {
        const size_t n = size_t(std::min<uint64_t>(left, buf.size()));
        if (!in.read(buf.data(), std::streamsize(n)) || std::fwrite(buf.data(), 1, n, f_) != n) return ok_ = false;
        left -= n;
    }
    return true;
}

bool ZipWriter::finish() {
    if (!ok_) return false;
    std::vector<uint8_t> cd;
    for (const auto& c : central_) {
        put32(cd, 0x02014b50), put16(cd, 20), put16(cd, 20), put16(cd, 0x0800), put16(cd, 0), put16(cd, time_), put16(cd, date_);
        put32(cd, c.crc), put32(cd, c.size), put32(cd, c.size), put16(cd, uint16_t(c.name.size())), put16(cd, 0), put16(cd, 0);
        put16(cd, 0), put16(cd, 0), put32(cd, 0), put32(cd, c.offset);
        cd.insert(cd.end(), c.name.begin(), c.name.end());
    }
    const uint32_t cdSize = uint32_t(cd.size());
    if (offset_ + cdSize > 0xfffffffeull) return ok_ = false;
    put32(cd, 0x06054b50), put16(cd, 0), put16(cd, 0), put16(cd, uint16_t(central_.size())), put16(cd, uint16_t(central_.size()));
    put32(cd, cdSize), put32(cd, uint32_t(offset_)), put16(cd, 0);
    if (std::fwrite(cd.data(), 1, cd.size(), f_) != cd.size()) return ok_ = false;
    const bool closed = std::fclose(f_) == 0;
    f_ = nullptr;
    return ok_ = closed;
}

}  // namespace bridge
