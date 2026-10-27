// A plug-in window to the front, over Safari or Chrome too: on macOS 14 and
// later an app asking to be active while another one is may be refused
// (cooperative activation), so the window is also ordered front regardless.
#pragma once
#import <AppKit/AppKit.h>

namespace bridge {

inline void bringToFront(NSWindow* window) {
    if (window.miniaturized) [window deminiaturize:nil];
    [window orderFrontRegardless];
    [window makeKeyWindow];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

}  // namespace bridge
