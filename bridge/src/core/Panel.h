// What the Togeda app's plug-in panel shows, worked out once from BridgeStatus
// so the Mac and Windows apps say the same thing in every state. The same
// panel is the small window and the menu-bar popover (Mac) or tray flyout
// (Windows). Browsers don't pair with the app any more (Leo 2026-11-30, B3:
// the browser is for listening), so it says the plug-ins are ready; the
// pairing code shows only while a page waits for it (a dev user's tests):
//
//   status line     a square dot and what's going on
//   hero            a message (ready, paused, can't start), the pairing code
//                   with a bar that runs down, or the paired browsers
//   buttons         at most two
//   instruction     one or two lines
//   three rows      Plug-ins, MIDI, CPU
//   footer          version or update, and buttons
//
// Every slot keeps its place in every state, so the window never jumps.
#pragma once

#include <string>
#include <vector>

#include "Bridge.h"

namespace bridge {

enum class PanelDot { Idle, Attention, Ok, Problem };

enum class PanelAction {
    CopyCode,
    NewCode,
    OpenTogeda,   // the Togeda window
    TryAgain,     // the bridge couldn't start
    ShowSkipped,  // plug-ins that didn't load
    Rescan,
    Settings,
    InstallUpdate,
    Help,
    Quit,
};

struct PanelButton {
    PanelAction action;
    std::string title;
    bool primary = false;
};

struct PanelRow {
    std::string label, value;
    bool hasLink = false;
    PanelButton link{PanelAction::Help, ""};  // shown after the value, as a link
};

enum class PanelHero { Code, Browsers, Message };

struct PanelView {
    PanelDot dot = PanelDot::Idle;
    std::string status;
    PanelHero hero = PanelHero::Code;
    std::string code;          // "108 161"
    double codeLeft = -1;      // share of the code's time left, 0..1 (-1: no bar)
    bool codeEnding = false;   // under a minute left: the bar turns yellow
    std::string codeNote;      // "New code in 0:42"
    struct Browser {
        std::string title, detail;
    };
    std::vector<Browser> browsers;  // at most two
    std::string moreBrowsers;       // "+1 more"
    std::string message;
    std::vector<PanelButton> buttons;
    std::string instruction;
    std::vector<PanelRow> rows;  // always three: Plug-ins, MIDI, CPU
    std::string footer;
    std::vector<PanelButton> footerButtons;
};

struct PanelInput {
    BridgeStatus st;
    bool mac = true;
    bool menu = false;          // the menu-bar popover or tray flyout (it has Quit), not the window
    std::string version;        // "0.1.130"
    std::string update;         // a downloaded version waiting to install
    bool installing = false;
};

PanelView makePanel(const PanelInput& in);

// A page connected without pairing yet and is waiting for the code (after a
// moment, so a paired page signing in doesn't count).
bool tabWaiting(const BridgeStatus& st);
int pairedCount(const BridgeStatus& st);

// The plug-ins that didn't load, one per line with the reason:
// "Overstayer Saturator (VST3): crashed while Togeda Bridge read it".
std::string skippedReport(const BridgeStatus& st);

// CI screenshots (DAW_BRIDGE_SNAPSHOT_STATE): a made-up status for each state
// the window can be in. False for an unknown name.
bool fakePanelState(const std::string& state, PanelInput& in);

// "studio.togeda.app" from "https://studio.togeda.app".
std::string hostOf(const std::string& origin);
// "Chrome", "Safari", "Edge", "Firefox" from a User-Agent; "" when unknown.
std::string browserOf(const std::string& userAgent);

}  // namespace bridge
