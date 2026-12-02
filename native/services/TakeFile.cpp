#include "TakeFile.h"

#include <cerrno>
#include <cstring>
#include <vector>

#ifdef _WIN32
#include <io.h>
#define ftruncateFile(f, n) _chsize_s(_fileno(f), (long long)(n))
#else
#include <unistd.h>
#define ftruncateFile(f, n) ftruncate(fileno(f), off_t(n))
#endif

namespace bridge {

bool TakeFile::full() const {
#ifdef EDQUOT
    if (error_ == EDQUOT) return true;
#endif
    return error_ == ENOSPC;
}

namespace {
void put32(uint8_t* p, uint32_t v) {
    for (int i = 0; i < 4; ++i) p[i] = uint8_t(v >> (8 * i));
}
void put16(uint8_t* p, uint16_t v) { p[0] = uint8_t(v), p[1] = uint8_t(v >> 8); }

// A plain 44-byte header: format 3 (IEEE float), 32 bits.
void header(uint8_t* h, int channels, int rate, uint64_t frames) {
    const uint64_t data = frames * uint64_t(channels) * 4;
    const uint32_t d = data > 0xFFFFFFFFull - 36 ? uint32_t(0xFFFFFFFFull - 36) : uint32_t(data);
    std::memcpy(h, "RIFF", 4);
    put32(h + 4, 36 + d);
    std::memcpy(h + 8, "WAVEfmt ", 8);
    put32(h + 16, 16);
    put16(h + 20, 3);
    put16(h + 22, uint16_t(channels));
    put32(h + 24, uint32_t(rate));
    put32(h + 28, uint32_t(rate * channels * 4));
    put16(h + 32, uint16_t(channels * 4));
    put16(h + 34, 32);
    std::memcpy(h + 36, "data", 4);
    put32(h + 40, d);
}
}  // namespace

bool TakeFile::open(const fs::path& path, int rate, int channels) {
    close();
    path_ = path;
    rate_ = rate, channels_ = channels;
    frames_ = sincePatch_ = 0;
    failed_ = false;
    error_ = 0;
    std::error_code ec;
    fs::create_directories(path.parent_path(), ec);
#ifdef _WIN32
    f_ = _wfopen(path.c_str(), L"w+b");
#else
    f_ = std::fopen(path.c_str(), "w+b");
#endif
    if (!f_) {
        failed_ = true;
        error_ = errno;
        return false;
    }
    uint8_t h[kHeader];
    header(h, channels_, rate_, 0);
    if (std::fwrite(h, 1, kHeader, f_) != size_t(kHeader) || std::fflush(f_) != 0) {
        error_ = errno;
        failed_ = true;
        std::fclose(f_);
        f_ = nullptr;
        fs::remove(path_, ec);
        return false;
    }
    return true;
}

bool TakeFile::append(const float* interleaved, uint64_t frames) {
    if (!f_ || failed_) return false;
    if (frames == 0) return true;
    const uint64_t frameBytes = uint64_t(channels_) * 4;
    uint64_t take = frames;
    bool cut = false;
    if (limitBytes) {  // tests: a disk this size
        const uint64_t room = limitBytes > kHeader + frames_ * frameBytes ? limitBytes - kHeader - frames_ * frameBytes : 0;
        if (room < frames * frameBytes) take = room / frameBytes, cut = true;
    }
    const size_t bytes = size_t(take * frameBytes);
    const size_t wrote = bytes ? std::fwrite(interleaved, 1, bytes, f_) : 0;
    int err = wrote < bytes ? errno : 0;
    if (wrote == bytes && !cut && std::fflush(f_) != 0) err = errno, cut = true;  // a full disk often shows here
    if (wrote < bytes || cut) {
        // Back to whole frames of what is surely on disk, and a header that says so.
        const uint64_t whole = wrote < bytes ? uint64_t(wrote) / frameBytes : take;
        frames_ += whole;
        failed_ = true;
        error_ = err ? err : ENOSPC;
        std::fflush(f_);
        (void)!ftruncateFile(f_, kHeader + frames_ * frameBytes);  // shrinking needs no room
        patch();
        return false;
    }
    frames_ += take;
    sincePatch_ += take;
    if (sincePatch_ >= uint64_t(rate_)) patch();  // about once a second
    return true;
}

void TakeFile::patch() {
    if (!f_) return;
    sincePatch_ = 0;
    uint8_t h[kHeader];
    header(h, channels_, rate_, frames_);
    std::fflush(f_);
    if (std::fseek(f_, 0, SEEK_SET) == 0) {
        std::fwrite(h, 1, kHeader, f_);  // overwrites bytes already there: needs no room
        std::fflush(f_);
    }
    std::fseek(f_, 0, SEEK_END);
}

void TakeFile::close() {
    if (!f_) return;
    patch();
    std::fclose(f_);
    f_ = nullptr;
}

}  // namespace bridge
