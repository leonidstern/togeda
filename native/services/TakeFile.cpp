#include "TakeFile.h"

#include <algorithm>
#include <cerrno>
#include <cstring>
#include <vector>

#ifdef _WIN32
#include <io.h>
#define ftruncateFile(f, n) _chsize_s(_fileno(f), (long long)(n))
#define fileBytes(f) uint64_t(std::max<long long>(0, _filelengthi64(_fileno(f))))
#else
#include <sys/stat.h>
#include <unistd.h>
#define ftruncateFile(f, n) ftruncate(fileno(f), off_t(n))
static uint64_t fileBytes(std::FILE* f) {
    struct stat st {};
    return fstat(fileno(f), &st) == 0 && st.st_size > 0 ? uint64_t(st.st_size) : 0;
}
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
    const uint32_t d = data > TakeFile::kMaxData ? uint32_t(TakeFile::kMaxData) : uint32_t(data);  // append stops before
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
    int err = 0;
    // A plain WAV's sizes are 32 bits: the file stops at the last whole frame that fits (about 93 minutes of 96 kHz
    // stereo); the take goes on in memory (not full(): NativeEngine::keepTake).
    const uint64_t fits = maxData / frameBytes;
    if (frames_ + take > fits) take = fits > frames_ ? fits - frames_ : 0, cut = true, err = EFBIG;
    if (limitBytes) {  // tests: a disk this size
        const uint64_t room = limitBytes > kHeader + frames_ * frameBytes ? limitBytes - kHeader - frames_ * frameBytes : 0;
        if (room < take * frameBytes) take = room / frameBytes, cut = true, err = 0;
    }
    const size_t bytes = size_t(take * frameBytes);
    const size_t wrote = bytes ? std::fwrite(interleaved, 1, bytes, f_) : 0;
    if (wrote < bytes) err = errno;
    if (wrote == bytes && !cut && std::fflush(f_) != 0) err = errno, cut = true;  // a full disk often shows here
    if (wrote < bytes || cut) {
        // Back to whole frames of what is surely in the file (not what stdio took: a failed flush may have kept
        // some), and a header that says so.
        std::fflush(f_);
        const uint64_t onDisk = fileBytes(f_);
        const uint64_t inFile = onDisk > uint64_t(kHeader) ? (onDisk - kHeader) / frameBytes : 0;
        const uint64_t whole = std::min(take, inFile > frames_ ? inFile - frames_ : 0);
        frames_ += whole;
        failed_ = true;
        error_ = err ? err : ENOSPC;
        // Shrinking needs no room; if it fails anyway, the bytes past the header's data stay and WAV readers stop at
        // its size, so the file still reads as frames().
        (void)!ftruncateFile(f_, kHeader + frames_ * frameBytes);
        patch();
        return false;
    }
    frames_ += take;
    sincePatch_ += take;
    if (sincePatch_ >= uint64_t(rate_) && !patch()) return false;  // about once a second
    return true;
}

bool TakeFile::patch() {
    if (!f_) return false;
    sincePatch_ = 0;
    uint8_t h[kHeader];
    header(h, channels_, rate_, frames_);
    std::fflush(f_);
    bool ok = std::fseek(f_, 0, SEEK_SET) == 0 && std::fwrite(h, 1, kHeader, f_) == size_t(kHeader) && std::fflush(f_) == 0;  // overwrites bytes already there: needs no room
    const int err = errno;
    ok = std::fseek(f_, 0, SEEK_END) == 0 && ok;
    if (!ok) {  // the header may say fewer frames than the file has: nothing more is written, failed() says so
        if (!failed_) error_ = err ? err : EIO;
        failed_ = true;
    }
    return ok;
}

bool TakeFile::close() {
    if (!f_) return !failed_;
    const bool patched = patch();
    const bool closed = std::fclose(f_) == 0;
    if (!closed && !failed_) failed_ = true, error_ = errno ? errno : EIO;
    f_ = nullptr;
    return patched && closed && !failed_;
}

}  // namespace bridge
