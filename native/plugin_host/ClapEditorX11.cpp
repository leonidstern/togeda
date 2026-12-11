// A CLAP plug-in's own editor in an X11 window on Linux (CLAP_WINDOW_API_X11): the twin of ClapEditor.mm. The
// plug-in's X connection and timers run on the helper's run loop through CLAP's posix-fd and timer support
// (ClapHost.cpp).
#include <cstdint>

#include "ClapHost.h"
#include "RunLoopLinux.h"
#include "WindowX11.h"

namespace bridge {

struct ClapWindow {
    x11::Window* window = nullptr;
};

bool clapWindowsSupported() { return x11::available(); }

ClapWindow* clapOpenWindow(const std::string& title, int width, int height, bool resizable,
                           std::function<bool(void*)> attach, std::function<void()> onClose,
                           std::function<void(int&, int&)> onResize) {
    auto* w = new ClapWindow();
    w->window = x11::open(
        title, width, height, resizable,
        [w, onClose = std::move(onClose)] {  // closed by the person: tell the plug-in object, then free
            w->window = nullptr;
            runloop::post([w] { delete w; });
            if (onClose) onClose();
        },
        std::move(onResize));
    if (!w->window) {
        delete w;
        return nullptr;
    }
    // The window's id rides in the pointer (ClapHost.cpp puts it in clap_window_t's x11).
    if (!attach(reinterpret_cast<void*>(uintptr_t(x11::id(w->window))))) {
        x11::close(w->window);
        delete w;
        return nullptr;
    }
    x11::show(w->window);
    return w;
}

void clapResizeWindow(ClapWindow* w, int width, int height) {
    if (w && w->window) x11::resize(w->window, width, height);
}

void clapFocusWindow(ClapWindow* w) {
    if (w && w->window) x11::focus(w->window);
}

// Closed from the bridge (plug-in removed): no onClose.
void clapCloseWindow(ClapWindow* w) {
    if (!w) return;
    if (w->window) x11::close(w->window);
    delete w;
}

}  // namespace bridge
