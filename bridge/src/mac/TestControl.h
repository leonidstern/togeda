// A test driver for the Togeda window (local builds only, started with
// DAW_TEST_CONTROL=<port>): a WebSocket on 127.0.0.1:<port> that drives the
// window as a person would, with real AppKit events, so tests run against
// the Mac app and not only headless Chromium (web/scripts/app/). Release
// builds (a CI run number) never open it.
//
// JSON in: {"id":1,"op":"…",…}; out: {"id":1,"ok":true,"result":…} or
// {"id":1,"ok":false,"error":"…"}, plus events {"event":"download"|"filechooser"|"message",…}.
// Ops: eval, mouse, wheel, key, text, menu, openFiles, shot, chrome, window,
// load, reload, scripts, stub, updateReady, messages, chooseFiles, quit.
#pragma once

#import <AppKit/AppKit.h>

@class TBStudio;

// Test mode: a local build started with DAW_TEST_CONTROL. Read at launch by App.mm.
bool tbTestMode();
// Headless: a test run with DAW_HEADLESS=1 (agents, togeda-agent): no Dock icon,
// no menu bar icon, never in front, its window kept off every screen.
bool tbHeadless();
// Starts the driver for this window; the app delegate takes song files (openFiles).
void tbStartTestControl(int port, TBStudio* studio, id<NSApplicationDelegate> app);
