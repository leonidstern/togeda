// The one WAV writer the tests and benches share: a canonical 44-byte header, then the samples as given.
#pragma once

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <vector>

namespace twav {

// A WAV file's bytes: `bits` per sample (16, 24 or 32), integer PCM or (asFloat) IEEE float, `data` already
// interleaved little-endian, `dataBytes` long.
inline std::vector<uint8_t> bytes(int rate, int channels, int bits, bool asFloat, const void* data, size_t dataBytes) {
    std::vector<uint8_t> out(44 + dataBytes);
    const auto u32 = [&](size_t o, uint32_t v) { std::memcpy(out.data() + o, &v, 4); };
    const auto u16 = [&](size_t o, uint16_t v) { std::memcpy(out.data() + o, &v, 2); };
    const int per = bits / 8;
    std::memcpy(out.data(), "RIFF", 4), u32(4, uint32_t(36 + dataBytes)), std::memcpy(out.data() + 8, "WAVEfmt ", 8), u32(16, 16);
    u16(20, asFloat ? 3 : 1), u16(22, uint16_t(channels)), u32(24, uint32_t(rate)), u32(28, uint32_t(rate * channels * per));
    u16(32, uint16_t(channels * per)), u16(34, uint16_t(bits)), std::memcpy(out.data() + 36, "data", 4), u32(40, uint32_t(dataBytes));
    if (dataBytes) std::memcpy(out.data() + 44, data, dataBytes);
    return out;
}

inline std::vector<uint8_t> pcm16(const std::vector<int16_t>& pcm, int rate, int channels) {
    return bytes(rate, channels, 16, false, pcm.data(), pcm.size() * 2);
}

inline bool write(const std::filesystem::path& file, const std::vector<uint8_t>& wav) {
    std::FILE* f = std::fopen(file.c_str(), "wb");
    if (!f) return false;
    const bool ok = std::fwrite(wav.data(), 1, wav.size(), f) == wav.size();
    return std::fclose(f) == 0 && ok;
}

inline bool writePcm16(const std::filesystem::path& file, const std::vector<int16_t>& pcm, int rate, int channels) {
    return write(file, pcm16(pcm, rate, channels));
}

}  // namespace twav
