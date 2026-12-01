#include "AudioPriority.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <mutex>

#include "Realtime.h"

#if defined(__APPLE__)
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

namespace bridge {

namespace {

std::mutex deviceMutex;
void* deviceWorkgroup = nullptr;  // retained while published
std::atomic<uint64_t> deviceGen{0};
std::atomic<double> devicePeriodSeconds{0.0};
std::atomic<int64_t> lastBeatNs{0};  // steady clock; 0 while the output isn't running

#if defined(__APPLE__)
uint64_t toMach(double seconds) {
    mach_timebase_info_data_t tb;
    mach_timebase_info(&tb);
    return uint64_t(seconds * 1e9 * tb.denom / tb.numer);
}

void qos(qos_class_t c) { pthread_set_qos_class_self_np(c, 0); }
#endif

}  // namespace

namespace audio_priority {

void setDevice(void* workgroup, double periodSeconds) {
    std::lock_guard<std::mutex> l(deviceMutex);
#if defined(__APPLE__)
    if (deviceWorkgroup) os_release(static_cast<os_workgroup_t>(deviceWorkgroup));
    if (workgroup) os_retain(static_cast<os_workgroup_t>(workgroup));
#endif
    deviceWorkgroup = workgroup;
    devicePeriodSeconds.store(periodSeconds > 0 ? periodSeconds : 0.0, std::memory_order_relaxed);
    if (periodSeconds <= 0) lastBeatNs.store(0, std::memory_order_relaxed);  // the output stopped: no heartbeat expected
    deviceGen.fetch_add(1, std::memory_order_release);
}

void clearDevice() { setDevice(nullptr, 0); }

void beat() DAW_NONBLOCKING {
    DAW_RT_TRUSTED_BEGIN  // reads the clock: no lock, no allocation
    lastBeatNs.store(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count(),
                     std::memory_order_relaxed);
    DAW_RT_TRUSTED_END
}

double secondsSinceBeat() {
    const int64_t last = lastBeatNs.load(std::memory_order_relaxed);
    if (!last) return -1;
    const int64_t now = std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now().time_since_epoch()).count();
    return double(now - last) / 1e9;
}

double devicePeriod() { return devicePeriodSeconds.load(std::memory_order_relaxed); }

uint64_t deviceGeneration() { return deviceGen.load(std::memory_order_acquire); }

void* takeDeviceWorkgroup() {
    std::lock_guard<std::mutex> l(deviceMutex);
#if defined(__APPLE__)
    if (deviceWorkgroup) os_retain(static_cast<os_workgroup_t>(deviceWorkgroup));
#endif
    return deviceWorkgroup;
}

void utility() {
#if defined(__APPLE__)
    qos(QOS_CLASS_UTILITY);
#elif defined(_WIN32)
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
#endif
}

void userInitiated() {
#if defined(__APPLE__)
    qos(QOS_CLASS_USER_INITIATED);
#endif
}

void background() {
#if defined(__APPLE__)
    qos(QOS_CLASS_BACKGROUND);
#elif defined(_WIN32)
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
#endif
}

}  // namespace audio_priority

AudioHelper::AudioHelper(double computeShare) : share_(computeShare) {
#if defined(__APPLE__)
    if (!RealtimeThread::enabled()) {
        qos(RealtimeThread::background() ? QOS_CLASS_USER_INITIATED : QOS_CLASS_USER_INTERACTIVE);
        return;
    }
#elif defined(_WIN32)
    SetThreadPriority(GetCurrentThread(), RealtimeThread::enabled() ? THREAD_PRIORITY_TIME_CRITICAL
                                          : RealtimeThread::background() ? THREAD_PRIORITY_BELOW_NORMAL : THREAD_PRIORITY_HIGHEST);
    if (RealtimeThread::enabled()) {
        DWORD task = 0;
        mmcss_ = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
    }
#endif
    refresh();
}

AudioHelper::~AudioHelper() {
    leave();
#if defined(_WIN32)
    if (mmcss_) AvRevertMmThreadCharacteristics(mmcss_);
#endif
}

void AudioHelper::leave() {
#if defined(__APPLE__)
    if (workgroup_) {
        auto wg = static_cast<os_workgroup_t>(workgroup_);
        os_workgroup_leave(wg, reinterpret_cast<os_workgroup_join_token_t>(token_));
        os_release(wg);
        workgroup_ = nullptr;
    }
#endif
}

void AudioHelper::refresh() {
#if defined(__APPLE__)
    if (!RealtimeThread::enabled()) return;
    const uint64_t gen = deviceGen.load(std::memory_order_acquire);
    const bool newDevice = gen != generation_;
    if (!newDevice && !retryPolicy_) return;  // retryPolicy_: the kernel refused the last numbers
    if (newDevice) {
        generation_ = gen;
        leave();
        std::lock_guard<std::mutex> l(deviceMutex);
        if (deviceWorkgroup) {
            auto wg = static_cast<os_workgroup_t>(deviceWorkgroup);
            static_assert(sizeof(os_workgroup_join_token_s) <= sizeof(token_), "token fits");
            if (os_workgroup_join(wg, reinterpret_cast<os_workgroup_join_token_t>(token_)) == 0) {
                os_retain(wg);
                workgroup_ = wg;
            }
        }
    }
    // As Core Audio sizes its own I/O thread: the device's period, a share of
    // it computing. Without a device yet: 1 ms rounds (the link's cadence).
    const double period = audio_priority::devicePeriod() > 0 ? audio_priority::devicePeriod() : 0.001;
    if (period != period_ || retryPolicy_) {
        // The kernel takes a computation of at least 50 us (a 32-frame buffer at 192 kHz is
        // 167 us, a 25% share 42 us) and refuses one past the constraint: clamp, don't lose it.
        const double computation = std::max(period * share_, 60e-6);
        const double constraint = std::max(period, computation);
        thread_time_constraint_policy_data_t p;
        p.period = uint32_t(toMach(period));
        p.computation = uint32_t(toMach(computation));
        p.constraint = uint32_t(toMach(constraint));
        p.preemptible = 1;
        const kern_return_t kr =
            thread_policy_set(pthread_mach_thread_np(pthread_self()), THREAD_TIME_CONSTRAINT_POLICY,
                              reinterpret_cast<thread_policy_t>(&p), THREAD_TIME_CONSTRAINT_POLICY_COUNT);
        // Asked again next round, but only a few times: a kernel that keeps refusing is not asked every round.
        if (period != triedPeriod_) policyFailures_ = 0;
        triedPeriod_ = period;
        retryPolicy_ = kr != KERN_SUCCESS && ++policyFailures_ < 5;
        if (!retryPolicy_) period_ = period;
    }
#endif
}

}  // namespace bridge
