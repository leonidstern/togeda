// The audio path never allocates or frees (Ardour's DEBUG_RT_ALLOC idea):
// tests run Player::process and BridgeStreams::prepare inside RT(...), and
// any operator new or delete made there is counted. Include in one test file
// per binary: it replaces the global operator new and delete.
#pragma once

#include <cstdio>
#include <cstdlib>
#include <new>

namespace rt {
inline thread_local bool inAudio = false;
inline int allocs = 0;
struct Scope {
    Scope() { inAudio = true; }
    ~Scope() { inAudio = false; }
};
inline void* get(std::size_t n, std::size_t align = 0) {
    if (inAudio) ++allocs;
    void* p = align > alignof(std::max_align_t) ? std::aligned_alloc(align, (n + align - 1) / align * align) : std::malloc(n ? n : 1);
    if (!p) throw std::bad_alloc();
    return p;
}
inline void put(void* p) {
    if (inAudio && p) ++allocs;
    std::free(p);
}
}  // namespace rt

// Runs an audio-thread call where allocating is counted.
#define RT(...) ([&]() -> decltype(auto) { rt::Scope rt_scope_; return __VA_ARGS__; }())

// ThreadSanitizer's runtime defines operator new and delete itself (a second definition doesn't link): under it
// nothing is counted (rt::allocs stays 0); the other builds count.
#if defined(__has_feature)
#if __has_feature(thread_sanitizer)
#define RT_ALLOC_UNCOUNTED 1
#endif
#endif
#if defined(__SANITIZE_THREAD__)
#define RT_ALLOC_UNCOUNTED 1
#endif
#ifndef RT_ALLOC_UNCOUNTED

void* operator new(std::size_t n) { return rt::get(n); }
void* operator new[](std::size_t n) { return rt::get(n); }
void* operator new(std::size_t n, std::align_val_t a) { return rt::get(n, std::size_t(a)); }
void* operator new[](std::size_t n, std::align_val_t a) { return rt::get(n, std::size_t(a)); }
// The nothrow forms too (std::stable_sort's buffer uses them): left out, they came from the library's allocator and
// went back through rt::put, which AddressSanitizer caught as a mismatch (2026-12-04), and they weren't counted.
void* operator new(std::size_t n, const std::nothrow_t&) noexcept { try { return rt::get(n); } catch (...) { return nullptr; } }
void* operator new[](std::size_t n, const std::nothrow_t&) noexcept { try { return rt::get(n); } catch (...) { return nullptr; } }
void* operator new(std::size_t n, std::align_val_t a, const std::nothrow_t&) noexcept { try { return rt::get(n, std::size_t(a)); } catch (...) { return nullptr; } }
void* operator new[](std::size_t n, std::align_val_t a, const std::nothrow_t&) noexcept { try { return rt::get(n, std::size_t(a)); } catch (...) { return nullptr; } }
void operator delete(void* p, const std::nothrow_t&) noexcept { rt::put(p); }
void operator delete[](void* p, const std::nothrow_t&) noexcept { rt::put(p); }
void operator delete(void* p, std::align_val_t, const std::nothrow_t&) noexcept { rt::put(p); }
void operator delete[](void* p, std::align_val_t, const std::nothrow_t&) noexcept { rt::put(p); }
void operator delete(void* p) noexcept { rt::put(p); }
void operator delete[](void* p) noexcept { rt::put(p); }
void operator delete(void* p, std::size_t) noexcept { rt::put(p); }
void operator delete[](void* p, std::size_t) noexcept { rt::put(p); }
void operator delete(void* p, std::align_val_t) noexcept { rt::put(p); }
void operator delete[](void* p, std::align_val_t) noexcept { rt::put(p); }
void operator delete(void* p, std::size_t, std::align_val_t) noexcept { rt::put(p); }
void operator delete[](void* p, std::size_t, std::align_val_t) noexcept { rt::put(p); }
#endif  // RT_ALLOC_UNCOUNTED
