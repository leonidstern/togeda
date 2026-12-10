// The microphone never opens a Bluetooth input on its own (rec 20, Leo 2026-12-02), and the output leaves a wireless
// device's rate and buffer alone and gives a wired one's rate back: DevicePick.h's rules.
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
    using bridge::device_pick::output;
    expect(!output(true).setRate && !output(true).setBuffer, "a Bluetooth or AirPlay output keeps its own rate and buffer size");
    expect(output(false).setRate && output(false).setBuffer, "a wired output runs at the engine's rate and buffer size");
    using bridge::device_pick::rateToGiveBack;
    expect(rateToGiveBack(44100, 48000, 48000) == 44100, "the rate a device had comes back when Togeda lets it go");
    expect(rateToGiveBack(44100, 48000, 96000) == 0, "a rate someone set since stays");
    expect(rateToGiveBack(0, 0, 48000) == 0, "a rate Togeda didn't change stays");
    using bridge::device_pick::retryAfter;
    expect(retryAfter(0) == 0.25 && retryAfter(1) == 0.5 && retryAfter(2) == 1.0, "a device that won't reopen is tried less and less often");
    expect(retryAfter(100) == 8.0, "at most every 8 s");
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
