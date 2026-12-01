#include "ShmWait.h"

#include <chrono>
#include <thread>

#if defined(__linux__)
#include <linux/futex.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>
#elif defined(_WIN32)
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>  // WaitOnAddress (Synchronization.lib)
#elif defined(__APPLE__)
extern "C" int __ulock_wait(uint32_t operation, void* addr, uint64_t value, uint32_t timeoutUs);
extern "C" int __ulock_wake(uint32_t operation, void* addr, uint64_t wakeValue);
#endif

namespace bridge::shm {

static_assert(sizeof(std::atomic<uint32_t>) == 4, "a plain 32-bit word in shared memory");

#if defined(__linux__)
void wait(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs) {
    if (addr->load(std::memory_order_acquire) != seen) return;
    timespec ts{time_t(timeoutUs / 1000000), long(timeoutUs % 1000000) * 1000};
    syscall(SYS_futex, reinterpret_cast<uint32_t*>(addr), FUTEX_WAIT, seen, timeoutUs ? &ts : nullptr, nullptr, 0);
}
void wake(std::atomic<uint32_t>* addr) {
    syscall(SYS_futex, reinterpret_cast<uint32_t*>(addr), FUTEX_WAKE, INT32_MAX, nullptr, nullptr, 0);
}
bool available() { return true; }
#elif defined(__APPLE__)
constexpr uint32_t kCompareAndWaitShared = 3;  // UL_COMPARE_AND_WAIT_SHARED
constexpr uint32_t kNoErrno = 0x01000000;      // ULF_NO_ERRNO
constexpr uint32_t kWakeAll = 0x00000100;      // ULF_WAKE_ALL
void wait(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs) {
    if (addr->load(std::memory_order_acquire) != seen) return;
    __ulock_wait(kCompareAndWaitShared | kNoErrno, reinterpret_cast<void*>(addr), seen, timeoutUs);
}
void wake(std::atomic<uint32_t>* addr) {
    __ulock_wake(kCompareAndWaitShared | kNoErrno | kWakeAll, reinterpret_cast<void*>(addr), 0);
}
bool available() { return true; }
#else
void wait(std::atomic<uint32_t>*, uint32_t, uint32_t) {}
void wake(std::atomic<uint32_t>*) {}
bool available() { return false; }
#endif

#if defined(_WIN32)
void waitHere(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs) {
    if (addr->load(std::memory_order_acquire) != seen) return;
    WaitOnAddress(reinterpret_cast<volatile VOID*>(addr), &seen, sizeof seen, timeoutUs ? DWORD((timeoutUs + 999) / 1000) : INFINITE);
}
void wakeHere(std::atomic<uint32_t>* addr) { WakeByAddressAll(reinterpret_cast<PVOID>(addr)); }
#elif defined(__linux__) || defined(__APPLE__)
void waitHere(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs) { wait(addr, seen, timeoutUs); }
void wakeHere(std::atomic<uint32_t>* addr) { wake(addr); }
#else
void waitHere(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs) {
    if (!timeoutUs) addr->wait(seen, std::memory_order_acquire);  // C++20
    else if (addr->load(std::memory_order_acquire) == seen) std::this_thread::sleep_for(std::chrono::microseconds(timeoutUs));
}
void wakeHere(std::atomic<uint32_t>* addr) { addr->notify_all(); }
#endif

}  // namespace bridge::shm
