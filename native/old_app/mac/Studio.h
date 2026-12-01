// The Togeda window (Leo 2026-11-08): Togeda itself in a window of Togeda
// Bridge, on Apple's web view, so the main DAW works with no browser and no
// network. The page is the web build inside the app, served by AppServer
// (old_app/core/AppServer.h) from http://127.0.0.1:47801; web/src/app.ts is its side.
#pragma once

#import <AppKit/AppKit.h>

@class WKWebView, WKWebsiteDataStore;

// Test mode (TestControl.mm: local builds started with DAW_TEST_CONTROL): what
// the test driver changes in the window. nil in every other run.
@interface TBStudioTest : NSObject
@property(copy) NSArray<NSString*>* scripts;   // run at document start after Togeda's own (page.addInitScript)
@property int bridgePort;                      // the page's Bridge port, when not 47800
@property(strong) WKWebsiteDataStore* store;   // this run's storage, not the person's
@property(copy) NSString* downloads;           // exports land here without a save sheet
// Every page message goes here first; YES = handled (stubs: sign-in, updates).
@property(copy) BOOL (^message)(NSDictionary* msg, void (^reply)(NSDictionary* r));
// The page's file input asks for files: the driver answers (page "filechooser").
@property(copy) void (^openPanel)(BOOL multiple, BOOL dirs, void (^done)(NSArray<NSURL*>* urls));
@property(copy) void (^downloaded)(NSString* path);
@end
extern TBStudioTest* gStudioTest;

@protocol TBStudioHost <NSObject>
- (void)studioCheckForUpdates;
- (void)studioInstallUpdate;
// The version of an update that's downloaded and waits, or nil.
- (NSString*)studioPendingUpdate;
- (void)studioDidClose;
// The page's menus for the Mac's menu bar (web/src/app.ts setMenus), and whether a text field there has the keyboard.
- (void)studioMenus:(NSArray*)menus;
- (void)studioEditing:(BOOL)on;
// The page's keys for the app (web/src/arrange/appKeys.ts): its key map ([combo, command id] pairs) and what it
// needs for itself now ({free: Play's keys it leaves to the app, take, cue: where Play starts}).
- (void)studioKeyMap:(NSArray*)keys;
- (void)studioKeyState:(NSDictionary*)state;
// The song open in the window now (its folder under ~/Music/Togeda), or nil:
// exports offer its Bounced Files.
- (NSString*)studioSongFolder;
// Files the person picked in the window's open panel (Bridge::picked).
- (void)studioPicked:(NSArray<NSURL*>*)urls;
// What the window used to keep in the web view's storage, kept by the app (services/AppState.h, web/src/appState.ts):
// the whole object as JSON (nil: none), and a page's change (value nil removes the key) or its first launch's copy
// of its old storage (merge). The app tells its socket's window connections (the native editor) itself.
- (NSString*)studioAppState;
- (void)studioAppStateSet:(NSString*)key value:(NSString*)value;
- (void)studioAppStateMerge:(NSDictionary<NSString*, NSString*>*)values;
// The page's offline store (services/KeptStore.h): a key's JSON (nil: none), set (nil or "" removes), every key and value
// that starts with a prefix.
- (NSString*)studioKeptGet:(NSString*)key;
- (BOOL)studioKeptPut:(NSString*)key value:(NSString*)value;
- (NSArray<NSArray<NSString*>*>*)studioKeptList:(NSString*)prefix;
// Sign-in on the web (services/SignIn.h): {supabase, key, landing}; done once with nil (signed in) or why not ("canceled").
- (void)studioSignIn:(NSDictionary<NSString*, NSString*>*)site done:(void (^)(NSString* error))done;
@end

@interface TBStudio : NSObject
- (instancetype)initWithURL:(NSURL*)url pairingId:(NSString*)pid token:(NSString*)token host:(id<TBStudioHost>)host;
- (void)show;
// The window and its front tab's page made now, not shown: the page loads while the launch goes on, so it's
// ready when show comes. Like a closed window until then.
- (void)prepare;
@property(readonly) BOOL open;
@property(readonly) NSWindow* window;    // nil until shown or prepared (tests)
@property(readonly) WKWebView* webView;  // nil until shown or prepared (tests)
// Test mode: the user scripts again, with gStudioTest.scripts (next load).
- (void)reloadScripts;
@property(readonly) BOOL key;  // the Togeda window is the key window
// Every edit on disk (the page's flush), then done; at most a few seconds.
- (void)flushThen:(void (^)(void))done;
// What quitting or an update's restart would cut off on the page ("An export", "Playback").
- (void)busyThen:(void (^)(NSArray<NSString*>*))done;
// Runs one of the page's menu commands (its id from studioMenus).
- (void)runCommand:(NSString*)commandId;
// Loads the page again (a newer Togeda is being served).
- (void)reloadPage;
// A browser's Open in Togeda (togeda-bridge://open/p/<id>): that page of the window ("/p/<id>"), the open project saved first.
- (void)openPath:(NSString*)path;
// Tells the page that an update is downloaded (its bar shows Restart).
- (void)updateReady:(NSString*)version;
// An event for the front tab's page (web/src/app.ts AppEvent): Play or Stop the app did, App Shortcuts' keys.
- (void)appEvent:(NSDictionary*)event;
// The app's state changed (services/AppState.h): every awake page but `except` hears it (value nil: removed).
- (void)appStateChanged:(NSString*)key value:(NSString*)value except:(WKWebView*)except;
// Project tabs (Leo 2026-11-30): each its own page; the page draws the tab row.
@property(readonly) BOOL pageTabs;  // the page draws the tab row (an older web build doesn't)
@property(readonly) BOOL canReopenTab;
@property(readonly) NSUInteger tabCount;
- (void)closeFrontTab;
- (void)reopenClosedTab;
- (void)selectTabBy:(NSInteger)step;  // Show Next (1) or Previous (-1) Tab
- (void)selectTabAt:(NSInteger)index;
@end
