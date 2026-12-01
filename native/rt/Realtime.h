#pragma once
// Real-time scheduling for a chain's thread, as DAWs and Core Audio give
// their audio threads (Leo 2026-10-28). Browsers can't do this for their
// Wasm workers, which miss deadlines on macOS while under half busy
// (engine-media.md, "Spike results"); the bridge is native, so it can.
//
// macOS: the time-constraint policy, with a period of one block, and on
// macOS 14+ an audio work interval (AudioWorkIntervalCreate) the thread
// joins; each block runs between os_workgroup_interval_start and _finish
// with a deadline one block away, so the scheduler keeps it on a
// performance core at a clock that makes the deadline.
// Windows: MMCSS "Pro Audio" at high priority, and no power throttling
// (EcoQoS would put the process on efficiency cores at low clocks).
// Elsewhere, and with DAW_BRIDGE_RT=0 (for bench comparisons): the old top
// priority only. Denormals are flushed to zero everywhere.

namespace bridge {

class RealtimeThread {
public:
    explicit RealtimeThread(double rate);  // on the chain's thread
    ~RealtimeThread();
    RealtimeThread(const RealtimeThread&) = delete;
    RealtimeThread& operator=(const RealtimeThread&) = delete;

    // Around each block: its length sets the period and the deadline.
    void begin(int frames);
    void end();

    // False with DAW_BRIDGE_RT=0 or DAW_BRIDGE_RT=background.
    static bool enabled();
    // DAW_BRIDGE_RT=background (Leo 2026-11-28): offline work only (agents' headless prints). No real-time
    // workgroup: the chain and helper threads always give way to whatever is playing on this computer, but
    // stay at user-initiated QoS (macOS), not utility, so they keep the performance cores and finish fast.
    static bool background();
    // The work interval this thread runs in (an os_workgroup_t), or nullptr.
    void* workgroup() const { return workgroup_; }

private:
    void setPeriod(int frames);

    double rate_;
    int frames_ = 0;
    bool open_ = false;  // inside begin() .. end()
    void* workgroup_ = nullptr;
    alignas(8) unsigned char token_[64] = {};  // os_workgroup_join_token_s
    // While the native engine plays through a device (AudioPriority.h), the
    // chain works for that device's deadline: it leaves its own interval and
    // joins the device's workgroup, and comes back when the device goes.
    void followDevice();
    unsigned long long deviceGen_ = ~0ull;
    void* device_ = nullptr;
    alignas(8) unsigned char deviceToken_[64] = {};
    void* mmcss_ = nullptr;
    unsigned long long period_ = 0;  // mach absolute time units
};

}  // namespace bridge
