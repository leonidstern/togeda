#import "Studio.h"
#import "TestControl.h"

#import <CommonCrypto/CommonDigest.h>
#import <Security/SecRandom.h>
#import <WebKit/WebKit.h>

#import "AppBasics.h"

// What the page may ask (web/src/app.ts): signIn, open, hello, checkUpdates,
// installUpdate, appStateSet, appStateMerge. Songs in a folder go through Bridge's own socket instead
// (core/SongFolders.h, web/src/arrange/songFolder.ts). Answers go back through window.togedaApp.reply, events
// through window.togedaApp.event.

// The web view keeps the last mouse-down, so a drag that starts on the
// toolbar's empty space moves the window (the page asks: "dragWindow").
@interface TBWebView : WKWebView
@property(nonatomic, strong) NSEvent* lastDown;
// Files dropped from the Finder (rec 17): the app learns where they are, so the project's Audio Files copies them
// from there (Bridge::seenLocal); the page gets the drop as before.
@property(nonatomic, copy) void (^dropped)(NSArray<NSURL*>* urls);
@end
@implementation TBWebView
- (BOOL)performDragOperation:(id<NSDraggingInfo>)info {
    NSArray<NSURL*>* urls = [info.draggingPasteboard readObjectsForClasses:@[ NSURL.class ]
                                                                   options:@{NSPasteboardURLReadingFileURLsOnlyKey : @YES}];
    if (urls.count && _dropped) _dropped(urls);
    return [super performDragOperation:info];
}
- (void)mouseDown:(NSEvent*)e {
    _lastDown = e;
    [super mouseDown:e];
}
- (BOOL)mouseDownCanMoveWindow { return NO; }
// WebKit's own right-click menu shows only in text fields (the page draws its
// own menus everywhere else): never Reload, Back, Forward, Open in New Window,
// Download or Inspect, which would take the window away from Togeda.
- (void)willOpenMenu:(NSMenu*)menu withEvent:(NSEvent*)event {
    static NSSet* keep = [NSSet setWithArray:@[
        @"WKMenuItemIdentifierCut", @"WKMenuItemIdentifierCopy", @"WKMenuItemIdentifierPaste",
        @"WKMenuItemIdentifierSpellingMenu", @"WKMenuItemIdentifierShowHideFontsPanel",
        @"WKMenuItemIdentifierSearchWeb", @"WKMenuItemIdentifierLookUp", @"WKMenuItemIdentifierSpeechMenu",
        @"WKMenuItemIdentifierTranslate", @"WKMenuItemIdentifierShareMenu"
    ]];
    for (NSMenuItem* i in [menu.itemArray copy])
        if (!i.isSeparatorItem && ![keep containsObject:i.identifier]) [menu removeItem:i];
    // No two separators in a row, none at either end.
    BOOL last = YES;
    for (NSMenuItem* i in [menu.itemArray copy]) {
        if (i.isSeparatorItem && last) [menu removeItem:i];
        last = i.isSeparatorItem;
    }
    while (menu.numberOfItems && menu.itemArray.lastObject.isSeparatorItem) [menu removeItemAtIndex:menu.numberOfItems - 1];
    [super willOpenMenu:menu withEvent:event];
}
@end

TBStudioTest* gStudioTest = nil;
// A test run's window: macOS won't bring a background-started app forward,
// so it says it's key and main, and the page behaves as in front (focus,
// pointer moves, clipboard) while the person's own apps stay in front.
@interface TBTestWindow : NSWindow
@end
@implementation TBTestWindow
- (BOOL)isKeyWindow { return self.visible; }
- (BOOL)isMainWindow { return self.visible; }
// Headless: stays where it's put, off every screen (AppKit would pull a titled window back on).
- (NSRect)constrainFrameRect:(NSRect)r toScreen:(NSScreen*)s { return tbHeadless() ? r : [super constrainFrameRect:r toScreen:s]; }
@end
static NSMapTable<WKDownload*, NSURL*>* gTestDownloads;  // where each test download is going
// A save sheet's download: [the file the person chose, the temporary file next to it]. WebKit
// wants a destination that doesn't exist, so a chosen Replace waits until the new file is whole.
static NSMapTable<WKDownload*, NSArray<NSURL*>*>* gPendingDownloads;
@implementation TBStudioTest
@end

namespace {

// The page draws the window's top (Leo 2026-11-08, "reuse topnav for app"):
// the window's own bar is see-through, the page draws under it, and the
// three window buttons sit centered in its top row, the tab row's 32 px
// (Leo 2026-11-30, project tabs: web/src/tabBar.ts), left of the tabs.
constexpr CGFloat kBarHeight = 32, kButtonsLeft = 12;
// Tabs that keep their page and plug-ins besides the one in front (the 2 used last); older ones fall asleep.
constexpr NSUInteger kWarmTabs = 2;
constexpr NSUInteger kClosedKept = 20;  // Reopen Closed Tab goes back this far
NSString* const kTabsKey = @"TogedaTabs";
NSString* const kFrontTabKey = @"TogedaFrontTab";

NSString* json(NSDictionary* d) {
    NSData* data = [NSJSONSerialization dataWithJSONObject:d options:0 error:nil];
    return data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : @"{}";
}

// A JavaScript string literal for s (JSON of a one-item array, brackets cut off).
NSString* jsString(NSString* s) {
    NSString* a = json(@{@"s" : s ?: @""});
    return [a substringWithRange:NSMakeRange(5, a.length - 6)];
}

bool outsideScheme(NSURL* u) {
    NSString* s = u.scheme.lowercaseString;
    return [s isEqualToString:@"http"] || [s isEqualToString:@"https"] || [s isEqualToString:@"mailto"];
}

}  // namespace

// One project tab (Leo 2026-11-30, "tabs like in figma for projects"): its own
// page in its own web view, as the window was before tabs. Asleep, it has no
// page: its plug-ins and memory are free, and it opens again from its address.
@interface TBTab : NSObject
@property(copy) NSString* tabId;
@property(copy) NSString* url;      // the page's address: where it opens again
@property(copy) NSString* name;     // the project's name, as the page says
@property(copy) NSString* project;  // its id: an open project goes to its tab
@property(strong) WKWebView* web;   // nil while asleep
@property(strong) WKUserScript* recovered;  // set for the one load after its process ended
@property BOOL playing, changed;
@property(copy) NSString* color;    // who changed it since it was last in front
@property double used;              // when it was last in front
@end
@implementation TBTab
@end

@interface TBStudio () <WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate,
                        NSWindowDelegate>
@end

@implementation TBStudio {
    NSURL* _url;
    NSString* _pairingId;
    NSString* _token;
    __weak id<TBStudioHost> _host;
    NSWindow* _window;
    NSView* _content;                  // holds the front tab's web view
    NSMutableArray<TBTab*>* _tabs;     // in the tab row's order
    TBTab* _front;
    NSMutableArray<NSDictionary*>* _closed;  // {url, name, project}, newest last
    NSArray<NSString*>* _pendingOpen;        // Open in Togeda before the window was made: address, project
    dispatch_source_t _pressure;       // macOS running low on memory: tabs behind fall asleep
    // A sign-in waiting for the browser to come back (signIn): its page and request, PKCE verifier, state, Supabase.
    NSDictionary* _signIn;
    BOOL _closing;
    BOOL _pageTabs;                    // the page draws the tab row (an older web build doesn't)
}

- (instancetype)initWithURL:(NSURL*)url pairingId:(NSString*)pid token:(NSString*)token host:(id<TBStudioHost>)host {
    if ((self = [super init])) {
        _url = url;
        _pairingId = pid;
        _token = token;
        _host = host;
    }
    return self;
}

- (BOOL)open { return _window != nil && _window.visible; }
- (NSWindow*)window { return _window; }
- (WKWebView*)webView { return _front.web; }
- (BOOL)pageTabs { return _pageTabs; }
// A test run's app isn't in front (macOS won't bring it forward): its open window counts as key.
- (BOOL)key { return _window != nil && (_window.isKeyWindow || (gStudioTest && _window.visible)); }

- (NSString*)origin {
    return [NSString stringWithFormat:@"%@://%@:%@", _url.scheme, _url.host, _url.port];
}

- (void)prepare {
    if (!_window) [self build];
}

- (void)show {
    if (!_window) [self build];
    if (tbHeadless()) {
        // Headless (agents): on, but off every screen and never in front, so
        // the person's own work keeps the keyboard and the screen. The page
        // runs at full speed anyway (inactiveSchedulingPolicy below).
        NSRect all = NSZeroRect;
        for (NSScreen* sc in NSScreen.screens) all = NSUnionRect(all, sc.frame);
        [_window setFrameOrigin:NSMakePoint(NSMinX(all) - NSWidth(_window.frame) - 4000, NSMinY(all) - NSHeight(_window.frame) - 4000)];
        _window.ignoresMouseEvents = YES;  // the driver's events go to the window itself
        [_window orderBack:nil];
        return;
    }
    [_window makeKeyAndOrderFront:nil];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

- (void)build {
    _window = [[(gStudioTest ? TBTestWindow.class : NSWindow.class) alloc] initWithContentRect:NSMakeRect(0, 0, 1440, 900)
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                    NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable |
                                                    NSWindowStyleMaskFullSizeContentView
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"Togeda";
    _window.titleVisibility = NSWindowTitleHidden;
    _window.titlebarAppearsTransparent = YES;
    _window.releasedWhenClosed = NO;
    _window.delegate = self;
    _window.minSize = NSMakeSize(960, 600);
    _window.backgroundColor = [NSColor colorWithSRGBRed:0x1e / 255.0 green:0x1e / 255.0 blue:0x1e / 255.0 alpha:1];
    _window.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
    _window.tabbingMode = NSWindowTabbingModeDisallowed;  // Togeda's own tabs, in the page's tab row
    _content = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 1440, 900)];
    _window.contentView = _content;
    [_window center];
    if (!gStudioTest) [_window setFrameAutosaveName:[TBAppBasics windowAutosaveName]];  // its place per screen setup; a test run leaves the person's window where it is
    [self placeButtons];
    // The tabs open last time, the one in front awake and the rest asleep until clicked; a test run or
    // headless agents always start with one tab.
    _tabs = [NSMutableArray new];
    _closed = [NSMutableArray new];
    NSArray* saved = gStudioTest || tbHeadless() ? nil : [NSUserDefaults.standardUserDefaults arrayForKey:kTabsKey];
    for (id x in saved) {
        if (![x isKindOfClass:NSDictionary.class] || ![x[@"url"] isKindOfClass:NSString.class]) continue;
        NSURL* u = [NSURL URLWithString:x[@"url"]];
        if (!u || ![[NSString stringWithFormat:@"%@://%@:%@", u.scheme, u.host, u.port] isEqualToString:self.origin]) continue;
        TBTab* t = [self newTab:x[@"url"]];
        t.name = [x[@"name"] isKindOfClass:NSString.class] ? x[@"name"] : @"";
        t.project = [x[@"project"] isKindOfClass:NSString.class] ? x[@"project"] : @"";
        [_tabs addObject:t];
    }
    if (!_tabs.count) [_tabs addObject:[self newTab:_url.absoluteString]];
    NSInteger front = [NSUserDefaults.standardUserDefaults integerForKey:kFrontTabKey];
    [self bringToFront:_tabs[front >= 0 && front < (NSInteger)_tabs.count && saved ? front : 0]];
    if (_pendingOpen) [self openTab:_pendingOpen[0] project:_pendingOpen[1]];
    _pendingOpen = nil;
    // macOS short of memory: the tabs behind fall asleep, oldest first (all of them when it's critical).
    _pressure = dispatch_source_create(DISPATCH_SOURCE_TYPE_MEMORYPRESSURE, 0,
                                       DISPATCH_MEMORYPRESSURE_WARN | DISPATCH_MEMORYPRESSURE_CRITICAL, dispatch_get_main_queue());
    __weak TBStudio* weakSelf = self;
    dispatch_source_set_event_handler(_pressure, ^{
      TBStudio* s = weakSelf;
      if (!s || !s->_pressure) return;
      const bool critical = dispatch_source_get_data(s->_pressure) & DISPATCH_MEMORYPRESSURE_CRITICAL;
      [s sleepTabsKeeping:critical ? 0 : 1];
    });
    dispatch_resume(_pressure);
}

- (TBTab*)newTab:(NSString*)url {
    TBTab* t = [TBTab new];
    t.tabId = NSUUID.UUID.UUIDString;
    t.url = url;
    t.name = @"";
    t.project = @"";
    return t;
}

// A tab's page: a web view of its own, with its own scripts (so one tab's
// recovery flag never reaches another's load).
- (WKWebView*)makeWebView {
    WKWebViewConfiguration* cfg = [WKWebViewConfiguration new];
    cfg.websiteDataStore = gStudioTest.store ?: WKWebsiteDataStore.defaultDataStore;  // the page's songs and audio stay between launches
    cfg.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;
    cfg.applicationNameForUserAgent = @"Togeda";
    if (@available(macOS 12.3, *)) cfg.preferences.elementFullscreenEnabled = YES;  // the picture's Full Screen
    // Full speed hidden, covered or minimized: WebKit otherwise slows a page it
    // can't see (timers, the engine's feeding), and the song would drop out
    // while Togeda is behind another app (Leo 2026-11-08, "priority cpu").
    if (@available(macOS 14.0, *)) cfg.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicyNone;
    WKUserContentController* ucc = [WKUserContentController new];
    [ucc addScriptMessageHandler:self name:@"togeda"];
    [self addScripts:ucc];
    cfg.userContentController = ucc;
    TBWebView* web = [[TBWebView alloc] initWithFrame:_content.bounds configuration:cfg];
    __weak id<TBStudioHost> dropHost = _host;
    web.dropped = ^(NSArray<NSURL*>* urls) {  // files dropped on the page: the app can copy them from disk (rec 17)
      [dropHost studioPicked:urls];
    };
    web.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    web.navigationDelegate = self;
    web.UIDelegate = self;
    web.allowsMagnification = NO;
    web.allowsBackForwardNavigationGestures = NO;
    // Safari's Develop menu reaches the page only in local builds, or after
    // `defaults write com.leonidstern.dawbridge TogedaInspector -bool YES`.
    if (@available(macOS 13.3, *))
        web.inspectable = DAW_BRIDGE_BUILD_NUMBER == 0 || [NSUserDefaults.standardUserDefaults boolForKey:@"TogedaInspector"];
    [web setValue:@NO forKey:@"drawsBackground"];  // no white flash before the page's dark background
    return web;
}

// Togeda's own user scripts, then a test's (gStudioTest.scripts).
- (void)addScripts:(WKUserContentController*)ucc {
    // Before the page's first paint: it leaves room for the window buttons (web/src/app.ts).
    // `in-tabs`: this app keeps projects in tabs, and the page draws their row (web/src/tabBar.ts).
    NSString* classes = (_window.styleMask & NSWindowStyleMaskFullScreen) ? @"document.documentElement.classList.add('in-app','in-tabs','full-screen')"
                                                                         : @"document.documentElement.classList.add('in-app','in-tabs')";
    [ucc addUserScript:[[WKUserScript alloc] initWithSource:classes
                                              injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                           forMainFrameOnly:YES]];
    // The window's own pairing (Bridge::appPairing), where the page keeps a
    // browser's (web/src/arrange/bridge/client.ts STORE): no code to type.
    if (_pairingId.length && _token.length) {
        NSString* pairing = json(@{@"id" : _pairingId, @"token" : _token});
        NSString* src = [NSString stringWithFormat:@"try{if(location.origin===%@)localStorage.setItem('daw.bridge',%@)}catch(e){}",
                                                   jsString(self.origin), jsString(pairing)];
        [ucc addUserScript:[[WKUserScript alloc] initWithSource:src
                                                  injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                               forMainFrameOnly:YES]];
    }
    [self addStateScript:ucc];
    if (gStudioTest.bridgePort && gStudioTest.bridgePort != 47800)
        [ucc addUserScript:[[WKUserScript alloc] initWithSource:[NSString stringWithFormat:@"window.__togedaBridgePort=%d", gStudioTest.bridgePort]
                                                  injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                               forMainFrameOnly:YES]];
    // Headless (agents): the page's text view for them (web/src/traced.ts togedaAgent).
    if (tbHeadless())
        [ucc addUserScript:[[WKUserScript alloc] initWithSource:@"window.__togedaHeadless=1"
                                                  injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                               forMainFrameOnly:YES]];
    for (NSString* src in gStudioTest.scripts)
        [ucc addUserScript:[[WKUserScript alloc] initWithSource:src injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES]];
}

// The app's state (core/AppState.h) as the page starts, before any of its code: it reads it where it read
// localStorage (web/src/appState.ts). Made again before each load of the page, so a reload sees what changed.
static NSString* const kStatePrefix = @"window.togedaAppState=";
- (void)addStateScript:(WKUserContentController*)ucc {
    NSString* state = [_host studioAppState];
    if (!state) return;
    [ucc addUserScript:[[WKUserScript alloc] initWithSource:[kStatePrefix stringByAppendingFormat:@"%@;", state]
                                              injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                           forMainFrameOnly:YES]];
}
- (void)freshState:(WKWebView*)w {
    WKUserContentController* ucc = w.configuration.userContentController;
    NSArray* keep = [ucc.userScripts filteredArrayUsingPredicate:[NSPredicate predicateWithBlock:^BOOL(id x, NSDictionary*) {
                                       return ![((WKUserScript*)x).source hasPrefix:kStatePrefix];
                                     }]];
    [ucc removeAllUserScripts];
    for (WKUserScript* u in keep) [ucc addUserScript:u];
    [self addStateScript:ucc];
}

- (void)appStateChanged:(NSString*)key value:(NSString*)value except:(WKWebView*)except {
    NSDictionary* e = @{@"t" : @"appState", @"key" : key ?: @"", @"value" : value ?: NSNull.null};
    for (WKWebView* w in self.pages)
        if (w != except)
            [w evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.event(%@)", json(e)] completionHandler:nil];
}

- (void)reloadScripts {
    WKUserContentController* ucc = _front.web.configuration.userContentController;
    [ucc removeAllUserScripts];
    [self addScripts:ucc];
}

// ---------- Tabs (Leo 2026-11-30, "tabs like in figma for projects") ----------
//
// Each tab is its own page, so a project in a tab is exactly the window
// before tabs. Only the front tab is in the window: it plays and has the
// keyboard. The page draws the tab row (web/src/tabBar.ts) from the list the
// app sends every page ("tabs", with `me`); what a tab shows comes from its
// page ("tabInfo"). The front tab and the kWarmTabs used last keep their
// page and plug-ins; older ones fall asleep (their page closes, so their
// plug-ins and memory go) and open again from their address when clicked.

- (TBTab*)tabOf:(WKWebView*)w {
    for (TBTab* t in _tabs)
        if (t.web == w) return t;
    return nil;
}
- (TBTab*)tabWithId:(id)tabId {
    if (![tabId isKindOfClass:NSString.class]) return nil;
    for (TBTab* t in _tabs)
        if ([t.tabId isEqualToString:tabId]) return t;
    return nil;
}

- (void)wake:(TBTab*)t {
    if (t.web) return;
    t.web = [self makeWebView];
    NSURL* u = [NSURL URLWithString:t.url] ?: _url;
    [t.web loadRequest:[NSURLRequest requestWithURL:u]];
}

// The tab comes to the front: its page in the window (woken if asleep), the one before behind it.
- (void)bringToFront:(TBTab*)t {
    if (!t) return;
    t.used = NSDate.timeIntervalSinceReferenceDate;
    t.changed = NO;
    t.color = nil;
    if (t == _front && t.web.superview) return;
    TBTab* was = _front;
    _front = t;
    [self wake:t];
    t.web.frame = _content.bounds;
    [_content addSubview:t.web];
    if (was.web && was != t) [was.web removeFromSuperview];
    if (_window) [_window makeFirstResponder:t.web];
    _window.title = t.name.length ? t.name : @"Togeda";
    [self tabsChanged];
    [self sleepTabsKeeping:kWarmTabs];
}

// Tabs behind beyond the `keep` used last fall asleep, oldest first; one that's exporting, recording or has an agent
// working (the page's busy list) stays awake.
- (void)sleepTabsKeeping:(NSUInteger)keep {
    NSArray<TBTab*>* behind = [[_tabs filteredArrayUsingPredicate:[NSPredicate predicateWithBlock:^BOOL(TBTab* t, NSDictionary*) {
                                  return t != self->_front && t.web != nil;
                                }]] sortedArrayUsingComparator:^NSComparisonResult(TBTab* a, TBTab* b) {
      return a.used > b.used ? NSOrderedAscending : a.used < b.used ? NSOrderedDescending : NSOrderedSame;
    }];
    for (NSUInteger i = keep; i < behind.count; i++) {
        TBTab* t = behind[i];
        __weak TBStudio* weakSelf = self;
        [self busyOf:t.web then:^(NSArray<NSString*>* busy) {
          if (busy.count) return;
          [weakSelf flush:t.web then:^{
            TBStudio* s = weakSelf;
            if (!s || t == s->_front || !t.web) return;
            [s drop:t.web];
            t.web = nil;
            [s tabsChanged];
          }];
        }];
    }
}

// A page goes for good (its tab closed or asleep): its messages, its process.
- (void)drop:(WKWebView*)w {
    if (!w) return;
    [w.configuration.userContentController removeScriptMessageHandlerForName:@"togeda"];
    w.navigationDelegate = nil;
    w.UIDelegate = nil;
    [w removeFromSuperview];
}

// The list, to every page, and kept for the next launch.
- (void)tabsChanged {
    NSMutableArray* list = [NSMutableArray new];
    for (TBTab* t in _tabs)
        [list addObject:@{@"id" : t.tabId, @"name" : t.name ?: @"", @"project" : t.project ?: @"", @"front" : @(t == _front),
                          @"asleep" : @(t.web == nil), @"playing" : @(t.playing), @"changed" : @(t.changed), @"color" : t.color ?: @""}];
    for (TBTab* t in _tabs)
        if (t.web)
            [t.web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.event(%@)",
                                                                 json(@{@"t" : @"tabs", @"me" : t.tabId, @"tabs" : list})]
                    completionHandler:nil];
    if (gStudioTest || tbHeadless()) return;
    NSMutableArray* keep = [NSMutableArray new];
    for (TBTab* t in _tabs) [keep addObject:@{@"url" : t.url ?: @"", @"name" : t.name ?: @"", @"project" : t.project ?: @""}];
    [NSUserDefaults.standardUserDefaults setObject:keep forKey:kTabsKey];
    [NSUserDefaults.standardUserDefaults setInteger:(NSInteger)[_tabs indexOfObject:_front] forKey:kFrontTabKey];
}

// A project to open: its tab if it has one, else a new tab right of the front one.
- (void)openTab:(NSString*)url project:(NSString*)project {
    if (project.length)
        for (TBTab* t in _tabs)
            if ([t.project isEqualToString:project]) return [self bringToFront:t];
    NSURL* u = [NSURL URLWithString:url];
    if (!u || ![[NSString stringWithFormat:@"%@://%@:%@", u.scheme, u.host, u.port] isEqualToString:self.origin]) return;
    TBTab* t = [self newTab:url];
    t.project = project ?: @"";
    const NSUInteger at = _front ? [_tabs indexOfObject:_front] + 1 : _tabs.count;
    [_tabs insertObject:t atIndex:MIN(at, _tabs.count)];
    [self bringToFront:t];
}

// Close Tab: edits on disk first; anything it would stop (an export, a take) is asked about.
- (void)closeTab:(TBTab*)t {
    if (!t) return;
    __weak TBStudio* weakSelf = self;
    void (^go)(void) = ^{
      [weakSelf flush:t.web then:^{ [weakSelf removeTab:t]; }];
    };
    if (!t.web) return go();
    [self busyOf:t.web then:^(NSArray<NSString*>* busy) {
      TBStudio* s = weakSelf;
      if (!s) return;
      if (!busy.count || !s->_window) return go();
      NSAlert* a = [NSAlert new];
      a.messageText = [NSString stringWithFormat:@"Close “%@”?", t.name.length ? t.name : @"this project"];
      a.informativeText = [NSString stringWithFormat:@"%@ would stop.", [busy componentsJoinedByString:@", "]];
      [a addButtonWithTitle:@"Close Tab"];
      [a addButtonWithTitle:@"Cancel"];
      [a beginSheetModalForWindow:s->_window completionHandler:^(NSModalResponse r) { if (r == NSAlertFirstButtonReturn) go(); }];
    }];
}

- (void)removeTab:(TBTab*)t {
    const NSUInteger i = [_tabs indexOfObject:t];
    if (i == NSNotFound) return;
    [_closed addObject:@{@"url" : t.url ?: @"", @"name" : t.name ?: @"", @"project" : t.project ?: @""}];
    if (_closed.count > kClosedKept) [_closed removeObjectAtIndex:0];
    [self drop:t.web];
    t.web = nil;
    [_tabs removeObjectAtIndex:i];
    if (!_tabs.count) {
        // The last tab: the window goes (the app keeps running); it opens again on the last project.
        _front = nil;
        [self tabsChanged];
        _closing = YES;
        [_window close];
        return;
    }
    if (t == _front) {
        _front = nil;
        TBTab* next = nil;
        for (TBTab* x in _tabs)
            if (!next || x.used > next.used) next = x;
        [self bringToFront:next];
    } else {
        [self tabsChanged];
    }
}

- (void)closeFrontTab { [self closeTab:_front]; }
- (void)reopenClosedTab {
    NSDictionary* last = _closed.lastObject;
    if (!last) return;
    [_closed removeLastObject];
    [self openTab:last[@"url"] project:last[@"project"]];
    for (TBTab* t in _tabs)
        if ([t.url isEqualToString:last[@"url"]] && !t.name.length) t.name = last[@"name"];
    [self tabsChanged];
}
- (BOOL)canReopenTab { return _closed.count > 0; }
- (NSUInteger)tabCount { return _tabs.count; }
- (void)selectTabBy:(NSInteger)step {
    if (_tabs.count < 2 || !_front) return;
    const NSInteger n = (NSInteger)_tabs.count, i = (NSInteger)[_tabs indexOfObject:_front];
    [self bringToFront:_tabs[(NSUInteger)(((i + step) % n + n) % n)]];
}
- (void)selectTabAt:(NSInteger)i {
    if (i >= 0 && i < (NSInteger)_tabs.count) [self bringToFront:_tabs[(NSUInteger)i]];
}

// What a page asks about tabs (web/src/app.ts tabs).
- (void)tabMessage:(NSString*)t msg:(NSDictionary*)msg from:(WKWebView*)w {
    TBTab* me = [self tabOf:w];
    if (!me) return;
    if ([t isEqualToString:@"tabInfo"]) {
        _pageTabs = YES;
        BOOL dirty = NO;
        NSString* url = [msg[@"url"] isKindOfClass:NSString.class] ? msg[@"url"] : nil;
        if (url && [url hasPrefix:self.origin] && ![url isEqualToString:me.url]) me.url = url, dirty = YES;
        for (NSString* k in @[ @"name", @"project" ])
            if ([msg[k] isKindOfClass:NSString.class] && ![[me valueForKey:k] isEqualToString:msg[k]]) [me setValue:msg[k] forKey:k], dirty = YES;
        const BOOL playing = [msg[@"playing"] isKindOfClass:NSNumber.class] && [msg[@"playing"] boolValue];
        if (playing != me.playing) me.playing = playing, dirty = YES;
        // Someone else's edit (a collaborator, an agent) came in while the tab was behind: its dot, in their color.
        if (me != _front && [msg[@"changed"] isKindOfClass:NSString.class] && [msg[@"changed"] length] && !me.changed)
            me.changed = YES, me.color = msg[@"changed"], dirty = YES;
        if (me == _front) _window.title = me.name.length ? me.name : @"Togeda";
        if (dirty) [self tabsChanged];
        return;
    }
    if ([t isEqualToString:@"tabOpen"]) {
        NSString* url = [msg[@"url"] isKindOfClass:NSString.class] ? msg[@"url"] : nil;
        NSString* project = [msg[@"project"] isKindOfClass:NSString.class] ? msg[@"project"] : @"";
        if (url) [self openTab:url project:project];
        return;
    }
    if ([t isEqualToString:@"tabReopen"]) return [self reopenClosedTab];
    TBTab* tab = [self tabWithId:msg[@"tab"]];
    if (!tab) return;
    if ([t isEqualToString:@"tabSelect"]) [self bringToFront:tab];
    else if ([t isEqualToString:@"tabClose"]) [self closeTab:tab];
    else if ([t isEqualToString:@"tabCloseOthers"] || [t isEqualToString:@"tabCloseRight"]) {
        const NSUInteger at = [_tabs indexOfObject:tab];
        const BOOL right = [t isEqualToString:@"tabCloseRight"];
        NSMutableArray* go = [NSMutableArray new];
        for (NSUInteger i = 0; i < _tabs.count; i++)
            if (_tabs[i] != tab && (!right || i > at)) [go addObject:_tabs[i]];
        if (!right) [self bringToFront:tab];
        for (TBTab* x in go) [self closeTab:x];
    } else if ([t isEqualToString:@"tabMove"] && [msg[@"to"] isKindOfClass:NSNumber.class]) {
        const NSInteger to = MAX(0, MIN((NSInteger)_tabs.count - 1, [msg[@"to"] integerValue]));
        [_tabs removeObject:tab];
        [_tabs insertObject:tab atIndex:(NSUInteger)to];
        [self tabsChanged];
    }
}

// The window buttons, centered in the toolbar. AppKit lays the title bar out
// again on resize and full screen, so this runs after each.
- (void)placeButtons {
    NSButton* close = [_window standardWindowButton:NSWindowCloseButton];
    NSView* bar = close.superview;
    NSView* box = bar.superview;
    if (!close || !box || (_window.styleMask & NSWindowStyleMaskFullScreen)) return;
    NSRect f = box.frame;
    f.size.height = kBarHeight;
    f.origin.y = NSHeight(_window.frame) - kBarHeight;
    box.frame = f;
    CGFloat x = kButtonsLeft;
    for (NSButton* b in @[ close, [_window standardWindowButton:NSWindowMiniaturizeButton],
                           [_window standardWindowButton:NSWindowZoomButton] ]) {
        NSRect bf = b.frame;
        bf.origin = NSMakePoint(x, round((NSHeight(bar.frame) - NSHeight(bf)) / 2));
        b.frame = bf;
        x += NSWidth(bf) + 6;
    }
}
- (void)windowDidResize:(NSNotification*)n { [self placeButtons]; }
- (void)windowDidEnterFullScreen:(NSNotification*)n { [self fullScreen:YES]; }
- (void)windowDidExitFullScreen:(NSNotification*)n {
    [self placeButtons];
    [self fullScreen:NO];
}
// Every awake tab's page.
- (NSArray<WKWebView*>*)pages {
    NSMutableArray* out = [NSMutableArray new];
    for (TBTab* t in _tabs)
        if (t.web) [out addObject:t.web];
    return out;
}

// In full screen the window buttons are gone: the page takes back their room.
- (void)fullScreen:(BOOL)on {
    for (WKWebView* w in self.pages)
        [w evaluateJavaScript:[NSString stringWithFormat:@"document.documentElement.classList.toggle('full-screen',%@)", on ? @"true" : @"false"]
            completionHandler:nil];
}

- (void)reply:(NSDictionary*)r to:(WKWebView*)w {
    [w evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.reply(%@)", json(r)] completionHandler:nil];
}

// A menu command: the tab in front's.
- (void)runCommand:(NSString*)commandId {
    [_front.web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.command(%@)", jsString(commandId)]
                 completionHandler:nil];
}

- (void)appEvent:(NSDictionary*)event {
    [_front.web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.event(%@)", json(event)]
                 completionHandler:nil];
}

// A newer Togeda is served: every awake tab loads it (asleep ones get it when they wake).
- (void)reloadPage {
    for (WKWebView* w in self.pages) [w reload];
}

// Open in Togeda: the project's tab if it has one, else a new tab right of the front one.
- (void)openPath:(NSString*)path {
    NSURL* u = [NSURL URLWithString:path relativeToURL:_url];
    if (!u) return;
    NSString* project = [path hasPrefix:@"/p/"] ? [path substringFromIndex:3] : @"";
    if (!_window) { _pendingOpen = @[ u.absoluteString, project ]; return; }  // not built yet: opened once the tabs are back
    [self openTab:u.absoluteString project:project];
}

- (void)updateReady:(NSString*)version {
    for (WKWebView* w in self.pages)
        [w evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.event(%@)",
                                                         json(@{@"t" : @"updateReady", @"version" : version ?: @""})]
            completionHandler:nil];
}

// One page's edits on disk, then done; at most 3 s.
- (void)flush:(WKWebView*)w then:(void (^)(void))done {
    if (!w) return done();
    __block BOOL called = NO;
    void (^once)(void) = ^{
      if (called) return;
      called = YES;
      done();
    };
    [w callAsyncJavaScript:@"if (window.togedaApp) await window.togedaApp.flush()"
                 arguments:@{}
                   inFrame:nil
            inContentWorld:WKContentWorld.pageWorld
         completionHandler:^(id, NSError*) { once(); }];
    // A page that hangs mustn't keep the window open: its edits are on disk within moments anyway.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(3 * NSEC_PER_SEC)), dispatch_get_main_queue(), once);
}

// Every tab's edits on disk (quitting, an update's restart, the window closing).
- (void)flushThen:(void (^)(void))done {
    NSArray<WKWebView*>* pages = self.pages;
    if (!pages.count) return done();
    __block NSUInteger left = pages.count;
    for (WKWebView* w in pages)
        [self flush:w then:^{ if (--left == 0) done(); }];
}

// ---------- The page's messages ----------

- (void)userContentController:(WKUserContentController*)ucc didReceiveScriptMessage:(WKScriptMessage*)m {
    if (![m.body isKindOfClass:NSDictionary.class]) return;
    if (![[self originOf:m.frameInfo.securityOrigin] isEqualToString:self.origin]) return;  // only our page
    NSDictionary* msg = m.body;
    NSString* t = [msg[@"t"] isKindOfClass:NSString.class] ? msg[@"t"] : @"";
    NSNumber* rid = [msg[@"id"] isKindOfClass:NSNumber.class] ? msg[@"id"] : @0;
    WKWebView* from = m.webView;  // the tab that asks: its answer goes back to it
    const BOOL front = from == _front.web;
    __weak TBStudio* weakSelf = self;
    if (gStudioTest.message && gStudioTest.message(msg, ^(NSDictionary* r) {
          NSMutableDictionary* out = [r mutableCopy];
          out[@"id"] = rid;
          [weakSelf reply:out to:from];
        }))
        return;
    if ([t hasPrefix:@"tab"]) return [self tabMessage:t msg:msg from:from];
    // The menu bar, the keyboard and the window are the front tab's; a tab behind keeps quiet.
    if (!front && ([t isEqualToString:@"menus"] || [t isEqualToString:@"editing"] || [t isEqualToString:@"dragWindow"] ||
                   [t isEqualToString:@"zoomWindow"] || [t isEqualToString:@"keyMap"] || [t isEqualToString:@"keyState"]))
        return;
    if ([t isEqualToString:@"hello"]) {
        NSString* v = [_host studioPendingUpdate];
        [self reply:@{@"id" : rid, @"update" : v ?: @"", @"tabs" : @YES} to:from];
        // The tab row from the start.
        dispatch_async(dispatch_get_main_queue(), ^{ [weakSelf tabsChanged]; });
    } else if ([t isEqualToString:@"signIn"]) {
        // Sign-in is on the web (Leo 2026-12-01, "move sign in to the web only"): the person's browser, the app's code.
        NSString* sb = [msg[@"supabase"] isKindOfClass:NSString.class] ? msg[@"supabase"] : nil;
        NSString* key = [msg[@"key"] isKindOfClass:NSString.class] ? msg[@"key"] : nil;
        NSString* landing = [msg[@"landing"] isKindOfClass:NSString.class] ? msg[@"landing"] : nil;
        NSURL* sbu = sb ? [NSURL URLWithString:sb] : nil, *lu = landing ? [NSURL URLWithString:landing] : nil;
        if (![sbu.scheme isEqualToString:@"https"] || !key.length || !([lu.scheme isEqualToString:@"https"] || [lu.host isEqualToString:@"localhost"]))
            return [self reply:@{@"id" : rid, @"error" : @"Couldn't start sign-in."} to:from];
        [self signInWith:sbu key:key landing:lu replyTo:rid from:from];
    }    } else if ([t isEqualToString:@"open"]) {
        NSURL* u = [msg[@"url"] isKindOfClass:NSString.class] ? [NSURL URLWithString:msg[@"url"]] : nil;
        if (u && outsideScheme(u)) [NSWorkspace.sharedWorkspace openURL:u];
    } else if ([t isEqualToString:@"menus"]) {
        if ([msg[@"menus"] isKindOfClass:NSArray.class]) [_host studioMenus:msg[@"menus"]];
    } else if ([t isEqualToString:@"keyMap"]) {
        if ([msg[@"keys"] isKindOfClass:NSArray.class]) [_host studioKeyMap:msg[@"keys"]];
    } else if ([t isEqualToString:@"keyState"]) {
        [_host studioKeyState:msg];
    } else if ([t isEqualToString:@"editing"]) {
        [_host studioEditing:[msg[@"on"] isKindOfClass:NSNumber.class] && [msg[@"on"] boolValue]];
    } else if ([t isEqualToString:@"dragWindow"]) {
        NSEvent* down = ((TBWebView*)from).lastDown;
        if (down) [_window performWindowDragWithEvent:down];
    } else if ([t isEqualToString:@"zoomWindow"]) {
        // A double-click on the toolbar does what System Settings says for title bars.
        NSString* act = [NSUserDefaults.standardUserDefaults stringForKey:@"AppleActionOnDoubleClick"];
        if ([act isEqualToString:@"Minimize"]) [_window performMiniaturize:nil];
        else if (![act isEqualToString:@"None"]) [_window performZoom:nil];
    } else if ([t isEqualToString:@"appStateSet"]) {
        // Any tab may: a project list or a setting changed in a tab behind is still the person's.
        NSString* key = [msg[@"key"] isKindOfClass:NSString.class] ? msg[@"key"] : nil;
        NSString* value = [msg[@"value"] isKindOfClass:NSString.class] ? msg[@"value"] : nil;
        if (!key) return;
        [_host studioAppStateSet:key value:value];
        [self appStateChanged:key value:value except:from];
    } else if ([t isEqualToString:@"appStateMerge"]) {
        if (![msg[@"values"] isKindOfClass:NSDictionary.class]) return;
        NSMutableDictionary<NSString*, NSString*>* values = [NSMutableDictionary new];
        [(NSDictionary*)msg[@"values"] enumerateKeysAndObjectsUsingBlock:^(id k, id v, BOOL*) {
          if ([k isKindOfClass:NSString.class] && [v isKindOfClass:NSString.class]) values[k] = v;
        }];
        [_host studioAppStateMerge:values];
        [self reply:@{@"id" : rid} to:from];
    } else if ([t isEqualToString:@"checkUpdates"]) {
        [_host studioCheckForUpdates];
    } else if ([t isEqualToString:@"installUpdate"]) {
        [_host studioInstallUpdate];
    }
}

- (NSString*)originOf:(WKSecurityOrigin*)o {
    return o.port ? [NSString stringWithFormat:@"%@://%@:%ld", o.protocol, o.host, (long)o.port]
                  : [NSString stringWithFormat:@"%@://%@", o.protocol, o.host];
}

// Sign-in on the web (Leo 2026-12-01, "move sign in to the web only", pick 1): the person's own browser opens
// Google's sign-in through Supabase, where they're usually signed in already, and lands on studio.togeda.app's
// signed-in page, which hands the code back to the app (togeda-bridge://auth, App.mm openLink). The app made the PKCE
// verifier, so a code caught by anyone else is worth nothing; it trades the code for the session itself and keeps it
// with the app's state (core/AppState.h), where the page's Supabase client and the native editor read it.
static NSString* base64url(NSData* d) {
    return [[[[d base64EncodedStringWithOptions:0] stringByReplacingOccurrencesOfString:@"+" withString:@"-"]
        stringByReplacingOccurrencesOfString:@"/" withString:@"_"] stringByReplacingOccurrencesOfString:@"=" withString:@""];
}
static NSString* randomText(size_t bytes) {
    NSMutableData* d = [NSMutableData dataWithLength:bytes];
    if (SecRandomCopyBytes(kSecRandomDefault, bytes, d.mutableBytes) != errSecSuccess) return nil;
    return base64url(d);
}
static NSString* query(NSString* s) {
    return [s stringByAddingPercentEncodingWithAllowedCharacters:NSCharacterSet.alphanumericCharacterSet];
}
constexpr double kSignInWaitSec = 15 * 60;  // a browser that never comes back: the page stops waiting

- (void)signInWith:(NSURL*)supabase key:(NSString*)key landing:(NSURL*)landing replyTo:(NSNumber*)rid from:(WKWebView*)from {
    [self endSignIn:@{@"error" : @"canceled"}];  // one at a time: an older wait ends
    NSString* verifier = randomText(48), *state = randomText(24);
    if (!verifier || !state) return [self reply:@{@"id" : rid, @"error" : @"Couldn't start sign-in."} to:from];
    NSData* v = [verifier dataUsingEncoding:NSUTF8StringEncoding];
    unsigned char digest[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256(v.bytes, CC_LONG(v.length), digest);
    NSString* challenge = base64url([NSData dataWithBytes:digest length:sizeof digest]);
    NSURLComponents* back = [NSURLComponents componentsWithURL:landing resolvingAgainstBaseURL:NO];
    back.queryItems = @[ [NSURLQueryItem queryItemWithName:@"state" value:state] ];
    NSString* authorize = [NSString stringWithFormat:@"%@/auth/v1/authorize?provider=google&redirect_to=%@&code_challenge=%@&code_challenge_method=s256",
                                                     supabase.absoluteString, query(back.URL.absoluteString), challenge];
    NSURL* u = [NSURL URLWithString:authorize];
    if (!u) return [self reply:@{@"id" : rid, @"error" : @"Couldn't start sign-in."} to:from];
    _signIn = @{@"rid" : rid, @"from" : from, @"verifier" : verifier, @"state" : state, @"supabase" : supabase.absoluteString, @"key" : key};
    [NSWorkspace.sharedWorkspace openURL:u];
    __weak TBStudio* weakSelf = self;
    NSDictionary* mine = _signIn;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(kSignInWaitSec * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      TBStudio* s = weakSelf;
      if (s && s->_signIn == mine) [s endSignIn:@{@"error" : @"canceled"}];
    });
}

// The waiting page hears how it went ({ok}, or {error}); nothing waits after.
- (void)endSignIn:(NSDictionary*)answer {
    NSDictionary* w = _signIn;
    _signIn = nil;
    if (!w) return;
    NSMutableDictionary* r = [answer mutableCopy];
    r[@"id"] = w[@"rid"];
    WKWebView* from = w[@"from"];
    if ([self.pages containsObject:from]) [self reply:r to:from];
}

- (void)signInCameBack:(NSURL*)url {
    NSDictionary* w = _signIn;
    if (!w) return;  // nothing asked for it (an old link, someone else's): ignored
    NSURLComponents* c = [NSURLComponents componentsWithURL:url resolvingAgainstBaseURL:NO];
    NSString *code = nil, *state = nil, *error = nil;
    for (NSURLQueryItem* q in c.queryItems) {
        if ([q.name isEqualToString:@"code"]) code = q.value;
        else if ([q.name isEqualToString:@"state"]) state = q.value;
        else if ([q.name isEqualToString:@"error_description"]) error = q.value;
    }
    if (!state || ![state isEqualToString:w[@"state"]]) return;  // not this sign-in's
    if (!code.length) return [self endSignIn:@{@"error" : error ?: @"Sign-in didn't finish."}];
    [self show];
    [NSApp activateIgnoringOtherApps:YES];
    NSMutableURLRequest* req = [NSMutableURLRequest
        requestWithURL:[NSURL URLWithString:[w[@"supabase"] stringByAppendingString:@"/auth/v1/token?grant_type=pkce"]]];
    req.HTTPMethod = @"POST";
    [req setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
    [req setValue:w[@"key"] forHTTPHeaderField:@"apikey"];
    req.HTTPBody = [NSJSONSerialization dataWithJSONObject:@{@"auth_code" : code, @"code_verifier" : w[@"verifier"]} options:0 error:nil];
    __weak TBStudio* weakSelf = self;
    [[NSURLSession.sharedSession dataTaskWithRequest:req
                                   completionHandler:^(NSData* data, NSURLResponse* resp, NSError* netError) {
                                     dispatch_async(dispatch_get_main_queue(), ^{
                                       [weakSelf sessionCame:data status:((NSHTTPURLResponse*)resp).statusCode error:netError for:w];
                                     });
                                   }] resume];
}

- (void)sessionCame:(NSData*)data status:(NSInteger)status error:(NSError*)netError for:(NSDictionary*)w {
    if (_signIn != w) return;  // ended meanwhile
    id j = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    NSDictionary* session = [j isKindOfClass:NSDictionary.class] ? j : nil;
    if (netError || status != 200 || ![session[@"access_token"] isKindOfClass:NSString.class] ||
        ![session[@"refresh_token"] isKindOfClass:NSString.class]) {
        NSString* why = [session[@"error_description"] isKindOfClass:NSString.class] ? session[@"error_description"]
                        : [session[@"msg"] isKindOfClass:NSString.class]                ? session[@"msg"]
                                                                                        : (netError.localizedDescription ?: @"Sign-in didn't finish.");
        return [self endSignIn:@{@"error" : why}];
    }
    // Kept as Supabase's own client keeps it (its storage key, expires_at in seconds), so the page reads it as its own.
    NSMutableDictionary* keep = [session mutableCopy];
    if (![keep[@"expires_at"] isKindOfClass:NSNumber.class] && [keep[@"expires_in"] isKindOfClass:NSNumber.class])
        keep[@"expires_at"] = @((long long)NSDate.date.timeIntervalSince1970 + [keep[@"expires_in"] longLongValue]);
    NSString* host = [NSURL URLWithString:w[@"supabase"]].host;
    NSString* ref = [host componentsSeparatedByString:@"."].firstObject ?: @"";
    NSString* storageKey = [NSString stringWithFormat:@"sb-%@-auth-token", ref];
    NSData* d = [NSJSONSerialization dataWithJSONObject:keep options:0 error:nil];
    NSString* value = d ? [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] : nil;
    if (!value) return [self endSignIn:@{@"error" : @"Sign-in didn't finish."}];
    [_host studioAppStateSet:storageKey value:value];
    [self appStateChanged:storageKey value:value except:nil];
    [self endSignIn:@{@"ok" : @YES}];
}

// ---------- Navigation: our page stays, other sites open in the browser ----------

- (void)webView:(WKWebView*)w
    decidePolicyForNavigationAction:(WKNavigationAction*)a
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    if (a.shouldPerformDownload) return decide(WKNavigationActionPolicyDownload);
    NSURL* u = a.request.URL;
    const bool ours = [[NSString stringWithFormat:@"%@://%@:%@", u.scheme, u.host, u.port] isEqualToString:self.origin];
    if (a.targetFrame.isMainFrame && ours) [self freshState:w];  // this load starts from the app's state as it is now
    if (!a.targetFrame.isMainFrame || ours || [u.scheme isEqualToString:@"about"] || [u.scheme isEqualToString:@"blob"] ||
        [u.scheme isEqualToString:@"data"])
        return decide(WKNavigationActionPolicyAllow);
    if (outsideScheme(u)) [NSWorkspace.sharedWorkspace openURL:u];
    decide(WKNavigationActionPolicyCancel);
}

- (void)webView:(WKWebView*)w
    decidePolicyForNavigationResponse:(WKNavigationResponse*)r
                      decisionHandler:(void (^)(WKNavigationResponsePolicy))decide {
    decide(r.canShowMIMEType ? WKNavigationResponsePolicyAllow : WKNavigationResponsePolicyDownload);
}

- (void)webView:(WKWebView*)w navigationAction:(WKNavigationAction*)a didBecomeDownload:(WKDownload*)d {
    d.delegate = self;
}
- (void)webView:(WKWebView*)w navigationResponse:(WKNavigationResponse*)r didBecomeDownload:(WKDownload*)d {
    d.delegate = self;
}

// DAW_BRIDGE_STUDIO_SHOT=<file.png> (tests, guide shots): a picture of the
// page and a <file.png>.json of what it reports, some seconds after it loads.
- (void)webView:(WKWebView*)w didFinishNavigation:(WKNavigation*)n {
    TBTab* tab = [self tabOf:w];
    if (w.URL && [w.URL.absoluteString hasPrefix:self.origin]) tab.url = w.URL.absoluteString;
    if (tab.recovered) {  // the flag went in with this load; not the next one
        WKUserScript* flag = tab.recovered;
        WKUserContentController* ucc = w.configuration.userContentController;
        NSArray* keep = [ucc.userScripts filteredArrayUsingPredicate:[NSPredicate predicateWithBlock:^BOOL(id x, NSDictionary*) {
                                           return x != flag;
                                         }]];
        [ucc removeAllUserScripts];
        for (WKUserScript* u in keep) [ucc addUserScript:u];
        tab.recovered = nil;
    }
    const char* shot = getenv("DAW_BRIDGE_STUDIO_SHOT");
    if (!shot) return;
    NSString* path = @(shot);
    const char* wait = getenv("DAW_BRIDGE_STUDIO_SHOT_WAIT");
    const double secs = wait ? atof(wait) : 8;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(secs * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      [w takeSnapshotWithConfiguration:nil
                     completionHandler:^(NSImage* img, NSError*) {
                       CGImageRef cg = [img CGImageForProposedRect:nil context:nil hints:nil];
                       if (cg) [[[[NSBitmapImageRep alloc] initWithCGImage:cg] representationUsingType:NSBitmapImageFileTypePNG properties:@{}]
                                   writeToFile:path atomically:YES];
                     }];
      NSString* probe = @"JSON.stringify({url: location.href, isolated: self.crossOriginIsolated, sab: typeof SharedArrayBuffer,"
                         " app: !!window.togedaApp, bridge: localStorage.getItem('daw.bridge') ? 'paired' : 'none',"
                         " text: document.body.innerText.slice(0, 600)})";
      [w evaluateJavaScript:probe
          completionHandler:^(id r, NSError* e) {
            NSString* out = [r isKindOfClass:NSString.class] ? r : (e.localizedDescription ?: @"?");
            [out writeToFile:[path stringByAppendingString:@".json"] atomically:YES encoding:NSUTF8StringEncoding error:nil];
          }];
    });
}

// The web content process went away (memory, a crash): open the page again;
// every edit is already on disk.
// The page's process ended (memory, a crash): the same song opens again (its
// edits are on disk), and the page says so once (main.tsx reads the flag).
- (void)webViewWebContentProcessDidTerminate:(WKWebView*)w {
    TBTab* tab = [self tabOf:w];
    NSURL* at = w.URL ?: (tab.url ? [NSURL URLWithString:tab.url] : nil) ?: _url;
    WKUserContentController* ucc = w.configuration.userContentController;
    tab.recovered = [[WKUserScript alloc] initWithSource:@"try{sessionStorage.setItem('togeda.recovered','1')}catch(e){}"
                                           injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                        forMainFrameOnly:YES];
    [ucc addUserScript:tab.recovered];
    [w loadRequest:[NSURLRequest requestWithURL:at]];
}

// What quitting or an update's restart would stop on the page (app.ts busy()); [] after 2 s without an answer.
- (void)busyThen:(void (^)(NSArray<NSString*>*))done {
    NSArray<WKWebView*>* pages = self.pages;
    if (!pages.count) return done(@[]);
    __block NSUInteger left = pages.count;
    NSMutableOrderedSet<NSString*>* all = [NSMutableOrderedSet new];
    for (WKWebView* w in pages)
        [self busyOf:w then:^(NSArray<NSString*>* list) {
          [all addObjectsFromArray:list];
          if (--left == 0) done(all.array);
        }];
}

// What one page would stop if it went (its tab closed or asleep, the app quit); [] after 2 s without an answer.
- (void)busyOf:(WKWebView*)w then:(void (^)(NSArray<NSString*>*))done {
    if (!w) return done(@[]);
    __block BOOL called = NO;
    void (^once)(NSArray*) = ^(NSArray* list) {
      if (called) return;
      called = YES;
      done(list);
    };
    [w callAsyncJavaScript:@"return window.togedaApp && window.togedaApp.busy ? window.togedaApp.busy() : []"
                    arguments:@{}
                      inFrame:nil
               inContentWorld:WKContentWorld.pageWorld
            completionHandler:^(id r, NSError*) {
              NSMutableArray* list = [NSMutableArray new];
              if ([r isKindOfClass:NSArray.class])
                  for (id x in r)
                      if ([x isKindOfClass:NSString.class]) [list addObject:x];
              once(list);
            }];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(2 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ once(@[]); });
}

// window.open and target=_blank: the person's browser.
- (WKWebView*)webView:(WKWebView*)w
    createWebViewWithConfiguration:(WKWebViewConfiguration*)c
               forNavigationAction:(WKNavigationAction*)a
                    windowFeatures:(WKWindowFeatures*)f {
    NSURL* u = a.request.URL;
    if (u && outsideScheme(u)) {
        const bool ours = [[NSString stringWithFormat:@"%@://%@:%@", u.scheme, u.host, u.port] isEqualToString:self.origin];
        if (ours) [w loadRequest:a.request];  // our own page: this window
        else [NSWorkspace.sharedWorkspace openURL:u];
    }
    return nil;
}

// ---------- Files in and out ----------

- (void)webView:(WKWebView*)w
    runOpenPanelWithParameters:(WKOpenPanelParameters*)p
              initiatedByFrame:(WKFrameInfo*)f
             completionHandler:(void (^)(NSArray<NSURL*>*))done {
    if (gStudioTest.openPanel) return gStudioTest.openPanel(p.allowsMultipleSelection, p.allowsDirectories, done);
    NSOpenPanel* panel = [NSOpenPanel openPanel];
    panel.allowsMultipleSelection = p.allowsMultipleSelection;
    panel.canChooseDirectories = p.allowsDirectories;
    panel.canChooseFiles = YES;
    [panel beginSheetModalForWindow:_window
                  completionHandler:^(NSModalResponse r) {
                    if (r == NSModalResponseOK) [self->_host studioPicked:panel.URLs];
                    done(r == NSModalResponseOK ? panel.URLs : nil);
                  }];
}

// Exports and Save to Computer: a save sheet with the page's file name.
- (void)download:(WKDownload*)d
    decideDestinationUsingResponse:(NSURLResponse*)r
                 suggestedFilename:(NSString*)name
                 completionHandler:(void (^)(NSURL*))done {
    if (gStudioTest.downloads) {
        NSString* to = [gStudioTest.downloads stringByAppendingPathComponent:name.length ? name.lastPathComponent : @"Togeda export"];
        [NSFileManager.defaultManager removeItemAtPath:to error:nil];
        gTestDownloads = gTestDownloads ?: [NSMapTable weakToStrongObjectsMapTable];
        [gTestDownloads setObject:[NSURL fileURLWithPath:to] forKey:d];
        done([NSURL fileURLWithPath:to]);
        return;
    }
    NSSavePanel* panel = [NSSavePanel savePanel];
    panel.nameFieldStringValue = name.length ? name : @"Togeda export";
    // The song's Bounced Files when the window has its folder (core/SongFolders.h), else Downloads.
    NSString* song = [_host studioSongFolder];
    NSString* bounced = song ? [song stringByAppendingPathComponent:@"Bounced Files"] : nil;
    BOOL dir = NO;
    panel.directoryURL = bounced && [NSFileManager.defaultManager fileExistsAtPath:bounced isDirectory:&dir] && dir
                             ? [NSURL fileURLWithPath:bounced]
                             : [NSFileManager.defaultManager URLsForDirectory:NSDownloadsDirectory inDomains:NSUserDomainMask].firstObject;
    [panel beginSheetModalForWindow:_window
                  completionHandler:^(NSModalResponse res) {
                    if (res != NSModalResponseOK || !panel.URL) return done(nil);
                    // Into a hidden file in the same folder; the chosen file (a Replace) stays until it's whole.
                    NSURL* chosen = panel.URL;
                    NSURL* temp = [chosen.URLByDeletingLastPathComponent
                        URLByAppendingPathComponent:[NSString stringWithFormat:@".%@.%@.part", chosen.lastPathComponent,
                                                                               NSUUID.UUID.UUIDString]];
                    gPendingDownloads = gPendingDownloads ?: [NSMapTable weakToStrongObjectsMapTable];
                    [gPendingDownloads setObject:@[ chosen, temp ] forKey:d];
                    done(temp);
                  }];
}

- (void)downloadDidFinish:(WKDownload*)d {
    NSArray<NSURL*>* pending = [gPendingDownloads objectForKey:d];
    if (pending) {
        [gPendingDownloads removeObjectForKey:d];
        NSFileManager* fm = NSFileManager.defaultManager;
        NSError* err = nil;
        const BOOL ok = [fm fileExistsAtPath:pending[0].path]
                            ? [fm replaceItemAtURL:pending[0] withItemAtURL:pending[1] backupItemName:nil options:0 resultingItemURL:nil error:&err]
                            : [fm moveItemAtURL:pending[1] toURL:pending[0] error:&err];
        if (!ok) {
            NSLog(@"Togeda download couldn't be put in place: %@", err);
            [fm removeItemAtURL:pending[1] error:nil];
        }
        return;
    }
    if (gStudioTest.downloaded) gStudioTest.downloaded([gTestDownloads objectForKey:d].path ?: @"");
}

- (void)download:(WKDownload*)d didFailWithError:(NSError*)e resumeData:(NSData*)resume {
    NSArray<NSURL*>* pending = [gPendingDownloads objectForKey:d];
    if (pending) {  // the earlier file stays; only the half-written one goes
        [gPendingDownloads removeObjectForKey:d];
        [NSFileManager.defaultManager removeItemAtURL:pending[1] error:nil];
    }
    NSLog(@"Togeda download failed: %@", e);
}

// The microphone for voice notes: macOS asks the person once for the app.
- (void)webView:(WKWebView*)w
    requestMediaCapturePermissionForOrigin:(WKSecurityOrigin*)o
                          initiatedByFrame:(WKFrameInfo*)f
                                      type:(WKMediaCaptureType)type
                           decisionHandler:(void (^)(WKPermissionDecision))decide API_AVAILABLE(macos(12.0)) {
    decide([[self originOf:o] isEqualToString:self.origin] && type == WKMediaCaptureTypeMicrophone ? WKPermissionDecisionGrant
                                                                                                   : WKPermissionDecisionDeny);
}

- (void)webView:(WKWebView*)w
    runJavaScriptAlertPanelWithMessage:(NSString*)message
                      initiatedByFrame:(WKFrameInfo*)f
                     completionHandler:(void (^)(void))done {
    NSAlert* a = [NSAlert new];
    a.messageText = message;
    [a beginSheetModalForWindow:_window completionHandler:^(NSModalResponse) { done(); }];
}

- (void)webView:(WKWebView*)w
    runJavaScriptConfirmPanelWithMessage:(NSString*)message
                        initiatedByFrame:(WKFrameInfo*)f
                       completionHandler:(void (^)(BOOL))done {
    NSAlert* a = [NSAlert new];
    a.messageText = message;
    [a addButtonWithTitle:@"OK"];
    [a addButtonWithTitle:@"Cancel"];
    [a beginSheetModalForWindow:_window completionHandler:^(NSModalResponse r) { done(r == NSAlertFirstButtonReturn); }];
}

// ---------- Closing: edits on disk first ----------

- (BOOL)windowShouldClose:(NSWindow*)w {
    if (_closing) return YES;
    __weak TBStudio* weakSelf = self;
    [self flushThen:^{
      TBStudio* s = weakSelf;
      if (!s) return;
      s->_closing = YES;
      [s->_window close];
    }];
    return NO;
}

- (void)windowWillClose:(NSNotification*)n {
    // Nothing plays on with the window gone: the pages and their engines go with it. The tabs are kept for the
    // window's next opening (none when the last tab was closed).
    [self endSignIn:@{@"error" : @"canceled"}];
    [self tabsChanged];
    for (TBTab* t in _tabs) {
        [self drop:t.web];
        t.web = nil;
    }
    _tabs = nil;
    _front = nil;
    if (_pressure) {
        dispatch_source_cancel(_pressure);
        _pressure = nil;
    }
    _content = nil;
    _window.delegate = nil;
    _window = nil;
    _closing = NO;
    [_host studioDidClose];
}

@end
