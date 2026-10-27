// A CLAP plug-in's own editor in a native window (the win32 window API).
#include "ClapHost.h"
#include "PluginWindow.h"

namespace bridge {

struct ClapWindow {
    HWND hwnd = nullptr;
};

bool clapWindowsSupported() { return true; }
double clapWindowScale() { return pluginScale(); }

ClapWindow* clapOpenWindow(const std::string& title, int width, int height, bool resizable,
                           std::function<bool(void*)> attach, std::function<void()> onClose) {
    auto* w = new ClapWindow();
    PluginWindowEvents events;
    // Closed by the user: tell the plug-in object, then free.
    events.closedByUser = [w, onClose = std::move(onClose)] {
        delete w;
        if (onClose) onClose();
    };
    w->hwnd = openPluginWindow(title, width, height, resizable, std::move(events));
    if (!w->hwnd || !attach(w->hwnd)) {
        closePluginWindow(w->hwnd);
        delete w;
        return nullptr;
    }
    return w;
}

void clapResizeWindow(ClapWindow* w, int width, int height) {
    if (w) resizePluginWindow(w->hwnd, width, height);
}

// Closed from the bridge (plug-in removed): no onClose.
void clapFocusWindow(ClapWindow* w) {
    if (w) focusPluginWindow(w->hwnd);
}

void clapCloseWindow(ClapWindow* w) {
    if (!w) return;
    closePluginWindow(w->hwnd);
    delete w;
}

}  // namespace bridge
