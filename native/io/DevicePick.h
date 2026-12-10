// Which input the microphone opens (Leo 2026-12-02, rec 20 of the deeper options page): never a Bluetooth input on its
// own, since opening a headset's microphone drops its sound to call quality. A Bluetooth default input gives way to
// the first input that isn't Bluetooth. No platform code: HardwareMac.cpp asks it with the devices it reads from Core
// Audio, and device-pick-test checks it. (The output is the Audio menu's Output Device, NativeOut::setDevice; how it
// treats a wireless one is `output` below.)
#pragma once

#include <string>
#include <vector>

namespace bridge::device_pick {

struct Dev {
    std::string uid, name;
    bool bluetooth = false;
};

// The Mac's default unless it is Bluetooth, then the first that isn't; "" when every input is Bluetooth (the
// microphone says so instead of taking one).
inline std::string input(const std::vector<Dev>& ins, const std::string& def) {
    for (const auto& d : ins)
        if (d.uid == def && !d.bluetooth) return d.uid;
    for (const auto& d : ins)
        if (!d.bluetooth) return d.uid;
    return "";
}

// What the output may change on its device (2026-12-10, a Sony WH-1000XM5 on macOS 26.2: every app's sound stuttered
// twice a second while Togeda ran, and after Quit until coreaudiod restarted). A Bluetooth or AirPlay output is shared
// with every app and its rate is the wireless link's: Togeda leaves its rate and buffer size to macOS (Core Audio
// converts, as Logic and Ableton do there). A wired device runs at the engine's rate and the Audio menu's buffer size,
// and gets the rate it had back when Togeda stops or quits.
struct OutRules {
    bool setRate = true;
    bool setBuffer = true;
};
inline OutRules output(bool wireless) { return {!wireless, !wireless}; }

// The rate to put back on a device when the output lets it go: what it ran at before, only while it still runs at the
// rate Togeda set (someone who changed it since keeps theirs); 0 for nothing to do.
inline double rateToGiveBack(double before, double set, double now) { return before > 0 && set > 0 && now == set && before != set ? before : 0; }

// Seconds before the output tries to reopen its device again after `fails` tries in a row came to nothing: a quarter
// second, then doubling up to 8 s. Every try reconfigures the device for every app on it, so a device that won't come
// back is not hammered (a try every 250 ms was heard as a stutter in all sound).
inline double retryAfter(int fails) {
    double s = 0.25;
    for (int i = 0; i < fails && s < 8.0; ++i) s *= 2;
    return s < 8.0 ? s : 8.0;
}

}  // namespace bridge::device_pick
