// DAW Bridge for macOS: a small window around the bridge core. It shows the
// pairing code, the Safari certificate step, the plug-ins found and who is
// connected, and it asks before any plug-in loads (security critique 1).
// A normal Dock app, not a menu-bar agent: plug-in editor windows need a
// foreground app for focus and keyboard input (host critique 11).
#import <AppKit/AppKit.h>

#include <deque>
#include <memory>

#include "Bridge.h"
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

@interface AppDelegate : NSObject <NSApplicationDelegate>
@end

@implementation AppDelegate {
    std::unique_ptr<Bridge> _bridge;
    NSWindow* _window;
    NSTextField* _status;
    NSTextField* _code;
    NSTextField* _safari;
    NSButton* _trust;
    NSTextField* _plugins;
    NSTextField* _clients;
    NSTextField* _cpu;
    id<NSObject> _activity;
    BOOL _trusted;
    BOOL _asking;
    std::deque<std::pair<ApprovalRequest, std::function<void(bool)>>> _approvals;
}

- (void)applicationDidFinishLaunching:(NSNotification*)n {
    [self buildMenu];
    [self buildWindow];

    // Keep processing on time while the browser is in front (no App Nap): host critique 10.
    _activity = [[NSProcessInfo processInfo]
        beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical
                          reason:@"Processing audio for browser DAW tracks"];

    NSURL* support = [[NSFileManager defaultManager] URLsForDirectory:NSApplicationSupportDirectory
                                                            inDomains:NSUserDomainMask].firstObject;
    BridgeOptions o;
    o.dataDir = fs::path(support.path.UTF8String) / "DAW Bridge";
    if (const char* extra = getenv("DAW_BRIDGE_ORIGINS")) o.extraOrigins.push_back(extra);

    Platform p;
    p.postMain = postMain;
    __weak AppDelegate* weakSelf = self;
    p.askApproval = [weakSelf](const ApprovalRequest& r, std::function<void(bool)> answer) {
        [weakSelf queueApproval:r answer:std::move(answer)];
    };
    p.changed = [weakSelf] { [weakSelf refresh]; };
    _bridge = std::make_unique<Bridge>(o, p);
    _bridge->addHost(makeAuHost());
    _bridge->addHost(makeVst3Host(o.dataDir, {}));
    _bridge->start();
    [self checkTrust];
    [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer*) { [weakSelf refresh]; }];
    [self refresh];
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app { return NO; }
- (BOOL)applicationShouldHandleReopen:(NSApplication*)app hasVisibleWindows:(BOOL)visible {
    [_window makeKeyAndOrderFront:nil];
    return YES;
}
- (void)applicationWillTerminate:(NSNotification*)n { _bridge.reset(); }

- (void)buildMenu {
    NSMenu* bar = [NSMenu new];
    NSMenuItem* appItem = [NSMenuItem new];
    [bar addItem:appItem];
    NSMenu* appMenu = [NSMenu new];
    [appMenu addItemWithTitle:@"Show DAW Bridge" action:@selector(showWindow:) keyEquivalent:@"0"];
    [appMenu addItem:[NSMenuItem separatorItem]];
    [appMenu addItemWithTitle:@"Hide DAW Bridge" action:@selector(hide:) keyEquivalent:@"h"];
    [appMenu addItemWithTitle:@"Quit DAW Bridge" action:@selector(terminate:) keyEquivalent:@"q"];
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

- (void)buildWindow {
    _window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 420, 400)
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                    NSWindowStyleMaskMiniaturizable
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"DAW Bridge";
    _window.releasedWhenClosed = NO;

    NSTextField* codeTitle = label(@"Pairing code", 12, NSFontWeightSemibold);
    _code = label(@"", 30, NSFontWeightMedium);
    _code.font = [NSFont monospacedDigitSystemFontOfSize:30 weight:NSFontWeightMedium];
    _code.selectable = YES;
    NSTextField* codeHint = label(@"Type this code in the DAW (Plug-ins → Connect) to pair a browser.", 11,
                                  NSFontWeightRegular);
    codeHint.textColor = NSColor.secondaryLabelColor;
    NSButton* newCode = [NSButton buttonWithTitle:@"New Code" target:self action:@selector(newCode:)];

    _safari = label(@"", 12, NSFontWeightRegular);
    _trust = [NSButton buttonWithTitle:@"Trust for Safari…" target:self action:@selector(trust:)];

    _plugins = label(@"", 12, NSFontWeightRegular);
    NSButton* rescan = [NSButton buttonWithTitle:@"Rescan" target:self action:@selector(rescan:)];

    NSTextField* connTitle = label(@"Connected", 12, NSFontWeightSemibold);
    _clients = label(@"", 12, NSFontWeightRegular);
    _cpu = label(@"", 11, NSFontWeightRegular);
    _cpu.textColor = NSColor.secondaryLabelColor;
    _status = label(@"", 11, NSFontWeightRegular);
    _status.textColor = NSColor.secondaryLabelColor;
    NSButton* forget = [NSButton buttonWithTitle:@"Forget Paired Browsers" target:self action:@selector(forget:)];

    auto row = ^NSStackView*(NSArray<NSView*>* views) {
      NSStackView* s = [NSStackView stackViewWithViews:views];
      s.orientation = NSUserInterfaceLayoutOrientationHorizontal;
      s.alignment = NSLayoutAttributeCenterY;
      s.spacing = 10;
      return s;
    };
    NSStackView* stack = [NSStackView stackViewWithViews:@[
        codeTitle, row(@[ _code, newCode ]), codeHint, [NSBox new], row(@[ _safari, _trust ]),
        row(@[ _plugins, rescan ]), [NSBox new], connTitle, _clients, _cpu, [NSBox new], row(@[ _status, forget ])
    ]];
    stack.orientation = NSUserInterfaceLayoutOrientationVertical;
    stack.alignment = NSLayoutAttributeLeading;
    stack.spacing = 8;
    stack.edgeInsets = NSEdgeInsetsMake(18, 20, 18, 20);
    stack.translatesAutoresizingMaskIntoConstraints = NO;
    for (NSView* v in stack.arrangedSubviews)
        if ([v isKindOfClass:[NSBox class]]) {
            ((NSBox*)v).boxType = NSBoxSeparator;
            [v.widthAnchor constraintEqualToConstant:380].active = YES;
        }
    [_clients.widthAnchor constraintLessThanOrEqualToConstant:380].active = YES;
    [codeHint.widthAnchor constraintLessThanOrEqualToConstant:380].active = YES;
    [_safari.widthAnchor constraintLessThanOrEqualToConstant:250].active = YES;
    [_status.widthAnchor constraintLessThanOrEqualToConstant:200].active = YES;

    NSView* content = _window.contentView;
    [content addSubview:stack];
    [NSLayoutConstraint activateConstraints:@[
        [stack.leadingAnchor constraintEqualToAnchor:content.leadingAnchor],
        [stack.trailingAnchor constraintEqualToAnchor:content.trailingAnchor],
        [stack.topAnchor constraintEqualToAnchor:content.topAnchor],
        [stack.bottomAnchor constraintEqualToAnchor:content.bottomAnchor],
    ]];
    [_window center];
    [_window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (void)refresh {
    if (!_bridge) return;
    const BridgeStatus st = _bridge->status();
    NSString* code = st.code.size() == 6 ? [NSString stringWithFormat:@"%s %s", st.code.substr(0, 3).c_str(),
                                                                      st.code.substr(3).c_str()]
                                         : ns(st.code);
    _code.stringValue = code;
    _status.stringValue = st.listening ? [NSString stringWithFormat:@"Listening on 127.0.0.1:%d", st.port]
                                       : ns(st.error.empty() ? "Not running" : st.error);
    if (!st.error.empty() && st.listening) _status.stringValue = ns(st.error);
    _safari.stringValue = _trusted ? @"Safari: certificate trusted ✓"
                                   : @"Safari needs this Mac to trust DAW Bridge's own certificate (once).";
    _trust.hidden = _trusted || !st.tls;
    _plugins.stringValue = st.plugins ? [NSString stringWithFormat:@"%d plug-ins found (Audio Unit and VST3)", st.plugins]
                                      : @"No Audio Unit or VST3 effects found.";
    NSMutableString* clients = [NSMutableString new];
    for (const auto& c : st.clients) {
        [clients appendFormat:@"%@%s · %s", clients.length ? @"\n" : @"",
                              (c.name.empty() ? (c.authed ? "Browser" : "Not paired yet") : c.name.c_str()),
                              host(c.origin).c_str()];
        if (c.tracks) [clients appendFormat:@" · %d track%s, %d plug-in%s", c.tracks, c.tracks == 1 ? "" : "s",
                                            c.instances, c.instances == 1 ? "" : "s"];
    }
    _clients.stringValue = clients.length ? clients : @"No browser connected.";
    _cpu.stringValue = [NSString stringWithFormat:@"CPU %.0f%% of one core · %d paired browser%s", st.cpu, st.pairings,
                                                  st.pairings == 1 ? "" : "s"];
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

- (void)newCode:(id)sender { _bridge->newCode(); }
- (void)rescan:(id)sender { _bridge->rescan(); }
- (void)forget:(id)sender { _bridge->forgetPairings(); }

- (void)trust:(id)sender {
    NSAlert* a = [NSAlert new];
    a.messageText = @"Trust DAW Bridge's certificate?";
    a.informativeText =
        @"Safari only connects to DAW Bridge over an encrypted connection. DAW Bridge made its own certificate for "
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

// One prompt at a time; the bridge waits for each answer.
- (void)queueApproval:(const ApprovalRequest&)r answer:(std::function<void(bool)>)answer {
    _approvals.emplace_back(r, std::move(answer));
    [self nextApproval];
}

- (void)nextApproval {
    if (_asking || _approvals.empty()) return;
    _asking = YES;
    auto item = std::move(_approvals.front());
    _approvals.pop_front();
    const ApprovalRequest& r = item.first;
    NSAlert* a = [NSAlert new];
    a.messageText = [NSString stringWithFormat:@"Load “%@” by %@?", ns(r.pluginName), ns(r.vendor)];
    NSMutableString* info = [NSMutableString
        stringWithFormat:@"The project “%@” on %@ wants to run this plug-in on your Mac.",
                         ns(r.projectName.empty() ? "Untitled" : r.projectName), ns(host(r.origin))];
    if (!r.by.empty()) [info appendFormat:@" Its settings were last saved by %@.", ns(r.by)];
    [info appendString:@"\n\nPlug-ins run with your account's rights. Allow only projects and people you trust. "
                       @"DAW Bridge remembers your answer for this project."];
    a.informativeText = info;
    [a addButtonWithTitle:@"Allow"];
    [a addButtonWithTitle:@"Don't Allow"];
    [NSApp activateIgnoringOtherApps:YES];
    __weak AppDelegate* weakSelf = self;
    auto answer = std::make_shared<std::function<void(bool)>>(std::move(item.second));
    // Run the alert on a fresh turn of the main queue, not inside the caller.
    dispatch_async(dispatch_get_main_queue(), ^{
      const bool allow = [a runModal] == NSAlertFirstButtonReturn;
      (*answer)(allow);
      AppDelegate* s = weakSelf;
      if (!s) return;
      s->_asking = NO;
      [s nextApproval];
    });
}

@end

int main(int argc, const char* argv[]) {
    @autoreleasepool {
        NSApplication* app = [NSApplication sharedApplication];
        app.activationPolicy = NSApplicationActivationPolicyRegular;
        AppDelegate* d = [AppDelegate new];
        app.delegate = d;
        [app run];
    }
    return 0;
}
