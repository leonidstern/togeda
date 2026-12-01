// Waiting on a 32-bit counter in memory shared with another process (plug-ins
// in their own process, RemoteHost.h): the waiter sleeps until the counter
// leaves the value it saw, the other side changes it and wakes it. One
// syscall to sleep, one to wake, nothing per block beyond that.
//
// Linux: a shared futex. macOS: the kernel's compare-and-wait on a shared
// address (__ulock_wait/__ulock_wake with UL_COMPARE_AND_WAIT_SHARED, what
// libc++ and os_sync_wait_on_address are built on; there since 10.12).
// Windows: not used yet (plug-ins stay in the bridge's process there).
#pragma once

#include <atomic>
#include <cstdint>

namespace bridge::shm {

// Sleeps while *addr == seen, at most timeoutUs (0: no limit). Returns at once
// when it already differs; may return early (spuriously): callers re-check.
void wait(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs);
// Wakes every waiter on addr.
void wake(std::atomic<uint32_t>* addr);
// False where shared waiting isn't available (plug-ins stay in process).
bool available();

// The same within this process, on every system (Windows: WaitOnAddress): a plug-in chain's thread sleeping until
// a block comes (Chain.cpp).
void waitHere(std::atomic<uint32_t>* addr, uint32_t seen, uint32_t timeoutUs);
void wakeHere(std::atomic<uint32_t>* addr);

}  // namespace bridge::shm
