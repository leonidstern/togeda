// togeda-plugins (Linux): plug-ins in their own process (plugin_host/RemoteHost.h), the twin of PluginHelper.mm. A
// crash in a plug-in ends this process only; the Togeda window and the project go on, and the plug-in's card says
// "Stopped working · Reload". Its main thread is the run loop (RunLoopLinux.h) that plug-in windows need: X11
// windows (WindowX11.h), through XWayland under Wayland. VST3 and CLAP; Audio Units are Mac only.
#include "HostFor.h"
#include "RemoteHost.h"
#include "RunLoopLinux.h"
#include "WindowX11.h"

using namespace bridge;

int main(int argc, const char* argv[]) {
    x11::prepare();  // before any plug-in loads
    int rc = 1;
    HelperHooks hooks;
    hooks.makeHost = [](const std::string& format, const fs::path& dataDir) { return makeHostFor(format, dataDir, runloop::post); };
    hooks.post = runloop::post;
    hooks.onMain = runloop::onLoopThread;
    hooks.runMain = [](const std::function<void(std::function<void()>)>& setQuit) {
        // Every instance is gone by now (RemoteHost's reader stops them first).
        setQuit([] { std::exit(0); });
        runloop::run();
    };
    hooks.setting = [](const std::string& name, bool on) {  // the run loop's thread (handle runs there)
        if (name == "shown") x11::setShown(on);              // Togeda in front or not
        if (name == "front") x11::setAbove(on);              // Keep plug-in windows in front
    };
    // Togeda's keys from plug-in windows (Front.h's handBackKeys on a Mac), and where each window was last.
    hooks.keys = [](const std::vector<std::string>& combos) { x11::handBack(combos, pluginHelperKey); };
    if (argc >= 4) x11::rememberIn((fs::u8path(argv[3]) / "plugin-windows.json").string());
    if (!runPluginHelper(argc, argv, rc, hooks)) return 2;  // only ever started by the app
    return rc;
}
