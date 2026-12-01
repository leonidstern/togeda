// "Togeda Plug-ins.app" (macOS): plug-ins in their own process
// (plugin_host/RemoteHost.h), in the app's Contents/Helpers. A crash in a plug-in
// ends this process only; the Togeda window and the song go on, and the
// plug-in's card says "Stopped working · Reload".
//
// Its own app, not the scan helper: the scan helper is LSBackgroundOnly and
// can't show the plug-ins' windows. This one is LSUIElement
// (PluginHelperInfo.plist.in): no Dock icon or app switcher entry, but its
// plug-in windows open, take the keyboard and float like the app's did.
#include <pthread.h>
#import <AppKit/AppKit.h>

#include <cstdlib>
#include <sstream>

#include "ClapHost.h"
#include "Front.h"
#include "RemoteHost.h"
#include "Vst3Host.h"

namespace bridge {
std::unique_ptr<Host> makeAuHost();
}

using namespace bridge;

namespace {

void post(std::function<void()> fn) {
    auto box = std::make_shared<std::function<void()>>(std::move(fn));
    dispatch_async(dispatch_get_main_queue(), ^{
      @autoreleasepool {
          (*box)();
      }
    });
}

std::vector<std::string> dirsFrom(const char* var) {
    std::vector<std::string> dirs;
    const char* v = std::getenv(var);
    std::stringstream ss(v ? v : "");
    for (std::string d; std::getline(ss, d, ':');)
        if (!d.empty()) dirs.push_back(d);
    return dirs;
}

std::unique_ptr<Host> makeHost(const std::string& format, const fs::path& dataDir) {
    if (format == "AU") return makeAuHost();
    if (format == "VST3") return makeVst3Host(dataDir, dirsFrom("DAW_BRIDGE_VST3_PATH"));
    if (format == "CLAP") return makeClapHost(dataDir, dirsFrom("DAW_BRIDGE_CLAP_PATH"), post);
    if (format == "Test") return makeTestHost();
    return nullptr;
}

}  // namespace

int main(int argc, const char* argv[]) {
    @autoreleasepool {
        int rc = 1;
        HelperHooks hooks;
        hooks.makeHost = makeHost;
        hooks.post = post;
        hooks.onMain = [] { return pthread_main_np() != 0; };
        hooks.runMain = [](const std::function<void(std::function<void()>)>& setQuit) {
            NSApplication* app = [NSApplication sharedApplication];
            app.activationPolicy = NSApplicationActivationPolicyAccessory;
            closePluginWindowsOnCmdW();
            // Every instance is gone by now (RemoteHost's reader stops them first).
            setQuit([] { std::exit(0); });
            [app run];
        };
        hooks.setting = [](const std::string& name, bool on) {  // main thread (handle runs there)
            if (name == "shown") return showPluginWindows(on);  // Togeda in front or not
            if (name != "front") return;
            gPluginWindowsInFront = on;
            for (NSWindow* w in NSApp.windows)
                if ([w.identifier isEqualToString:kPluginWindowId]) levelPluginWindow(w);
        };
        hooks.keys = handBackKeys;  // main thread (handle runs there)
        if (!runPluginHelper(argc, argv, rc, hooks)) return 2;  // only ever started by the app
        return rc;
    }
}
