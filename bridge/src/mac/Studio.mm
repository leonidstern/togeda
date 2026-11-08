#import "Studio.h"

#import <AuthenticationServices/AuthenticationServices.h>
#import <WebKit/WebKit.h>

// What the page may ask (web/src/app.ts): signIn, open, hello, checkUpdates,
// installUpdate. Songs in a folder go through Bridge's own socket instead
// (core/SongFolders.h, web/src/arrange/songFolder.ts). Answers go back through window.togedaApp.reply, events
// through window.togedaApp.event.

namespace {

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
- (BOOL)key { return _window != nil && _window.isKeyWindow; }

- (NSString*)origin {
    return [NSString stringWithFormat:@"%@://%@:%@", _url.scheme, _url.host, _url.port];
}

- (void)show {
    if (!_window) [self build];
    [_window makeKeyAndOrderFront:nil];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

- (void)build {
    WKWebViewConfiguration* cfg = [WKWebViewConfiguration new];
    cfg.websiteDataStore = WKWebsiteDataStore.defaultDataStore;  // the page's songs and audio stay between launches
    cfg.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeNone;
    cfg.applicationNameForUserAgent = @"Togeda";
    if (@available(macOS 12.3, *)) cfg.preferences.elementFullscreenEnabled = YES;  // the picture's Full Screen
    WKUserContentController* ucc = [WKUserContentController new];
    [ucc addScriptMessageHandler:self name:@"togeda"];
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
    cfg.userContentController = ucc;

    _web = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 1440, 900) configuration:cfg];
    _web.navigationDelegate = self;
    _web.UIDelegate = self;
    _web.allowsMagnification = NO;
    _web.allowsBackForwardNavigationGestures = NO;
    if (@available(macOS 13.3, *)) _web.inspectable = YES;  // Safari's Develop menu
    [_web setValue:@NO forKey:@"drawsBackground"];        // no white flash before the page's dark background

    _window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 1440, 900)
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                    NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"Togeda";
    _window.releasedWhenClosed = NO;
    _window.delegate = self;
    _window.minSize = NSMakeSize(960, 600);
    _window.backgroundColor = [NSColor colorWithSRGBRed:0x1e / 255.0 green:0x1e / 255.0 blue:0x1e / 255.0 alpha:1];
    _window.collectionBehavior |= NSWindowCollectionBehaviorFullScreenPrimary;
    _window.tabbingMode = NSWindowTabbingModeDisallowed;
    _window.contentView = _web;
    [_window center];
    [_window setFrameAutosaveName:@"TogedaWindow"];
    [_web loadRequest:[NSURLRequest requestWithURL:_url]];
}

- (void)reply:(NSDictionary*)r {
    [_web evaluateJavaScript:[NSString stringWithFormat:@"window.togedaApp&&window.togedaApp.reply(%@)", json(r)]
           completionHandler:nil];
}

- (void)reloadPage {
    [_web reload];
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
- (void)webViewWebContentProcessDidTerminate:(WKWebView*)w {
    [w loadRequest:[NSURLRequest requestWithURL:_url]];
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
    NSOpenPanel* panel = [NSOpenPanel openPanel];
    panel.allowsMultipleSelection = p.allowsMultipleSelection;
    panel.canChooseDirectories = p.allowsDirectories;
    panel.canChooseFiles = YES;
    [panel beginSheetModalForWindow:_window
                  completionHandler:^(NSModalResponse r) { done(r == NSModalResponseOK ? panel.URLs : nil); }];
}

// Exports and Save to Computer: a save sheet with the page's file name.
- (void)download:(WKDownload*)d
    decideDestinationUsingResponse:(NSURLResponse*)r
                 suggestedFilename:(NSString*)name
                 completionHandler:(void (^)(NSURL*))done {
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
                    [NSFileManager.defaultManager removeItemAtURL:panel.URL error:nil];  // Replace was chosen
                    done(panel.URL);
                  }];
}

- (void)download:(WKDownload*)d didFailWithError:(NSError*)e resumeData:(NSData*)resume {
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
