#import "Studio.h"
#import "TestControl.h"

#import <AuthenticationServices/AuthenticationServices.h>
#import <WebKit/WebKit.h>

#import "AppBasics.h"

// What the page may ask (web/src/app.ts): signIn, open, hello, checkUpdates,
// installUpdate. Songs in a folder go through Bridge's own socket instead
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

// Togeda's toolbar is the title bar (Leo 2026-11-08, "reuse topnav for app"):
// the window's own bar is see-through, the page draws under it, and the
// three window buttons sit centered in the toolbar's 52 px
// (web/src/theme.css --spacing-toolbar), left of what the page puts there.
constexpr CGFloat kBarHeight = 52, kButtonsLeft = 12;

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

@interface TBStudio () <WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate,
                        NSWindowDelegate, ASWebAuthenticationPresentationContextProviding>
@end

@implementation TBStudio {
    NSURL* _url;
    NSString* _pairingId;
    NSString* _token;
    __weak id<TBStudioHost> _host;
    NSWindow* _window;
    WKWebView* _web;
    ASWebAuthenticationSession* _auth;
    NSURL* _lastURL;               // the page now: where it comes back after its process ends
    WKUserScript* _recovered;      // set for the one load after such an end
    BOOL _closing;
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
- (WKWebView*)webView { return _web; }
// A test run's app isn't in front (macOS won't bring it forward): its open window counts as key.
- (BOOL)key { return _window != nil && (_window.isKeyWindow || (gStudioTest && _window.visible)); }

- (NSString*)origin {
    return [NSString stringWithFormat:@"%@://%@:%@", _url.scheme, _url.host, _url.port];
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
    [self buildWindowWith:cfg];
}

// Togeda's own user scripts, then a test's (gStudioTest.scripts).
- (void)addScripts:(WKUserContentController*)ucc {
    // Before the page's first paint: it leaves room for the window buttons (web/src/app.ts).
    [ucc addUserScript:[[WKUserScript alloc] initWithSource:@"document.documentElement.classList.add('in-app')"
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

- (void)reloadScripts {
    WKUserContentController* ucc = _web.configuration.userContentController;
    [ucc removeAllUserScripts];
    [self addScripts:ucc];
}

- (void)buildWindowWith:(WKWebViewConfiguration*)cfg {
    _web = [[TBWebView alloc] initWithFrame:NSMakeRect(0, 0, 1440, 900) configuration:cfg];
    __weak id<TBStudioHost> dropHost = _host;
    ((TBWebView*)_web).dropped = ^(NSArray<NSURL*>* urls) {
      [dropHost studioPicked:urls];
    };
    _web.navigationDelegate = self;
    _web.UIDelegate = self;
    _web.allowsMagnification = NO;
    _web.allowsBackForwardNavigationGestures = NO;
    // Safari's Develop menu reaches the page only in local builds, or after
    // `defaults write com.leonidstern.dawbridge TogedaInspector -bool YES`.
    if (@available(macOS 13.3, *))
        _web.inspectable = DAW_BRIDGE_BUILD_NUMBER == 0 || [NSUserDefaults.standardUserDefaults boolForKey:@"TogedaInspector"];
    [_web setValue:@NO forKey:@"drawsBackground"];        // no white flash before the page's dark background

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
    _window.tabbingMode = NSWindowTabbingModeDisallowed;
    _window.contentView = _web;
    [_window center];
    if (!gStudioTest) [_window setFrameAutosaveName:[TBAppBasics windowAutosaveName]];  // its place per screen setup; a test run leaves the person's window where it is
    [self placeButtons];
    [_web loadRequest:[NSURLRequest requestWithURL:_url]];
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
// In full screen the window buttons are gone: the page takes back their room.
- (void)fullScreen:(BOOL)on {
    [_web evaluateJavaScript:[NSString stringWithFormat:@"document.documentElement.classList.toggle('full-screen',%@)", on ? @"true" : @"false"]
           completionHandler:nil];
}

- (void)reply:(NSDictionary*)r {
    [_web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.reply(%@)", json(r)]
           completionHandler:nil];
}

- (void)runCommand:(NSString*)commandId {
    [_web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.command(%@)", jsString(commandId)]
           completionHandler:nil];
}

- (void)reloadPage {
    [_web reload];
}

- (void)openPath:(NSString*)path {
    NSURL* u = [NSURL URLWithString:path relativeToURL:_url];
    if (!u) return;
    if (!_web) { _url = u.absoluteURL; return; }  // not built yet: the window starts there
    __weak WKWebView* web = _web;
    [self flushThen:^{ [web loadRequest:[NSURLRequest requestWithURL:u]]; }];
}

- (void)updateReady:(NSString*)version {
    if (!_web) return;
    [_web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.event(%@)",
                                                        json(@{@"t" : @"updateReady", @"version" : version ?: @""})]
           completionHandler:nil];
}

- (void)flushThen:(void (^)(void))done {
    if (!_web) return done();
    __block BOOL called = NO;
    void (^once)(void) = ^{
      if (called) return;
      called = YES;
      done();
    };
    [_web callAsyncJavaScript:@"if (window.togedaApp) await window.togedaApp.flush()"
                    arguments:@{}
                      inFrame:nil
               inContentWorld:WKContentWorld.pageWorld
            completionHandler:^(id, NSError*) { once(); }];
    // A page that hangs mustn't keep the window open: its edits are on disk within moments anyway.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(3 * NSEC_PER_SEC)), dispatch_get_main_queue(), once);
}

// ---------- The page's messages ----------

- (void)userContentController:(WKUserContentController*)ucc didReceiveScriptMessage:(WKScriptMessage*)m {
    if (![m.body isKindOfClass:NSDictionary.class]) return;
    if (![[self originOf:m.frameInfo.securityOrigin] isEqualToString:self.origin]) return;  // only our page
    NSDictionary* msg = m.body;
    NSString* t = [msg[@"t"] isKindOfClass:NSString.class] ? msg[@"t"] : @"";
    NSNumber* rid = [msg[@"id"] isKindOfClass:NSNumber.class] ? msg[@"id"] : @0;
    __weak TBStudio* weakSelf = self;
    if (gStudioTest.message && gStudioTest.message(msg, ^(NSDictionary* r) {
          NSMutableDictionary* out = [r mutableCopy];
          out[@"id"] = rid;
          [weakSelf reply:out];
        }))
        return;
    if ([t isEqualToString:@"hello"]) {
        NSString* v = [_host studioPendingUpdate];
        [self reply:@{@"id" : rid, @"update" : v ?: @""}];
    } else if ([t isEqualToString:@"signIn"]) {
        NSURL* u = [msg[@"url"] isKindOfClass:NSString.class] ? [NSURL URLWithString:msg[@"url"]] : nil;
        if (!u || ![u.scheme isEqualToString:@"https"]) return [self reply:@{@"id" : rid, @"error" : @"Couldn't start sign-in."}];
        [self signIn:u replyTo:rid];
    } else if ([t isEqualToString:@"open"]) {
        NSURL* u = [msg[@"url"] isKindOfClass:NSString.class] ? [NSURL URLWithString:msg[@"url"]] : nil;
        if (u && outsideScheme(u)) [NSWorkspace.sharedWorkspace openURL:u];
    } else if ([t isEqualToString:@"menus"]) {
        if ([msg[@"menus"] isKindOfClass:NSArray.class]) [_host studioMenus:msg[@"menus"]];
    } else if ([t isEqualToString:@"editing"]) {
        [_host studioEditing:[msg[@"on"] isKindOfClass:NSNumber.class] && [msg[@"on"] boolValue]];
    } else if ([t isEqualToString:@"dragWindow"]) {
        NSEvent* down = ((TBWebView*)_web).lastDown;
        if (down) [_window performWindowDragWithEvent:down];
    } else if ([t isEqualToString:@"zoomWindow"]) {
        // A double-click on the toolbar does what System Settings says for title bars.
        NSString* act = [NSUserDefaults.standardUserDefaults stringForKey:@"AppleActionOnDoubleClick"];
        if ([act isEqualToString:@"Minimize"]) [_window performMiniaturize:nil];
        else if (![act isEqualToString:@"None"]) [_window performZoom:nil];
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

// Google refuses sign-in inside app web views, so Apple's sign-in sheet does
// it (with Safari's Google sign-in) and hands back the togeda://auth address.
- (void)signIn:(NSURL*)url replyTo:(NSNumber*)rid {
    [_auth cancel];
    __weak TBStudio* weakSelf = self;
    _auth = [[ASWebAuthenticationSession alloc]
              initWithURL:url
        callbackURLScheme:@"togeda"
        completionHandler:^(NSURL* back, NSError* error) {
          dispatch_async(dispatch_get_main_queue(), ^{
            TBStudio* s = weakSelf;
            if (!s) return;
            s->_auth = nil;
            if (back) return [s reply:@{@"id" : rid, @"url" : back.absoluteString}];
            const bool canceled = [error.domain isEqualToString:ASWebAuthenticationSessionErrorDomain] &&
                                  error.code == ASWebAuthenticationSessionErrorCodeCanceledLogin;
            [s reply:@{@"id" : rid, @"error" : canceled ? @"canceled" : (error.localizedDescription ?: @"Sign-in didn't finish.")}];
          });
        }];
    _auth.presentationContextProvider = self;
    _auth.prefersEphemeralWebBrowserSession = NO;
    if (![_auth start]) {
        _auth = nil;
        [self reply:@{@"id" : rid, @"error" : @"Couldn't open the sign-in sheet."}];
    }
}

- (ASPresentationAnchor)presentationAnchorForWebAuthenticationSession:(ASWebAuthenticationSession*)session {
    return _window;
}

// ---------- Navigation: our page stays, other sites open in the browser ----------

- (void)webView:(WKWebView*)w
    decidePolicyForNavigationAction:(WKNavigationAction*)a
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    if (a.shouldPerformDownload) return decide(WKNavigationActionPolicyDownload);
    NSURL* u = a.request.URL;
    const bool ours = [[NSString stringWithFormat:@"%@://%@:%@", u.scheme, u.host, u.port] isEqualToString:self.origin];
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
    if (w.URL) _lastURL = w.URL;
    if (_recovered) {  // the flag went in with this load; not the next one
        WKUserContentController* ucc = w.configuration.userContentController;
        NSArray* keep = [ucc.userScripts filteredArrayUsingPredicate:[NSPredicate predicateWithBlock:^BOOL(id x, NSDictionary*) {
                                           return x != self->_recovered;
                                         }]];
        [ucc removeAllUserScripts];
        for (WKUserScript* u in keep) [ucc addUserScript:u];
        _recovered = nil;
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
    NSURL* at = w.URL ?: _lastURL ?: _url;
    WKUserContentController* ucc = w.configuration.userContentController;
    _recovered = [[WKUserScript alloc] initWithSource:@"try{sessionStorage.setItem('togeda.recovered','1')}catch(e){}"
                                        injectionTime:WKUserScriptInjectionTimeAtDocumentStart
                                     forMainFrameOnly:YES];
    [ucc addUserScript:_recovered];
    [w loadRequest:[NSURLRequest requestWithURL:at]];
}

// What quitting or an update's restart would stop on the page (app.ts busy()); [] after 2 s without an answer.
- (void)busyThen:(void (^)(NSArray<NSString*>*))done {
    if (!_web) return done(@[]);
    __block BOOL called = NO;
    void (^once)(NSArray*) = ^(NSArray* list) {
      if (called) return;
      called = YES;
      done(list);
    };
    [_web callAsyncJavaScript:@"return window.togedaApp && window.togedaApp.busy ? window.togedaApp.busy() : []"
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
    // Nothing plays on with the window gone: the page and its engine go with it.
    [_auth cancel];
    _auth = nil;
    [_web.configuration.userContentController removeScriptMessageHandlerForName:@"togeda"];
    _web.navigationDelegate = nil;
    _web.UIDelegate = nil;
    [_web removeFromSuperview];
    _web = nil;
    _window.delegate = nil;
    _window = nil;
    _closing = NO;
    [_host studioDidClose];
}

@end
