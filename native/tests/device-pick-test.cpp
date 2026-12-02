// The microphone never opens a Bluetooth input on its own (rec 20, Leo 2026-12-02): DevicePick.h's rule.
//
//   device-pick-test      instant
#include <cstdio>

#include "DevicePick.h"

using bridge::device_pick::Dev;

static int failures = 0;
static void expect(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) ++failures;
}

int main() {
    using bridge::device_pick::input;
    const std::vector<Dev> ins = {{"airpods", "AirPods", true}, {"mic", "MacBook Pro Microphone", false}, {"usb", "USB Mic", false}};
    expect(input(ins, "airpods") == "mic", "a Bluetooth default input gives way to the first wired one");
    expect(input(ins, "usb") == "usb", "a wired default input opens");
    expect(input(ins, "gone") == "mic", "a default that isn't there: the first wired one");
    expect(input({{"airpods", "AirPods", true}}, "airpods").empty(), "only Bluetooth inputs: none opens");
    expect(input({}, "").empty(), "no inputs: none");
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
