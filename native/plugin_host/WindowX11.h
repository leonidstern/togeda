// Plug-in windows on Linux: top-level X11 windows a plug-in's editor embeds itself into (VST3's
// kPlatformTypeX11EmbedWindowID, CLAP's CLAP_WINDOW_API_X11). Under Wayland they open through XWayland, as every
// Linux plug-in's own window does. The twin of Front.h's placing and floating on a Mac.
//
// libX11 is opened at run time (as io/NativeOutAlsa.cpp opens ALSA): nothing to install for a computer without a
// screen, and no X11 library to link. Everything here runs on the run loop's thread (RunLoopLinux.h), which also
// reads the X server's connection.
#pragma once

#include <functional>
#include <string>
#include <vector>

namespace bridge::x11 {

struct Window;

// Before any plug-in loads (the helper's main): Xlib's thread support, which must come before any other Xlib call
// in the process, the plug-ins' own included. Harmless without an X server.
void prepare();
// True when plug-in windows can open: the run loop runs on this thread and the X server answered.
bool available();

// A window `width` x `height` (its inside), not shown yet: the editor embeds into id() first, then show().
// `onClose`: the person closed it; the window goes right after it returns. `onResize`: the person resized it to
// width x height; the plug-in may change the two numbers, and the window takes what is left.
Window* open(const std::string& title, int width, int height, bool resizable, std::function<void()> onClose,
             std::function<void(int& width, int& height)> onResize = nullptr);
unsigned long id(Window* w);  // the X window id to embed into
void show(Window* w);         // placed and shown, in front
void resize(Window* w, int width, int height);
void focus(Window* w);        // Plug-in Window again: shown and in front
void close(Window* w);        // closed by Togeda: no onClose

// Before the first window: the file that keeps where each plug-in window was (by title), read now and written
// after the person moves one. A window opens there again while that place is on the screen (Front.h's twin).
void rememberIn(const std::string& file);

// Togeda's keys in plug-in windows (Front.h's handBackKeys): these combos (Keys.h's words, Mod is Ctrl) go to `key`
// instead of the plug-in while one of its windows has the keyboard; Ctrl+W closes that window. X can't tell a
// plug-in's text field from the rest of it, so a key handed back is the app's there too.
void handBack(const std::vector<std::string>& combos, std::function<void(const std::string& combo, bool repeat)> key);

// Settings from the app (Front.h's twins): keep plug-in windows above others, and show or hide them all while
// Togeda is or isn't the app in front.
void setAbove(bool on);
void setShown(bool on);

}  // namespace bridge::x11
