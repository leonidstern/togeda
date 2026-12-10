// WAV headers past 4 GB (Leo 2026-12-02, deeper recs 11): a WAV's sizes are 32 bits, so a file whose RIFF body is
// over 4 GB is written as RF64 (EBU Tech 3306): "RF64", 0xFFFFFFFF sizes in the RIFF and data headers and a ds64
// chunk right after "WAVE" with the 64-bit sizes. Files under it stay plain RIFF, byte for byte as before.
//
// - streamHeader: an 80-byte header for a file written as it goes (takes, the picture's guide track): a JUNK chunk
//   keeps the ds64's place, so a file that grows past 4 GB turns RF64 by rewriting its header only.
// - withChunk: puts a chunk (bext, acid, iXML) in before a header's data chunk, RIFF or RF64.
//
// Header only: the services, the tools and togeda-picture use it without linking the engine.
#pragma once

#include <cstdint>
#include <cstring>
#include <string>
#include <string_view>
#include <vector>

namespace daw::wav {

inline uint8_t* le(uint8_t* p, uint64_t v, int n) {
    for (int i = 0; i < n; ++i) p[i] = uint8_t(v >> (8 * i));
    return p + n;
}
inline uint64_t rd(const uint8_t* p, int n) {
    uint64_t v = 0;
    for (int i = n - 1; i >= 0; --i) v = (v << 8) | p[i];
    return v;
}

constexpr uint64_t kRiffLimit = 0xFFFFFFFFull;  // the most a 32-bit RIFF size says
constexpr int kDs64 = 8 + 28;                    // ds64 (or the JUNK that keeps its place): RIFF, data, frames, table 0

// The ds64 chunk at p: the RIFF body's size, the data's and the frames'.
inline uint8_t* ds64(uint8_t* p, uint64_t riff, uint64_t data, uint64_t frames) {
    std::memcpy(p, "ds64", 4);
    p = le(p + 4, 28, 4);
    p = le(p, riff, 8);
    p = le(p, data, 8);
    p = le(p, frames, 8);
    return le(p, 0, 4);  // no table
}

// A streamed file's header: RIFF/RF64, JUNK/ds64, a 16-byte fmt (PCM, or IEEE float when isFloat), data.
constexpr int kStreamHeader = 12 + kDs64 + 24 + 8;  // 80
// `limit`: the RIFF body size past which it is RF64 (tests make it small).
inline void streamHeader(uint8_t* h, bool isFloat, int channels, int rate, int bits, uint64_t data, uint64_t limit = kRiffLimit) {
    const uint64_t pad = data & 1;
    const uint64_t riff = uint64_t(kStreamHeader - 8) + data + pad;
    const bool big = riff > limit;
    const int bytes = bits / 8;
    const uint64_t frames = channels > 0 && bytes > 0 ? data / uint64_t(channels * bytes) : 0;
    uint8_t* p = h;
    std::memcpy(p, big ? "RF64" : "RIFF", 4);
    p = le(p + 4, big ? kRiffLimit : riff, 4);
    std::memcpy(p, "WAVE", 4);
    p += 4;
    if (big) {
        p = ds64(p, riff, data, frames);
    } else {
        std::memcpy(p, "JUNK", 4);
        p = le(p + 4, 28, 4);
        std::memset(p, 0, 28);
        p += 28;
    }
    std::memcpy(p, "fmt ", 4);
    p = le(p + 4, 16, 4);
    p = le(p, isFloat ? 3 : 1, 2);
    p = le(p, uint64_t(channels), 2);
    p = le(p, uint64_t(rate), 4);
    p = le(p, uint64_t(rate) * uint64_t(channels) * uint64_t(bytes), 4);
    p = le(p, uint64_t(channels * bytes), 2);
    p = le(p, uint64_t(bits), 2);
    std::memcpy(p, "data", 4);
    le(p + 4, big ? kRiffLimit : data, 4);
}

// The header with `chunk` (a whole chunk: id, size, body, padded) in before its data chunk; the RIFF size (or an
// RF64's ds64) grows by it, and a RIFF it takes past 4 GB becomes RF64. A header with no data chunk comes back as it was.
inline std::vector<uint8_t> withChunk(const uint8_t* head, int n, const std::vector<uint8_t>& chunk) {
    std::vector<uint8_t> out(head, head + n);
    if (n < 12 || chunk.empty()) return out;
    const bool rf64 = !std::memcmp(out.data(), "RF64", 4) || !std::memcmp(out.data(), "BW64", 4);
    if (!rf64 && std::memcmp(out.data(), "RIFF", 4) != 0) return out;
    int at = 12;
    while (at + 8 <= n && std::memcmp(out.data() + at, "data", 4) != 0) {
        const uint64_t size = rd(out.data() + at + 4, 4);
        at += 8 + int(size) + int(size & 1);
    }
    if (at + 8 > n) return out;
    out.insert(out.begin() + at, chunk.begin(), chunk.end());
    if (rf64) {
        if (n >= 12 + kDs64 && !std::memcmp(out.data() + 12, "ds64", 4)) le(out.data() + 20, rd(out.data() + 20, 8) + chunk.size(), 8);
    } else if (const uint64_t riff = rd(out.data() + 4, 4) + chunk.size(); riff <= kRiffLimit) {
        le(out.data() + 4, riff, 4);
    } else {
        // The chunk took a body just under 4 GB past it: RF64, as wavHeader makes one (a ds64 after WAVE).
        const int dataAt = at + int(chunk.size());
        const uint64_t data = rd(out.data() + dataAt + 4, 4);
        uint64_t align = 0;
        for (int c = 12; c + 8 <= dataAt;) {
            const uint64_t size = rd(out.data() + c + 4, 4);
            if (!std::memcmp(out.data() + c, "fmt ", 4) && size >= 14) align = rd(out.data() + c + 8 + 12, 2);
            c += 8 + int(size) + int(size & 1);
        }
        uint8_t ds[kDs64];
        ds64(ds, riff + kDs64, data, align ? data / align : 0);
        std::memcpy(out.data(), "RF64", 4);
        le(out.data() + 4, kRiffLimit, 4);
        le(out.data() + dataAt + 4, kRiffLimit, 4);
        out.insert(out.begin() + 12, ds, ds + kDs64);
    }
    return out;
}

// An acid chunk (Acidized loops; Live, Logic and Togeda read its tempo): not a one-shot, stretch on, `beats` long,
// num/den, at `bpm`.
inline std::vector<uint8_t> acidChunk(double bpm, uint32_t beats, int num, int den) {
    std::vector<uint8_t> out(8 + 24, 0);
    uint8_t* p = out.data();
    std::memcpy(p, "acid", 4);
    p = le(p + 4, 24, 4);
    p = le(p, 0x04 | 0x02, 4);  // stretch on, root note set
    p = le(p, 60, 2);           // root note C3: none known, the usual
    p = le(p, 0x8000, 2);
    p = le(p, 0, 4);            // (a float, 0)
    p = le(p, beats, 4);
    p = le(p, uint64_t(den), 2);
    p = le(p, uint64_t(num), 2);
    const float t = float(bpm);
    uint32_t bits;
    std::memcpy(&bits, &t, 4);
    le(p, bits, 4);
    return out;
}

// An iXML chunk with one NOTE (padded to an even size).
inline std::vector<uint8_t> ixmlChunk(const std::string_view note) {
    std::string esc;
    for (char c : note) esc += c == '&' ? std::string("&amp;") : c == '<' ? std::string("&lt;") : c == '>' ? std::string("&gt;") : std::string(1, c);
    const std::string xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<BWFXML><IXML_VERSION>1.61</IXML_VERSION><NOTE>" + esc +
                            "</NOTE></BWFXML>\n";
    std::vector<uint8_t> out(8 + xml.size() + (xml.size() & 1), 0);
    std::memcpy(out.data(), "iXML", 4);
    le(out.data() + 4, xml.size(), 4);
    std::memcpy(out.data() + 8, xml.data(), xml.size());
    return out;
}

}  // namespace daw::wav
