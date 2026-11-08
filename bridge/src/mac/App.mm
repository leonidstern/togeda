// Togeda Bridge for macOS: an icon in the menu bar (Leo 2026-10-28, option B
// of the design review). Clicking it opens a panel with the pairing code or
// the connected browsers, plug-ins, MIDI and updates (core/Panel.h); the same
// panel is the window that opens on first run, when a tab waits for the code,
// and when pairing pauses or the bridge can't start. Settings has the formats
// Togeda lists, plug-in windows, paired browsers, Places folders, MIDI and
// Open at Login.
//
// The app runs as an accessory (no Dock icon). While a plug-in window is open
// it becomes a regular app, so the plug-in gets the menu bar with Edit (copy
// and paste in its text fields) and keyboard focus (host critique 11).
//
// Togeda itself opens in a window of this app too (Studio.h, Leo 2026-11-08):
// opening the app shows it, and while it's open the app has a Dock icon.
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <ServiceManagement/ServiceManagement.h>
#import <Sparkle/Sparkle.h>

#include <algorithm>
#include <cstring>
#include <memory>

#include "AppServer.h"
#include "Bridge.h"
#include "ClapHost.h"
#include "Front.h"
#include "Panel.h"
#include "Scan.h"
#include "Vst3Host.h"
#import "Studio.h"
#import "WebUpdate.h"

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

NSColor* rgb(uint32_t hex) {
    return [NSColor colorWithSRGBRed:((hex >> 16) & 255) / 255.0 green:((hex >> 8) & 255) / 255.0 blue:(hex & 255) / 255.0 alpha:1];
}

// Togeda's dark grays (web/src/theme.css).
NSColor* colBg() { return rgb(0x1e1e1e); }
NSColor* colSheet() { return rgb(0x2c2c2e); }
NSColor* colText() { return rgb(0xe5e5e7); }
NSColor* colText2() { return rgb(0xa1a1a6); }
NSColor* colCtl() { return rgb(0x48484a); }
NSColor* colCtlDown() { return rgb(0x636366); }
NSColor* colAccent() { return rgb(0x0a84ff); }
NSColor* colLine() { return rgb(0x000000); }

NSColor* dotColor(PanelDot d) {
    switch (d) {
    case PanelDot::Attention: return colAccent();
    case PanelDot::Ok: return rgb(0x30d158);
    case PanelDot::Problem: return rgb(0xff453a);
    default: return colText2();
    }
}

NSFont* font(CGFloat size, NSFontWeight weight = NSFontWeightRegular) { return [NSFont systemFontOfSize:size weight:weight]; }

NSTextField* label(CGFloat size, NSFontWeight weight, NSColor* color, NSInteger lines = 1) {
    NSTextField* l = [NSTextField wrappingLabelWithString:@""];
    l.font = font(size, weight);
    l.textColor = color;
    l.maximumNumberOfLines = lines;
    l.lineBreakMode = lines == 1 ? NSLineBreakByTruncatingTail : NSLineBreakByWordWrapping;
    l.drawsBackground = NO;
    l.bezeled = NO;
    l.editable = NO;
    l.selectable = NO;
    return l;
}

NSString* const kGuide = @"https://togeda.app/docs/togeda-bridge";

}  // namespace

// ---------- Buttons: square, flat, in Togeda's colors ----------

@interface TBButton : NSButton
@property(nonatomic) BOOL primary;
@property(nonatomic) BOOL link;
@property(nonatomic) PanelAction panelAction;
- (void)setText:(NSString*)text;
- (CGFloat)fitWidth;
@end

@implementation TBButton
- (instancetype)init {
    self = [super initWithFrame:NSMakeRect(0, 0, 80, 22)];
    if (!self) return nil;
    self.title = @"";  // not NSButton's own "Button" before setText
    self.bordered = NO;
    self.focusRingType = NSFocusRingTypeExterior;
    return self;
}
- (void)setText:(NSString*)text {
    NSColor* color = self.link ? colAccent() : self.primary ? NSColor.whiteColor : colText();
    NSMutableParagraphStyle* p = [NSMutableParagraphStyle new];
    p.alignment = self.link ? NSTextAlignmentLeft : NSTextAlignmentCenter;
    self.title = text;  // VoiceOver reads the title
    self.attributedTitle = [[NSAttributedString alloc]
        initWithString:text
            attributes:@{NSFontAttributeName : font(11), NSForegroundColorAttributeName : color, NSParagraphStyleAttributeName : p}];
    [self setNeedsDisplay:YES];
}
- (CGFloat)fitWidth { return ceil(self.attributedTitle.size.width) + (self.link ? 2 : 20); }
// Drawn here, not as layer colors, so CI's screenshots (cacheDisplayInRect) show them.
- (void)drawRect:(NSRect)dirty {
    if (!self.link) {
        const BOOL down = self.cell.isHighlighted;
        NSColor* fill = self.primary ? colAccent() : colCtl();
        if (down) fill = self.primary ? [colAccent() blendedColorWithFraction:0.25 ofColor:NSColor.blackColor] : colCtlDown();
        [fill setFill];
        [[NSBezierPath bezierPathWithRoundedRect:self.bounds xRadius:2 yRadius:2] fill];
    }
    [super drawRect:dirty];
}
@end

// ---------- The panel (core/Panel.h) ----------

@protocol TBPanelTarget <NSObject>
- (void)panelAction:(PanelAction)action;
@end

@interface TBBar : NSView
@property(nonatomic) double fraction;
@property(nonatomic, strong) NSColor* color;
@end

@implementation TBBar
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)r {
    [colCtl() setFill];
    NSRectFill(self.bounds);
    [self.color ?: colAccent() setFill];
    NSRectFill(NSMakeRect(0, 0, self.bounds.size.width * self.fraction, self.bounds.size.height));
}
@end

@interface TBPanelView : NSView
- (instancetype)initForMenu:(BOOL)menu;
- (void)show:(const PanelView&)v;
@property(nonatomic, weak) id<TBPanelTarget> target;
@property(nonatomic, readonly) CGFloat height;
@end

@implementation TBPanelView {
    BOOL _menu;
    CGFloat _top;
    NSColor* _dotColor;
    NSRect _dotRect, _line1, _line2;
    NSTextField* _status;
    NSTextField* _code;
    TBBar* _bar;
    NSTextField* _codeNote;
    NSTextField* _b1;
    NSTextField* _b1d;
    NSTextField* _b2;
    NSTextField* _b2d;
    NSTextField* _more;
    NSTextField* _message;
    NSMutableArray<TBButton*>* _buttons;
    NSTextField* _instruction;
    NSMutableArray<NSTextField*>* _rowLabels;
    NSMutableArray<NSTextField*>* _rowValues;
    NSMutableArray<TBButton*>* _rowLinks;
    NSTextField* _footer;
    NSMutableArray<TBButton*>* _footerButtons;
    std::string _lastStatus;
}

// Slots, top to bottom, in points: nothing moves between states.
static const CGFloat kW = 300, kM = 16, kStatus = 18, kHero = 56, kButtons = 22, kInstruction = 30, kRow = 20,
                     kFooter = 30;

static CGFloat panelHeight(CGFloat top) {
    return top + kStatus + 8 + kHero + 6 + kButtons + 8 + kInstruction + 10 + 1 + 8 + 3 * kRow + 4 + 8 + 1 + 8 + kFooter + 12;
}

- (instancetype)initForMenu:(BOOL)menu {
    const CGFloat top = menu ? 14 : 34;  // the window's buttons sit above
    self = [super initWithFrame:NSMakeRect(0, 0, kW, panelHeight(top))];
    if (!self) return nil;
    _menu = menu;
    _top = top;
    _dotColor = colText2();
    _status = label(13, NSFontWeightMedium, colText());
    _code = label(30, NSFontWeightRegular, colText());
    _code.font = [NSFont monospacedDigitSystemFontOfSize:30 weight:NSFontWeightRegular];
    _bar = [TBBar new];
    _codeNote = label(11, NSFontWeightRegular, colText2());
    _codeNote.alignment = NSTextAlignmentRight;
    _b1 = label(13, NSFontWeightMedium, colText());
    _b1d = label(11, NSFontWeightRegular, colText2());
    _b2 = label(13, NSFontWeightMedium, colText());
    _b2d = label(11, NSFontWeightRegular, colText2());
    _more = label(11, NSFontWeightRegular, colText2());
    _message = label(13, NSFontWeightRegular, colText(), 3);
    _instruction = label(11, NSFontWeightRegular, colText2(), 2);
    _footer = label(11, NSFontWeightRegular, colText2(), 2);
    for (NSView* v in @[ _status, _code, _bar, _codeNote, _b1, _b1d, _b2, _b2d, _more, _message, _instruction, _footer ])
        [self addSubview:v];
    _buttons = [NSMutableArray new];
    _footerButtons = [NSMutableArray new];
    _rowLabels = [NSMutableArray new];
    _rowValues = [NSMutableArray new];
    _rowLinks = [NSMutableArray new];
    for (int i = 0; i < 3; ++i) {
        NSTextField* l = label(11, NSFontWeightRegular, colText2());
        NSTextField* v = label(11, NSFontWeightRegular, colText());
        TBButton* link = [TBButton new];
        link.link = YES;
        link.target = self;
        link.action = @selector(clicked:);
        [self addSubview:l];
        [self addSubview:v];
        [self addSubview:link];
        [_rowLabels addObject:l];
        [_rowValues addObject:v];
        [_rowLinks addObject:link];
    }
    return self;
}

- (BOOL)isFlipped { return YES; }

- (CGFloat)height { return panelHeight(_top); }

- (void)drawRect:(NSRect)dirty {
    [(_menu ? colSheet() : colBg()) setFill];
    NSRectFill(self.bounds);
    [colLine() setFill];
    NSRectFill(_line1);
    NSRectFill(_line2);
    [_dotColor setFill];
    [[NSBezierPath bezierPathWithRoundedRect:_dotRect xRadius:1 yRadius:1] fill];
}

- (void)clicked:(TBButton*)sender {
    [self.target panelAction:sender.panelAction];
}

- (void)setButtons:(NSMutableArray<TBButton*>*)list to:(const std::vector<PanelButton>&)want {
    while (list.count < want.size()) {
        TBButton* b = [TBButton new];
        b.target = self;
        b.action = @selector(clicked:);
        [self addSubview:b];
        [list addObject:b];
    }
    for (NSUInteger i = 0; i < list.count; ++i) {
        TBButton* b = list[i];
        b.hidden = i >= want.size();
        if (b.hidden) continue;
        b.primary = want[i].primary;
        b.panelAction = want[i].action;
        [b setText:ns(want[i].title)];
        b.keyEquivalent = want[i].primary ? @"\r" : @"";
    }
}

- (void)show:(const PanelView&)v {
    const CGFloat w = kW - 2 * kM;
    CGFloat y = _top;

    _dotColor = dotColor(v.dot);
    _dotRect = NSMakeRect(kM, y + 5, 8, 8);
    [self setNeedsDisplay:YES];
    _status.stringValue = ns(v.status);
    _status.frame = NSMakeRect(kM + 14, y, w - 14, kStatus);
    if (v.status != _lastStatus && !_lastStatus.empty())
        NSAccessibilityPostNotificationWithUserInfo(
            NSApp, NSAccessibilityAnnouncementRequestedNotification,
            @{NSAccessibilityAnnouncementKey : ns(v.status), NSAccessibilityPriorityKey : @(NSAccessibilityPriorityMedium)});
    _lastStatus = v.status;
    y += kStatus + 8;

    // Hero
    const bool code = v.hero == PanelHero::Code, browsers = v.hero == PanelHero::Browsers,
               message = v.hero == PanelHero::Message;
    _code.hidden = _bar.hidden = _codeNote.hidden = !code;
    const bool two = browsers && v.browsers.size() > 1;
    _b1.hidden = _b1d.hidden = !browsers;
    _b2.hidden = _b2d.hidden = !two;
    _more.hidden = !two || v.moreBrowsers.empty();
    _message.hidden = !message;
    if (code) {
        _code.stringValue = ns(v.code);
        std::string spoken = "Pairing code";
        for (char c : v.code)
            if (c != ' ') spoken += std::string(" ") + c;
        _code.accessibilityLabel = ns(spoken);
        _code.frame = NSMakeRect(kM - 1, y, w, 40);
        _bar.hidden = v.codeLeft < 0;
        _bar.fraction = std::max(0.0, v.codeLeft);
        _bar.color = v.codeEnding ? rgb(0xffd60a) : colAccent();
        _bar.frame = NSMakeRect(kM, y + 44, w, 2);
        [_bar setNeedsDisplay:YES];
        _codeNote.stringValue = ns(v.codeNote);
        _codeNote.frame = NSMakeRect(kW / 2, y + 12, w / 2, 16);
    } else if (browsers) {
        NSTextField* fields[] = {_b1, _b1d, _b2, _b2d};
        for (int i = 0; i < 2; ++i) {
            const bool has = i < int(v.browsers.size());
            fields[i * 2].stringValue = has ? ns(v.browsers[i].title) : @"";
            fields[i * 2 + 1].stringValue = has ? ns(v.browsers[i].detail) : @"";
        }
        _b1.frame = NSMakeRect(kM, y + (two ? 0 : 10), w, 17);
        _b1d.frame = NSMakeRect(kM, y + (two ? 16 : 27), w, 14);
        _b2.frame = NSMakeRect(kM, y + 30, w * 0.7, 17);
        _b2d.frame = NSMakeRect(kM, y + 46, w * 0.7, 14);
        _more.stringValue = ns(v.moreBrowsers);
        _more.alignment = NSTextAlignmentRight;
        _more.frame = NSMakeRect(kM + w * 0.6, y + 46, w * 0.4, 14);
    } else {
        _message.stringValue = ns(v.message);
        const bool short_ = v.message.size() < 24;
        _message.font = font(short_ ? 20 : 13);
        _message.frame = NSMakeRect(kM, y + (short_ ? 14 : 2), w, short_ ? 28 : 52);
    }
    y += kHero + 6;

    [self setButtons:_buttons to:v.buttons];
    CGFloat x = kM;
    for (TBButton* b in _buttons) {
        if (b.hidden) continue;
        const CGFloat bw = [b fitWidth];
        b.frame = NSMakeRect(x, y, bw, kButtons);
        x += bw + 8;
    }
    y += kButtons + 8;

    _instruction.stringValue = ns(v.instruction);
    _instruction.frame = NSMakeRect(kM, y, w, kInstruction);
    y += kInstruction + 10;

    _line1 = NSMakeRect(0, y, kW, 1);
    y += 1 + 8;

    for (int i = 0; i < 3; ++i) {
        const PanelRow& r = v.rows[i];
        NSTextField* l = _rowLabels[i];
        NSTextField* val = _rowValues[i];
        TBButton* link = _rowLinks[i];
        l.stringValue = ns(r.label);
        l.frame = NSMakeRect(kM, y + 2, 64, 16);
        val.stringValue = ns(r.value);
        const CGFloat vx = kM + 70;
        link.hidden = !r.hasLink;
        CGFloat linkW = 0;
        if (r.hasLink) {
            link.panelAction = r.link.action;
            [link setText:ns(r.link.title)];
            linkW = [link fitWidth];
        }
        const CGFloat valW = std::min(ceil(val.attributedStringValue.size.width) + 4, w - 70 - (linkW ? linkW + 10 : 0));
        val.frame = NSMakeRect(vx, y + 2, valW, 16);
        link.frame = NSMakeRect(vx + valW + 6, y, linkW, kRow);
        y += kRow + 2;
    }
    y += 8 - 2;

    _line2 = NSMakeRect(0, y, kW, 1);
    y += 1 + 8;

    [self setButtons:_footerButtons to:v.footerButtons];
    CGFloat right = kW - kM;
    for (TBButton* b in _footerButtons.reverseObjectEnumerator) {
        if (b.hidden) continue;
        const CGFloat bw = [b fitWidth];
        right -= bw;
        b.frame = NSMakeRect(right, y + (kFooter - kButtons) / 2, bw, kButtons);
        right -= 8;
    }
    _footer.stringValue = ns(v.footer);
    _footer.frame = NSMakeRect(kM, y + (v.footer.size() > 40 ? 0 : 7), right - kM - 4, kFooter);
}
@end

// ---------- The app ----------

@interface AppDelegate : NSObject <NSApplicationDelegate, SPUUpdaterDelegate, TBPanelTarget, NSMenuDelegate, TBStudioHost>
@end

@implementation AppDelegate {
    std::unique_ptr<Bridge> _bridge;
    std::unique_ptr<AppServer> _appServer;  // the Togeda window's page
    TBStudio* _studio;                      // nil when this build has no web app inside
    TBWebUpdater* _webUpdater;              // newer Togeda from studio.togeda.app (WebUpdate.h)
    NSString* _webPending;                  // a downloaded build waiting for the window's Restart
    NSArray* _pageMenus;                    // the page's menus (web/src/app.ts setMenus), nil before it sends them
    BOOL _pageEditing;                      // a text field in the page has the keyboard
    BOOL _loginLaunch;
    NSMutableArray<NSString*>* _pendingOpens;  // song files opened before the bridge was up
    NSString* _songFolder;  // the song open in the Togeda window (SongFolders.h), nil when none
    NSWindow* _window;
    TBPanelView* _windowPanel;
    NSStatusItem* _item;
    NSPopover* _popover;
    TBPanelView* _popoverPanel;
    NSWindow* _settings;
    NSStackView* _settingsStack;
    std::string _settingsShown;  // what Settings lists now, rebuilt when it changes
    id<NSObject> _activity;
    BOOL _trusted;
    BOOL _pairAnother;
    BOOL _openedByLink;
    BOOL _shownForTab, _shownForProblem;
    PanelDot _iconState;
    int _iconLevel;
    SPUStandardUpdaterController* _updater;
    void (^_installUpdate)(void);
    std::string _updateVersion;
    BOOL _installing;
    NSString* _snapshotState;
    NSDate* _copiedUntil;
}

- (void)applicationWillFinishLaunching:(NSNotification*)n {
    // togeda-bridge://open from the page's Open Togeda Bridge button
    [NSAppleEventManager.sharedAppleEventManager setEventHandler:self
                                                     andSelector:@selector(openLink:withReply:)
                                                   forEventClass:kInternetEventClass
                                                      andEventID:kAEGetURL];
}

- (void)openLink:(NSAppleEventDescriptor*)event withReply:(NSAppleEventDescriptor*)reply {
    _openedByLink = YES;  // the page only needs Bridge running; the window comes up when it waits for the code
}

// Opened at login: Bridge waits in the menu bar, no Togeda window.
- (BOOL)launchedAtLogin {
    NSAppleEventDescriptor* e = NSAppleEventManager.sharedAppleEventManager.currentAppleEvent;
    return e.eventID == kAEOpenApplication &&
           [e paramDescriptorForKeyword:keyAEPropData].enumCodeValue == keyAELaunchedAsLogInItem;
}

- (void)applicationDidFinishLaunching:(NSNotification*)n {
    // Always dark, like Togeda. DAW_BRIDGE_APPEARANCE=light for a look at the other.
    const char* look = getenv("DAW_BRIDGE_APPEARANCE");
    NSApp.appearance = [NSAppearance
        appearanceNamed:look && strcmp(look, "light") == 0 ? NSAppearanceNameAqua : NSAppearanceNameDarkAqua];
    if (const char* s = getenv("DAW_BRIDGE_SNAPSHOT_STATE")) _snapshotState = @(s);
    const bool snapshot = getenv("DAW_BRIDGE_SNAPSHOT") != nullptr;

    // Updates (Sparkle): checked hourly, downloaded quietly, installed when no
    // browser is connected (installWhenIdle) or on Install Now. Builds without
    // the public key (local ones) don't check.
    NSString* edKey = NSBundle.mainBundle.infoDictionary[@"SUPublicEDKey"];
    if ([edKey isKindOfClass:NSString.class] && edKey.length > 0 && !snapshot)
        _updater = [[SPUStandardUpdaterController alloc] initWithStartingUpdater:YES updaterDelegate:self userDriverDelegate:nil];

    // Keep processing on time while the browser is in front (no App Nap): host critique 10.
    _activity = [[NSProcessInfo processInfo]
        beginActivityWithOptions:NSActivityUserInitiated | NSActivityLatencyCritical
                          reason:@"Processing audio for Togeda tracks"];

    NSURL* support = [[NSFileManager defaultManager] URLsForDirectory:NSApplicationSupportDirectory
                                                            inDomains:NSUserDomainMask].firstObject;
    BridgeOptions o;
    // its data keeps the folder of the bridge's first name, so pairings, the certificate and Places
    // survive the rename to Togeda Bridge (2026-10-27)
    o.dataDir = fs::path(support.path.UTF8String) / "DAW Bridge";
    if (const char* extra = getenv("DAW_BRIDGE_ORIGINS")) o.extraOrigins.push_back(extra);
    _loginLaunch = [self launchedAtLogin];

    // The Togeda window's page: the web build in Resources/web (CI puts it
    // there), or DAW_BRIDGE_WEB_DIR for a local build.
    const char* webDir = getenv("DAW_BRIDGE_WEB_DIR");
    NSString* web = webDir ? @(webDir) : [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"web"];
    // A newer download beats the app's own copy (WebUpdate.h); not for a local web folder.
    if (!snapshot && !webDir && [NSFileManager.defaultManager fileExistsAtPath:web]) {
        const char* source = getenv("DAW_BRIDGE_WEB_SOURCE");
        _webUpdater = [[TBWebUpdater alloc] initWithBundled:web
                                                      store:ns((o.dataDir / "Web").string())
                                                     source:[NSURL URLWithString:source ? @(source) : @"https://studio.togeda.app/"]];
        web = [_webUpdater bestRoot];
    }
    if (!snapshot) {
        _appServer = std::make_unique<AppServer>(fs::path(web.UTF8String));
        if (_appServer->start()) {
            o.appOrigin = _appServer->origin();
            // The window's songs, like Pro Tools sessions (core/SongFolders.h).
            NSURL* music = [NSFileManager.defaultManager URLsForDirectory:NSMusicDirectory inDomains:NSUserDomainMask].firstObject;
            if (music) o.songsDir = fs::path(music.path.UTF8String) / "Togeda";
            // The native engine plays through the Mac's output; DAW_BRIDGE_NATIVE_OUT=null for a silent clock.
            if (const char* out = getenv("DAW_BRIDGE_NATIVE_OUT")) o.nativeNullOut = strcmp(out, "null") == 0;
        } else {
            _appServer.reset();
        }
    }

    Platform p;
    p.postMain = postMain;
    __weak AppDelegate* weakSelf = self;
    p.changed = [weakSelf] { [weakSelf refresh]; };
    p.pickFolder = [weakSelf](std::function<void(std::string)> done) { [weakSelf pickFolder:std::move(done)]; };
    p.reveal = [](const std::string& path) {
        [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[ [NSURL fileURLWithPath:ns(path)] ]];
    };
    p.songFolder = [weakSelf](const std::string& path) {
        if (AppDelegate* s = weakSelf) s->_songFolder = path.empty() ? nil : ns(path);
    };
    // A song file opened with no Togeda window to tell: open the window; its page asks for it.
    p.opened = [weakSelf] { [weakSelf showStudio:nil]; };
    _bridge = std::make_unique<Bridge>(o, p);
    _bridge->addHost(makeAuHost());
    _bridge->addHost(makeVst3Host(o.dataDir, {}));
    _bridge->addHost(makeClapHost(o.dataDir, {}, postMain));
    _bridge->setMidi(makeSystemMidi());
    gPluginWindowsInFront = _bridge->pluginWindowsInFront();

    [self buildMenu];
    [self buildWindow];
    [self buildStatusItem];
    _bridge->start();
    [self checkTrust];
    if (_appServer) {
        const auto [pid, token] = _bridge->appPairing();
        // DAW_BRIDGE_STUDIO_PATH opens another page first (tests: /check).
        const char* first = getenv("DAW_BRIDGE_STUDIO_PATH");
        _studio = [[TBStudio alloc] initWithURL:[NSURL URLWithString:ns(_appServer->origin() + (first ? first : "/"))]
                                      pairingId:ns(pid)
                                          token:ns(token)
                                           host:self];
        if (_webUpdater) {
            __weak AppDelegate* weakSelf = self;
            _webUpdater.onReady = ^(NSString* root, NSString*) { [weakSelf webReady:root]; };
            [_webUpdater startWithServing:web];
            [_webUpdater serving:web];  // older downloads go
        }
    }
    [self offerPendingOpens];  // song files that opened the app

    // A plug-in window makes this a regular app while it's open (see the top).
    [NSNotificationCenter.defaultCenter addObserverForName:NSWindowDidBecomeKeyNotification
                                                    object:nil
                                                     queue:nil
                                                usingBlock:^(NSNotification* note) {
                                                  NSWindow* w = note.object;
                                                  if ([w.identifier isEqualToString:kPluginWindowId])
                                                      [weakSelf dockWhilePluginWindows];
                                                }];
    [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer*) { [weakSelf refresh]; }];
    [self refresh];

    if (snapshot) return [self snapshot];

    // First run, or the first start since Togeda Bridge moved to the menu bar:
    // the window shows where to find it. Opened by the page's link, the window
    // waits until the page asks for the code (refresh).
    NSString* const seen = @"MenuBarIntroSeen";
    const bool first = _bridge->pairings().empty() || ![NSUserDefaults.standardUserDefaults boolForKey:seen];
    [NSUserDefaults.standardUserDefaults setBool:YES forKey:seen];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(0.3 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      AppDelegate* s = weakSelf;
      if (!s || s->_openedByLink) return;
      // Opening the app opens Togeda; at login only the menu bar icon.
      if (s->_studio && !s->_loginLaunch) [s showStudio:nil];
      else if (first) [s showWindow:nil];
    });
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app { return NO; }
- (BOOL)applicationShouldHandleReopen:(NSApplication*)app hasVisibleWindows:(BOOL)visible {
    if (_studio) [self showStudio:nil];
    else [self showWindow:nil];
    return YES;
}
// Quitting with Togeda open: its edits on disk first.
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication*)app {
    if (!_studio.open) return NSTerminateNow;
    [_studio flushThen:^{ [NSApp replyToApplicationShouldTerminate:YES]; }];
    return NSTerminateLater;
}
- (void)applicationWillTerminate:(NSNotification*)n {
    _bridge.reset();
    _appServer.reset();
}

// ---------- Song files from the Finder (Bridge::offerFile) ----------

// Double-click, Open With, a drop on the Dock icon: .togeda and .dawproject.
- (void)application:(NSApplication*)app openFiles:(NSArray<NSString*>*)files {
    _pendingOpens = _pendingOpens ?: [NSMutableArray new];
    [_pendingOpens addObjectsFromArray:files];
    [self offerPendingOpens];
    [app replyToOpenOrPrint:NSApplicationDelegateReplySuccess];
}

- (void)offerPendingOpens {
    if (!_bridge || !_studio || !_pendingOpens.count) return;
    [self showStudio:nil];
    for (NSString* f in _pendingOpens) _bridge->offerFile(fs::path(f.UTF8String));
    [_pendingOpens removeAllObjects];
}

// File > Open… (Cmd+O; Togeda in the page has no Cmd+O).
- (void)openDocument:(id)sender {
    NSOpenPanel* panel = [NSOpenPanel openPanel];
    panel.allowsMultipleSelection = NO;
    panel.message = @"Open a Togeda song (.togeda) or a DAWproject (.dawproject).";
    if (@available(macOS 11.0, *)) {
        NSMutableArray* types = [NSMutableArray new];
        for (NSString* ext in @[ @"togeda", @"dawproject" ])
            if (UTType* t = [UTType typeWithFilenameExtension:ext]) [types addObject:t];
        if (types.count) panel.allowedContentTypes = types;
    }
    [panel beginWithCompletionHandler:^(NSModalResponse r) {
      if (r != NSModalResponseOK || !panel.URL) return;
      [self application:NSApp openFiles:@[ panel.URL.path ]];
    }];
}

// ---------- The Togeda window (Studio.h) ----------

- (void)showStudio:(id)sender {
    [_popover performClose:nil];
    if (NSApp.activationPolicy != NSApplicationActivationPolicyRegular)
        [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [_studio show];
    [_webUpdater checkNow];
}

- (void)studioDidClose { [self relaxDock]; }
- (void)studioCheckForUpdates {
    [_updater checkForUpdates:nil];
    [_webUpdater checkNow];
}
// Restart in the update bar: an app update restarts the app; a newer Togeda only reloads the window.
- (void)studioInstallUpdate {
    if (_installUpdate) return [self installNow];
    if (!_webPending) return;
    [self useWeb:_webPending];
    [_studio reloadPage];
}
- (NSString*)studioPendingUpdate { return _installUpdate ? ns(_updateVersion) : _webPending ? @"Togeda" : nil; }

// A newer Togeda is downloaded: used at once with the window closed, else after the bar's Restart.
- (void)webReady:(NSString*)root {
    if (!_studio.open) return [self useWeb:root];
    _webPending = root;
    [_studio updateReady:@"Togeda"];
}

- (void)useWeb:(NSString*)root {
    _webPending = nil;
    if (_appServer) _appServer->setRoot(fs::path(root.UTF8String));
    [_webUpdater serving:root];
}
- (NSString*)studioSongFolder { return _songFolder; }

// ---------- Menus (HIG: app, Bridge, Edit, Window, Help) ----------

- (NSMenuItem*)add:(NSMenu*)m title:(NSString*)t action:(SEL)a key:(NSString*)k {
    NSMenuItem* i = [m addItemWithTitle:t action:a keyEquivalent:k];
    if (a && [self respondsToSelector:a]) i.target = self;
    return i;
}

- (void)buildMenu {
    NSMenu* bar = [NSMenu new];

    NSMenu* app = [NSMenu new];
    [self add:app title:@"About Togeda" action:@selector(about:) key:@""];
    [app addItem:NSMenuItem.separatorItem];
    if (_updater) [app addItemWithTitle:@"Check for Updates…" action:@selector(checkForUpdates:) keyEquivalent:@""].target = _updater;
    [self add:app title:@"Settings…" action:@selector(showSettings:) key:@","];
    [app addItem:NSMenuItem.separatorItem];
    NSMenuItem* services = [app addItemWithTitle:@"Services" action:nil keyEquivalent:@""];
    services.submenu = [NSMenu new];
    NSApp.servicesMenu = services.submenu;
    [app addItem:NSMenuItem.separatorItem];
    [app addItemWithTitle:@"Hide Togeda" action:@selector(hide:) keyEquivalent:@"h"];
    [app addItemWithTitle:@"Hide Others" action:@selector(hideOtherApplications:) keyEquivalent:@"h"].keyEquivalentModifierMask =
        NSEventModifierFlagCommand | NSEventModifierFlagOption;
    [app addItemWithTitle:@"Show All" action:@selector(unhideAllApplications:) keyEquivalent:@""];
    [app addItem:NSMenuItem.separatorItem];
    [app addItemWithTitle:@"Quit Togeda" action:@selector(terminate:) keyEquivalent:@"q"];
    [bar addItemWithTitle:@"" action:nil keyEquivalent:@""].submenu = app;

    // The page's menus (Leo 2026-11-08 "also add menus"): File, Edit, View,
    // Track and Transport, filled from its commands. The page keeps its keys:
    // items show their shortcut beside the name and only run on a click.
    NSDictionary* page = [self pageMenusByTitle];
    NSMenu* file = [[NSMenu alloc] initWithTitle:@"File"];
    [self fill:file with:page[@"File"]];
    if (page[@"File"]) [file addItem:NSMenuItem.separatorItem];
    [self add:file title:@"Open…" action:@selector(openDocument:) key:@"o"];
    [bar addItemWithTitle:@"File" action:nil keyEquivalent:@""].submenu = file;

    // Edit: plug-in windows and the page's text fields need copy, paste and
    // select all; in the Togeda window (no text field) they're Togeda's own
    // Undo, Copy and so on (editProxy:).
    NSMenu* edit = [[NSMenu alloc] initWithTitle:@"Edit"];
    NSArray* std = @[ @[ @"Undo", @"z", @"undo" ], @[ @"Redo", @"Z", @"redo" ], @[ @"-" ], @[ @"Cut", @"x", @"cut" ],
                      @[ @"Copy", @"c", @"copy" ], @[ @"Paste", @"v", @"paste" ], @[ @"Select All", @"a", @"select-all" ] ];
    for (NSArray* e in std) {
        if ([e[0] isEqualToString:@"-"]) { [edit addItem:NSMenuItem.separatorItem]; continue; }
        NSMenuItem* i = [edit addItemWithTitle:e[0] action:@selector(editProxy:) keyEquivalent:e[1]];
        i.target = self;
        i.representedObject = e[2];
    }
    if (page[@"Edit"]) [edit addItem:NSMenuItem.separatorItem];
    [self fill:edit with:page[@"Edit"]];
    [bar addItemWithTitle:@"Edit" action:nil keyEquivalent:@""].submenu = edit;
    for (NSString* title in @[ @"View", @"Track", @"Transport" ]) {
        if (!page[title]) continue;
        NSMenu* m = [[NSMenu alloc] initWithTitle:title];
        [self fill:m with:page[title]];
        [bar addItemWithTitle:title action:nil keyEquivalent:@""].submenu = m;
    }

    NSMenu* bridgeMenu = [[NSMenu alloc] initWithTitle:@"Bridge"];
    [self fillBridgeMenu:bridgeMenu];
    [bar addItemWithTitle:@"Bridge" action:nil keyEquivalent:@""].submenu = bridgeMenu;

    NSMenu* window = [[NSMenu alloc] initWithTitle:@"Window"];
    [window addItemWithTitle:@"Minimize" action:@selector(performMiniaturize:) keyEquivalent:@"m"];
    [window addItemWithTitle:@"Zoom" action:@selector(performZoom:) keyEquivalent:@""];
    [window addItemWithTitle:@"Close" action:@selector(performClose:) keyEquivalent:@"w"];
    [window addItem:NSMenuItem.separatorItem];
    [self add:window title:@"Keep Plug-in Windows in Front" action:@selector(toggleInFront:) key:@""];
    [window addItem:NSMenuItem.separatorItem];
    [window addItemWithTitle:@"Bring All to Front" action:@selector(arrangeInFront:) keyEquivalent:@""];
    [bar addItemWithTitle:@"Window" action:nil keyEquivalent:@""].submenu = window;
    NSApp.windowsMenu = window;

    NSMenu* help = [[NSMenu alloc] initWithTitle:@"Help"];
    [self add:help title:@"Togeda Bridge Guide" action:@selector(openGuide:) key:@""];
    [bar addItemWithTitle:@"Help" action:nil keyEquivalent:@""].submenu = help;
    NSApp.helpMenu = help;

    NSApp.mainMenu = bar;
}

- (NSDictionary*)pageMenusByTitle {
    NSMutableDictionary* out = [NSMutableDictionary new];
    for (NSDictionary* m in _pageMenus)
        if ([m isKindOfClass:NSDictionary.class] && [m[@"title"] isKindOfClass:NSString.class] && [m[@"items"] isKindOfClass:NSArray.class])
            out[m[@"title"]] = m[@"items"];
    return out;
}

// One of the page's menus: the name, and its shortcut on the right in grey (shown, not taken).
- (void)fill:(NSMenu*)menu with:(NSArray*)items {
    NSMutableParagraphStyle* ps = [NSMutableParagraphStyle new];
    ps.tabStops = @[ [[NSTextTab alloc] initWithTextAlignment:NSTextAlignmentRight location:300 options:@{}] ];
    for (id it in items) {
        if ([it isKindOfClass:NSString.class]) { if (menu.numberOfItems) [menu addItem:NSMenuItem.separatorItem]; continue; }
        if (![it isKindOfClass:NSDictionary.class] || ![it[@"id"] isKindOfClass:NSString.class] || ![it[@"label"] isKindOfClass:NSString.class]) continue;
        NSMenuItem* i = [menu addItemWithTitle:it[@"label"] action:@selector(pageCommand:) keyEquivalent:@""];
        i.target = self;
        i.representedObject = it[@"id"];
        NSString* keys = [it[@"keys"] isKindOfClass:NSString.class] ? it[@"keys"] : @"";
        if (keys.length) {
            NSMutableAttributedString* t = [[NSMutableAttributedString alloc]
                initWithString:it[@"label"] attributes:@{NSFontAttributeName : [NSFont menuFontOfSize:0], NSParagraphStyleAttributeName : ps}];
            [t appendAttributedString:[[NSAttributedString alloc]
                initWithString:[@"\t" stringByAppendingString:keys]
                    attributes:@{NSFontAttributeName : [NSFont menuFontOfSize:0], NSParagraphStyleAttributeName : ps,
                                 NSForegroundColorAttributeName : NSColor.secondaryLabelColor}]];
            i.attributedTitle = t;
        }
    }
}

- (void)pageCommand:(NSMenuItem*)item {
    if (!_studio) return;
    if (!_studio.open) [self showStudio:nil];
    [_studio runCommand:item.representedObject];
}

// Edit's Undo, Copy and so on: Togeda's own in the Togeda window, else (a
// plug-in window, a text field in the page) the usual ones.
- (void)editProxy:(NSMenuItem*)item {
    NSString* cmd = item.representedObject;
    if (_studio.key && !_pageEditing) return [_studio runCommand:cmd];
    NSDictionary* sel = @{@"undo" : @"undo:", @"redo" : @"redo:", @"cut" : @"cut:", @"copy" : @"copy:", @"paste" : @"paste:", @"select-all" : @"selectAll:"};
    [NSApp sendAction:NSSelectorFromString(sel[cmd]) to:nil from:item];
}

- (void)studioMenus:(NSArray*)menus {
    _pageMenus = menus;
    [self buildMenu];
}
- (void)studioEditing:(BOOL)on { _pageEditing = on; }

- (void)fillBridgeMenu:(NSMenu*)m {
    if (_studio) [self add:m title:@"Open Togeda" action:@selector(showStudio:) key:@""];
    [self add:m title:@"Show Togeda Bridge" action:@selector(showWindow:) key:@"0"];
    [m addItem:NSMenuItem.separatorItem];
    [self add:m title:@"New Pairing Code" action:@selector(newCode:) key:@"n"];
    [self add:m title:@"Rescan Plug-ins" action:@selector(rescan:) key:@"r"];
    [self add:m title:@"Set Up Safari…" action:@selector(trust:) key:@""];
    [m addItem:NSMenuItem.separatorItem];
    [self add:m title:@"Forget Paired Browsers…" action:@selector(forget:) key:@""];
}

- (BOOL)pluginWindowIsKey {
    return [NSApp.keyWindow.identifier isEqualToString:kPluginWindowId];
}

- (BOOL)validateMenuItem:(NSMenuItem*)item {
    // A plug-in window's own keys, and Togeda's: ⌘N and ⌘R don't reach the bridge while one is in front.
    if (item.action == @selector(newCode:) || item.action == @selector(rescan:))
        return item.menu != [NSApp.mainMenu itemWithTitle:@"Bridge"].submenu || !(self.pluginWindowIsKey || _studio.key);
    if (item.action == @selector(openDocument:)) return _studio != nil;
    if (item.action == @selector(trust:)) return !_trusted;
    if (item.action == @selector(forget:)) return !_bridge->pairings().empty();
    if (item.action == @selector(toggleInFront:)) item.state = _bridge->pluginWindowsInFront() ? NSControlStateValueOn : NSControlStateValueOff;
    return YES;
}

// ---------- The window and the menu-bar panel ----------

- (void)buildWindow {
    _windowPanel = [[TBPanelView alloc] initForMenu:NO];
    _windowPanel.target = self;
    _window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 300, _windowPanel.height)
                                          styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                                                    NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskFullSizeContentView
                                            backing:NSBackingStoreBuffered
                                              defer:NO];
    _window.title = @"Togeda Bridge";
    _window.titleVisibility = NSWindowTitleHidden;
    _window.titlebarAppearsTransparent = YES;
    _window.movableByWindowBackground = YES;
    _window.releasedWhenClosed = NO;
    _window.backgroundColor = colBg();
    _window.contentView = _windowPanel;
    [_window center];
}

- (void)showWindow:(id)sender {
    [_popover performClose:nil];
    [_window makeKeyAndOrderFront:nil];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

// Without taking the keyboard from the browser: a tab waits for the code, or something needs a look.
- (void)showWindowQuietly {
    if (_window.visible || _popover.shown) return;
    [_window orderFrontRegardless];
}

- (void)buildStatusItem {
    _item = [NSStatusBar.systemStatusBar statusItemWithLength:NSSquareStatusItemLength];
    _item.button.target = self;
    _item.button.action = @selector(statusClicked:);
    [_item.button sendActionOn:NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp];
    _item.button.toolTip = @"Togeda Bridge (plug-ins for Togeda)";
    _iconLevel = -1;
    _popoverPanel = [[TBPanelView alloc] initForMenu:YES];
    _popoverPanel.target = self;
    NSViewController* vc = [NSViewController new];
    vc.view = _popoverPanel;
    _popover = [NSPopover new];
    _popover.contentViewController = vc;
    _popover.contentSize = NSMakeSize(300, _popoverPanel.height);
    _popover.behavior = NSPopoverBehaviorTransient;
    _popover.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
}

- (void)statusClicked:(id)sender {
    NSEvent* e = NSApp.currentEvent;
    if (e.type == NSEventTypeRightMouseUp || (e.modifierFlags & NSEventModifierFlagControl)) {
        NSMenu* m = [NSMenu new];
        if (_studio) [self add:m title:@"Open Togeda" action:@selector(showStudio:) key:@""];
        [self add:m title:@"Show Togeda Bridge" action:@selector(showWindow:) key:@""];
        [self add:m title:@"New Pairing Code" action:@selector(newCode:) key:@""];
        [self add:m title:@"Rescan Plug-ins" action:@selector(rescan:) key:@""];
        [self add:m title:@"Settings…" action:@selector(showSettings:) key:@""];
        if (_updater) [m addItemWithTitle:@"Check for Updates…" action:@selector(checkForUpdates:) keyEquivalent:@""].target = _updater;
        [m addItem:NSMenuItem.separatorItem];
        [self add:m title:@"About Togeda" action:@selector(about:) key:@""];
        [self add:m title:@"Togeda Bridge Guide" action:@selector(openGuide:) key:@""];
        [m addItem:NSMenuItem.separatorItem];
        [m addItemWithTitle:@"Quit Togeda" action:@selector(terminate:) keyEquivalent:@""];
        [m popUpMenuPositioningItem:nil atLocation:NSMakePoint(0, -4) inView:_item.button];
        return;
    }
    if (_popover.shown) return [_popover performClose:nil];
    [self preparePopover];
    [_popover showRelativeToRect:_item.button.bounds ofView:_item.button preferredEdge:NSRectEdgeMinY];
    [_popover.contentViewController.view.window makeKeyWindow];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

// Filled before it opens: refresh only fills it while shown, and the first
// click otherwise showed an empty panel until the next tick (Leo 2026-10-29).
- (void)preparePopover {
    [self refresh];
    [_popoverPanel show:[self panel:YES]];
}

// The menu-bar icon: dim while nothing is connected, full when connected,
// with a square mark when something needs a look.
- (void)setIcon:(PanelDot)state connected:(bool)connected {
    const int level = (connected ? 1 : 0) + (state == PanelDot::Problem || state == PanelDot::Attention ? 2 : 0);
    if (level == _iconLevel) return;
    _iconLevel = level;
    NSImage* img = [NSImage imageWithSize:NSMakeSize(20, 18)
                                  flipped:NO
                           drawingHandler:^BOOL(NSRect r) {
                             [[NSColor.blackColor colorWithAlphaComponent:(level & 1) ? 1.0 : 0.45] setFill];
                             // The Slab mark (web/public/favicon.svg) at 0.9 scale: a deck with a
                             // round arch cut up from its bottom edge. The arch is drawn as part of the
                             // outline, so nothing hangs below the deck or past the image's edge.
                             NSBezierPath* p = [NSBezierPath bezierPath];
                             [p moveToPoint:NSMakePoint(1, 3.8)];
                             [p lineToPoint:NSMakePoint(1, 14.2)];
                             [p lineToPoint:NSMakePoint(19, 14.2)];
                             [p lineToPoint:NSMakePoint(19, 3.8)];
                             [p lineToPoint:NSMakePoint(14.71, 3.8)];
                             [p appendBezierPathWithArcWithCenter:NSMakePoint(10, 5.6) radius:5.04 startAngle:-20.9 endAngle:200.9 clockwise:NO];
                             [p closePath];
                             [p fill];
                             if (level & 2) {
                                 [NSColor.blackColor setFill];
                                 NSRectFill(NSMakeRect(15, 13, 5, 5));
                             }
                             return YES;
                           }];
    [img setTemplate:YES];
    img.accessibilityDescription = @"Togeda Bridge";
    _item.button.image = img;
}

- (void)panelAction:(PanelAction)a {
    switch (a) {
    case PanelAction::CopyCode: return [self copyCode];
    case PanelAction::NewCode: return [self newCode:nil];
    case PanelAction::PairAnother: _pairAnother = YES; return [self refresh];
    case PanelAction::Done: _pairAnother = NO; return [self refresh];
    case PanelAction::TryAgain: _bridge->start(); return [self refresh];
    case PanelAction::ShowSkipped: return [self showSkipped];
    case PanelAction::Rescan: return [self rescan:nil];
    case PanelAction::SetUpSafari: return [self trust:nil];
    case PanelAction::Settings: return [self showSettings:nil];
    case PanelAction::InstallUpdate: return [self installNow];
    case PanelAction::Help: return [self openGuide:nil];
    case PanelAction::Quit: return [NSApp terminate:nil];
    }
}

- (PanelInput)input:(BOOL)menu {
    PanelInput in;
    in.st = _bridge->status();
    in.menu = menu;
    in.pairAnother = _pairAnother;
    in.safariTrusted = _trusted;
    in.version = [NSBundle.mainBundle.infoDictionary[@"CFBundleShortVersionString"] UTF8String] ?: "";
    in.update = _updateVersion;
    in.installing = _installing;
    if (_snapshotState) fakePanelState(_snapshotState.UTF8String, in);
    return in;
}

- (PanelView)panel:(BOOL)menu {
    PanelView v = makePanel([self input:menu]);
    if (_copiedUntil && _copiedUntil.timeIntervalSinceNow > 0)
        for (auto& b : v.buttons)
            if (b.action == PanelAction::CopyCode) b.title = "Copied";
    return v;
}

- (void)refresh {
    if (!_bridge) return;
    [self installWhenIdle];
    const PanelInput in = [self input:NO];
    const BridgeStatus& st = in.st;
    if (!pairedCount(st) && _pairAnother && !in.pairAnother) _pairAnother = NO;
    const PanelView v = [self panel:NO];
    [_windowPanel show:v];
    if (_popover.shown) [_popoverPanel show:[self panel:YES]];
    const bool problem = !st.listening || st.pairingPaused || !st.skipped.empty() || !in.update.empty();
    [self setIcon:problem ? PanelDot::Problem : v.dot connected:pairedCount(st) > 0];

    // The window comes up, without taking focus, when a tab waits for the code
    // or pairing paused or the bridge can't start; once each time.
    const bool tab = tabWaiting(st);
    if (tab && !_shownForTab) [self showWindowQuietly];
    _shownForTab = tab;
    const bool stuck = !st.listening || st.pairingPaused;
    if (stuck && !_shownForProblem) [self showWindowQuietly];
    _shownForProblem = stuck;
    if (_settings.visible) [self fillSettings:NO];
    [self relaxDock];
}

- (void)copyCode {
    const std::string code = _bridge->status().code;
    if (code.empty()) return;
    [NSPasteboard.generalPasteboard clearContents];
    [NSPasteboard.generalPasteboard setString:ns(code) forType:NSPasteboardTypeString];
    _copiedUntil = [NSDate dateWithTimeIntervalSinceNow:1.5];  // the button reads Copied for a moment
    [self refresh];
    __weak AppDelegate* weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(1.6 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      [weakSelf refresh];
    });
}

- (void)newCode:(id)sender {
    _bridge->newCode();
}
- (void)rescan:(id)sender { _bridge->rescan(); }

- (void)forget:(id)sender {
    const size_t n = _bridge->pairings().size();
    if (!n) return;
    NSAlert* a = [NSAlert new];
    a.messageText = n == 1 ? @"Forget the paired browser?" : [NSString stringWithFormat:@"Forget %zu paired browsers?", n];
    a.informativeText = @"They disconnect now and need a new pairing code to connect again.";
    [a addButtonWithTitle:@"Forget"];
    [a addButtonWithTitle:@"Cancel"];
    a.buttons[0].hasDestructiveAction = YES;
    if ([a runModal] == NSAlertFirstButtonReturn) _bridge->forgetPairings();
}

- (void)showSkipped {
    const BridgeStatus st = _bridge->status();
    if (st.skipped.empty()) return;
    NSAlert* a = [NSAlert new];
    a.messageText = st.skipped.size() == 1 ? @"1 plug-in didn't load"
                                           : [NSString stringWithFormat:@"%zu plug-ins didn't load", st.skipped.size()];
    a.informativeText = [ns(skippedReport(st))
        stringByAppendingString:@"\n\nTogeda Bridge skips them until you try again. Update or license them first if they need it."];
    [a addButtonWithTitle:@"Try Again"];
    [a addButtonWithTitle:@"Close"];
    [NSApp activateIgnoringOtherApps:YES];
    if ([a runModal] == NSAlertFirstButtonReturn) _bridge->rescan();
}

- (void)openGuide:(id)sender { [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:kGuide]]; }

- (void)about:(id)sender {
    [NSApp activateIgnoringOtherApps:YES];
    [NSApp orderFrontStandardAboutPanelWithOptions:@{
        NSAboutPanelOptionCredits : [[NSAttributedString alloc]
            initWithString:@"Togeda, and Togeda Bridge inside it: runs your Audio Unit, VST3 and CLAP plug-ins for Togeda "
                           @"here and in the browser."
                attributes:@{NSFontAttributeName : font(11), NSForegroundColorAttributeName : NSColor.secondaryLabelColor}]
    }];
}

- (void)toggleInFront:(id)sender { [self setInFront:!_bridge->pluginWindowsInFront()]; }

- (void)setInFront:(BOOL)on {
    _bridge->setPluginWindowsInFront(on);
    gPluginWindowsInFront = on;
    for (NSWindow* w in NSApp.windows)
        if ([w.identifier isEqualToString:kPluginWindowId]) levelPluginWindow(w);
}

// ---------- Dock icon only while plug-in windows are open ----------

- (void)dockWhilePluginWindows {
    if (NSApp.activationPolicy == NSApplicationActivationPolicyRegular) return;
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    if (@available(macOS 14.0, *)) [NSApp activate];
    else [NSApp activateIgnoringOtherApps:YES];
}

- (void)relaxDock {
    if (NSApp.activationPolicy != NSApplicationActivationPolicyRegular || _studio.open) return;
    for (NSWindow* w in NSApp.windows)
        if (w.visible && [w.identifier isEqualToString:kPluginWindowId]) return;
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
}

// ---------- Updates ----------

// Sparkle has downloaded an update. It goes in when no browser is connected
// (the app quits, updates and opens again), or now on Install Now.
- (BOOL)updater:(SPUUpdater*)updater
    willInstallUpdateOnQuit:(SUAppcastItem*)item
    immediateInstallationBlock:(void (^)(void))install {
    _installUpdate = install;
    _updateVersion = item.displayVersionString.UTF8String ?: "";
    [_studio updateReady:ns(_updateVersion)];  // its bar shows Restart
    [self installWhenIdle];
    [self refresh];
    return YES;
}

- (void)installWhenIdle {
    if (!_installUpdate || !_bridge || !_bridge->status().clients.empty()) return;
    [self installNow];
}

- (void)installNow {
    if (!_installUpdate) return;
    void (^install)(void) = _installUpdate;
    _installUpdate = nil;
    _installing = YES;
    [_windowPanel show:[self panel:NO]];
    install();
}

// ---------- Settings ----------

- (void)showSettings:(id)sender {
    [_popover performClose:nil];
    if (!_settings) {
        _settings = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 380, 200)
                                                styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                                  backing:NSBackingStoreBuffered
                                                    defer:NO];
        _settings.title = @"Togeda Bridge Settings";
        _settings.releasedWhenClosed = NO;
        _settings.backgroundColor = colBg();
        _settingsStack = [NSStackView new];
        _settingsStack.orientation = NSUserInterfaceLayoutOrientationVertical;
        _settingsStack.alignment = NSLayoutAttributeLeading;
        _settingsStack.spacing = 6;
        _settingsStack.edgeInsets = NSEdgeInsetsMake(16, 16, 16, 16);
        _settings.contentView = _settingsStack;
        [_settingsStack.widthAnchor constraintEqualToConstant:380].active = YES;
    }
    [self fillSettings:YES];
    [_settings center];
    [_settings makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
}

- (NSTextField*)heading:(NSString*)t {
    NSTextField* l = label(11, NSFontWeightMedium, colText2());
    l.stringValue = t.uppercaseString;
    return l;
}

- (NSView*)row:(NSArray<NSView*>*)views {
    NSStackView* r = [NSStackView stackViewWithViews:views];
    r.spacing = 8;
    r.alignment = NSLayoutAttributeCenterY;
    return r;
}

- (NSTextField*)text:(NSString*)t secondary:(BOOL)secondary {
    NSTextField* l = label(12, NSFontWeightRegular, secondary ? colText2() : colText(), 3);
    l.stringValue = t;
    l.preferredMaxLayoutWidth = 348;
    return l;
}

- (TBButton*)button:(NSString*)t action:(SEL)a tag:(NSInteger)tag {
    TBButton* b = [TBButton new];
    [b setText:t];
    b.target = self;
    b.action = a;
    b.tag = tag;
    [b.widthAnchor constraintEqualToConstant:[b fitWidth]].active = YES;
    [b.heightAnchor constraintEqualToConstant:22].active = YES;
    return b;
}

- (NSButton*)check:(NSString*)t on:(BOOL)on action:(SEL)a {
    NSButton* b = [NSButton checkboxWithTitle:t target:self action:a];
    b.font = font(12);
    b.state = on ? NSControlStateValueOn : NSControlStateValueOff;
    return b;
}

- (void)fillSettings:(BOOL)force {
    // Settings lists browsers, folders and ports; rebuilt only when one of them changes.
    const BridgeStatus st = _bridge->status();
    std::string key = std::to_string(_bridge->pluginWindowsInFront()) + (_trusted ? "t" : "f");
    for (const auto& f : _bridge->formats()) key += f + (_bridge->formatShown(f) ? "1" : "0");
    for (const auto& p : _bridge->pairings()) key += p.id;
    for (const auto& p : _bridge->places()) key += p.id;
    for (const auto& m : st.midiOpen) key += m;
    if (@available(macOS 13.0, *)) key += std::to_string(int(SMAppService.mainAppService.status));
    if (!force && key == _settingsShown) return;
    _settingsShown = key;
    for (NSView* v in _settingsStack.arrangedSubviews.copy) [_settingsStack removeView:v];
    NSStackView* s = _settingsStack;
    const auto gap = [s](CGFloat g) { [s setCustomSpacing:g afterView:s.arrangedSubviews.lastObject]; };

    [s addArrangedSubview:[self heading:@"Plug-ins"]];
    NSMutableArray* boxes = [NSMutableArray arrayWithObject:[self text:@"List in Togeda:" secondary:NO]];
    for (const auto& f : _bridge->formats()) {
        if (f == "Test") continue;
        NSButton* b = [self check:ns(f) on:_bridge->formatShown(f) action:@selector(formatToggled:)];
        b.identifier = ns(f);
        [boxes addObject:b];
    }
    [s addArrangedSubview:[self row:boxes]];
    [s addArrangedSubview:[self text:@"Projects that already use a format you turn off still load its plug-ins." secondary:YES]];
    gap(10);
    [s addArrangedSubview:[self check:@"Keep plug-in windows in front" on:_bridge->pluginWindowsInFront() action:@selector(inFrontToggled:)]];
    [s addArrangedSubview:[self text:@"Plug-in windows stay above the browser, and open where you left them." secondary:YES]];
    gap(10);
    [s addArrangedSubview:[self button:@"Rescan Plug-ins" action:@selector(rescan:) tag:0]];
    gap(18);

    [s addArrangedSubview:[self heading:@"Browsers"]];
    const auto pairings = _bridge->pairings();
    if (pairings.empty()) [s addArrangedSubview:[self text:@"No browsers paired yet." secondary:YES]];
    NSInteger i = 0;
    for (const auto& p : pairings) {
        NSDateFormatter* df = [NSDateFormatter new];
        df.dateStyle = NSDateFormatterMediumStyle;
        NSString* when = [df stringFromDate:[NSDate dateWithTimeIntervalSince1970:p.created]];
        NSString* name = [NSString stringWithFormat:@"%@ · %@", ns(p.name.empty() ? "Browser" : p.name), ns(hostOf(p.origin))];
        [s addArrangedSubview:[self row:@[ [self text:name secondary:NO], [self text:[@"Paired " stringByAppendingString:when] secondary:YES],
                                           [self button:@"Forget" action:@selector(forgetOne:) tag:i++] ]]];
    }
    gap(18);

    [s addArrangedSubview:[self heading:@"Places"]];
    if (_bridge->places().empty())
        [s addArrangedSubview:[self text:@"No folders. Add them from Places in Togeda's browser." secondary:YES]];
    i = 0;
    for (const auto& p : _bridge->places()) {
        [s addArrangedSubview:[self row:@[ [self text:ns(p.path.string()) secondary:NO],
                                           [self button:@"Remove" action:@selector(removePlace:) tag:i++] ]]];
    }
    gap(18);

    [s addArrangedSubview:[self heading:@"MIDI"]];
    std::string ports;
    for (const auto& m : st.midiOpen) ports += (ports.empty() ? "" : ", ") + m;
    [s addArrangedSubview:[self text:ns(ports.empty() ? "No controllers open." : "Open: " + ports) secondary:ports.empty()]];
    [s addArrangedSubview:[self text:@"Turn controllers on or off in Togeda's Audio menu." secondary:YES]];
    gap(18);

    [s addArrangedSubview:[self heading:@"General"]];
    if (@available(macOS 13.0, *))
        [s addArrangedSubview:[self check:@"Open at login" on:SMAppService.mainAppService.status == SMAppServiceStatusEnabled
                                   action:@selector(loginToggled:)]];
    NSString* version = NSBundle.mainBundle.infoDictionary[@"CFBundleShortVersionString"] ?: @"";
    NSMutableArray* vrow = [NSMutableArray arrayWithObject:[self text:[@"Version " stringByAppendingString:version] secondary:NO]];
    if (_updater) [vrow addObject:[self button:@"Check for Updates…" action:@selector(checkUpdates:) tag:0]];
    [s addArrangedSubview:[self row:vrow]];
    if (st.tls)
        [s addArrangedSubview:[self row:_trusted ? @[ [self text:@"Safari is set up." secondary:NO] ]
                                                 : @[ [self text:@"Safari isn't set up." secondary:NO],
                                                      [self button:@"Set Up…" action:@selector(trust:) tag:0] ]]];

    for (NSView* v in s.arrangedSubviews) [v.widthAnchor constraintLessThanOrEqualToConstant:348].active = YES;
    [s layoutSubtreeIfNeeded];
    NSRect f = _settings.frame;
    const NSSize fit = s.fittingSize;
    const NSRect content = NSMakeRect(0, 0, 380, fit.height);
    const NSRect frame = [_settings frameRectForContentRect:content];
    _settings.contentMinSize = content.size;
    [_settings setFrame:NSMakeRect(f.origin.x, NSMaxY(f) - frame.size.height, frame.size.width, frame.size.height) display:YES];
}

- (void)formatToggled:(NSButton*)b {
    _bridge->setFormatShown(b.identifier.UTF8String, b.state == NSControlStateValueOn);
}
- (void)inFrontToggled:(NSButton*)b { [self setInFront:b.state == NSControlStateValueOn]; }
- (void)checkUpdates:(id)sender { [_updater checkForUpdates:sender]; }

- (void)forgetOne:(NSButton*)b {
    const auto pairings = _bridge->pairings();
    if (b.tag < 0 || b.tag >= NSInteger(pairings.size())) return;
    const auto p = pairings[b.tag];
    NSAlert* a = [NSAlert new];
    a.messageText = [NSString stringWithFormat:@"Forget %@ at %@?", ns(p.name.empty() ? "this browser" : p.name), ns(hostOf(p.origin))];
    a.informativeText = @"It disconnects now and needs a new pairing code to connect again.";
    [a addButtonWithTitle:@"Forget"];
    [a addButtonWithTitle:@"Cancel"];
    a.buttons[0].hasDestructiveAction = YES;
    [a beginSheetModalForWindow:_settings
              completionHandler:^(NSModalResponse r) {
                if (r == NSAlertFirstButtonReturn) self->_bridge->forgetPairing(p.id);
              }];
}

- (void)removePlace:(NSButton*)b {
    const auto& places = _bridge->places();
    if (b.tag < 0 || b.tag >= NSInteger(places.size())) return;
    _bridge->removePlace(places[b.tag].id);
    [self fillSettings:YES];
}

- (void)loginToggled:(NSButton*)b {
    if (@available(macOS 13.0, *)) {
        NSError* err = nil;
        if (b.state == NSControlStateValueOn) [SMAppService.mainAppService registerAndReturnError:&err];
        else [SMAppService.mainAppService unregisterAndReturnError:&err];
        if (err) {
            NSAlert* a = [NSAlert alertWithError:err];
            [a beginSheetModalForWindow:_settings completionHandler:nil];
        }
        [self fillSettings:YES];
    }
}

// ---------- Safari ----------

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

- (void)trust:(id)sender {
    [_popover performClose:nil];
    NSAlert* a = [NSAlert new];
    a.messageText = @"Set up Safari?";
    a.informativeText = @"Safari only connects to Togeda Bridge over an encrypted connection. Togeda Bridge adds its own "
                        @"certificate, which works only on this Mac and can't be used for anything else.\n\nmacOS asks "
                        @"for your password next.";
    [a addButtonWithTitle:@"Set Up Safari"];
    [a addButtonWithTitle:@"Cancel"];
    [NSApp activateIgnoringOtherApps:YES];
    if ([a runModal] != NSAlertFirstButtonReturn) return;
    __weak AppDelegate* weakSelf = self;
    const fs::path dir = _bridge->dataDir();
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
      std::string err;
      const bool ok = trustAuthority(dir, err);
      dispatch_async(dispatch_get_main_queue(), ^{
        AppDelegate* s = weakSelf;
        if (!s) return;
        NSAlert* e = [NSAlert new];
        e.messageText = ok ? @"Safari is set up" : @"Safari wasn't set up";
        e.informativeText = ok ? @"Reload Togeda in Safari to connect." : ns(err);
        [e runModal];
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

// ---------- CI screenshots ----------

// DAW_BRIDGE_SNAPSHOT=<file.png> saves a picture and quits.
// DAW_BRIDGE_SNAPSHOT_STATE: a Panel.cpp state (waiting, connected, paused, …)
// for the window, "menu-<state>" for the menu-bar panel, or "settings".
- (void)snapshot {
    __weak AppDelegate* weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      AppDelegate* s = weakSelf;
      if (!s) return;
      NSString* state = s->_snapshotState ?: @"waiting";
      NSView* v = nil;
      if ([state isEqualToString:@"settings"]) {
          s->_snapshotState = @"connected";
          [s showSettings:nil];
          v = s->_settings.contentView.superview;
      } else if ([state hasPrefix:@"menu-"]) {
          s->_snapshotState = [state substringFromIndex:5];
          TBPanelView* p = s->_popoverPanel;  // the panel a click on the icon opens, filled the same way
          [s preparePopover];
          NSWindow* w = [[NSWindow alloc] initWithContentRect:p.frame styleMask:NSWindowStyleMaskBorderless
                                                      backing:NSBackingStoreBuffered defer:NO];
          w.contentView = p;
          [w orderFrontRegardless];
          v = p;
      } else {
          [s refresh];
          [s->_window orderFrontRegardless];
          v = s->_window.contentView.superview ?: s->_window.contentView;  // with the window buttons
      }
      [v layoutSubtreeIfNeeded];
      dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(0.5 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
        NSBitmapImageRep* rep = [v bitmapImageRepForCachingDisplayInRect:v.bounds];
        [v cacheDisplayInRect:v.bounds toBitmapImageRep:rep];
        [[rep representationUsingType:NSBitmapImageFileTypePNG properties:@{}] writeToFile:ns(getenv("DAW_BRIDGE_SNAPSHOT"))
                                                                               atomically:YES];
        [NSApp terminate:nil];
      });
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
        app.activationPolicy = NSApplicationActivationPolicyAccessory;  // the menu bar; a Dock icon only with plug-in windows
        AppDelegate* d = [AppDelegate new];
        app.delegate = d;
        [app run];
    }
    return 0;
}
