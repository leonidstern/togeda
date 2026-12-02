// What a plug-in hands back is made safe before anything else hears it (Leo 2026-12-02, recs 22): NaN and infinity
// become 0, denormals are flushed to 0, and samples it never wrote are silence. A host fills a plug-in's own output
// buffers with kUnwritten before its process call (a NaN with a payload no arithmetic makes); what still holds it
// afterwards the plug-in didn't write. In-place hosts pass the input through as before.
//
// Real time: no allocation, no locks; one pass over the bits, which the compiler vectorizes (no branches in the loop).
#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

#include "daw/rt.h"

namespace daw {

// A quiet NaN with a payload of our own: a plug-in's NaN is the default one (0x7fc00000 or 0xffc00000).
constexpr uint32_t kUnwritten = 0x7fd0beefu;

// Fills `n` samples with kUnwritten.
inline void markUnwritten(float* p, std::size_t n) DAW_NONBLOCKING {
    for (std::size_t i = 0; i < n; ++i) std::memcpy(p + i, &kUnwritten, sizeof(float));
}

struct Sanitized {
    uint32_t bad = 0;        // NaN or infinity made 0
    uint32_t unwritten = 0;  // still kUnwritten, made 0
};

// In place over `n` samples; denormals become 0 too (not counted).
inline Sanitized sanitize(float* p, std::size_t n) DAW_NONBLOCKING {
    uint32_t bad = 0, unwritten = 0;
    for (std::size_t i = 0; i < n; ++i) {
        uint32_t b;
        std::memcpy(&b, p + i, sizeof b);
        const uint32_t e = b & 0x7f800000u;
        const uint32_t isUnwritten = b == kUnwritten;
        const uint32_t isBad = (e == 0x7f800000u) & !isUnwritten;
        const uint32_t keep = (e != 0) & (e != 0x7f800000u);  // a normal number (zero and denormals go to +0)
        bad += isBad;
        unwritten += isUnwritten;
        b &= 0u - keep;
        std::memcpy(p + i, &b, sizeof b);
    }
    return {bad, unwritten};
}

// Both sides of a stereo block.
inline Sanitized sanitize(float* left, float* right, std::size_t n) DAW_NONBLOCKING {
    const Sanitized a = sanitize(left, n), b = sanitize(right, n);
    return {a.bad + b.bad, a.unwritten + b.unwritten};
}

}  // namespace daw
