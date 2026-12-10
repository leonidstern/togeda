// Real-time checks (Leo 2026-12-01, C++ upgrades pick 1). DAW_NONBLOCKING after a function's parameter list marks
// it as running on an audio thread: with Clang 20 and later (Apple Clang 21 in Xcode 27) -Wfunction-effects then
// warns at build time about anything inside it that may lock, allocate, throw or wait, including in what it calls
// whose code the compiler sees. Other compilers ignore it.
//
//   void render(float* l, float* r, int frames) DAW_NONBLOCKING;
//
// A call that is known to be safe though the compiler can't tell (a lock-free call into another file) goes between
// DAW_RT_TRUSTED_BEGIN and DAW_RT_TRUSTED_END, with a line saying why.
#pragma once

#if defined(__clang__) && defined(__has_cpp_attribute)
#if __has_cpp_attribute(clang::nonblocking)
#define DAW_NONBLOCKING [[clang::nonblocking]]
#endif
#endif
#ifndef DAW_NONBLOCKING
#define DAW_NONBLOCKING
#endif

// In a RealtimeSanitizer build (-DTOGEDA_SANITIZE=realtime, the nightly) the same marks are checked while the code
// runs: anything a DAW_NONBLOCKING function does that may lock, allocate or call the system stops the program, also
// inside system libraries and calls the compiler can't follow. The trusted span is let through there too, so it is
// a span of statements in one block, never left early (no return or break between BEGIN and END).
#if defined(__has_feature)
#if __has_feature(realtime_sanitizer)
#include <sanitizer/rtsan_interface.h>
#define DAW_RTSAN_OFF __rtsan_disable();
#define DAW_RTSAN_ON __rtsan_enable();
#endif
#endif
#ifndef DAW_RTSAN_OFF
#define DAW_RTSAN_OFF
#define DAW_RTSAN_ON
#endif

#if defined(__clang__)
#define DAW_RT_TRUSTED_BEGIN _Pragma("clang diagnostic push") _Pragma("clang diagnostic ignored \"-Wunknown-warning-option\"") \
    _Pragma("clang diagnostic ignored \"-Wfunction-effects\"") DAW_RTSAN_OFF
#define DAW_RT_TRUSTED_END DAW_RTSAN_ON _Pragma("clang diagnostic pop")
#else
#define DAW_RT_TRUSTED_BEGIN DAW_RTSAN_OFF
#define DAW_RT_TRUSTED_END DAW_RTSAN_ON
#endif

// Diagnostics only: a call the compiler can't see into but that is real-time safe (an OS clock read, a callback whose
// own code is marked), while RealtimeSanitizer keeps checking it at run time. Unlike the trusted span it may hold a
// return or a break.
#if defined(__clang__)
#define DAW_RT_UNSEEN_BEGIN _Pragma("clang diagnostic push") _Pragma("clang diagnostic ignored \"-Wunknown-warning-option\"") \
    _Pragma("clang diagnostic ignored \"-Wfunction-effects\"")
#define DAW_RT_UNSEEN_END _Pragma("clang diagnostic pop")
#else
#define DAW_RT_UNSEEN_BEGIN
#define DAW_RT_UNSEEN_END
#endif

#ifdef __cplusplus
#include <cstddef>
#include <string>
namespace daw {
// `s == "text"` for code marked DAW_NONBLOCKING: std::string's operator== goes through char_traits (memcmp), which
// the compiler can't follow; this loop it can, and it allocates nothing either way.
template <std::size_t N>
inline bool rtIs(const std::string& s, const char (&text)[N]) DAW_NONBLOCKING {
    if (s.size() != N - 1) return false;
    const char* p = s.data();
    for (std::size_t i = 0; i + 1 < N; ++i)
        if (p[i] != text[i]) return false;
    return true;
}
}  // namespace daw
#endif
