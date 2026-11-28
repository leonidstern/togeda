#include "Realtime.h"

#include "AudioPriority.h"

#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <mutex>

#if defined(__APPLE__)
#include <AudioToolbox/AudioWorkInterval.h>
#include <mach/mach.h>
#include <mach/mach_time.h>
#include <mach/thread_policy.h>
#include <os/workgroup.h>
#include <pthread.h>
#include <pthread/qos.h>
#elif defined(_WIN32)
#include <windows.h>
#include <avrt.h>
#endif
#if defined(__x86_64__) || defined(_M_X64)
#include <xmmintrin.h>
#endif

namespace bridge {

namespace {

void flushDenormals() {
    // Many plug-ins count on it: reverb tails and filters slow down many times over without it.
#if defined(__x86_64__) || defined(_M_X64)
    _mm_setcsr(_mm_getcsr() | 0x8040);  // FTZ and DAZ
#elif defined(__aarch64__)
    uint64_t fpcr;
    __asm__ __volatile__("mrs %0, fpcr" : "=r"(fpcr));
    __asm__ __volatile__("msr fpcr, %0" : : "r"(fpcr | (uint64_t(1) << 24)));  // FZ
#endif
}

#if defined(__APPLE__)
uint64_t toMach(double seconds) {
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    return uint64_t(seconds * 1e9 * tb.denom / tb.numer);
}
#endif

}  // namespace

bool RealtimeThread::enabled() {
    static const bool on = [] {
        const char* v = std::getenv("DAW_BRIDGE_RT");
        return !(v && (std::strcmp(v, "0") == 0 || std::strcmp(v, "background") == 0));
    }();
    return on;
}

bool RealtimeThread::background() {
    static const bool on = [] {
        const char* v = std::getenv("DAW_BRIDGE_RT");
        return v && std::strcmp(v, "background") == 0;
    }();
    return on;
}

RealtimeThread::RealtimeThread(double rate) : rate_(rate > 0 ? rate : 48000) {
    flushDenormals();
#if defined(__APPLE__)
    if (!enabled()) {
        pthread_set_qos_class_self_np(background() ? QOS_CLASS_USER_INITIATED : QOS_CLASS_USER_INTERACTIVE, 0);
        return;
    }
    setPeriod(1024);
    if (__builtin_available(macOS 14.0, *)) {
        os_workgroup_interval_t wg = AudioWorkIntervalCreate("Togeda chain", OS_CLOCK_MACH_ABSOLUTE_TIME, nullptr);
        static_assert(sizeof(os_workgroup_join_token_s) <= sizeof(token_), "token fits");
        if (wg && os_workgroup_join(wg, reinterpret_cast<os_workgroup_join_token_t>(token_)) == 0) {
            workgroup_ = wg;
        } else if (wg) {
            os_release(wg);
        }
    }
#elif defined(_WIN32)
    if (!enabled()) {
        SetThreadPriority(GetCurrentThread(), background() ? THREAD_PRIORITY_BELOW_NORMAL : THREAD_PRIORITY_HIGHEST);
        return;
    }
    static std::once_flag process;
    std::call_once(process, [] {
        PROCESS_POWER_THROTTLING_STATE p{};
        p.Version = PROCESS_POWER_THROTTLING_CURRENT_VERSION;
        p.ControlMask = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
        p.StateMask = 0;  // opted out: full speed
        SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &p, sizeof p);
    });
    THREAD_POWER_THROTTLING_STATE t{};
    t.Version = THREAD_POWER_THROTTLING_CURRENT_VERSION;
    t.ControlMask = THREAD_POWER_THROTTLING_EXECUTION_SPEED;
    t.StateMask = 0;
    SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &t, sizeof t);
    DWORD task = 0;
    if (HANDLE h = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task)) {
        AvSetMmThreadPriority(h, AVRT_PRIORITY_HIGH);
        mmcss_ = h;
    } else {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
#endif
}

RealtimeThread::~RealtimeThread() {
#if defined(__APPLE__)
    if (device_) {
        os_workgroup_leave(static_cast<os_workgroup_t>(device_), reinterpret_cast<os_workgroup_join_token_t>(deviceToken_));
        os_release(static_cast<os_workgroup_t>(device_));
    }
    if (workgroup_ && !device_) {
        auto wg = static_cast<os_workgroup_interval_t>(workgroup_);
        if (open_) (void)os_workgroup_interval_finish(wg, nullptr);
        os_workgroup_leave(wg, reinterpret_cast<os_workgroup_join_token_t>(token_));
        os_release(wg);
    } else if (workgroup_) {
        os_release(static_cast<os_workgroup_t>(workgroup_));  // left when it joined the device's
    }
#elif defined(_WIN32)
    if (mmcss_) AvRevertMmThreadCharacteristics(static_cast<HANDLE>(mmcss_));
#endif
}

void RealtimeThread::setPeriod(int frames) {
    if (frames == frames_) return;
    frames_ = frames;
#if defined(__APPLE__)
    // As Core Audio sets its I/O threads: one block's period, up to half of
    // it computing, done by the end of the period.
    period_ = toMach(frames / rate_);
    thread_time_constraint_policy_data_t p;
    p.period = uint32_t(period_);
    p.computation = uint32_t(period_ / 2);
    p.constraint = uint32_t(period_);
    p.preemptible = 1;
    thread_policy_set(pthread_mach_thread_np(pthread_self()), THREAD_TIME_CONSTRAINT_POLICY, reinterpret_cast<thread_policy_t>(&p),
                      THREAD_TIME_CONSTRAINT_POLICY_COUNT);
#endif
}

void RealtimeThread::followDevice() {
#if defined(__APPLE__)
    const unsigned long long gen = audio_priority::deviceGeneration();
    if (gen == deviceGen_) return;
    deviceGen_ = gen;
    if (device_) {  // the device went or changed: back to its own interval
        os_workgroup_leave(static_cast<os_workgroup_t>(device_), reinterpret_cast<os_workgroup_join_token_t>(deviceToken_));
        os_release(static_cast<os_workgroup_t>(device_));
        device_ = nullptr;
        if (workgroup_ && os_workgroup_join(static_cast<os_workgroup_t>(workgroup_), reinterpret_cast<os_workgroup_join_token_t>(token_)) != 0) {
            os_release(static_cast<os_workgroup_t>(workgroup_));
            workgroup_ = nullptr;
        }
    }
    void* dev = audio_priority::takeDeviceWorkgroup();
    if (!dev) return;
    if (workgroup_) os_workgroup_leave(static_cast<os_workgroup_t>(workgroup_), reinterpret_cast<os_workgroup_join_token_t>(token_));
    static_assert(sizeof(os_workgroup_join_token_s) <= sizeof(deviceToken_), "token fits");
    if (os_workgroup_join(static_cast<os_workgroup_t>(dev), reinterpret_cast<os_workgroup_join_token_t>(deviceToken_)) == 0) {
        device_ = dev;
    } else {
        os_release(static_cast<os_workgroup_t>(dev));
        if (workgroup_ && os_workgroup_join(static_cast<os_workgroup_t>(workgroup_), reinterpret_cast<os_workgroup_join_token_t>(token_)) != 0) {
            os_release(static_cast<os_workgroup_t>(workgroup_));
            workgroup_ = nullptr;
        }
    }
#endif
}

void RealtimeThread::begin(int frames) {
    if (!enabled()) return;
    setPeriod(frames);
#if defined(__APPLE__)
    // DAW_BRIDGE_CHAIN_OWN=1 keeps chains in their own intervals (bench comparisons).
    static const bool own = std::getenv("DAW_BRIDGE_CHAIN_OWN") != nullptr;
    if (!own) followDevice();
    if (workgroup_ && !open_ && !device_) {
        const uint64_t now = mach_absolute_time();
        open_ = os_workgroup_interval_start(static_cast<os_workgroup_interval_t>(workgroup_), now, now + period_, nullptr) == 0;
    }
#endif
}

void RealtimeThread::end() {
#if defined(__APPLE__)
    if (open_) {
        (void)os_workgroup_interval_finish(static_cast<os_workgroup_interval_t>(workgroup_), nullptr);
        open_ = false;
    }
#endif
}

}  // namespace bridge
