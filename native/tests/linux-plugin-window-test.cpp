// Linux plug-in windows end to end (local, not in CI: it needs an X server, Xvfb will do, and plug-ins installed):
// every VST3 and CLAP plug-in on the computer is scanned through togeda-helper, made in togeda-plugins as the app
// makes them, and its editor opened in an X11 window there. Each window is found by its title, photographed
// (ImageMagick's import) and checked to show something; the first of each format is closed as a person would
// (WM_DELETE_WINDOW, which must reach the plug-in object as "editor closed"), the rest by Togeda. The first of each
// format also hands Togeda's keys back while the plug-in's own window has the keyboard (Space, Ctrl+S, not A), closes
// on Ctrl+W, and opens again where it was moved to.
//
//   DISPLAY=:99 linux-plugin-window-test <togeda-plugins> <folder for the pictures> [limit per format]
#include <X11/Xlib.h>
#include <unistd.h>

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <future>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "HostFor.h"
#include "RemoteHost.h"
#include "RunLoopLinux.h"
#include "Scan.h"

using namespace bridge;

namespace {

int bad = 0;
void expect(bool ok, const std::string& what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what.c_str());
    std::fflush(stdout);
    if (!ok) bad++;
}

std::string run(const std::string& cmd) {
    std::string out;
    if (FILE* p = popen(cmd.c_str(), "r")) {
        char buf[256];
        while (std::fgets(buf, sizeof buf, p)) out += buf;
        pclose(p);
    }
    while (!out.empty() && (out.back() == '\n' || out.back() == ' ')) out.pop_back();
    return out;
}

std::string quoted(const std::string& s) {
    std::string o = "'";
    for (char c : s) o += c == '\'' ? std::string("'\\''") : std::string(1, c);
    return o + "'";
}

// The window with this exact title, after waiting up to `ms` for it (0 when none).
unsigned long findWindow(const std::string& title, int ms) {
    for (int waited = 0; waited <= ms; waited += 100) {
        std::string re;
        for (char c : title) {
            if (std::strchr(".^$*+?()[]{}|\\", c)) re += '\\';
            re += c;
        }
        const std::string id = run("xdotool search --onlyvisible --name " + quoted("^" + re + "$") + " 2>/dev/null | head -1");
        if (!id.empty()) return std::stoul(id);
        std::this_thread::sleep_for(std::chrono::milliseconds(100));
    }
    return 0;
}

// As a window manager's close button: WM_DELETE_WINDOW to the window.
void closeAsPerson(unsigned long xid) {
    Display* d = XOpenDisplay(nullptr);
    if (!d) return;
    XEvent e{};
    e.xclient.type = ClientMessage;
    e.xclient.window = xid;
    e.xclient.message_type = XInternAtom(d, "WM_PROTOCOLS", False);
    e.xclient.format = 32;
    e.xclient.data.l[0] = long(XInternAtom(d, "WM_DELETE_WINDOW", False));
    XSendEvent(d, xid, False, NoEventMask, &e);
    XFlush(d);
    XCloseDisplay(d);
}

// The plug-in's own window inside ours (the editor embeds there), else ours.
unsigned long innerWindow(unsigned long xid) {
    Display* d = XOpenDisplay(nullptr);
    if (!d) return xid;
    ::Window root = 0, parent = 0, *kids = nullptr;
    unsigned n = 0;
    unsigned long inner = xid;
    if (XQueryTree(d, xid, &root, &parent, &kids, &n) && n > 0) inner = kids[n - 1];
    if (kids) XFree(kids);
    XCloseDisplay(d);
    return inner;
}

// "x,y" of a window's inside on the screen.
std::string position(unsigned long xid) {
    return run("xdotool getwindowgeometry " + std::to_string(xid) + " 2>/dev/null | sed -n 's/.*Position: \\([0-9]*,[0-9]*\\).*/\\1/p'");
}

std::mutex gKeysMutex;
std::vector<std::string> gKeysHeard;
std::vector<std::string> keysHeard(int waitMs) {
    std::this_thread::sleep_for(std::chrono::milliseconds(waitMs));
    std::lock_guard<std::mutex> l(gKeysMutex);
    auto out = gKeysHeard;
    gKeysHeard.clear();
    return out;
}

void testFormat(const std::string& format, const std::string& helper, const fs::path& data, const fs::path& pics, int limit) {
    auto inner = makeHostFor(format, data, runloop::post);
    if (!inner) return expect(false, format + " host");
    auto host = makeRemoteHost(std::move(inner), helper, data);
    std::atomic<bool> cancel{false};
    const auto plugins = host->list(cancel);
    expect(!plugins.empty(), format + ": " + std::to_string(plugins.size()) + " plug-ins scanned through " + scanHelperPath());
    int n = 0;
    for (const auto& d : plugins) {
        if (limit > 0 && n >= limit) break;
        if (const char* only = std::getenv("TEST_ONLY"); only && d.name.find(only) == std::string::npos) continue;
        if (const char* skip = std::getenv("TEST_SKIP"); skip && d.name.find(skip) != std::string::npos) continue;
        std::promise<std::unique_ptr<Plugin>> made;
        host->create(d.id, 48000, 512, [&](std::unique_ptr<Plugin> p, std::string e) {
            if (!p) std::printf("     %s %s doesn't load: %s\n", format.c_str(), d.name.c_str(), e.c_str());
            made.set_value(std::move(p));
        });
        auto p = made.get_future().get();
        if (!p) continue;  // one the host can't play (a mono plug-in): no window to check
        if (!p->hasEditor()) {
            std::printf("     %s %s has no editor\n", format.c_str(), d.name.c_str());
            continue;
        }
        ++n;
        std::atomic<bool> closed{false};
        p->onEditorClosed = [&] { closed = true; };
        const std::string title = "Test - " + d.name + " - " + format;
        p->openEditor(title);
        unsigned long xid = findWindow(title, 5000);
        expect(xid != 0, format + " " + d.name + ": its window opens");
        if (!xid) continue;
        std::this_thread::sleep_for(std::chrono::milliseconds(1500));  // its first frames
        const std::string size = run("xdotool getwindowgeometry " + std::to_string(xid) + " 2>/dev/null | sed -n 's/.*Geometry: //p'");
        const fs::path pic = pics / (format + "-" + d.name + ".png");
        run("import -window " + std::to_string(xid) + " " + quoted(pic.string()) + " 2>/dev/null");
        const std::string colors = run("convert " + quoted(pic.string()) + " -format %k info: 2>/dev/null");
        expect(!colors.empty() && std::stoi(colors) > 8,
               format + " " + d.name + ": the editor draws in it (" + size + ", " + (colors.empty() ? "no" : colors) + " colors)");
        if (n == 1) {
            const std::string w = std::to_string(xid), name = format + " " + d.name;
            // Togeda's keys while the plug-in's own window has the keyboard.
            run("xdotool windowfocus --sync " + std::to_string(innerWindow(xid)) + " 2>/dev/null");
            keysHeard(200);
            run("xdotool key space");
            auto heard = keysHeard(500);
            expect(heard.size() == 1 && heard[0] == "Space", name + ": Space in its window goes to Togeda");
            run("xdotool key ctrl+s");
            heard = keysHeard(500);
            expect(heard.size() == 1 && heard[0] == "Mod+S", name + ": so does Ctrl+S (Togeda's Mod+S)");
            run("xdotool key a");
            heard = keysHeard(500);
            expect(heard.empty(), name + ": A stays the plug-in's");
            // Moved, closed by Togeda and opened again: where it was moved to (under a window manager its title bar
            // takes room: where it ended up).
            run("xdotool windowmove --sync " + w + " 123 77");
            std::this_thread::sleep_for(std::chrono::milliseconds(900));  // written half a second after the move
            const std::string moved = position(xid);
            std::ifstream places(data / "plugin-windows.json");
            const std::string kept((std::istreambuf_iterator<char>(places)), std::istreambuf_iterator<char>());
            expect(kept.find(title) != std::string::npos, name + ": its place is kept in plugin-windows.json");
            p->closeEditor();
            std::this_thread::sleep_for(std::chrono::milliseconds(300));
            p->openEditor(title);
            const unsigned long again = findWindow(title, 5000);
            const std::string at = again ? position(again) : "";
            expect(!moved.empty() && moved != "0,0" && at == moved, name + ": it opens again where it was moved to (" + at + ")");
            // Ctrl+W closes it as a person would.
            run("xdotool windowfocus --sync " + std::to_string(innerWindow(again)) + " 2>/dev/null");
            run("xdotool key ctrl+w");
            for (int i = 0; i < 50 && !closed; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(100));
            expect(closed, name + ": Ctrl+W closes its window");
            closed = false;
            p->openEditor(title);
            xid = findWindow(title, 5000);
            if (!xid) continue;
            closeAsPerson(xid);
            for (int i = 0; i < 50 && !closed; ++i) std::this_thread::sleep_for(std::chrono::milliseconds(100));
            expect(closed, format + " " + d.name + ": closing the window tells the plug-in object");
            expect(findWindow(title, 0) == 0, format + " " + d.name + ": and the window is gone");
            p->openEditor(title);
            expect(findWindow(title, 5000) != 0, format + " " + d.name + ": it opens again after that");
        }
        p->closeEditor();
        std::this_thread::sleep_for(std::chrono::milliseconds(300));
        expect(findWindow(title, 0) == 0, format + " " + d.name + ": closed by Togeda");
        p.reset();
    }
}

}  // namespace

int main(int argc, char** argv) {
    if (int rc = 0; runScanHelper(argc, argv, rc)) return rc;
    if (argc < 3) {
        std::fprintf(stderr, "usage: linux-plugin-window-test <togeda-plugins> <pictures folder> [limit per format]\n");
        return 2;
    }
    const std::string helper = argv[1];
    const fs::path pics = fs::u8path(argv[2]);
    const int limit = argc > 3 ? std::atoi(argv[3]) : 0;
    fs::create_directories(pics);
    const fs::path data = fs::temp_directory_path() / ("linux-plugin-window-test-" + std::to_string(getpid()));
    fs::create_directories(data);
    setenv("DAW_BRIDGE_SCAN_SHARED", "off", 1);
    setPluginHelperKeys({"Mod+S", "Space"});
    onPluginHelperKey([](const std::string& combo, bool) {
        std::lock_guard<std::mutex> l(gKeysMutex);
        gKeysHeard.push_back(combo);
    });
    std::thread work([&] {
        testFormat("VST3", helper, data, pics, limit);
        testFormat("CLAP", helper, data, pics, limit);
        runloop::quit();
    });
    runloop::run();  // the CLAP scan host's main-thread calls
    work.join();
    std::error_code ec;
    fs::remove_all(data, ec);
    std::printf(bad ? "%d failed\n" : "all passed\n", bad);
    return bad ? 1 : 0;
}
