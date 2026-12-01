// VST3 plug-ins through the Steinberg VST3 SDK (MIT since 3.8). Plug-ins run in
// the bridge's process; one process per plug-in is the sandbox step that
// follows (brief: "note the design, don't build").
#pragma once

#include <filesystem>
#include <functional>
#include <memory>
#include <string>
#include <vector>

#include <nlohmann/json.hpp>

#include "Host.h"

namespace Steinberg {
class IPlugView;
}

namespace bridge {

// `dataDir` keeps the scan cache; `extraDirs` are searched for .vst3 bundles
// besides the system folders (tests).
std::unique_ptr<Host> makeVst3Host(std::filesystem::path dataDir, std::vector<std::string> extraDirs);

// Loads one bundle in this process and lists its effects: the scan helper's
// work (Scan.h), never called in the bridge itself.
nlohmann::json vst3ScanFile(const std::string& path);
// Describes a bundle from its moduleinfo.json without loading it; null when it has none.
nlohmann::json vst3ModuleInfo(const std::string& path);

// Native editor window (macOS: plugin_host/Vst3Editor.mm, Windows: win/Vst3Editor.cpp;
// elsewhere none yet). Attaches the view, follows its resize requests;
// `onClose` runs when the user closes the window. vst3CloseWindow detaches
// and closes it.
struct Vst3Window;
Vst3Window* vst3OpenWindow(Steinberg::IPlugView* view, const std::string& title, std::function<void()> onClose);
void vst3CloseWindow(Vst3Window* window);
void vst3FocusWindow(Vst3Window* window);  // Plug-in Window again: to the front
bool vst3WindowsSupported();

}  // namespace bridge
