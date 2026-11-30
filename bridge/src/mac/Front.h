// Plug-in windows: where they open, whether they float, and bringing one to
// the front over Safari or Chrome. On macOS 14 and later an app asking to be
// active while another one is may be refused (cooperative activation), so the
// window is also ordered front regardless.
#pragma once
#import <AppKit/AppKit.h>

#include <atomic>
#include <string>
#include <vector>

#include "Keys.h"
#include "RemoteHost.h"

namespace bridge {

// Settings > Keep plug-in windows in front (Bridge::pluginWindowsInFront),
// set by the app. On: plug-in windows float above the browser, as plug-in
// windows float above the arrangement in Live.
inline std::atomic<bool> gPluginWindowsInFront{true};
inline NSString* const kPluginWindowId = @"togeda.plugin";

inline void levelPluginWindow(NSWindow* window) {
    window.level = gPluginWindowsInFront ? NSFloatingWindowLevel : NSNormalWindowLevel;
}

// Plug-in windows show only while Togeda is the app in front (or the browser
// whose page uses them), as in Logic and Live: switching to another app hides
// them and coming back brings them back where they were. The app decides
// (App.mm showPluginWindowsForFront) and tells its plug-in helpers
// ("shown"); each process hides and shows its own windows. Main thread.
inline NSHashTable<NSWindow*>* pluginWindowsHidden() {
    static NSHashTable<NSWindow*>* hidden = [NSHashTable weakObjectsHashTable];
    return hidden;
}
inline bool gPluginWindowsShown = true;

inline void showPluginWindows(bool on) {
    if (gPluginWindowsShown == on) return;
    gPluginWindowsShown = on;
    NSHashTable<NSWindow*>* hidden = pluginWindowsHidden();
    if (!on) {
        for (NSWindow* w in NSApp.windows)
            if (w.visible && !w.miniaturized && [w.identifier isEqualToString:kPluginWindowId]) {
                [hidden addObject:w];
                [w orderOut:nil];
            }
        return;
    }
    // Back in the order they had, without taking the keyboard from Togeda.
    for (NSWindow* w in hidden.allObjects) [w orderFrontRegardless];
    [hidden removeAllObjects];
}

// Togeda's keys in a helper's plug-in windows (Leo 2026-11-30, as in Logic and Live): the ones the app asked
// for (setPluginHelperKeys, RemoteHost.h) go back to it while no text field there has the keyboard. Main thread.
inline NSSet<NSString*>* gHandBackKeys = nil;
inline void handBackKeys(const std::vector<std::string>& combos) {
    NSMutableSet* set = [NSMutableSet new];
    for (const auto& c : combos) [set addObject:[NSString stringWithUTF8String:c.c_str()]];
    gHandBackKeys = set;
}

// Cmd+W closes the plug-in window that has the keyboard. The app's own
// windows get it from File › Close Window; a plug-in helper has no menu bar,
// so it watches for the key itself. Esc stays the plug-in's (its own menus
// and fields use it). In a helper, Togeda's keys go back to the app (handBackKeys).
inline void closePluginWindowsOnCmdW() {
    [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown
                                          handler:^NSEvent*(NSEvent* e) {
                                            const NSEventModifierFlags mods = e.modifierFlags & NSEventModifierFlagDeviceIndependentFlagsMask &
                                                                              (NSEventModifierFlagCommand | NSEventModifierFlagOption |
                                                                               NSEventModifierFlagControl | NSEventModifierFlagShift);
                                            NSWindow* w = e.window ?: NSApp.keyWindow;
                                            // The helper is in front with no window holding the keyboard
                                            // (just shown again): the front plug-in window.
                                            if (!w)
                                                for (NSWindow* o in NSApp.orderedWindows)
                                                    if (o.visible && [o.identifier isEqualToString:kPluginWindowId]) {
                                                        w = o;
                                                        break;
                                                    }
                                            if (mods == NSEventModifierFlagCommand && [e.charactersIgnoringModifiers isEqualToString:@"w"] &&
                                                [w.identifier isEqualToString:kPluginWindowId]) {
                                                [w performClose:nil];
                                                return nil;
                                            }
                                            NSString* combo = gHandBackKeys.count ? comboOf(e) : nil;
                                            if (combo && [gHandBackKeys containsObject:combo] && [w.identifier isEqualToString:kPluginWindowId] &&
                                                ![w.firstResponder isKindOfClass:NSText.class]) {
                                                pluginHelperKey(combo.UTF8String, e.ARepeat);
                                                return nil;
                                            }
                                            return e;
                                          }];
}

// Before a plug-in window is first shown: it opens where it was last time
// (by title, "Bass · Pro-Q 3"), otherwise on the screen with the pointer,
// a little below and right of the plug-in windows already open.
inline void placePluginWindow(NSWindow* window, const std::string& title) {
    window.identifier = kPluginWindowId;
    levelPluginWindow(window);
    NSString* key = [@"PluginWindowOrigin " stringByAppendingString:[NSString stringWithUTF8String:title.c_str()] ?: @""];
    NSString* saved = [NSUserDefaults.standardUserDefaults stringForKey:key];
    NSPoint origin = saved ? NSPointFromString(saved) : NSZeroPoint;
    BOOL onScreen = NO;
    for (NSScreen* s in NSScreen.screens)
        if (saved && NSPointInRect(NSMakePoint(origin.x + 40, origin.y + window.frame.size.height - 10), s.visibleFrame))
            onScreen = YES;
    if (onScreen) {
        [window setFrameOrigin:origin];
    } else {
        NSScreen* screen = NSScreen.mainScreen;
        for (NSScreen* s in NSScreen.screens)
            if (NSPointInRect(NSEvent.mouseLocation, s.frame)) screen = s;
        int open = 0;
        for (NSWindow* w in NSApp.windows)
            if (w != window && w.visible && [w.identifier isEqualToString:kPluginWindowId]) ++open;
        const NSRect vf = screen.visibleFrame;
        const NSSize size = window.frame.size;
        CGFloat x = NSMidX(vf) - size.width / 2 + 24 * open, y = NSMidY(vf) - size.height / 2 - 24 * open;
        x = MAX(NSMinX(vf), MIN(x, NSMaxX(vf) - size.width));
        y = MAX(NSMinY(vf), MIN(y, NSMaxY(vf) - size.height));
        [window setFrameOrigin:NSMakePoint(x, y)];
    }
    // Remember where it was moved to. The observer goes when the window closes.
    __block id moved = [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowDidMoveNotification
                    object:window
                     queue:nil
                usingBlock:^(NSNotification* n) {
                  NSWindow* w = n.object;
                  [NSUserDefaults.standardUserDefaults setObject:NSStringFromPoint(w.frame.origin) forKey:key];
                }];
    __block id closed = [NSNotificationCenter.defaultCenter
        addObserverForName:NSWindowWillCloseNotification
                    object:window
                     queue:nil
                usingBlock:^(NSNotification*) {
                  [NSNotificationCenter.defaultCenter removeObserver:moved];
                  [NSNotificationCenter.defaultCenter removeObserver:closed];
                }];
}

inline void bringToFront(NSWindow* window) {
    [pluginWindowsHidden() removeObject:window];
    if (window.miniaturized) [window deminiaturize:nil];
    [window orderFrontRegardless];
    [window makeKeyWindow];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

}  // namespace bridge
