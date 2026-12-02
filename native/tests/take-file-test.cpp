// A take written to disk as it records (Leo 2026-12-02, recs 17), with no window or page:
//
// - TakeFile writes a 32-bit float stereo WAV whose header is patched about once a second, so the file is whole
//   while it is still being written;
// - a disk that fills up mid-take cuts the file back to whole frames with a header that says so, and says full();
// - past a WAV's 4 GB (made small here) the header turns RF64 in place (deeper recs 11).
//
//   take-file-test
#include <chrono>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <string>
#include <vector>

#include "TakeFile.h"

using namespace bridge;

namespace {
int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (!ok) bad++;
}
std::string slurp(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    return std::string(std::istreambuf_iterator<char>(f), {});
}
uint64_t le(const std::string& s, size_t at, int n) {
    uint64_t v = 0;
    for (int i = n - 1; i >= 0; --i) v = (v << 8) | uint8_t(s[at + size_t(i)]);
    return v;
}
uint32_t u32(const std::string& s, size_t at) { return uint32_t(le(s, at, 4)); }
constexpr size_t H = TakeFile::kHeader;  // 80: RIFF, JUNK (the ds64's place), fmt, data
constexpr size_t D = H - 4;              // the data chunk's size
}  // namespace

int main() {
    const fs::path dir = fs::temp_directory_path() / ("take-file-test-" + std::to_string(std::chrono::steady_clock::now().time_since_epoch().count()));
    std::vector<float> block(2 * 4800);
    for (size_t i = 0; i < block.size(); ++i) block[i] = float(i % 100) / 100.0f;
    {
        TakeFile t;
        expect(t.open(dir / "Take 1.wav", 48000), "a take file opens");
        for (int i = 0; i < 12; ++i) t.append(block.data(), 4800);  // 1.2 s
        const std::string mid = slurp(dir / "Take 1.wav");
        expect(mid.size() >= H && u32(mid, D) == 48000u * 8 && u32(mid, 4) == H - 8 + 48000u * 8,
               "while it records, the header already says the first whole second (" + std::to_string(u32(mid, D) / 8) + " frames)");
        t.close();
        const std::string all = slurp(dir / "Take 1.wav");
        expect(all.size() == H + 12 * 4800 * 8 && u32(all, D) == 12u * 4800 * 8 && all.compare(H - 8, 4, "data") == 0 && all.compare(12, 4, "JUNK") == 0 && all[56] == 3,
               "closed, it is a whole float WAV of every frame");
        float first[2];
        std::memcpy(first, all.data() + H + 8, 8);
        expect(first[0] == block[2] && first[1] == block[3], "the samples are the take's");
    }
    {
        TakeFile t;
        t.limitBytes = H + 10000 * 8 + 5;  // room for 10,000 frames and a bit
        t.open(dir / "Take 2.wav", 48000);
        bool ok = true;
        int calls = 0;
        while (ok && calls < 10) ok = t.append(block.data(), 4800), ++calls;
        expect(!ok && calls == 3 && t.full() && t.frames() == 10000, "a full disk stops it at the last whole frame (" + std::to_string(t.frames()) + ")");
        expect(!t.append(block.data(), 4800) && t.frames() == 10000, "and nothing more is written");
        t.close();
        const std::string got = slurp(dir / "Take 2.wav");
        expect(got.size() == H + 10000 * 8 && u32(got, D) == 10000u * 8 && u32(got, 4) == H - 8 + 10000u * 8,
               "what was recorded up to there is a valid file, its header patched");
    }
    {
        TakeFile t;
        t.maxData = 10000 * 8;  // a disk's largest file, made small
        t.open(dir / "Take 3.wav", 48000);
        bool ok = true;
        int calls = 0;
        while (ok && calls < 10) ok = t.append(block.data(), 4800), ++calls;
        expect(!ok && calls == 3 && !t.full() && t.failed() && t.frames() == 10000, "a take past the largest file stops its file at the last frame that fits, not as a full disk");
        t.close();
        const std::string got = slurp(dir / "Take 3.wav");
        expect(got.size() == H + 10000 * 8 && u32(got, D) == 10000u * 8, "and the header covers every byte written");
    }
    {
        TakeFile t;
        t.rf64Above = 1000 * 8;  // a WAV's 4 GB, made small
        t.open(dir / "Take 4.wav", 48000);
        t.append(block.data(), 4800);
        t.close();
        const std::string got = slurp(dir / "Take 4.wav");
        const uint64_t data = 4800 * 8;
        expect(got.compare(0, 4, "RF64") == 0 && u32(got, 4) == 0xFFFFFFFFu && got.compare(12, 4, "ds64") == 0 && u32(got, D) == 0xFFFFFFFFu,
               "past the limit the header is RF64, its 32-bit sizes all ones");
        expect(le(got, 20, 8) == H - 8 + data && le(got, 28, 8) == data && le(got, 36, 8) == 4800 && got.size() == H + data,
               "and its ds64 says the RIFF, data and frame counts");
    }
    {
        TakeFile t;
        expect(!t.open(dir / "Take 1.wav" / "under a file.wav", 48000) && t.failed(), "a folder that can't be made: no file, said");
    }
    std::error_code ec;
    fs::remove_all(dir, ec);
    std::printf("%s\n", bad ? "FAILED" : "all passed");
    return bad ? 1 : 0;
}
