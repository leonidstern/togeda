// A take written to disk as it records (Leo 2026-12-02, recs 17): a 32-bit float stereo WAV whose header is patched
// every second, so the file is a whole take up to the last second even if the app ends. A write that fails (a full
// disk, ENOSPC) cuts the file back to whole frames, patches the header to them and stops: what was recorded up to
// there stays a valid file, and full() says why the take ended. Past a WAV's 4 GB the header turns RF64 (deeper recs
// 11, daw/wav.h streamHeader: its JUNK chunk keeps the ds64's place), so a long take goes on in its file.
//
// Not real time: the recorder thread writes it (NativeEngine::recorder), never the audio thread.
#pragma once

#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <string>

namespace bridge {

namespace fs = std::filesystem;

class TakeFile {
public:
    TakeFile() = default;
    TakeFile(const TakeFile&) = delete;
    TakeFile& operator=(const TakeFile&) = delete;
    ~TakeFile() { close(); }

    // A new file (replaces one there); false when it can't be made.
    bool open(const fs::path& path, int rate, int channels = 2);
    // Interleaved frames. False once a write failed: nothing more is written, the file is whole up to frames().
    bool append(const float* interleaved, uint64_t frames);
    // Patches the header to the frames written and closes; false when the take isn't whole on disk (a write or the
    // header's patch failed: failed() and error() say why). Again: nothing.
    bool close();

    bool isOpen() const { return f_ != nullptr; }
    bool failed() const { return failed_; }
    bool full() const;  // the write failed for want of room (ENOSPC, EDQUOT)
    int error() const { return error_; }
    uint64_t frames() const { return frames_; }
    const fs::path& path() const { return path_; }

    static constexpr int kHeader = 80;  // RIFF/RF64, JUNK/ds64, a 16-byte fmt (format 3, IEEE float), data
    // The most a file holds: the file stops (EFBIG, not full()) at the last whole frame under it.
    static constexpr uint64_t kMaxData = 1ull << 62;

    // Tests: a disk with room for this many bytes of the file (0: the real disk), a smaller size limit, and the RIFF
    // size past which the header turns RF64 (a WAV's 4 GB).
    uint64_t limitBytes = 0;
    uint64_t maxData = kMaxData;
    uint64_t rf64Above = 0xFFFFFFFFull;

private:
    bool patch();  // false (and failed()) when the header couldn't be written
    std::FILE* f_ = nullptr;
    fs::path path_;
    int channels_ = 2, rate_ = 48000;
    uint64_t frames_ = 0, sincePatch_ = 0;
    bool failed_ = false;
    int error_ = 0;
};

}  // namespace bridge
