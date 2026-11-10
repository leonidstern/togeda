#pragma once
// Plain words shared between the audio thread and the page loader (a
// streamed file's page table and fade marks). GCC and Clang (Wasm, Mac,
// Linux) use the builtins; MSVC (the Windows app) uses std::atomic_ref on
// the same words.
#if defined(_MSC_VER) && !defined(__clang__)
#include <atomic>
#endif

namespace daw {
#if defined(_MSC_VER) && !defined(__clang__)
template <class T> T loadAcquire(const T* p) { return std::atomic_ref<T>(*const_cast<T*>(p)).load(std::memory_order_acquire); }
template <class T> T loadRelaxed(const T* p) { return std::atomic_ref<T>(*const_cast<T*>(p)).load(std::memory_order_relaxed); }
template <class T> void storeRelaxed(T* p, T v) { std::atomic_ref<T>(*p).store(v, std::memory_order_relaxed); }
template <class T> void storeRelease(T* p, T v) { std::atomic_ref<T>(*p).store(v, std::memory_order_release); }
#else
template <class T> T loadAcquire(const T* p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
template <class T> T loadRelaxed(const T* p) { return __atomic_load_n(p, __ATOMIC_RELAXED); }
template <class T> void storeRelaxed(T* p, T v) { __atomic_store_n(p, v, __ATOMIC_RELAXED); }
template <class T> void storeRelease(T* p, T v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }
#endif
}  // namespace daw
