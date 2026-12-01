// CLAP plug-ins through the CLAP headers (free-audio/clap, MIT). Like VST3,
// they run in the bridge's process.
#pragma once

#include <filesystem>
#include <functional>
#include <memory>
#include <string>
#include <vector>

#include <nlohmann/json.hpp>

#include "Host.h"

namespace bridge {

// `dataDir` keeps the scan cache; `extraDirs` are searched for .clap
// plug-ins besides the system folders (tests). CLAP plug-ins ask the host to
// call them back on the main thread: `postMain` does that. Create the host on
// the main thread.
std::unique_ptr<Host> makeClapHost(std::filesystem::path dataDir, std::vector<std::string> extraDirs,
                                   std::function<void(std::function<void()>)> postMain);

// Loads one file in this process and lists its audio effects: the scan
// helper's work (Scan.h), never called in the bridge itself.
nlohmann::json clapScanFile(const std::string& path);

// Native editor window (macOS: plugin_host/ClapEditor.mm, Windows: win/ClapEditor.cpp;
// elsewhere none yet). The window calls `attach` with its content view (an
// NSView or an HWND) and closes again when that fails; `onClose` runs when
// the user closes it. `onResize` (Windows) runs when the user resizes the frame, with its new
// client size: the plug-in may change it (the CLAP gui's adjust_size, then set_size), and what
// is left in the two numbers is the size the frame keeps.
struct ClapWindow;
ClapWindow* clapOpenWindow(const std::string& title, int width, int height, bool resizable,
                           std::function<bool(void* view)> attach, std::function<void()> onClose,
                           std::function<void(int& width, int& height)> onResize = nullptr);
void clapResizeWindow(ClapWindow* window, int width, int height);
void clapCloseWindow(ClapWindow* window);
void clapFocusWindow(ClapWindow* window);  // Plug-in Window again: to the front
bool clapWindowsSupported();
#ifdef _WIN32
double clapWindowScale();  // the display scale editors draw at
#endif

}  // namespace bridge
