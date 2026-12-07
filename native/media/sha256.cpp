// SHA-256 (FIPS 180-4), incremental, so the media worker can hash a file
// in chunks without holding it in memory (CD-76).
#include <algorithm>
#include <cstring>

#include "daw/media.h"

#if defined(__x86_64__) && !defined(__APPLE__) && (defined(__GNUC__) || defined(__clang__))
#include <immintrin.h>
#define DAW_SHA_NI 1
#endif

namespace daw::media {

#ifndef __APPLE__
namespace {

constexpr uint32_t K[64] = {
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};

inline uint32_t rotr(uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }

void scalarBlocks(uint32_t* hs, const uint8_t* p, size_t n);

#ifdef DAW_SHA_NI
// SHA-NI rounds: state kept as ABEF / CDGH, four rounds per step.
__attribute__((target("sha,sse4.1,ssse3"))) void shaNiBlocks(uint32_t* hs, const uint8_t* p,
                                                              size_t n) {
    const __m128i swap = _mm_set_epi64x(0x0c0d0e0f08090a0bLL, 0x0405060700010203LL);
    __m128i t = _mm_loadu_si128(reinterpret_cast<const __m128i*>(hs));
    __m128i s1 = _mm_loadu_si128(reinterpret_cast<const __m128i*>(hs + 4));
    t = _mm_shuffle_epi32(t, 0xB1);
    s1 = _mm_shuffle_epi32(s1, 0x1B);
    __m128i s0 = _mm_alignr_epi8(t, s1, 8);
    s1 = _mm_blend_epi16(s1, t, 0xF0);
    for (; n; --n, p += 64) {
        const __m128i save0 = s0, save1 = s1;
        __m128i m[4];
        for (int i = 0; i < 4; ++i)
            m[i] = _mm_shuffle_epi8(_mm_loadu_si128(reinterpret_cast<const __m128i*>(p + 16 * i)),
                                    swap);
        for (int i = 0; i < 16; ++i) {
            if (i >= 4) {
                // w[i] from w[i-4..i-1]: msg1 + the middle words, then msg2.
                __m128i w = _mm_sha256msg1_epu32(m[i & 3], m[(i + 1) & 3]);
                w = _mm_add_epi32(w, _mm_alignr_epi8(m[(i + 3) & 3], m[(i + 2) & 3], 4));
                m[i & 3] = _mm_sha256msg2_epu32(w, m[(i + 3) & 3]);
            }
            __m128i msg = _mm_add_epi32(
                m[i & 3], _mm_loadu_si128(reinterpret_cast<const __m128i*>(K + 4 * i)));
            s1 = _mm_sha256rnds2_epu32(s1, s0, msg);
            msg = _mm_shuffle_epi32(msg, 0x0E);
            s0 = _mm_sha256rnds2_epu32(s0, s1, msg);
        }
        s0 = _mm_add_epi32(s0, save0);
        s1 = _mm_add_epi32(s1, save1);
    }
    t = _mm_shuffle_epi32(s0, 0x1B);
    s1 = _mm_shuffle_epi32(s1, 0xB1);
    s0 = _mm_blend_epi16(t, s1, 0xF0);
    s1 = _mm_alignr_epi8(s1, t, 8);
    _mm_storeu_si128(reinterpret_cast<__m128i*>(hs), s0);
    _mm_storeu_si128(reinterpret_cast<__m128i*>(hs + 4), s1);
}

// Chosen once, on first use.
const bool haveShaNi = [] {
    __builtin_cpu_init();
    return __builtin_cpu_supports("sha") && __builtin_cpu_supports("sse4.1") &&
           __builtin_cpu_supports("ssse3");
}();
#endif

void compress(uint32_t* hs, const uint8_t* p, size_t n) {
#ifdef DAW_SHA_NI
    if (haveShaNi) return shaNiBlocks(hs, p, n);
#endif
    scalarBlocks(hs, p, n);
}

}  // namespace
#endif  // !__APPLE__

#ifdef __APPLE__
Sha256::Sha256() { CC_SHA256_Init(&cc_); }

void Sha256::update(const void* data, size_t size) {
    if (!size) return;  // update(nullptr, 0): a memcpy from null is undefined even for 0 bytes (UBSan, 2026-12-04)
    auto p = static_cast<const uint8_t*>(data);
    // CC_SHA256_Update takes a 32-bit length: feed in chunks under 4 GB.
    while (size) {
        const size_t n = std::min<size_t>(size, size_t(1) << 30);
        CC_SHA256_Update(&cc_, p, CC_LONG(n));
        p += n;
        size -= n;
    }
}

std::array<uint8_t, 32> Sha256::finish() {
    std::array<uint8_t, 32> out;
    CC_SHA256_Final(out.data(), &cc_);
    return out;
}
#else
Sha256::Sha256()
    : h_{0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
         0x5be0cd19} {}

namespace {

void scalarBlock(uint32_t* h_, const uint8_t* p) {
    uint32_t w[64];
    for (int i = 0; i < 16; ++i)
        w[i] = uint32_t(p[i * 4]) << 24 | uint32_t(p[i * 4 + 1]) << 16 |
               uint32_t(p[i * 4 + 2]) << 8 | p[i * 4 + 3];
    for (int i = 16; i < 64; ++i) {
        uint32_t s0 = rotr(w[i - 15], 7) ^ rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = rotr(w[i - 2], 17) ^ rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = h_[0], b = h_[1], c = h_[2], d = h_[3], e = h_[4], f = h_[5], g = h_[6],
             h = h_[7];
    for (int i = 0; i < 64; ++i) {
        uint32_t t1 = h + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + K[i] + w[i];
        uint32_t t2 = (rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c));
        h = g;
        g = f;
        f = e;
        e = d + t1;
        d = c;
        c = b;
        b = a;
        a = t1 + t2;
    }
    h_[0] += a;
    h_[1] += b;
    h_[2] += c;
    h_[3] += d;
    h_[4] += e;
    h_[5] += f;
    h_[6] += g;
    h_[7] += h;
}

void scalarBlocks(uint32_t* hs, const uint8_t* p, size_t n) {
    for (; n; --n, p += 64) scalarBlock(hs, p);
}

}  // namespace

void Sha256::block(const uint8_t* p) { compress(h_, p, 1); }

void Sha256::update(const void* data, size_t size) {
    if (!size) return;  // update(nullptr, 0): a memcpy from null is undefined even for 0 bytes (UBSan, 2026-12-04)
    auto p = static_cast<const uint8_t*>(data);
    total_ += size;
    if (used_) {
        size_t n = std::min(size, sizeof buf_ - used_);
        std::memcpy(buf_ + used_, p, n);
        used_ += n;
        p += n;
        size -= n;
        if (used_ < sizeof buf_) return;
        block(buf_);
        used_ = 0;
    }
    if (size >= 64) {
        compress(h_, p, size / 64);
        p += size & ~size_t(63);
        size &= 63;
    }
    std::memcpy(buf_, p, size);
    used_ = size;
}

std::array<uint8_t, 32> Sha256::finish() {
    const uint64_t bits = total_ * 8;
    const uint8_t pad = 0x80;
    update(&pad, 1);
    const uint8_t zero = 0;
    while (used_ != 56) update(&zero, 1);
    uint8_t len[8];
    for (int i = 0; i < 8; ++i) len[i] = uint8_t(bits >> (56 - 8 * i));
    update(len, 8);
    std::array<uint8_t, 32> out;
    for (int i = 0; i < 8; ++i)
        for (int j = 0; j < 4; ++j) out[i * 4 + j] = uint8_t(h_[i] >> (24 - 8 * j));
    return out;
}

#endif  // __APPLE__

std::string Sha256::hex(const std::array<uint8_t, 32>& digest) {
    static const char* d = "0123456789abcdef";
    std::string s(64, '0');
    for (int i = 0; i < 32; ++i) {
        s[i * 2] = d[digest[i] >> 4];
        s[i * 2 + 1] = d[digest[i] & 15];
    }
    return s;
}

}  // namespace daw::media
