// The Audio menu's Output (rec 20, Leo 2026-12-02): the picked output plays while it is connected, the Mac's default
// while it isn't, and the pick again once it is back; a Bluetooth microphone never opens on its own. DevicePick.h's
// two rules, then a fake output (fake-out.h) that moves as MacOut's keeper does, checked while it renders:
//
//   pick       setDevice(B) plays to B
//   fallback   B unplugged: the default plays, info().fallback says so, and rendering goes on
//   back       B plugged in again: B plays, no fallback
//   default    "" follows the default, and a new default is followed
//
//   device-pick-test      under a second
#include <chrono>
#include <cstdio>
#include <thread>

#include "DevicePick.h"
#include "fake-out.h"

using namespace bridge;
using device_pick::Dev;

static int failures = 0;
static void expect(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) ++failures;
}

int main() {
    // ---- the rules ----
    const std::vector<Dev> outs = {{"speakers", "MacBook Pro Speakers", false}, {"apollo", "Apollo Twin", false}, {"airpods", "AirPods", true}};
    expect(device_pick::output("apollo", outs, "speakers").uid == "apollo", "a connected pick plays");
    expect(!device_pick::output("apollo", outs, "speakers").fallback, "no fallback while it is connected");
    const auto gone = device_pick::output("scarlett", outs, "speakers");
    expect(gone.uid == "speakers" && gone.fallback, "a pick that isn't connected: the default, with fallback");
    expect(device_pick::output("", outs, "airpods").uid == "airpods" && !device_pick::output("", outs, "airpods").fallback,
           "no pick follows the default output, Bluetooth too");
    expect(device_pick::output("x", {}, "").uid.empty(), "no outputs at all: none");
    expect(device_pick::output("x", outs, "gone").uid == "speakers", "no default either: the first output");

    const std::vector<Dev> ins = {{"airpods", "AirPods", true}, {"mic", "MacBook Pro Microphone", false}};
    expect(device_pick::input(ins, "airpods") == "mic", "a Bluetooth default input gives way to the built-in microphone");
    expect(device_pick::input(ins, "mic") == "mic", "a wired default input opens");
    expect(device_pick::input({{"airpods", "AirPods", true}}, "airpods").empty(), "only Bluetooth inputs: none opens");

    // ---- a fake output moving while it renders ----
    ntest::FakeOut out(48000);
    std::atomic<long> frames{0};
    std::string error;
    out.start([&](float* l, float* r, int n, uint64_t) {
        for (int i = 0; i < n; ++i) l[i] = r[i] = 0.0f;
        frames += n;
    }, error);
    out.connect({"speakers", "MacBook Pro Speakers", false}, true);
    out.connect({"apollo", "Apollo Twin", false});
    expect(out.info().uid == "speakers", "starts on the default");
    expect(out.devices().size() == 2, "lists the outputs");

    out.setDevice("apollo");
    expect(out.info().uid == "apollo" && out.info().device == "Apollo Twin" && !out.info().fallback, "pick: plays to the Apollo");

    const auto renders = [&] {
        const long before = frames.load();
        std::this_thread::sleep_for(std::chrono::milliseconds(40));
        return frames.load() > before;
    };
    out.disconnect("apollo");
    expect(out.info().uid == "speakers" && out.info().fallback, "fallback: the Apollo unplugged, the default plays");
    expect(renders(), "fallback: the engine is still pulled");

    out.connect({"apollo", "Apollo Twin", false});
    expect(out.info().uid == "apollo" && !out.info().fallback, "back: the Apollo again once it returns");
    expect(renders(), "back: the engine is pulled");

    out.setDevice("");
    expect(out.info().uid == "speakers", "default: no pick follows the Mac's default");
    out.connect({"airpods", "AirPods", true}, true);
    expect(out.info().uid == "airpods", "default: a new default is followed");
    out.stop();

    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
