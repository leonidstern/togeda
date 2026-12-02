// Which input the microphone opens (Leo 2026-12-02, rec 20 of the deeper options page): never a Bluetooth input on its
// own, since opening a headset's microphone drops its sound to call quality. A Bluetooth default input gives way to
// the first input that isn't Bluetooth. No platform code: HardwareMac.cpp asks it with the devices it reads from Core
// Audio, and device-pick-test checks it. (The output is the Audio menu's Output Device, NativeOut::setDevice.)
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

}  // namespace bridge::device_pick
