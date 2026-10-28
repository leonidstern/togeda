// Togeda Bridge for macOS: a small window around the bridge core. It shows the
// pairing code or who is connected, which plug-in formats the DAW lists, a
// Safari set-up link when needed, and it asks before any plug-in loads
// (security critique 1). Everything else (new code, rescan, forget browsers)
// is in the app menu.
// A normal Dock app, not a menu-bar agent: plug-in editor windows need a
// foreground app for focus and keyboard input (host critique 11).
#import <AppKit/AppKit.h>
#import <Sparkle/Sparkle.h>

#include <cstring>
#include <memory>

#include "Bridge.h"
#include "Scan.h"
#include "ClapHost.h"
#include "Vst3Host.h"

namespace bridge {
std::unique_ptr<Host> makeAuHost();
}

using namespace bridge;

namespace {

void postMain(std::function<void()> fn) {
    auto* heap = new std::function<void()>(std::move(fn));
    dispatch_async_f(dispatch_get_main_queue(), heap, [](void* p) {
        auto* f = static_cast<std::function<void()>*>(p);
        (*f)();
        delete f;
    });
}

NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()] ?: @""; }

NSTextField* label(NSString* text, CGFloat size, NSFontWeight weight) {
    NSTextField* l = [NSTextField labelWithString:text];
    l.font = [NSFont systemFontOfSize:size weight:weight];
    l.translatesAutoresizingMaskIntoConstraints = NO;
    l.lineBreakMode = NSLineBreakByWordWrapping;
    l.maximumNumberOfLines = 0;
    return l;
}

std::string host(const std::string& origin) {
    const auto p = origin.find("://");
    return p == std::string::npos ? origin : origin.substr(p + 3);
}

}  // namespace

@interface AppDelegate : NSObject <NSApplicationDelegate, SPUUpdaterDelegate>
@end

@implementation AppDelegate {
    std::unique_ptr<Bridge> _bridge;
    NSWindow* _window;
    NSView* _dot;
    NSTextField* _state;
    NSTextField* _code;
    NSButton* _copy;
    NSTextField* _detail;
    NSButton* _safari;
    NSTextField* _footer;
    NSStackView* _formats;
    NSTextField* _skipped;
    NSButton* _retry;
    id<NSObject> _activity;
    BOOL _trusted;
    SPUStandardUpdaterController* _updater;
    void (^_installUpdate)(void);
}

- (void)applicationDidFinishLaunching:(NSNotification*)n {
    if (const char* look = getenv("DAW_BRIDGE_APPEARANCE"))
        NSApp.appearance = [NSAppearance appearanceNamed:strcmp(look, "dark") == 0 ? NSAppearanceNameDarkAqua
                                                                                   : NSAppearanceNameAqua];
    // Updates (Sparkle): checked hourly, downloaded quietly and installed while
    // no audio goes through the bridge (installWhenIdle). Builds without the
    // public key (local ones) don't check.
    NSString* edKey = NSBundle.mainBundle.infoDictionary[@"SUPublicEDKey"];
    if ([edKey isKindOfClass:NSString.class] && edKey.length > 0 && !getenv("DAW_BRIDGE_SNAPSHOT"))
        _updater = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES updaterDelegate:self userDriverDelegate:nil];
    [self buildMenu];
    [self buildWindow];

    // Keep processing on time while the browser is in front (no App Nap): host critique 10.
    _activity = [[NSProcessInfo processInfo]
        beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical
                          reason:@"Processing audio for browser DAW tracks"];

    NSURL* support = [[NSFileManager defaultManager] URLsForDirectory:NSApplicationSupportDirectory
                                                            inDomains:NSUserDomainMask].firstObject;
    BridgeOptions o;
    // its data keeps the folder of the bridge's first name, so pairings, the certificate and Places
    // survive the rename to Togeda Bridge (2026-10-27)
    o.dataDir = fs::path(support.path.UTF8String) / "DAW Bridge";
    if (const char* extra = getenv("DAW_BRIDGE_ORIGINS")) o.extraOrigins.push_back(extra);

    Platform p;
    p.postMain = postMain;
    __weak AppDelegate* weakSelf = self;
    p.changed = [weakSelf] { [weakSelf refresh]; };
    p.pickFolder = [weakSelf](std::function<void(std::string)> done) { [weakSelf pickFolder:std::move(done)]; };
    _bridge = std::make_unique<Bridge>(o, p);
    _bridge->addHost(makeAuHost());
    _bridge->addHost(makeVst3Host(o.dataDir, {}));
    _bridge->addHost(makeClapHost(o.dataDir, {}, postMain));
    _bridge->setMidi(makeSystemMidi());
    [self buildFormats];
    _bridge->start();
    [self checkTrust];
    [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer*) { [weakSelf refresh]; }];
    [self refresh];

    // CI: DAW_BRIDGE_SNAPSHOT=<file.png> saves the window and quits
    // (DAW_BRIDGE_SNAPSHOT_STATE=connected shows a made-up connection).
    if (const char* shot = getenv("DAW_BRIDGE_SNAPSHOT")) {
        const std::string path = shot;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
          AppDelegate* s = weakSelf;
          if (!s) return;
          [s refresh];
          NSView* v = s->_window.contentView.superview ?: s->_window.contentView;  // with the window buttons
          [v layoutSubtreeIfNeeded];
          NSBitmapImageRep* rep = [v bitmapImageRepForCachingDisplayInRect:v.bounds];
          [v cacheDisplayInRect:v.bounds toBitmapImageRep:rep];
          [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:ns(path) atomically:YES];
          [NSApp terminate:nil];
        });
    }
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app { return NO; }
- (BOOL)applicationShouldHandleReopen:(NSApplication*)app hasVisibleWindows:(BOOL)visible {
    [_window makeKeyAndOrderFront:nil];
    return YES;
}
- (void)applicationWillTerminate:(NSNotification*)n { _bridge.reset(); }

// Everything that isn't the code or the connection lives in the menu.
- (void)buildMenu {
    NSMenu* bar = [NSMenu new];
    NSMenuItem* appItem = [NSMenuItem new];
    [bar addItem:appItem];
    NSMenu* appMenu = [NSMenu new];
    [appMenu addItemWithTitle:@"Show Togeda Bridge" action:@selector(showWindow:) keyEquivalent:@"0"];
    if (_updater) {
        NSMenuItem* check = [appMenu addItemWithTitle:@"Check for Updates…" action:@selector(checkForUpdates:) keyEquivalent:@""];
        check.target = _updater;
    }
    [appMenu addItem:[NSMenuItem separatorItem]];
    [appMenu addItemWithTitle:@"New Pairing Code" action:@selector(newCode:) keyEquivalent:@"n"];
    [appMenu addItemWithTitle:@"Rescan Plug-ins" action:@selector(rescan:) keyEquivalent:@"r"];
    [appMenu addItemWithTitle:@"Set Up Safari…" action:@selector(trust:) keyEquivalent:@""];
    [appMenu addItemWithTitle:@"Forget Paired Browsers" action:@selector(forget:) keyEquivalent:@""];
    [appMenu addItem:[NSMenuItem separatorItem]];
    [appMenu addItemWithTitle:@"Hide Togeda Bridge" action:@selector(hide:) keyEquivalent:@"h"];
    [appMenu addItemWithTitle:@"Quit Togeda Bridge" action:@selector(terminate:) keyEquivalent:@"q"];
    appItem.submenu = appMenu;
    // Edit menu: plug-in editors need copy, paste and select all in their text fields.
    NSMenuItem* editItem = [NSMenuItem new];
    [bar addItem:editItem];
    NSMenu* edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    [edit addItemWithTitle:@"Undo" action:NSSelectorFromString(@"undo:") keyEquivalent:@"z"];
    [edit addItemWithTitle:@"Redo" action:NSSelectorFromString(@"redo:") keyEquivalent:@"Z"];
    [edit addItem:[NSMenuItem separatorItem]];
    [edit addItemWithTitle:@"Cut" action:@selector(cut:) keyEquivalent:@"x"];
    [edit addItemWithTitle:@"Copy" action:@selector(copy:) keyEquivalent:@"c"];
    [edit addItemWithTitle:@"Paste" action:@selector(paste:) keyEquivalent:@"v"];
    [edit addItemWithTitle:@"Select All" action:@selector(selectAll:) keyEquivalent:@"a"];
    editItem.submenu = edit;
    NSMenuItem* windowItem = [NSMenuItem new];
    [bar addItem:windowItem];
    NSMenu* window = [[NSMenu alloc] initWithTitle:@"Window"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    [window addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    windowItem.submenu = window;
    NSApp.windowsMenu = window;
    NSApp.mainMenu = bar;
}

- (void)showWindow:(id)sender {
    [_window makeKeyAndOrderFront:nil];
}

// One small window: a status line, the pairing code (or who is connected),
// checkboxes for the formats the DAW lists, and a quiet footer. No title
// text, no buttons unless Safari needs setting up.
- (void)buildWindow {
    _window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 280, 200)
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                    NSWindowStyleMaskMiniaturizable |
                                                    NSWindowStyleMaskFullSizeContentView
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"Togeda Bridge";
    _window.titleVisibility = NSWindowTitleHidden;
    _window.titlebarAppearsTransparent = YES;
    _window.movableByWindowBackground = YES;
    _window.releasedWhenClosed = NO;

    _dot = [NSView new];
    _dot.wantsLayer = YES;
    _dot.layer.cornerRadius = 3.5;
    _dot.translatesAutoresizingMaskIntoConstraints = NO;
    [_dot.widthAnchor constraintEqualToConstant:7].active = YES;
    [_dot.heightAnchor constraintEqualToConstant:7].active = YES;
    _state = label(@"", 12, NSFontWeightMedium);
    _state.textColor = NSColor.secondaryLabelColor;
    NSStackView* stateRow = [NSStackView stackViewWithViews:@[ _dot, _state ]];
    stateRow.spacing = 6;
    stateRow.alignment = NSLayoutAttributeCenterY;

    _code = label(@"", 34, NSFontWeightLight);
    _code.font = [NSFont monospacedDigitSystemFontOfSize:34 weight:NSFontWeightLight];
    _code.alignment = NSTextAlignmentCenter;
    _code.selectable = YES;
    _detail = label(@"", 11, NSFontWeightRegular);
    _detail.textColor = NSColor.secondaryLabelColor;
    _detail.alignment = NSTextAlignmentCenter;

    // Leo 2026-10-27: a button to copy the code, to paste it in the DAW.
    _copy = [NSButton buttonWithTitle:@"Copy Code" target:self action:@selector(copyCode:)];
    _copy.bezelStyle = NSBezelStyleRounded;
    _copy.controlSize = NSControlSizeSmall;
    _copy.font = [NSFont systemFontOfSize:11];

    _safari = [NSButton buttonWithTitle:@"Set up Safari" target:self action:@selector(trust:)];
    _safari.bordered = NO;
    _safari.contentTintColor = NSColor.linkColor;
    _safari.font = [NSFont systemFontOfSize:11];

    // Which plug-in formats the DAW lists (filled once the hosts exist).
    _formats = [NSStackView new];
    _formats.spacing = 12;

    // Plug-ins the scan skipped (Scan.h), by name, with Rescan as a button.
    _skipped = label(@"", 11, NSFontWeightRegular);
    _skipped.textColor = NSColor.secondaryLabelColor;
    _skipped.alignment = NSTextAlignmentCenter;
    _retry = [NSButton buttonWithTitle:@"Try Again" target:self action:@selector(rescan:)];
    _retry.bezelStyle = NSBezelStyleRounded;
    _retry.controlSize = NSControlSizeSmall;
    _retry.font = [NSFont systemFontOfSize:11];

    _footer = label(@"", 10, NSFontWeightRegular);
    _footer.textColor = NSColor.tertiaryLabelColor;
    _footer.alignment = NSTextAlignmentCenter;

    NSStackView* stack =
        [NSStackView stackViewWithViews:@[ stateRow, _code, _copy, _detail, _safari, _formats, _skipped, _retry, _footer ]];
    stack.orientation = NSUserInterfaceLayoutOrientationVertical;
    stack.alignment = NSLayoutAttributeCenterX;
    stack.spacing = 6;
    [stack setCustomSpacing:14 afterView:stateRow];
    [stack setCustomSpacing:14 afterView:_detail];
    [stack setCustomSpacing:10 afterView:_formats];
    stack.edgeInsets = NSEdgeInsetsMake(34, 20, 16, 20);  // top clears the window buttons
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    [_detail.widthAnchor constraintLessThanOrEqualToConstant:240].active = YES;
    [_skipped.widthAnchor constraintLessThanOrEqualToConstant:240].active = YES;

    NSView* content = _window.contentView;
    [content addSubview:stack];
    [NSLayoutConstraint activateConstraints:@[
        [stack.leadingAnchor constraintEqualToAnchor:content.leadingAnchor],
        [stack.trailingAnchor constraintEqualToAnchor:content.trailingAnchor],
        [stack.topAnchor constraintEqualToAnchor:content.topAnchor],
        [stack.bottomAnchor constraintEqualToAnchor:content.bottomAnchor],
        [content.widthAnchor constraintEqualToConstant:280],
    ]];
    [_window center];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (void)buildFormats {
    for (const auto& f : _bridge->formats()) {
        if (f == "Test") continue;
        NSButton* b = [NSButton checkboxWithTitle:ns(f) target:self action:@selector(formatToggled:)];
        b.identifier = ns(f);
        b.font = [NSFont systemFontOfSize:11];
        b.controlSize = NSControlSizeSmall;
        b.toolTip = [NSString stringWithFormat:@"List %@ plug-ins in the DAW", ns(f)];
        [_formats addArrangedSubview:b];
    }
}

- (void)formatToggled:(NSButton*)sender {
    _bridge->setFormatShown(sender.identifier.UTF8String, sender.state == NSControlStateValueOn);
}

// Sparkle has downloaded an update: install it now (the app quits, updates and
// opens again, and the page reconnects) unless audio is going through.
- (BOOL)updater:(SPUUpdater*)updater
    willInstallUpdateOnQuit:(SUAppcastItem*)item
    immediateInstallationBlock:(void (^)(void))install {
    _installUpdate = install;
    [self installWhenIdle];
    return YES;
}

- (void)installWhenIdle {
    if (!_installUpdate || !_bridge || _bridge->status().playing) return;
    void (^install)(void) = _installUpdate;
    _installUpdate = nil;
    install();
}

- (void)refresh {
    if (!_bridge) return;
    [self installWhenIdle];
    BridgeStatus st = _bridge->status();
    if (const char* fake = getenv("DAW_BRIDGE_SNAPSHOT_STATE"); fake && strcmp(fake, "connected") == 0) {
        BridgeStatus::Client c;
        c.origin = "https://studio.togeda.app";
        c.name = "Chrome";
        c.authed = true;
        c.tracks = 3;
        c.instances = 5;
        st.clients = {c};
        _trusted = YES;
    }

    int instances = 0;
    const BridgeStatus::Client* paired = nullptr;
    for (const auto& c : st.clients) {
        instances += c.instances;
        if (c.authed && !paired) paired = &c;
    }
    NSColor* dot;
    if (!st.error.empty() || !st.listening) {
        dot = NSColor.systemRedColor;
        _state.stringValue = ns(st.error.empty() ? "Not running" : st.error);
    } else if (paired) {
        dot = NSColor.systemGreenColor;
        _state.stringValue = st.clients.size() > 1 ? [NSString stringWithFormat:@"%zu browsers connected", st.clients.size()]
                                                    : @"Connected";
    } else {
        dot = NSColor.tertiaryLabelColor;
        _state.stringValue = @"Waiting for the DAW";
    }
    _dot.layer.backgroundColor = dot.CGColor;

    if (paired) {
        _code.stringValue = ns(paired->name.empty() ? "Browser" : paired->name);
        _code.font = [NSFont systemFontOfSize:22 weight:NSFontWeightRegular];
        _detail.stringValue =
            instances ? [NSString stringWithFormat:@"%s\n%d plug-in%s running", host(paired->origin).c_str(), instances,
                                                   instances == 1 ? "" : "s"]
                      : ns(host(paired->origin));
    } else if (st.pairingPaused) {
        // Wrong codes came in (Bridge.cpp kMaxWrongCodes): nothing pairs until a new code.
        _code.stringValue = @"Pairing paused";
        _code.font = [NSFont systemFontOfSize:22 weight:NSFontWeightRegular];
        _detail.stringValue = @"Wrong codes were typed. Choose New Pairing Code (⌘N) to pair.";
    } else {
        _code.stringValue = st.code.size() == 6 ? [NSString stringWithFormat:@"%s %s", st.code.substr(0, 3).c_str(),
                                                                             st.code.substr(3).c_str()]
                                                : ns(st.code);
        _code.font = [NSFont monospacedDigitSystemFontOfSize:34 weight:NSFontWeightLight];
        _detail.stringValue = @"Enter this code in the DAW to connect.";
    }
    _copy.hidden = paired || st.code.size() != 6;
    _safari.hidden = _trusted || !st.tls;
    for (NSButton* b in _formats.arrangedSubviews)
        b.state = _bridge->formatShown(b.identifier.UTF8String) ? NSControlStateValueOn : NSControlStateValueOff;
    std::string skipped;
    for (const auto& n : st.skipped) skipped += (skipped.empty() ? "" : ", ") + n;
    _skipped.stringValue = st.skipped.empty() ? @""
                                              : [NSString stringWithFormat:@"Skipped, crashed or didn't finish loading: %s",
                                                                           skipped.c_str()];
    _skipped.hidden = _retry.hidden = st.skipped.empty() || st.scanning;
    _footer.stringValue = [NSString stringWithFormat:@"%d plug-ins%@ · CPU %.0f%%", st.plugins,
                                                     st.scanning ? @", looking for more…" : @"", st.cpu];
}

- (void)checkTrust {
    __weak AppDelegate* weakSelf = self;
    const fs::path dir = _bridge->dataDir();
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
      const bool trusted = identityTrusted(dir);
      dispatch_async(dispatch_get_main_queue(), ^{
        AppDelegate* s = weakSelf;
        if (!s) return;
        s->_trusted = trusted;
        [s refresh];
      });
    });
}

- (BOOL)validateMenuItem:(NSMenuItem*)item {
    if (item.action == @selector(trust:)) return !_trusted;
    return YES;
}

- (void)newCode:(id)sender { _bridge->newCode(); }

- (void)copyCode:(id)sender {
    const std::string code = _bridge->status().code;
    if (code.empty()) return;
    [NSPasteboard.generalPasteboard clearContents];
    [NSPasteboard.generalPasteboard setString:ns(code) forType:NSPasteboardTypeString];
    _copy.title = @"Copied";
    __weak NSButton* button = _copy;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(1.5 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      button.title = @"Copy Code";
    });
}
- (void)rescan:(id)sender { _bridge->rescan(); }
- (void)forget:(id)sender { _bridge->forgetPairings(); }

- (void)trust:(id)sender {
    NSAlert* a = [NSAlert new];
    a.messageText = @"Set up Safari?";
    a.informativeText =
        @"Safari only connects to Togeda Bridge over an encrypted connection. Togeda Bridge made its own certificate for "
        @"127.0.0.1 (this Mac only) when it first started, and threw away the key that signed it, so it can never "
        @"sign anything else.\n\nmacOS asks for your password next.";
    [a addButtonWithTitle:@"Continue"];
    [a addButtonWithTitle:@"Cancel"];
    if ([a runModal] != NSAlertFirstButtonReturn) return;
    __weak AppDelegate* weakSelf = self;
    const fs::path dir = _bridge->dataDir();
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      std::string err;
      const bool ok = trustAuthority(dir, err);
      dispatch_async(dispatch_get_main_queue(), ^{
        AppDelegate* s = weakSelf;
        if (!s) return;
        if (!ok) {
            NSAlert* e = [NSAlert new];
            e.messageText = @"The certificate was not added";
            e.informativeText = ns(err);
            [e runModal];
        }
        [s checkTrust];
      });
    });
}

// "Add Folder…" in a page's Places: the folder is picked here, never by the page.
- (void)pickFolder:(std::function<void(std::string)>)done {
    auto answer = std::make_shared<std::function<void(std::string)>>(std::move(done));
    dispatch_async(dispatch_get_main_queue(), ^{
      NSOpenPanel* panel = [NSOpenPanel openPanel];
      panel.canChooseDirectories = YES;
      panel.canChooseFiles = NO;
      panel.allowsMultipleSelection = NO;
      panel.prompt = @"Add to Places";
      panel.message = @"Choose a folder of samples or stems. Browsers paired with Togeda Bridge can list and read "
                      @"the audio files in it.";
      [NSApp activateIgnoringOtherApps:YES];
      const bool ok = [panel runModal] == NSModalResponseOK && panel.URL.path;
      (*answer)(ok ? std::string(panel.URL.path.UTF8String) : std::string());
    });
}

@end

int main(int argc, const char* argv[]) {
    @autoreleasepool {
        int rc = 0;
        // A scan helper (Scan.h), only when the app's Togeda Bridge Helper.app
        // is missing: run from here, each helper shows in the Dock.
        if (runScanHelper(argc, argv, rc)) return rc;
        NSApplication* app = [NSApplication sharedApplication];
        app.activationPolicy = NSApplicationActivationPolicyRegular;
        AppDelegate* d = [AppDelegate new];
        app.delegate = d;
        [app run];
    }
    return 0;
}
