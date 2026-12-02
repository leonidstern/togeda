// Who gets the CPU first in Native playback (Leo 2026-11-08: "priority cpu
// thing must be best"). Sound before everything else, as Logic and Live
// schedule it:
//
// - The output's I/O thread is Core Audio's own: real time, in the device's
//   audio workgroup. NativeOut publishes that workgroup here (macOS 11+,
//   kAudioOutputUnitProperty_OSWorkgroup) with the device's buffer period;
//   the null clock used by tests and Linux makes a work interval of its own
//   and publishes that, so tests measure the same arrangement.
// - Helper threads that make sound for that output (the link to the plug-in
//   chains, the warp stream workers) hold an AudioHelper: time-constraint
//   policy sized from the device buffer, and they join the device's
//   workgroup, so macOS keeps them on performance cores at the clock the I/O
//   deadline needs (Apple, "Meet Audio Workgroups", WWDC20). They call
//   refresh() each round, which follows the device when the output restarts.
// - Plug-in helper processes (RemoteHost.h) get the device's workgroup too, as a Mach send right through a
//   rendezvous service (plugin_host/Workgroup.h, recs 18): their instance threads follow it as chain threads
//   do. Print helpers (exports, Commit) run at background priority and never join it.
// - Plug-in chain threads keep their own audio work interval
//   (rt/Realtime.h): they run ahead of the output by the chain's horizon,
//   not in step with its cycles.
// - Everything else steps aside: decoding and the Native Cache at utility,
//   the disk pager at user-initiated (it must keep 8 s ahead, but never
//   before sound), scans at background.
//
// On Windows there is no workgroup: the output's thread (NativeOutWasapi.cpp)
// and these helpers all join MMCSS "Pro Audio", the class Windows' own audio
// engine runs in, and the helpers run at time-critical priority.
//
// DAW_BRIDGE_RT=0 turns all of it off (for bench comparisons), as for chains.
#pragma once

#include <cstdint>

#include "daw/rt.h"

namespace bridge {

namespace audio_priority {

// NativeOut, while it runs: the device's workgroup (an os_workgroup_t, retained
// here; nullptr when there is none) and its buffer period in seconds.
void setDevice(void* workgroup, double periodSeconds);
void clearDevice();
// The period helpers size their time constraint from (seconds; 0 without a device).
double devicePeriod();
// Changes each time the device's workgroup changes; and the workgroup, retained
// for the caller (os_release it), or nullptr.
uint64_t deviceGeneration();
void* takeDeviceWorkgroup();

// Called after each setDevice (any thread, not the audio one; never under a lock of ours): plug-in helpers are told
// to join the new device's workgroup (RemoteHost.cpp, recs 18). One listener; nullptr: none.
void setDeviceListener(void (*listener)());

// The calling thread's QoS for work that must never take time from sound.
void utility();
void userInitiated();
void background();

}  // namespace audio_priority

// A thread that makes sound for the output (RAII, on that thread).
class AudioHelper {
public:
    explicit AudioHelper(double computeShare = 0.25);
    ~AudioHelper();
    AudioHelper(const AudioHelper&) = delete;
    AudioHelper& operator=(const AudioHelper&) = delete;
    // Once a round: joins the output's workgroup when it changed, and resizes the policy.
    void refresh();
    bool joined() const { return workgroup_ != nullptr; }

private:
    void leave();
    double share_;
    uint64_t generation_ = ~uint64_t(0);
    double period_ = 0;
    bool retryPolicy_ = false;
    int policyFailures_ = 0;
    double triedPeriod_ = 0;
    void* workgroup_ = nullptr;
    void* mmcss_ = nullptr;  // Windows: the thread's MMCSS "Pro Audio" task, as the output's own
    alignas(8) unsigned char token_[64] = {};  // os_workgroup_join_token_s
};

}  // namespace bridge
