// What every good Mac app does, for the Togeda app (Leo 2026-11-08, "apply
// best practices"): recent songs in File › Open Recent and the Dock menu,
// an About panel with what's inside and its licences, the window's place
// remembered per screen setup, asking before Quit or an update restart cuts
// off playback, recording or an export, and a hang watchdog. Kept apart from
// App.mm so the app delegate only calls in.
#pragma once

#import <AppKit/AppKit.h>

@interface TBAppBasics : NSObject <NSMenuDelegate>
+ (instancetype)shared;

// ---- Recent songs (NSDocumentController's list, so Finder and the Dock see it too)
// A song file opened (double-click, Open…, a drop on the Dock icon).
+ (void)noteSong:(NSString*)path;
// A song's folder in ~/Music/Togeda: its .togeda, when there is one.
+ (void)noteSongFolder:(NSString*)folder;
// File › Open Recent: filled each time it opens; choosing one sends `action`
// to `target` with the path as the item's representedObject.
- (NSMenuItem*)openRecentItemWithTarget:(id)target action:(SEL)action;
// The Dock icon's menu: the recent songs, then `extra` items.
- (NSMenu*)dockMenuWithTarget:(id)target action:(SEL)action extra:(NSArray<NSMenuItem*>*)extra;

// ---- About Togeda: version and build come from the bundle; this is the rest.
+ (NSAttributedString*)aboutCredits;

// ---- The window's frame is remembered per screen setup (a laptop alone, with a monitor...).
+ (NSString*)windowAutosaveName;

// ---- Before Quit or an update's restart: `busy` from the page (app.ts busy()),
// and `uploads`, files the app still has to upload (they go on next time).
// Nothing: `go` at once. Else an alert naming what would stop or pause.
+ (void)confirmStopping:(NSArray<NSString*>*)busy
                uploads:(int)uploads
                  title:(NSString*)title
                     ok:(NSString*)ok
                 cancel:(NSString*)cancel
                 window:(NSWindow*)window
                   then:(void (^)(BOOL go))go;

// ---- Hang watchdog: a heartbeat from the main thread and from the audio
// output; either one silent for more than `seconds` writes a line to
// <dataDir>/hangs.log (kept under 64 KB), for Send Feedback to attach later.
// The audio output's heartbeat is core/AudioPriority.h's beat().
+ (void)startWatchdogIn:(NSString*)dataDir seconds:(double)seconds;
@end
