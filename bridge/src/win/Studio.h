// The Togeda window on Windows (Leo 2026-11-10, "go recs" on the Windows
// spec: rec 1a): Togeda itself in a window of the Togeda app, on WebView2, the
// Chromium web view that comes with Windows 10 and 11, so the DAW works with
// no browser and no network, as the Mac app's window does (mac/Studio.h).
// The page is the web build inside the app, served by AppServer
// (core/AppServer.h) from http://127.0.0.1:47801; web/src/app.ts is its side.
//
// The window has no Windows title bar: the page draws a thin menu row on top
// that is the title bar (rec 2a): the menus, the project's name, minimize,
// maximize and close (web/src/winBar.ts). Its empty space drags the window
// (CSS app-region, WebView2's non-client regions).
//
// Projects open in tabs (Leo 2026-11-30, "tabs like in figma for projects"),
// in that menu row: each tab its own page in its own WebView2 of one
// environment; only the front one shows and plays, the two used last behind
// it keep their page and plug-ins, older ones sleep (web/src/tabBar.ts; the
// Mac's mac/Studio.mm does the same).
#pragma once

#include <windows.h>

#include <functional>
#include <memory>
#include <string>
#include <vector>

#include <nlohmann/json.hpp>

#include "Util.h"

namespace bridge {

class Studio {
public:
    struct Host {
        std::function<void()> checkUpdates, installUpdate;
        // The version of an update that's downloaded and waits, or "".
        std::function<std::string()> pendingUpdate;
        // The song open in the window now (its folder under Music\Togeda), or "": exports offer its Bounced Files.
        std::function<std::string()> songFolder;
        // File › Open… and File › Open Recent.
        std::function<void()> openDialog;
        std::function<void(const std::string& path)> openPath;
        std::function<std::vector<std::string>()> recents;
        // Someone asked to close the window (its ✕, Alt+F4, File › Close): the app decides (rec 3a).
        std::function<void()> closeAsked;
        // File › Exit: quit Togeda, even with a browser using its plug-ins.
        std::function<void()> quitAsked;
        // The window is gone (after closeNow).
        std::function<void()> closed;
        // Closing a tab would stop these ("An export"): whether to go ahead (the project's name for the question).
        std::function<bool(const std::vector<std::string>& busy, const std::string& name)> confirmCloseTab;
    };

    Studio(std::string url, std::string pairingId, std::string token, fs::path userData, Host host);
    ~Studio();
    Studio(const Studio&) = delete;
    Studio& operator=(const Studio&) = delete;

    void show();
    bool open() const;
    HWND hwnd() const { return hwnd_; }
    // Loads the page again (a newer Togeda is being served).
    void reloadPage();
    // A browser's Open in Togeda (togeda-bridge://open/p/<id>): that page ("/p/<id>"), the open project saved first.
    void openPage(const std::string& path);
    // Tells the page that an update is downloaded (its bar shows Restart).
    void updateReady(const std::string& version);
    // Runs one of the front page's menu commands (Jump List's New Project); kept until it has loaded.
    void command(const std::string& id);
    // The recent songs changed (File › Open Recent).
    void recentsChanged();
    // Every edit on disk (each tab's page flushes), then done; at most 3 seconds.
    void flushThen(std::function<void()> done);
    // What quitting or an update's restart would cut off in any tab ("An export", "Playback"); [] after 2 s.
    void busyThen(std::function<void(std::vector<std::string>)> done);
    // The browser came back from Google sign-in on togeda://auth/…
    void signInReturned(const std::string& url);
    // Closes the window now (the app said yes to closeAsked and the page flushed).
    void closeNow();

    // The WebView2 runtime is missing or too old: the reason, for a message.
    const std::string& failure() const { return failure_; }

    struct Impl;

private:
    std::unique_ptr<Impl> impl_;
    HWND hwnd_ = nullptr;
    std::string failure_;
    friend struct Impl;
};

}  // namespace bridge
