#include "WindowX11.h"

#include <X11/XKBlib.h>
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <dlfcn.h>
#include <unistd.h>

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <map>
#include <memory>
#include <set>
#include <vector>

#include <nlohmann/json.hpp>

#include "KeysX11.h"
#include "RunLoopLinux.h"

namespace bridge::x11 {

namespace {

// libX11's functions, found at run time. The prototypes come from the headers, so a wrong one doesn't compile.
#define DAW_X11_FUNCTIONS(F)                                                                                        \
    F(XInitThreads) F(XOpenDisplay) F(XConnectionNumber) F(XDefaultScreen) F(XRootWindow) F(XBlackPixel)            \
    F(XDisplayWidth) F(XDisplayHeight) F(XCreateSimpleWindow) F(XDestroyWindow) F(XMapRaised) F(XMapWindow)         \
    F(XUnmapWindow) F(XRaiseWindow) F(XResizeWindow) F(XMoveWindow) F(XSelectInput) F(XInternAtom)                 \
    F(XSetWMProtocols) F(XChangeProperty) F(XStoreName) F(XAllocSizeHints) F(XSetWMNormalHints) F(XFree)          \
    F(XAllocClassHint) F(XSetClassHint) F(XPending) F(XNextEvent) F(XFlush) F(XSendEvent) F(XSetErrorHandler)      \
    F(XGrabKey) F(XUngrabKey) F(XTranslateCoordinates) F(XGetWindowProperty) F(XkbSetDetectableAutoRepeat)

struct Lib {
#define DAW_X11_FIELD(name) decltype(&::name) name = nullptr;
    DAW_X11_FUNCTIONS(DAW_X11_FIELD)
#undef DAW_X11_FIELD
    bool ok = false;
};

Lib& lib() {
    static Lib l = [] {
        Lib out;
        void* h = dlopen("libX11.so.6", RTLD_NOW | RTLD_GLOBAL);
        if (!h) h = dlopen("libX11.so", RTLD_NOW | RTLD_GLOBAL);
        if (!h) return out;
        bool all = true;
#define DAW_X11_LOAD(name)                                                       \
    out.name = reinterpret_cast<decltype(&::name)>(dlsym(h, #name));             \
    all = all && out.name;
        DAW_X11_FUNCTIONS(DAW_X11_LOAD)
#undef DAW_X11_LOAD
        out.ok = all;
        return out;
    }();
    return l;
}

struct Atoms {
    Atom protocols, deleteWindow, netName, utf8, netState, netAbove, netActive, netPid, netType, typeNormal, netFrame;
};

Display* gDisplay = nullptr;
bool gTried = false;
Atoms gAtoms{};
bool gAbove = true, gShown = true;

// Togeda's keys handed back from plug-in windows (handBack) and where they go.
std::vector<x11keys::Key> gKeys;
std::function<void(const std::string&, bool)> gKeyOut;

// Where each plug-in window was last, by title (rememberIn): the window frame's top left.
std::string gPlacesFile;
std::map<std::string, std::pair<int, int>> gPlaces;
int gSaveTimer = 0;
}  // namespace

struct Window {
    ::Window xid = 0;
    std::string title;
    bool resizable = false;
    bool mapped = false;   // shown by Togeda (setShown may hide it for a while)
    bool closing = false;
    bool seen = false;
    int x = 0, y = 0;           // where show() put its frame          // mapped by the X server: moves from here on are the person's
    int width = 0, height = 0;  // the inside, as last set or reported
    std::set<unsigned> held;    // handed-back keys down now (a press again is a repeat)
    std::function<void()> onClose;
    std::function<void(int&, int&)> onResize;
};

namespace {

std::map<::Window, Window*> gWindows;

void readEvents();

// Xlib's default error handler ends the process: a plug-in's bad request (a window gone already) must not.
int ignoreErrors(Display*, XErrorEvent* e) {
    char text[64] = {};
    std::snprintf(text, sizeof text, "%d/%d", int(e->error_code), int(e->request_code));
    std::fprintf(stderr, "[x11] error %s ignored\n", text);
    return 0;
}

bool connect() {
    if (gDisplay || gTried) return gDisplay != nullptr;
    gTried = true;
    Lib& x = lib();
    if (!x.ok) return false;
    gDisplay = x.XOpenDisplay(nullptr);
    if (!gDisplay) return false;
    x.XSetErrorHandler(ignoreErrors);
    auto atom = [&](const char* name) { return x.XInternAtom(gDisplay, name, False); };
    gAtoms = {atom("WM_PROTOCOLS"),   atom("WM_DELETE_WINDOW"),      atom("_NET_WM_NAME"),
              atom("UTF8_STRING"),    atom("_NET_WM_STATE"),         atom("_NET_WM_STATE_ABOVE"),
              atom("_NET_ACTIVE_WINDOW"), atom("_NET_WM_PID"),       atom("_NET_WM_WINDOW_TYPE"),
              atom("_NET_WM_WINDOW_TYPE_NORMAL"), atom("_NET_FRAME_EXTENTS")};
    // Key repeats arrive as presses without releases between them, so a held key reads as one (KeyPress below).
    x.XkbSetDetectableAutoRepeat(gDisplay, True, nullptr);
    runloop::addFd(x.XConnectionNumber(gDisplay), [](int) { readEvents(); });
    return true;
}

// _NET_WM_STATE_ABOVE on or off: as a property before the window is shown, as a message to the window manager after.
void applyAbove(Window* w) {
    Lib& x = lib();
    if (!w->mapped) {
        if (gAbove)
            x.XChangeProperty(gDisplay, w->xid, gAtoms.netState, XA_ATOM, 32, PropModeReplace,
                              reinterpret_cast<const unsigned char*>(&gAtoms.netAbove), 1);
        else
            x.XChangeProperty(gDisplay, w->xid, gAtoms.netState, XA_ATOM, 32, PropModeReplace, nullptr, 0);
        return;
    }
    XEvent e{};
    e.xclient.type = ClientMessage;
    e.xclient.window = w->xid;
    e.xclient.message_type = gAtoms.netState;
    e.xclient.format = 32;
    e.xclient.data.l[0] = gAbove ? 1 : 0;  // _NET_WM_STATE_ADD / _REMOVE
    e.xclient.data.l[1] = long(gAtoms.netAbove);
    e.xclient.data.l[3] = 1;  // from an application
    const ::Window root = x.XRootWindow(gDisplay, x.XDefaultScreen(gDisplay));
    x.XSendEvent(gDisplay, root, False, SubstructureRedirectMask | SubstructureNotifyMask, &e);
}

void activate(Window* w) {
    Lib& x = lib();
    x.XRaiseWindow(gDisplay, w->xid);
    XEvent e{};
    e.xclient.type = ClientMessage;
    e.xclient.window = w->xid;
    e.xclient.message_type = gAtoms.netActive;
    e.xclient.format = 32;
    e.xclient.data.l[0] = 1;  // from an application
    const ::Window root = x.XRootWindow(gDisplay, x.XDefaultScreen(gDisplay));
    x.XSendEvent(gDisplay, root, False, SubstructureRedirectMask | SubstructureNotifyMask, &e);
}

void sizeHints(Window* w) {
    Lib& x = lib();
    XSizeHints* h = x.XAllocSizeHints();
    if (!h) return;
    h->flags = PMinSize | PMaxSize | PPosition | USPosition;  // the place show() picked, kept by the window manager
    h->x = w->x;
    h->y = w->y;
    h->min_width = w->resizable ? 64 : w->width;
    h->min_height = w->resizable ? 64 : w->height;
    h->max_width = w->resizable ? 16384 : w->width;
    h->max_height = w->resizable ? 16384 : w->height;
    x.XSetWMNormalHints(gDisplay, w->xid, h);
    x.XFree(h);
}

void writePlaces() {
    if (gSaveTimer) runloop::removeTimer(gSaveTimer);
    gSaveTimer = 0;
    if (gPlacesFile.empty()) return;
    nlohmann::json j = nlohmann::json::object();
    for (const auto& [title, at] : gPlaces) j[title] = {at.first, at.second};
    const std::string tmp = gPlacesFile + ".tmp";
    {
        std::ofstream out(tmp, std::ios::trunc);
        if (!out) return;
        out << j.dump(1);
        if (!out) return;
    }
    std::rename(tmp.c_str(), gPlacesFile.c_str());
}

// The window's frame (title bar and edges included) on the screen: where the window manager puts it back on a move.
bool framePlace(Window* w, int& fx, int& fy) {
    Lib& x = lib();
    const ::Window root = x.XRootWindow(gDisplay, x.XDefaultScreen(gDisplay));
    ::Window child = 0;
    if (!x.XTranslateCoordinates(gDisplay, w->xid, root, 0, 0, &fx, &fy, &child)) return false;
    Atom type = 0;
    int format = 0;
    unsigned long n = 0, after = 0;
    unsigned char* data = nullptr;
    if (x.XGetWindowProperty(gDisplay, w->xid, gAtoms.netFrame, 0, 4, False, XA_CARDINAL, &type, &format, &n, &after, &data) ==
            Success &&
        data) {
        if (format == 32 && n == 4) {  // left, right, top, bottom
            const long* e = reinterpret_cast<const long*>(data);
            fx -= int(e[0]);
            fy -= int(e[2]);
        }
        x.XFree(data);
    }
    return true;
}

// The person moved it (or the window manager placed it): remembered by its title, written half a second later.
void remember(Window* w) {
    if (gPlacesFile.empty()) return;
    int fx = 0, fy = 0;
    if (!framePlace(w, fx, fy)) return;
    auto& at = gPlaces[w->title];
    if (at == std::make_pair(fx, fy)) return;
    at = {fx, fy};
    if (!gSaveTimer) gSaveTimer = runloop::addTimer(500, [] { writePlaces(); });
}

// Togeda's keys (handBack) and Ctrl+W on the window. The grab sits on the top window, so a key comes here while the
// plug-in's own window inside it has the keyboard. A grab names its modifiers exactly: once more for each of Caps
// Lock and Num Lock on.
void grabKeys(Window* w) {
    Lib& x = lib();
    x.XUngrabKey(gDisplay, AnyKey, AnyModifier, w->xid);
    std::vector<x11keys::Key> keys = gKeys;
    for (const auto& k : x11keys::keysOf("Mod+W")) keys.push_back(k);
    for (const auto& k : keys)
        for (unsigned locks : {0u, unsigned(x11keys::kLock), unsigned(x11keys::kMod2), unsigned(x11keys::kLock | x11keys::kMod2)})
            x.XGrabKey(gDisplay, int(k.code), k.mods | locks, w->xid, False, GrabModeAsync, GrabModeAsync);
}

void destroy(Window* w) {
    if (gSaveTimer) writePlaces();  // a move half a second ago, before the helper may end
    gWindows.erase(w->xid);
    lib().XDestroyWindow(gDisplay, w->xid);
    lib().XFlush(gDisplay);
    delete w;
}

// Closed as a person would (the window manager's close, Ctrl+W): the editor lets go of the window first.
void personCloses(Window* w) {
    if (w->closing) return;
    w->closing = true;
    auto onClose = std::move(w->onClose);
    if (onClose) onClose();
    destroy(w);
}

void readEvents() {
    Lib& x = lib();
    while (gDisplay && x.XPending(gDisplay) > 0) {
        XEvent e;
        x.XNextEvent(gDisplay, &e);
        auto it = gWindows.find(e.xany.window);
        if (it == gWindows.end()) continue;
        Window* w = it->second;
        if (e.type == ClientMessage && Atom(e.xclient.message_type) == gAtoms.protocols &&
            Atom(e.xclient.data.l[0]) == gAtoms.deleteWindow) {
            personCloses(w);
        } else if (e.type == KeyPress && !w->closing) {
            const unsigned code = e.xkey.keycode, state = e.xkey.state & x11keys::kCombo;
            const std::string combo = x11keys::comboOf(code, state);
            if (combo == "Mod+W") {  // as Cmd+W on a Mac: the plug-in window closes, not Togeda's tab
                personCloses(w);
                continue;
            }
            const bool repeat = !w->held.insert(code).second;
            if (!combo.empty() && gKeyOut) gKeyOut(combo, repeat);
        } else if (e.type == KeyRelease) {
            w->held.erase(e.xkey.keycode);
        } else if (e.type == MapNotify) {
            w->seen = true;
        } else if (e.type == UnmapNotify) {
            w->held.clear();
        } else if (e.type == ConfigureNotify && !w->closing) {
            if (w->seen) remember(w);
            int width = e.xconfigure.width, height = e.xconfigure.height;
            if (width == w->width && height == w->height) continue;
            w->width = width;
            w->height = height;
            if (!w->resizable || !w->onResize) continue;
            w->onResize(width, height);
            if (width != w->width || height != w->height) {  // the plug-in wanted another size
                w->width = width;
                w->height = height;
                x.XResizeWindow(gDisplay, w->xid, unsigned(width), unsigned(height));
            }
        }
    }
    if (gDisplay) x.XFlush(gDisplay);
}

}  // namespace

void prepare() {
    if (lib().ok) lib().XInitThreads();
}

bool available() { return runloop::onLoopThread() && connect(); }

Window* open(const std::string& title, int width, int height, bool resizable, std::function<void()> onClose,
             std::function<void(int&, int&)> onResize) {
    if (!available()) return nullptr;
    Lib& x = lib();
    width = std::max(width, 1);
    height = std::max(height, 1);
    const int screen = x.XDefaultScreen(gDisplay);
    const ::Window root = x.XRootWindow(gDisplay, screen);
    auto* w = new Window();
    w->title = title;
    w->resizable = resizable;
    w->width = width;
    w->height = height;
    w->onClose = std::move(onClose);
    w->onResize = std::move(onResize);
    w->xid = x.XCreateSimpleWindow(gDisplay, root, 0, 0, unsigned(width), unsigned(height), 0, x.XBlackPixel(gDisplay, screen),
                                   x.XBlackPixel(gDisplay, screen));
    if (!w->xid) {
        delete w;
        return nullptr;
    }
    gWindows[w->xid] = w;
    x.XSelectInput(gDisplay, w->xid, StructureNotifyMask);
    x.XSetWMProtocols(gDisplay, w->xid, &gAtoms.deleteWindow, 1);
    x.XStoreName(gDisplay, w->xid, title.c_str());
    x.XChangeProperty(gDisplay, w->xid, gAtoms.netName, gAtoms.utf8, 8, PropModeReplace,
                      reinterpret_cast<const unsigned char*>(title.data()), int(title.size()));
    const long pid = long(getpid());
    x.XChangeProperty(gDisplay, w->xid, gAtoms.netPid, XA_CARDINAL, 32, PropModeReplace,
                      reinterpret_cast<const unsigned char*>(&pid), 1);
    x.XChangeProperty(gDisplay, w->xid, gAtoms.netType, XA_ATOM, 32, PropModeReplace,
                      reinterpret_cast<const unsigned char*>(&gAtoms.typeNormal), 1);
    if (XClassHint* c = x.XAllocClassHint()) {
        char name[] = "togeda-plugins", cls[] = "Togeda";
        c->res_name = name;
        c->res_class = cls;
        x.XSetClassHint(gDisplay, w->xid, c);
        x.XFree(c);
    }
    sizeHints(w);
    applyAbove(w);
    grabKeys(w);
    x.XFlush(gDisplay);
    return w;
}

unsigned long id(Window* w) { return w ? w->xid : 0; }

void show(Window* w) {
    if (!w || !gDisplay) return;
    Lib& x = lib();
    // Where it was last time (by title, "Bass · Pro-Q 3") while that is still on the screen; otherwise in the middle
    // of the screen, a little below and right of the plug-in windows already open (Front.h's placePluginWindow).
    const int screen = x.XDefaultScreen(gDisplay);
    const int sw = x.XDisplayWidth(gDisplay, screen), sh = x.XDisplayHeight(gDisplay, screen);
    const auto saved = gPlaces.find(w->title);
    if (saved != gPlaces.end() && saved->second.first + 40 >= 0 && saved->second.first + 40 < sw &&
        saved->second.second >= 0 && saved->second.second + 10 < sh) {
        w->x = saved->second.first;
        w->y = saved->second.second;
    } else {
        int open = 0;
        for (const auto& [id, o] : gWindows)
            if (o != w && o->mapped) ++open;
        w->x = std::clamp(sw / 2 - w->width / 2 + 24 * open, 0, std::max(0, sw - w->width));
        w->y = std::clamp(sh / 2 - w->height / 2 + 24 * open, 0, std::max(0, sh - w->height));
    }
    sizeHints(w);
    x.XMoveWindow(gDisplay, w->xid, w->x, w->y);
    w->mapped = true;
    if (gShown) {
        x.XMapRaised(gDisplay, w->xid);
        activate(w);
    }
    x.XFlush(gDisplay);
}

void resize(Window* w, int width, int height) {
    if (!w || !gDisplay || width <= 0 || height <= 0) return;
    if (width == w->width && height == w->height) return;
    w->width = width;
    w->height = height;
    if (!w->resizable) sizeHints(w);  // a fixed window keeps its new size fixed
    lib().XResizeWindow(gDisplay, w->xid, unsigned(width), unsigned(height));
    lib().XFlush(gDisplay);
}

void focus(Window* w) {
    if (!w || !gDisplay) return;
    if (!gShown) return;  // Togeda isn't in front: it shows with the rest
    lib().XMapRaised(gDisplay, w->xid);
    activate(w);
    lib().XFlush(gDisplay);
}

void close(Window* w) {
    if (!w || w->closing) return;
    w->closing = true;
    destroy(w);
}

void rememberIn(const std::string& file) {
    gPlacesFile = file;
    gPlaces.clear();
    std::ifstream in(file);
    if (!in) return;
    const nlohmann::json j = nlohmann::json::parse(in, nullptr, false);
    if (!j.is_object()) return;
    for (const auto& [title, at] : j.items())
        if (at.is_array() && at.size() == 2 && at[0].is_number_integer() && at[1].is_number_integer())
            gPlaces[title] = {at[0].get<int>(), at[1].get<int>()};
}

void handBack(const std::vector<std::string>& combos, std::function<void(const std::string& combo, bool repeat)> key) {
    gKeyOut = std::move(key);
    gKeys.clear();
    for (const auto& c : combos)
        for (const auto& k : x11keys::keysOf(c)) gKeys.push_back(k);
    if (!gDisplay) return;
    for (const auto& [id, w] : gWindows) grabKeys(w);
    lib().XFlush(gDisplay);
}

void setAbove(bool on) {
    if (gAbove == on) return;
    gAbove = on;
    if (!gDisplay) return;
    for (const auto& [id, w] : gWindows) applyAbove(w);
    lib().XFlush(gDisplay);
}

void setShown(bool on) {
    if (gShown == on) return;
    gShown = on;
    if (!gDisplay) return;
    for (const auto& [id, w] : gWindows) {
        if (!w->mapped) continue;
        if (on) lib().XMapWindow(gDisplay, w->xid);  // back without taking the keyboard from Togeda
        else lib().XUnmapWindow(gDisplay, w->xid);
    }
    lib().XFlush(gDisplay);
}

}  // namespace bridge::x11
