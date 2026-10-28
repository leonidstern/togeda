// A top-level window that hosts a plug-in's own editor (VST3 HWND views and
// the CLAP win32 window API). Main thread only.
#pragma once

#include <windows.h>

#include <atomic>
#include <functional>
#include <string>

namespace bridge {

struct PluginWindowEvents {
    std::function<void()> closedByUser;           // the window is gone when this runs
    std::function<void(int w, int h)> resized;    // client size, after the user resized
};

// Settings > Keep plug-in windows in front (Bridge::pluginWindowsInFront),
// set by the app: plug-in windows stay above the browser. levelPluginWindows()
// applies a change to the windows already open.
extern std::atomic<bool> gPluginWindowsInFront;
void levelPluginWindows();

// Client area of width x height where this plug-in's window was last time
// (by title), otherwise on the screen with the pointer, a little below and
// right of the plug-in windows already open; shown and in front.
HWND openPluginWindow(const std::string& title, int width, int height, bool resizable, PluginWindowEvents events);
void resizePluginWindow(HWND window, int width, int height);  // client size, from the plug-in
void closePluginWindow(HWND window);                          // from the bridge: no closedByUser
void focusPluginWindow(HWND window);                          // restore if minimized, bring to the front

// The display scale plug-in editors should draw at (1.5 at 144 dpi). The app
// is system-DPI aware, so editors that support scaling are told this factor.
double pluginScale();

}  // namespace bridge
