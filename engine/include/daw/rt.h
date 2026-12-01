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

#if defined(__clang__)
#define DAW_RT_TRUSTED_BEGIN _Pragma("clang diagnostic push") _Pragma("clang diagnostic ignored \"-Wunknown-warning-option\"") \
    _Pragma("clang diagnostic ignored \"-Wfunction-effects\"")
#define DAW_RT_TRUSTED_END _Pragma("clang diagnostic pop")
#else
#define DAW_RT_TRUSTED_BEGIN
#define DAW_RT_TRUSTED_END
#endif
