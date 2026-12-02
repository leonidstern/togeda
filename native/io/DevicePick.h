// Which sound devices the native engine opens (Leo 2026-12-02, rec 20 of the deeper options page): the output the
// person picked in the Audio menu, remembered per Mac by its UID, while it is connected; the Mac's default output
// while it isn't (and the pick again once it is back). The microphone never opens a Bluetooth input on its own:
// opening a headset's microphone drops its sound to call quality, so a Bluetooth default input gives way to the
// first input that isn't Bluetooth. No platform code: NativeOut.cpp (MacOut) and HardwareMac.cpp ask these with the
// devices they read from Core Audio, and device-pick-test checks them.
#pragma once

#include <string>
#include <vector>

namespace bridge::device_pick {

struct Dev {
    std::string uid, name;
    bool bluetooth = false;
};

// The output to play to now.
struct Out {
    std::string uid;        // "" when there is no output at all
    bool fallback = false;  // a pick that isn't connected: the default plays meanwhile
};

inline const Dev* find(const std::vector<Dev>& devs, const std::string& uid) {
    if (uid.empty()) return nullptr;
    for (const auto& d : devs)
        if (d.uid == uid) return &d;
    return nullptr;
}

// `picked`: the person's output ("" follows the Mac's), `outs`: the outputs connected now, `def`: the Mac's default.
inline Out output(const std::string& picked, const std::vector<Dev>& outs, const std::string& def) {
    if (find(outs, picked)) return {picked, false};
    const bool gone = !picked.empty();
    if (find(outs, def)) return {def, gone};
    if (!outs.empty()) return {outs.front().uid, gone};
    return {"", gone};
}

// The input the microphone opens: the Mac's default unless it is Bluetooth, then the first that isn't; "" when every
// input is Bluetooth (the microphone says so instead of taking one).
inline std::string input(const std::vector<Dev>& ins, const std::string& def) {
    if (const Dev* d = find(ins, def); d && !d->bluetooth) return d->uid;
    for (const auto& d : ins)
        if (!d.bluetooth) return d.uid;
    return "";
}

}  // namespace bridge::device_pick
