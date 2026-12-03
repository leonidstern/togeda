// Plug-ins in their own process (Bridge redesign rec 8, Leo 2026-11-08). The
// Togeda window, the native engine and the plug-ins all live in one app, so a
// plug-in that crashes must not take the song with it. RemoteHost wraps a
// format's Host: listing and scanning stay as they are, but create() makes
// the plug-in in a helper process and hands the chain a RemotePlugin that
// stands in for it. See docs/dev/bridge.md, "Plug-ins in their own process".
//
// - Audio: each instance has a block of shared memory (both channels, the
//   block's time, the result). The chain thread writes the input, bumps a
//   counter and wakes the helper's thread for that instance, which processes
//   and bumps the answer counter (shm::wait/wake: one syscall each way).
// - Everything else (parameters, state, presets, latency, editors) goes over
//   a socket as JSON: requests with answers from the main thread, and events
//   from the helper (a parameter moved in the plug-in's window, the latency
//   changed, the window closed).
// - A helper that dies (crash, kill) closes its socket: every instance in it
//   fails its next blocks at once, so the chain stops the slot after
//   Slot::kFailsToStop blocks and plays it dry with its latency, as for a
//   plug-in that fails. Reload makes a new instance in a new helper. A helper
//   that stops answering for kHangMs is killed the same way.
// - Grouping (setGrouping): one helper per instance, per plug-in (all its
//   instances share one, as Logic does per plug-in type), or one for all;
//   "off" makes plug-ins in the bridge's process, as before.
#pragma once

#include <atomic>
#include <functional>
#include <memory>
#include <string>
#include <vector>

#include "Host.h"
#include "Util.h"

namespace bridge {

enum class PluginProcess { Off, PerInstance, PerPlugin, Together };

// Wraps `inner`. `helper` is the program to run with
// `--plugins <format> <dataDir>` (Scan.cpp's helperPath()); `dataDir` is
// the bridge's (VST3 and CLAP hosts read their caches from it).
std::unique_ptr<Host> makeRemoteHost(std::unique_ptr<Host> inner, std::string helper, fs::path dataDir);

// A plug-in in a helper that wasn't made and set up within its time limit (recs 23, a minute; a hung helper is
// ended): its create fails with an error starting with this. Bridge shows it as stopped working, with Reload.
inline constexpr const char* kStartTimedOut = "it didn't start in time";
inline bool startTimedOut(const std::string& error) { return error.rfind(kStartTimedOut, 0) == 0; }

// A person is at this Togeda (the app): plug-ins that didn't load before are tried again, once for every slot that
// wants them at that moment. Off (the headless host, togeda-play, tests): they fail at once with a line saying they
// didn't load before, so no run opens a plug-in's licence or "Fatal Error" window again. Kept for the computer in
// load-failed.json beside the shared scans (Scan.h, DAW_BRIDGE_LOAD_FAILED: another file, or "off"); a load that
// works or a Rescan takes a plug-in off it. Any thread.
void setPluginsAttended(bool on);

// The grouping new plug-ins get (existing ones stay where they are). Any
// thread. DAW_BRIDGE_PLUGIN_PROCESS=off|instance|plugin|together sets the
// start value; "plugin" when unset.
void setPluginProcess(PluginProcess p);
PluginProcess pluginProcess();

// A setting every helper follows, now and when it starts ("front": keep
// plug-in windows in front, Front.h). Any thread.
void setPluginHelperSetting(const std::string& name, bool on);

// Togeda's keys in plug-in windows (Leo 2026-11-30, as in Logic and Live): the keys every helper hands back to the
// app when one of its plug-in windows has the keyboard and no text field (combos in the page's words, "Space",
// "Shift+ArrowLeft"), now and when it starts; and where the app hears them (any thread). Any thread.
void setPluginHelperKeys(const std::vector<std::string>& combos);
void onPluginHelperKey(std::function<void(const std::string& combo, bool repeat)> f);
// In a helper: hands a key back to the app (main thread).
void pluginHelperKey(const std::string& combo, bool repeat);

// For main(): runs `--plugins <format> <dataDir>` here (the helper side),
// before anything else starts. `makeHost` makes the format's host in this
// process; `post` runs a function on the main thread; `runMain` first hands
// `setQuit` the function that ends its loop, then runs the main thread's
// loop until that is called (the bridge closed the socket).
// Returns false when the arguments aren't for a plug-in helper.
struct HelperHooks {
    std::function<std::unique_ptr<Host>(const std::string& format, const fs::path& dataDir)> makeHost;
    std::function<void(std::function<void()>)> post;
    std::function<void(const std::function<void(std::function<void()> quit)>& setQuit)> runMain;
    // A setting from the bridge ("front": keep plug-in windows in front). Main thread.
    std::function<void(const std::string& name, bool on)> setting;
    // The keys to hand back to the app (setPluginHelperKeys). Main thread.
    std::function<void(const std::vector<std::string>& combos)> keys;
    // True on the main thread (`post`'s); unset: never assumed.
    std::function<bool()> onMain;
};
bool runPluginHelper(int argc, const char* const* argv, int& rc, const HelperHooks& hooks);
// True in a plug-in helper process (runPluginHelper ran): the plug-in is already apart from the app or host.
bool inPluginHelper();

}  // namespace bridge
