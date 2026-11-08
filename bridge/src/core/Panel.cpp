#include "Panel.h"

#include <algorithm>
#include <cmath>
#include <cstdio>

namespace bridge {

namespace {

constexpr double kCodeLifetimeMs = 5 * 60 * 1000;  // Bridge.cpp
constexpr double kEndingMs = 60 * 1000;
const char* const kDot = " \xC2\xB7 ";  // " · "

std::string plural(int n, const char* one, const char* many) {
    return std::to_string(n) + " " + (n == 1 ? one : many);
}

std::string spacedCode(const std::string& code) {
    return code.size() == 6 ? code.substr(0, 3) + " " + code.substr(3) : code;
}

std::string browserDetail(const BridgeStatus::Client& c) {
    if (!c.tracks) return "No plug-ins in use";
    return plural(c.tracks, "track", "tracks") + kDot + plural(c.instances, "plug-in", "plug-ins");
}

}  // namespace

std::string hostOf(const std::string& origin) {
    const auto p = origin.find("://");
    return p == std::string::npos ? origin : origin.substr(p + 3);
}

// The Togeda window's own connection (Client::app) is never a browser here.
bool tabWaiting(const BridgeStatus& st) {
    return std::any_of(st.clients.begin(), st.clients.end(),
                       [](const BridgeStatus::Client& c) { return !c.app && !c.authed && c.ageMs > 1500; });
}

int pairedCount(const BridgeStatus& st) {
    return int(std::count_if(st.clients.begin(), st.clients.end(),
                             [](const BridgeStatus::Client& c) { return !c.app && c.authed; }));
}

std::string browserOf(const std::string& ua) {
    if (ua.find("Edg/") != std::string::npos) return "Edge";
    if (ua.find("Firefox/") != std::string::npos) return "Firefox";
    if (ua.find("Chrome/") != std::string::npos || ua.find("Chromium/") != std::string::npos) return "Chrome";
    if (ua.find("Safari/") != std::string::npos) return "Safari";
    return "";
}

std::string waitingBrowser(const BridgeStatus& st) {
    for (const auto& c : st.clients)
        if (!c.app && !c.authed && !c.browser.empty()) return c.browser;
    return "A browser";
}

std::string skippedReport(const BridgeStatus& st) {
    std::string out;
    for (const auto& s : st.skipped) {
        if (!out.empty()) out += "\n";
        out += s.name + " (" + s.format + "): " +
               (s.hung ? "took more than a minute to load" : "crashed while loading");
    }
    return out;
}

PanelView makePanel(const PanelInput& in) {
    const BridgeStatus& st = in.st;
    PanelView v;
    const int paired = pairedCount(st);
    // What the app is called here: one Togeda app on a Mac, Togeda Bridge on Windows.
    const std::string app = in.mac ? "Togeda" : "Togeda Bridge";
    const std::string togeda = in.mac ? "In Togeda in the browser, choose Open Togeda App, then type this code."
                                      : "In Togeda, choose Open Togeda Bridge, then type this code.";

    if (!st.listening) {
        v.dot = PanelDot::Problem;
        v.status = "Can't start";
        v.hero = PanelHero::Message;
        v.message = st.error.empty() ? app + " couldn't start." : st.error;
        v.buttons = {{PanelAction::TryAgain, "Try Again", true}, {PanelAction::Help, "Help"}};
        v.instruction = in.mac ? "Browsers can't use your plug-ins until it starts." : "Togeda can't reach Togeda Bridge until it starts.";
    } else if (st.pairingPaused) {
        v.dot = PanelDot::Problem;
        v.status = "Pairing paused";
        v.hero = PanelHero::Message;
        v.message = "Pairing stopped";
        v.buttons = {{PanelAction::NewCode, "New Code", true}};
        v.instruction = "3 wrong codes were typed. Make a new code, then type it in Togeda.";
    } else if (!paired || in.pairAnother) {
        v.instruction = togeda;
        if (tabWaiting(st)) {
            // The site that asks is named, so a code is only typed where it belongs.
            v.dot = PanelDot::Attention;
            v.status = "Togeda is waiting for this code";
            for (const auto& c : st.clients)
                if (!c.authed && !c.app) v.instruction = "Type it in Togeda at " + hostOf(c.origin) + " to connect.";
        } else if (paired) {
            v.dot = PanelDot::Ok;
            v.status = "Pair another browser";
        } else {
            v.dot = PanelDot::Idle;
            v.status = "Waiting for Togeda";
        }
        v.hero = PanelHero::Code;
        v.code = spacedCode(st.code);
        if (st.codeLeftMs >= 0) {
            v.codeLeft = std::clamp(st.codeLeftMs / kCodeLifetimeMs, 0.0, 1.0);
            if (st.codeLeftMs < kEndingMs) {
                const int s = int(std::ceil(st.codeLeftMs / 1000));
                char buf[32];
                std::snprintf(buf, sizeof buf, "New code in %d:%02d", s / 60, s % 60);
                v.codeEnding = true;
                v.codeNote = buf;
            }
        }
        v.buttons = {{PanelAction::CopyCode, "Copy Code", true}};
        v.buttons.push_back(in.pairAnother && paired ? PanelButton{PanelAction::Done, "Done"}
                                                     : PanelButton{PanelAction::NewCode, "New Code"});
    } else {
        v.dot = PanelDot::Ok;
        v.status = paired == 1 ? "Connected" : std::to_string(paired) + " browsers connected";
        v.hero = PanelHero::Browsers;
        int shown = 0;
        for (const auto& c : st.clients) {
            if (!c.authed || c.app) continue;
            if (shown++ == 2) break;
            v.browsers.push_back({(c.name.empty() ? std::string("Browser") : c.name) + kDot + hostOf(c.origin),
                                  browserDetail(c)});
        }
        if (paired > 2) v.moreBrowsers = "+" + plural(paired - 2, "more browser", "more browsers");
        v.buttons = {{PanelAction::PairAnother, "Pair Another Browser"}};
        v.instruction = in.menu ? "" : "Plug-ins keep running when this window is closed.";
    }

    // Plug-ins
    PanelRow plugins{"Plug-ins", ""};
    const int skipped = int(st.skipped.size());
    if (st.scanning) {
        plugins.value = "Scanning" + std::string("\xE2\x80\xA6 ") + std::to_string(st.plugins) + " found";
    } else if (skipped) {
        plugins.value = std::to_string(st.plugins) + " found" + kDot + std::to_string(skipped) + " didn't load";
        plugins.hasLink = true;
        plugins.link = {PanelAction::ShowSkipped, "Show"};
    } else if (!st.plugins) {
        plugins.value = "None found";
        plugins.hasLink = true;
        plugins.link = {PanelAction::Rescan, "Rescan"};
    } else {
        plugins.value = std::to_string(st.plugins) + " found";
        if (st.running) plugins.value += kDot + std::to_string(st.running) + " running";
    }
    v.rows.push_back(plugins);

    // MIDI
    // One name fits the row; Settings lists them all.
    std::string midi = st.midiOpen.empty() ? "None" : st.midiOpen.front();
    if (st.midiOpen.size() > 1) midi += " and " + std::to_string(st.midiOpen.size() - 1) + " more";
    v.rows.push_back({"MIDI", midi});

    // Safari (Mac, until set up), else CPU
    if (in.mac && st.listening && !st.certError.empty()) {
        v.rows.push_back({"Safari", "Can't connect: " + st.certError});
    } else if (in.mac && st.listening && st.tls && !in.safariTrusted) {
        PanelRow safari{"Safari", "Not set up"};
        safari.hasLink = true;
        safari.link = {PanelAction::SetUpSafari, "Set Up\xE2\x80\xA6"};
        v.rows.push_back(safari);
    } else {
        char buf[48];
        std::snprintf(buf, sizeof buf, "%.0f%% of one core", st.cpu);
        v.rows.push_back({"CPU", buf});
    }

    // Footer
    const PanelButton settings{PanelAction::Settings, "Settings\xE2\x80\xA6"};
    const PanelButton quit{PanelAction::Quit, in.mac ? "Quit" : "Exit"};
    if (in.installing) {
        v.footer = "Installing " + in.update + "\xE2\x80\xA6";
    } else if (!in.update.empty()) {
        v.footer = "Update " + in.update + " installs when no browser is connected.";
        v.footerButtons.push_back({PanelAction::InstallUpdate, "Install Now", true});
    } else {
        v.footer = "Version " + in.version;
    }
    if (in.update.empty() || in.installing) v.footerButtons.push_back(settings);
    if (in.menu) v.footerButtons.push_back(quit);
    return v;
}

bool fakePanelState(const std::string& state, PanelInput& in) {
    BridgeStatus& st = in.st;
    st = {};
    st.listening = true;
    st.tls = true;
    st.code = "108161";
    st.codeLeftMs = 3.1 * 60 * 1000;
    st.plugins = 212;
    st.cpu = 4;
    st.midiOpen = {"Launchkey Mini 37"};
    in.version = "0.1.130";
    in.safariTrusted = true;
    BridgeStatus::Client chrome;
    chrome.origin = "https://studio.togeda.app";
    chrome.name = "Chrome";
    chrome.authed = true;
    chrome.tracks = 3;
    chrome.instances = 5;
    chrome.ageMs = 60000;
    if (state == "waiting") {
        st.midiOpen.clear();
        in.safariTrusted = false;
    } else if (state == "tab") {
        BridgeStatus::Client tab;
        tab.origin = "https://studio.togeda.app";
        tab.ageMs = 4000;
        st.clients = {tab};
    } else if (state == "ending") {
        st.code = "946433";
        st.codeLeftMs = 42 * 1000;
    } else if (state == "paused") {
        st.code.clear();
        st.pairingPaused = true;
    } else if (state == "connected") {
        st.clients = {chrome};
        st.running = 5;
    } else if (state == "browsers") {
        BridgeStatus::Client safari = chrome, firefox = chrome;
        safari.name = "Safari";
        safari.tracks = 1;
        safari.instances = 2;
        firefox.name = "Firefox";
        st.clients = {chrome, safari, firefox};
        st.running = 12;
    } else if (state == "another") {
        st.clients = {chrome};
        in.pairAnother = true;
    } else if (state == "scanning") {
        st.plugins = 140;
        st.scanning = true;
        st.clients = {chrome};
    } else if (state == "skipped") {
        st.skipped = {{"Overstayer Saturator", "VST3", false}, {"Pro-R 2", "VST3", true}, {"Surge XT Effects", "CLAP", false}};
        st.clients = {chrome};
        st.running = 5;
    } else if (state == "empty") {
        st.plugins = 0;
        st.midiOpen.clear();
    } else if (state == "error") {
        st.listening = false;
        st.code.clear();
        st.error = std::string("Port 47800 is in use, maybe by a second copy of ") + (in.mac ? "the Togeda app" : "Togeda Bridge") +
                   ". Quit it, then choose Try Again.";
    } else if (state == "update") {
        st.clients = {chrome};
        st.running = 5;
        in.update = "0.1.131";
    } else {
        return false;
    }
    return true;
}

}  // namespace bridge
