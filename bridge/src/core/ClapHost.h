// CLAP plug-ins through the CLAP headers (free-audio/clap, MIT). Like VST3,
// they run in the bridge's process.
#pragma once

#include <filesystem>
#include <functional>
#include <memory>
#include <string>
#include <vector>

#include "Host.h"

namespace bridge {

// `dataDir` keeps the scan cache and the crash marker; `extraDirs` are
// searched for .clap plug-ins besides the system folders (tests). CLAP
// plug-ins ask the host to call them back on the main thread: `postMain`
// does that. Create the host on the main thread.
std::unique_ptr<Host> makeClapHost(std::filesystem::path dataDir, std::vector<std::string> extraDirs,
                                   std::function<void(std::function<void()>)> postMain);

// Native editor window (macOS: mac/ClapEditor.mm; elsewhere none yet). The
// window calls `attach` with its content view (an NSView) and closes again
// when that fails; `onClose` runs when the user closes it.
struct ClapWindow;
ClapWindow* clapOpenWindow(const std::string& title, int width, int height, bool resizable,
                           std::function<bool(void* view)> attach, std::function<void()> onClose);
void clapResizeWindow(ClapWindow* window, int width, int height);
void clapCloseWindow(ClapWindow* window);
bool clapWindowsSupported();

}  // namespace bridge
