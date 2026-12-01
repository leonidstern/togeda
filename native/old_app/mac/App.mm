// Togeda for macOS (Leo 2026-11-08, one app, offline first): Togeda opens in
// its own window (Studio.h) and the app runs the plug-ins for that window.
// Just "Togeda" on Windows too since Leo 2026-11-09 ("rename app to just
// Togeda, without bridge").
//
// The Bridge redesign ("do recs" on 1-6): a normal Mac app with a Dock icon;
// closing the window keeps it running. The menu bar icon (its panel: plug-ins,
// MIDI, updates; services/Panel.h) shows only when Settings asks for it. Browsers
// don't pair any more (Leo 2026-11-30, B3: the browser is for listening), so
// there is no Browsers tab or pairing notice; the panel shows a code only
// while a page waits for one (a dev user's tests, the local stack).
// One Togeda Settings window has General, Plug-ins, MIDI, Places.
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <ServiceManagement/ServiceManagement.h>
#import <Sparkle/Sparkle.h>

#include <algorithm>
#include <cstring>
#include <memory>
#include <sstream>

#import <SystemConfiguration/SystemConfiguration.h>

#include "AppServer.h"
#include "Host.h"
#import <WebKit/WebKit.h>
#include "Bridge.h"
#include "ClapHost.h"
#include "Front.h"
#include "Keys.h"
#include "Panel.h"
#include "RemoteHost.h"
#include "Scan.h"
#include "Vst3Host.h"
#import "Studio.h"
#import "TestControl.h"
#import "WebUpdate.h"
#import "Http.h"
#include "PlayableCopy.h"
#include "M4a.h"
#include "ReadPictureMac.h"
#include "AppAudio.h"
#include "ShareVideoMac.h"
#include "CutRender.h"
#import "AppBasics.h"
#import "Keychain.h"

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

NSString* const kGuide = @"https://togeda.app/docs/togeda-app";
NSString* const kShowInMenuBar = @"ShowInMenuBar";  // Settings › General: the menu bar icon
NSArray<NSString*>* const kSettingsTabs = @[ @"General", @"Plug-ins", @"MIDI", @"Places" ];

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

// A sheet-grey box with a hairline edge, drawn here so screenshots show it (the notice).
@interface TBSheetView : NSView
@end
@implementation TBSheetView
- (void)drawRect:(NSRect)r {
    [colSheet() setFill];
    NSRectFill(self.bounds);
    [[NSColor colorWithWhite:1 alpha:0.1] setStroke];
    NSBezierPath* edge = [NSBezierPath bezierPathWithRect:NSInsetRect(self.bounds, 0.5, 0.5)];
    edge.lineWidth = 1;
    [edge stroke];
}
@end

// ---------- The panel (services/Panel.h) ----------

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
    _message = label(13, NSFontWeightRegular, colText(), 3);
    _instruction = label(11, NSFontWeightRegular, colText2(), 2);
    _footer = label(11, NSFontWeightRegular, colText2(), 2);
    for (NSView* v in @[ _status, _code, _bar, _codeNote, _message, _instruction, _footer ])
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
    const bool code = v.hero == PanelHero::Code;
    _code.hidden = _bar.hidden = _codeNote.hidden = !code;
    _message.hidden = code;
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
    NSString* _pageShape;                   // their ids and submenus: the same shape updates in place, another rebuilds
    NSMutableDictionary<NSString*, NSMenuItem*>* _pageItems;   // page item by id
    NSMutableDictionary<NSString*, NSNumber*>* _pageEnabled;   // page item by id: whether it can run now
    NSMutableSet<NSString*>* _pageOwnKeys;  // items whose key the page doesn't take itself, so the menu runs them on it
    NSMutableDictionary<NSString*, NSDictionary*>* _nativeState;  // a native item's label and enabled from the page ("undo": "Undo Split")
    NSMapTable<NSMenuItem*, NSArray<NSString*>*>* _keyText;  // item: its label and the shortcut written beside it
    NSMapTable<NSMenuItem*, NSMenuItem*>* _twins;            // item: the hidden item that takes its Cmd chord
    BOOL _menuOpen;                         // the menu bar is open: a rebuild waits until it closes
    BOOL _menusWaiting;
    BOOL _menuWatch;
    BOOL _pageEditing;                      // a text field in the page has the keyboard
    // Keys in the app (Leo 2026-11-30, "make shortcuts desktop native as well"; web/src/arrange/appKeys.ts):
    NSDictionary<NSString*, NSString*>* _keyMap;  // the key set in use: combo (Keys.h words) to command id
    NSSet<NSString*>* _keyFree;   // Play's keys the page doesn't need now (no field, list or hand has them)
    BOOL _keyTake;                // the app may play and stop Native itself (no recording, preview or listen view)
    NSDictionary* _keyCue;        // where Play starts: {from, bpm, num, den}; nil until the page says again
    NSDictionary* _userKeys;      // App Shortcuts' keys for the page's items (id: combo), as last sent
    NSSet<NSString*>* _userCombos;
    id _keyMonitor;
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
    NSString* _settingsTab;      // General, Plug-ins, MIDI, Places
    NSTextField* _cpuLabel;      // Settings › Plug-ins, kept up to date without a rebuild
    std::string _settingsShown;  // what Settings lists now, rebuilt when it changes
    id<NSObject> _activity;
    BOOL _openedByLink;
    NSString* _linkPath;  // Open in Togeda's project page, for the window once it's made
    BOOL _shownForProblem;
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
    // The menus draw their own shortcut column (layoutKeys:): no items the Mac adds
    // with its own column (Edit's Start Dictation and Emoji & Symbols, a second
    // Enter Full Screen in View).
    [NSUserDefaults.standardUserDefaults registerDefaults:@{
        @"NSDisabledDictationMenuItem" : @YES, @"NSDisabledCharacterPaletteMenuItem" : @YES, @"NSFullScreenMenuItemEverywhere" : @NO}];
    // togeda-bridge://open from the page's Open Togeda App button
    [NSAppleEventManager.sharedAppleEventManager setEventHandler:self
                                                     andSelector:@selector(openLink:withReply:)
                                                   forEventClass:kInternetEventClass
                                                      andEventID:kAEGetURL];
}

// A project's page from a browser's Open in Togeda (the listen view, web/src/arrange/ui/Listen.tsx):
// togeda-bridge://open/p/<project id> is "/p/<id>"; anything else is nil.
static NSString* projectPathIn(NSString* link) {
    NSURL* u = link ? [NSURL URLWithString:link] : nil;
    if (!u || ![u.host isEqualToString:@"open"] || u.pathComponents.count != 3 || ![u.pathComponents[1] isEqualToString:@"p"]) return nil;
    NSString* project = u.pathComponents[2];
    if (project.length != 36 || ![[NSUUID alloc] initWithUUIDString:project]) return nil;
    return [@"/p/" stringByAppendingString:project.lowercaseString];
}

- (void)openLink:(NSAppleEventDescriptor*)event withReply:(NSAppleEventDescriptor*)reply {
    // Sign-in on the web coming back (services/SignIn.h): the app trades the code; Togeda comes to the front.
    NSURL* link = [NSURL URLWithString:[event paramDescriptorForKeyword:keyDirectObject].stringValue ?: @""];
    if ([link.scheme isEqualToString:@"togeda-bridge"] && [link.host isEqualToString:@"auth"]) {
        if (_bridge && _bridge->signInBack(link.absoluteString.UTF8String)) {
            if (_studio) [self showStudio:nil];
            [NSApp activateIgnoringOtherApps:YES];
        }
        return;
    }
    if (NSString* path = projectPathIn([event paramDescriptorForKeyword:keyDirectObject].stringValue)) {
        if (_studio) { [_studio openPath:path]; [self showStudio:nil]; }
        else _linkPath = path;  // a cold start: the window opens there (applicationDidFinishLaunching)
        return;
    }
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
    // survive the renames to Togeda Bridge (2026-10-27) and Togeda (2026-11-08)
    o.dataDir = fs::path(support.path.UTF8String) / "DAW Bridge";
    if (const char* d = getenv("DAW_BRIDGE_DATA")) o.dataDir = d;  // snapshots: a made-up Mac's pairings and folders
    if (const char* extra = getenv("DAW_BRIDGE_ORIGINS")) o.extraOrigins.push_back(extra);
    // A local stack's api and media edge (comma separated) the app may upload to (services/Uploads.h).
    if (const char* hosts = getenv("DAW_BRIDGE_UPLOAD_HOSTS")) {
        std::stringstream list(hosts);
        for (std::string h; std::getline(list, h, ',');)
            if (!h.empty()) o.uploadHosts.push_back(h);
    }
    // Test mode (TestControl.h): this run's own ports and data, beside the person's own Togeda.
    const bool test = tbTestMode();
    int appPort = kAppPort;
    if (test) {
        auto env = [](const char* k) { const char* v = getenv(k); return v ? std::string(v) : std::string(); };
        if (!env("DAW_BRIDGE_DATA").empty()) o.dataDir = env("DAW_BRIDGE_DATA");
        if (!env("DAW_BRIDGE_PORT").empty()) o.port = std::stoi(env("DAW_BRIDGE_PORT"));
        if (!env("DAW_APP_PORT").empty()) appPort = std::stoi(env("DAW_APP_PORT"));
        o.fixedCode = env("DAW_BRIDGE_CODE");
        gStudioTest = [TBStudioTest new];
        gStudioTest.bridgePort = o.port;
        if (@available(macOS 14.0, *)) gStudioTest.store = [WKWebsiteDataStore dataStoreForIdentifier:[NSUUID UUID]];
        else gStudioTest.store = WKWebsiteDataStore.nonPersistentDataStore;
        if (!env("DAW_TEST_DOWNLOADS").empty()) gStudioTest.downloads = ns(env("DAW_TEST_DOWNLOADS"));
    }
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
        _appServer = std::make_unique<AppServer>(fs::path(web.UTF8String), appPort);
        if (_appServer->start()) {
            o.appOrigin = _appServer->origin();
            // The window's songs, like Pro Tools sessions (services/SongFolders.h).
            NSURL* music = [NSFileManager.defaultManager URLsForDirectory:NSMusicDirectory inDomains:NSUserDomainMask].firstObject;
            if (music) o.songsDir = fs::path(music.path.UTF8String) / "Togeda";
            if (const char* songs = getenv("DAW_BRIDGE_SONGS"); songs && test) o.songsDir = songs;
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
    // An alternative deleted for good, what Combine into One Project leaves of a folder: the Mac's Trash (Put Back works).
    p.trash = [](const fs::path& path) {
        NSError* error = nil;
        return bool([NSFileManager.defaultManager trashItemAtURL:[NSURL fileURLWithPath:ns(path.string())] resultingItemURL:nil error:&error]);
    };
    p.songFolder = [weakSelf](const std::string& path) {
        if (AppDelegate* s = weakSelf) s->_songFolder = path.empty() ? nil : ns(path);
        if (!path.empty()) [TBAppBasics noteSongFolder:ns(path)];  // File › Open Recent, the Dock menu
    };
    // Sign-in on the web (services/SignIn.h) opens in the person's browser; the session goes in the Keychain (Keychain.h).
    p.openUrl = [](const std::string& url) {
        NSURL* u = [NSURL URLWithString:ns(url)];
        return u && [NSWorkspace.sharedWorkspace openURL:u];
    };
    p.secrets = macKeychain();
    // The native editor changed the app's state (services/AppState.h): the web window's pages hear it.
    p.appStateChanged = [weakSelf](const std::string& key, const std::string* value) {
        if (AppDelegate* s = weakSelf) [s->_studio appStateChanged:ns(key) value:value ? ns(*value) : nil except:nil];
    };
    // A song file opened with no Togeda window to tell: open the window; its page asks for it.
    p.opened = [weakSelf] { [weakSelf showStudio:nil]; };
    // The project's audio goes up from its folder through the Mac's own networking (services/Uploads.h).
    p.http = macHttp;
    p.download = macDownload;
    p.playableCopy = [](const std::string& dir, std::function<void(double)> progress,
                        std::function<void(std::string, std::string)> done) {
        macPlayableCopy(dir, std::move(progress), std::move(done));
    };
    p.m4a = macM4a;  // an export's AAC copy of the mix, made in the app (services/NativeExport.h)
    p.shareVideo = macShareVideo;  // Export Video, To Share, made in the app (services/ShareVideo.h)
    // Export Video of a cut list (agent video pick 1): drawn as togeda-picture --cut draws it (services/CutRender.h), in
    // Inter from the window's web build, each stretch kept in the project's Picture/Render Cache.
    p.cutVideo = [](const bridge::ShareVideoJob& j, const std::function<void(double)>& progress, const std::atomic<bool>& cancel) -> std::string {
        bridge::CutPlan plan;
        if (std::string why = bridge::readCutPlan(j.cutPlan, plan); !why.empty()) return why;
        const char* webDir = getenv("DAW_BRIDGE_WEB_DIR");
        NSString* fonts = [(webDir ? @(webDir) : [NSBundle.mainBundle.resourcePath stringByAppendingPathComponent:@"web"]) stringByAppendingPathComponent:@"fonts"];
        NSString* medium = [fonts stringByAppendingPathComponent:@"Inter-Medium.ttf"], *regular = [fonts stringByAppendingPathComponent:@"Inter-Regular.ttf"];
        if (plan.font.empty() && [NSFileManager.defaultManager fileExistsAtPath:medium]) plan.font = medium.UTF8String;
        if (plan.fontRegular.empty() && [NSFileManager.defaultManager fileExistsAtPath:regular]) plan.fontRegular = regular.UTF8String;
        const nlohmann::json js = nlohmann::json::parse(j.cutSegments, nullptr, false);
        std::vector<bridge::CutSegment> segs;
        if (js.is_array())
            for (const auto& g : js) segs.push_back({g.value("from", 0.0), g.value("to", 0.0), g.value("key", std::string())});
        if (segs.empty()) return "the cut list is empty";
        if (cancel.load()) return "cancelled";
        [NSFileManager.defaultManager createDirectoryAtPath:@(j.cutCache.c_str()) withIntermediateDirectories:YES attributes:nil error:nil];
        int rendered = 0;
        progress(0.05);
        std::string why = bridge::cutRender(plan, segs, j.cutCache, j.out, "h264", j.wav, rendered);
        if (why.empty() && cancel.load()) { [NSFileManager.defaultManager removeItemAtPath:@(j.out.c_str()) error:nil]; return "cancelled"; }
        progress(1);
        return why;
    };
    p.pictureCells = macPictureCells;  // cut marks and fingerprints read in the app (services/PictureRead.h)
    p.pictureSound = macPictureSound;  // ... and the guide track
    p.decodeAudio = macDecodeAudio;    // files only Apple's decoders read, converted for import (rec 9)
    p.voiceStart = macVoiceStart;      // voice notes for comments, recorded by the app (rec 16)
    p.voiceLevel = macVoiceLevel;
    p.voiceStop = macVoiceStop;
    _bridge = std::make_unique<Bridge>(o, p);
    // Plug-ins in their own process (plugin_host/RemoteHost.h, redesign rec 8): made
    // in Togeda Plug-ins.app, so a crashing one never takes the window and the
    // song with it. Without that helper (or DAW_BRIDGE_PLUGIN_PROCESS=off) they
    // run in this process, as before.
    NSString* plugins = [NSBundle.mainBundle.bundlePath
        stringByAppendingPathComponent:@"Contents/Helpers/Togeda Plug-ins.app/Contents/MacOS/Togeda Plug-ins"];
    const bool apart = [NSFileManager.defaultManager isExecutableFileAtPath:plugins];
    if (!apart) setPluginProcess(PluginProcess::Off);
    const auto add = [&](std::unique_ptr<Host> h) {
        _bridge->addHost(apart ? makeRemoteHost(std::move(h), plugins.UTF8String, o.dataDir) : std::move(h));
    };
    // A test run lists only the formats it asks for ("test": the built-in Test Gain and Test Delay).
    const std::string formats = test && getenv("DAW_BRIDGE_FORMATS") ? getenv("DAW_BRIDGE_FORMATS") : "au,vst3,clap";
    if (formats.find("au") != std::string::npos) add(makeAuHost());
    if (formats.find("vst3") != std::string::npos) add(makeVst3Host(o.dataDir, {}));
    if (formats.find("clap") != std::string::npos) add(makeClapHost(o.dataDir, {}, postMain));
    if (formats.find("test") != std::string::npos) add(makeTestHost());
    _bridge->setMidi(makeSystemMidi());
    // Outboard gear (plugin_host/Hardware.h): the audio interface's inputs and
    // outputs and MIDI to synths, opened while a hardware plug-in exists.
    // DAW_BRIDGE_HW=loop:<frames> (test runs) is the loop-back test gear.
    {
        const char* hw = test ? getenv("DAW_BRIDGE_HW") : nullptr;
        // The computer's name from Sharing settings ("Leo's MacBook Pro"), shown to collaborators.
        CFStringRef name = SCDynamicStoreCopyComputerName(nullptr, nullptr);
        NSString* mac = name ? (__bridge_transfer NSString*)name : @"this Mac";
        if (hw && strncmp(hw, "loop:", 5) == 0) {
            LoopGear gear = makeLoopGear(std::max(256, atoi(hw + 5)));
            _bridge->setHardware(std::make_shared<HardwareHub>(std::move(gear.duplex), std::move(gear.midi), o.dataDir, mac.UTF8String));
        } else {
            _bridge->setHardware(std::make_shared<HardwareHub>(makeSystemDuplex(), makeHardwareMidi(makeSystemMidi()), o.dataDir,
                                                               mac.UTF8String));
            // The microphone in Native (rec 18): a hub of its own on the Mac's input, its round trip kept apart.
            std::error_code ec;
            fs::create_directories(o.dataDir / "mic", ec);
            _bridge->setMic(std::make_shared<HardwareHub>(makeSystemMic(), nullptr, o.dataDir / "mic", mac.UTF8String));
        }
    }
    gPluginWindowsInFront = _bridge->pluginWindowsInFront();
    setPluginHelperSetting("front", gPluginWindowsInFront);

    [self buildMenu];  // a headless run keeps it: the driver's menu op runs Togeda's commands from it
    [self buildWindow];
    if (!tbHeadless()) [self buildStatusItem];
    _bridge->start();
    [self watchKeys];
    // Plug-in windows hide while another app is in front (Front.h showPluginWindows).
    [NSWorkspace.sharedWorkspace.notificationCenter addObserver:self
                                                       selector:@selector(frontAppChanged:)
                                                           name:NSWorkspaceDidActivateApplicationNotification
                                                         object:nil];
    // Main thread or audio output silent for 4 s: a line in hangs.log (AppBasics.h).
    [TBAppBasics startWatchdogIn:ns(o.dataDir.string()) seconds:4];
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
    if (_linkPath && _studio) [_studio openPath:_linkPath];  // the window shows below, as when the app is opened
    const BOOL linked = _linkPath != nil;
    _linkPath = nil;
    [self offerPendingOpens];  // song files that opened the app
    if (test && _studio) {
        tbStartTestControl(atoi(getenv("DAW_TEST_CONTROL")), _studio, self);
        [_studio show];
        return;  // no first-run window, no Bridge intro in a test run
    }

    [NSTimer scheduledTimerWithTimeInterval:1.0 repeats:YES block:^(NSTimer*) { [weakSelf refresh]; }];
    [self refresh];

    if (snapshot) return [self snapshot];

    // The window's page starts loading now, hidden, so it's ready when the window comes up below: on a plain
    // launch (the app opened from the Dock or its icon) and on Open in Togeda's project link. Not at login, and not for
    // other launches (a link may still say not to show it): those decide below, as before.
    const BOOL plainLaunch = [n.userInfo[NSApplicationLaunchIsDefaultLaunchKey] boolValue];
    if (_studio && !_loginLaunch && (plainLaunch || linked)) [_studio prepare];

    // Opening the app opens Togeda; at login, or opened by a browser's
    // "Open Togeda App", nothing comes up (a browser that needs pairing gets
    // the notice, refresh). No pairing code at launch.
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(0.3 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
      AppDelegate* s = weakSelf;
      if (!s || s->_openedByLink || s->_loginLaunch) return;
      if (s->_studio) [s showStudio:nil];
      else [s showSettings:nil];  // a build without the web app: there's nothing else to show
    });
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication*)app { return NO; }
- (BOOL)applicationShouldHandleReopen:(NSApplication*)app hasVisibleWindows:(BOOL)visible {
    if (_studio) [self showStudio:nil];
    else [self showSettings:nil];
    return YES;
}
// Quitting with Togeda open: never cutting off playback, recording or an
// export without asking (AppBasics.h); then its edits on disk first.
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication*)app {
    if (!_studio.open) {
        // Uploads go on with the window closed (services/Uploads.h): say they pause.
        const int uploads = _bridge && !_installing && !gStudioTest ? _bridge->uploadsPending() : 0;
        if (!uploads) return NSTerminateNow;
        [TBAppBasics confirmStopping:@[] uploads:uploads title:@"Quit Togeda?" ok:@"Quit" cancel:@"Cancel" window:nil
                                then:^(BOOL go) { [NSApp replyToApplicationShouldTerminate:go]; }];
        return NSTerminateLater;
    }
    TBStudio* studio = _studio;
    void (^quit)(void) = ^{ [studio flushThen:^{ [NSApp replyToApplicationShouldTerminate:YES]; }]; };
    if (_installing || gStudioTest) {  // an update asked already; a test run quits without a question
        quit();
        return NSTerminateLater;
    }
    const int uploads = _bridge ? _bridge->uploadsPending() : 0;
    [studio busyThen:^(NSArray<NSString*>* busy) {
      [TBAppBasics confirmStopping:busy uploads:uploads title:@"Quit Togeda?" ok:@"Quit" cancel:@"Cancel" window:studio.window
                              then:^(BOOL go) {
                                if (go) quit();
                                else [NSApp replyToApplicationShouldTerminate:NO];
                              }];
    }];
    return NSTerminateLater;
}
- (void)applicationWillTerminate:(NSNotification*)n {
    _bridge.reset();
    _appServer.reset();
}

// ---------- Song files from the Finder (Bridge::offerFile) ----------

// Double-click, Open With, a drop on the Dock icon: .togeda and .dawproject.
- (void)openRecent:(NSMenuItem*)item {
    if ([item.representedObject isKindOfClass:NSString.class]) [self application:NSApp openFiles:@[ item.representedObject ]];
}

// The Dock icon's menu: recent songs, New Project.
- (NSMenu*)applicationDockMenu:(NSApplication*)sender {
    NSMutableArray* extra = [NSMutableArray new];
    if (_studio) {
        NSMenuItem* n = [[NSMenuItem alloc] initWithTitle:@"New Project" action:@selector(pageCommand:) keyEquivalent:@""];
        n.target = self;
        n.representedObject = @"file:new";
        [extra addObject:n];
    }
    return [[TBAppBasics shared] dockMenuWithTarget:self action:@selector(openRecent:) extra:extra];
}

- (void)application:(NSApplication*)app openFiles:(NSArray<NSString*>*)files {
    for (NSString* f in files) [TBAppBasics noteSong:f];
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
    panel.message = @"Open a Togeda project (.togeda) or a DAWproject (.dawproject).";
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

- (void)closeTab:(id)sender { [_studio closeFrontTab]; }
- (void)reopenTab:(id)sender { [_studio reopenClosedTab]; }
- (void)nextTab:(id)sender { [_studio selectTabBy:1]; }
- (void)prevTab:(id)sender { [_studio selectTabBy:-1]; }
- (void)selectTab:(NSMenuItem*)sender { [_studio selectTabAt:sender.tag]; }

- (void)showStudio:(id)sender {
    [_popover performClose:nil];
    [_studio show];
    [_webUpdater checkNow];
}

- (void)studioDidClose {}
- (void)studioCheckForUpdates {
    [_updater checkForUpdates:nil];
    [_webUpdater checkNow];
}
// Restart in the update bar: an app update restarts the app; a newer Togeda only reloads the window.
- (void)studioInstallUpdate {
    if (_installUpdate) return [self installConfirmed];  // the page's bar asked already
    if (!_webPending) return;
    [self useWeb:_webPending];
    [_studio reloadPage];
}
- (NSString*)studioPendingUpdate { return _installUpdate ? ns(_updateVersion) : _webPending ? @"Togeda" : nil; }

// A newer Togeda is downloaded: used at once while the window hasn't been made, else after the bar's Restart
// (a page made at launch, prepare, or behind a closed window still loads its parts from the root it started on).
- (void)webReady:(NSString*)root {
    if (!_studio.window) return [self useWeb:root];
    _webPending = root;
    [_studio updateReady:@"Togeda"];
}

- (void)useWeb:(NSString*)root {
    _webPending = nil;
    if (_appServer) _appServer->setRoot(fs::path(root.UTF8String));
    [_webUpdater serving:root];
}
- (NSString*)studioSongFolder { return _songFolder; }

// The window's old web storage, kept by the app (services/AppState.h).
- (NSString*)studioAppState {
    AppState* s = _bridge ? _bridge->appState() : nullptr;
    return s ? ns(s->json()) : nil;
}
- (void)studioAppStateSet:(NSString*)key value:(NSString*)value {
    AppState* s = _bridge ? _bridge->appState() : nullptr;
    if (!s) return;
    const std::string k = key.UTF8String ?: "";
    const std::string v = value.UTF8String ?: "";
    if (!(value ? s->set(k, v) : s->remove(k))) return;
    _bridge->appStateTold(k, value ? &v : nullptr);
}
- (void)studioSignIn:(NSDictionary<NSString*, NSString*>*)site done:(void (^)(NSString* error))done {
    if (!_bridge) return done(@"Couldn't start sign-in.");
    auto get = [&](NSString* k) { return std::string(site[k].UTF8String ?: ""); };
    void (^keep)(NSString*) = [done copy];
    _bridge->signIn({get(@"supabase"), get(@"key"), get(@"landing")},
                    [keep](const std::string& error) { keep(error.empty() ? nil : ns(error)); });
}
- (void)studioAppStateMerge:(NSDictionary<NSString*, NSString*>*)values {
    AppState* s = _bridge ? _bridge->appState() : nullptr;
    if (!s) return;
    std::map<std::string, std::string> m;
    for (NSString* k in values) m[k.UTF8String ?: ""] = values[k].UTF8String ?: "";
    if (!s->merge(m)) return;
    for (const auto& [k, v] : m) _bridge->appStateTold(k, &v);
}
- (NSString*)studioKeptGet:(NSString*)key {
    KeptStore* k = _bridge ? _bridge->kept() : nullptr;
    if (!k) return nil;
    const std::string v = k->get(key.UTF8String ?: "");
    return v.empty() ? nil : ns(v);
}
- (BOOL)studioKeptPut:(NSString*)key value:(NSString*)value {
    KeptStore* k = _bridge ? _bridge->kept() : nullptr;
    return k && k->put(key.UTF8String ?: "", value.UTF8String ?: "");
}
- (NSArray<NSArray<NSString*>*>*)studioKeptList:(NSString*)prefix {
    KeptStore* k = _bridge ? _bridge->kept() : nullptr;
    NSMutableArray* out = [NSMutableArray new];
    if (k)
        for (const auto& [key, value] : k->list(prefix.UTF8String ?: "")) [out addObject:@[ ns(key), ns(value) ]];
    return out;
}
- (void)studioPicked:(NSArray<NSURL*>*)urls {
    std::vector<fs::path> files;
    for (NSURL* u in urls)
        if (u.isFileURL && u.path) files.push_back(fs::path(u.path.UTF8String));
    if (_bridge) _bridge->picked(files);
}

// ---------- Menus: the Togeda menu, then the page's nine (ten in all; no Bridge menu) ----------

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

    // The page's menus in its order (Leo 2026-11-08, "run ux agents and
    // critics on menu bars and reorganize it"): File, Edit, Clip, Track,
    // View, Transport, Audio, Window, Help. The Mac's own items (Open, Undo,
    // Minimize…) are placeholders the page puts where they go ({native:…}).
    // Before the page sends them: File, Edit, Window and Help with those only.
    _pageItems = [NSMutableDictionary new];
    _pageEnabled = [NSMutableDictionary new];
    _pageOwnKeys = [NSMutableSet new];
    _nativeState = [NSMutableDictionary new];
    _keyText = [NSMapTable strongToStrongObjectsMapTable];
    _twins = [NSMapTable strongToStrongObjectsMapTable];
    NSArray* menus = _pageMenus ?: @[
        @{@"title" : @"File", @"items" : @[ @{@"native" : @"open"}, @{@"native" : @"openRecent"}, @"-", @{@"native" : @"close"} ]},
        @{@"title" : @"Edit", @"items" : @[ @{@"native" : @"undo"}, @{@"native" : @"redo"}, @"-", @{@"native" : @"cut"}, @{@"native" : @"copy"},
                                           @{@"native" : @"paste"}, @{@"native" : @"selectAll"} ]},
        @{@"title" : @"Window", @"items" : @[ @{@"native" : @"minimize"}, @{@"native" : @"zoom"}, @"-", @{@"native" : @"togeda"}, @"-",
                                             @{@"native" : @"inFront"}, @"-", @{@"native" : @"bringAll"} ]},
        @{@"title" : @"Help", @"items" : @[ @{@"native" : @"guide"} ]},
    ];
    for (NSDictionary* m in menus) {
        if (![m isKindOfClass:NSDictionary.class] || ![m[@"title"] isKindOfClass:NSString.class] || ![m[@"items"] isKindOfClass:NSArray.class]) continue;
        NSMenu* menu = [[NSMenu alloc] initWithTitle:m[@"title"]];
        [self fill:menu with:m[@"items"]];
        [self layoutKeys:menu];
        [bar addItemWithTitle:m[@"title"] action:nil keyEquivalent:@""].submenu = menu;
        if ([m[@"title"] isEqualToString:@"Window"]) NSApp.windowsMenu = menu;
        if ([m[@"title"] isEqualToString:@"Help"]) NSApp.helpMenu = menu;
    }
    NSApp.mainMenu = bar;
    if (!_menuWatch) {
        _menuWatch = YES;
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(menuBegan:) name:NSMenuDidBeginTrackingNotification object:nil];
        [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(menuEnded:) name:NSMenuDidEndTrackingNotification object:nil];
    }
}

- (void)menuBegan:(NSNotification*)n { if (n.object == NSApp.mainMenu) _menuOpen = YES; }
- (void)menuEnded:(NSNotification*)n {
    if (n.object != NSApp.mainMenu) return;
    _menuOpen = NO;
    if (_menusWaiting) {
        _menusWaiting = NO;
        dispatch_async(dispatch_get_main_queue(), ^{ [self buildMenu]; });
    }
}

// A menu's shape: ids, separators and submenus, not labels or state.
static void shapeOf(NSArray* items, NSMutableString* out) {
    for (id it in items) {
        if ([it isKindOfClass:NSString.class]) { [out appendString:@"-,"]; continue; }
        if (![it isKindOfClass:NSDictionary.class]) continue;
        if ([it[@"native"] isKindOfClass:NSString.class]) { [out appendFormat:@"n:%@,", it[@"native"]]; continue; }
        [out appendFormat:@"i:%@", it[@"id"]];
        if ([it[@"items"] isKindOfClass:NSArray.class]) { [out appendString:@"["]; shapeOf(it[@"items"], out); [out appendString:@"]"]; }
        [out appendString:@","];
    }
}

// The Mac's own items, where the page puts them.
- (NSMenuItem*)nativeItem:(NSString*)name {
    NSMenuItem* (^make)(NSString*, SEL, NSString*) = ^(NSString* t, SEL a, NSString* k) {
        NSMenuItem* i = [[NSMenuItem alloc] initWithTitle:t action:a keyEquivalent:k];
        if (a && [self respondsToSelector:a]) i.target = self;
        return i;
    };
    NSDictionary* edit = @{@"undo" : @[ @"Undo", @"z" ], @"redo" : @[ @"Redo", @"Z" ], @"cut" : @[ @"Cut", @"x" ], @"copy" : @[ @"Copy", @"c" ],
                           @"paste" : @[ @"Paste", @"v" ], @"selectAll" : @[ @"Select All", @"a" ]};
    if (edit[name]) {
        // Plug-in windows and the page's text fields need Copy, Paste and Select
        // All; in the Togeda window (no text field) they're Togeda's own (editProxy:).
        NSMenuItem* i = make(edit[name][0], @selector(editProxy:), edit[name][1]);
        NSDictionary* cmd = @{@"undo" : @"undo", @"redo" : @"redo", @"cut" : @"cut", @"copy" : @"copy", @"paste" : @"paste", @"selectAll" : @"select-all"};
        i.representedObject = cmd[name];
        return i;
    }
    if ([name isEqualToString:@"open"]) return make(@"Open…", @selector(openDocument:), @"o");
    if ([name isEqualToString:@"openRecent"]) return [[TBAppBasics shared] openRecentItemWithTarget:self action:@selector(openRecent:)];
    if ([name isEqualToString:@"close"]) {
        // With tabs (the page draws their row), Cmd+W closes the tab and Cmd+Shift+W the window.
        NSMenuItem* i = make(@"Close Window", @selector(performClose:), _studio.pageTabs ? @"W" : @"w");
        return i;
    }
    // Project tabs (Leo 2026-11-30): Close Tab, Reopen Closed Tab, Show Next and Previous Tab as in Safari.
    if ([name isEqualToString:@"closeTab"]) return _studio.pageTabs ? make(@"Close Tab", @selector(closeTab:), @"w") : nil;
    if ([name isEqualToString:@"reopenTab"]) return _studio.pageTabs ? make(@"Reopen Closed Tab", @selector(reopenTab:), @"T") : nil;
    if ([name isEqualToString:@"nextTab"] || [name isEqualToString:@"prevTab"]) {
        if (!_studio.pageTabs) return nil;
        const BOOL next = [name isEqualToString:@"nextTab"];
        NSMenuItem* i = make(next ? @"Show Next Tab" : @"Show Previous Tab", next ? @selector(nextTab:) : @selector(prevTab:),
                             next ? @"\t" : [NSString stringWithFormat:@"%C", (unichar)NSBackTabCharacter]);
        i.keyEquivalentModifierMask = NSEventModifierFlagControl | (next ? 0 : NSEventModifierFlagShift);
        return i;
    }
    if ([name isEqualToString:@"fullScreen"]) {
        // Ours, not NSWindow's toggleFullScreen: (it renames the item itself: validateMenuItem: does here).
        NSMenuItem* i = make(@"Enter Full Screen", @selector(fullScreen:), @"f");
        i.keyEquivalentModifierMask = NSEventModifierFlagControl | NSEventModifierFlagCommand;
        return i;
    }
    if ([name isEqualToString:@"togeda"]) return _studio ? make(@"Togeda", @selector(showStudio:), @"0") : nil;  // the page has no Cmd+0
    if ([name isEqualToString:@"minimize"]) return make(@"Minimize", @selector(performMiniaturize:), @"m");
    if ([name isEqualToString:@"zoom"]) return make(@"Zoom", @selector(performZoom:), @"");
    if ([name isEqualToString:@"inFront"]) return make(@"Keep Plug-in Windows in Front", @selector(toggleInFront:), @"");
    if ([name isEqualToString:@"bringAll"]) return make(@"Bring All to Front", @selector(arrangeInFront:), @"");
    if ([name isEqualToString:@"guide"]) return make(@"Togeda Guide", @selector(openGuide:), @"");
    return nil;
}

// One of the page's menus, submenus inside. A separator never leads, trails or doubles.
- (void)fill:(NSMenu*)menu with:(NSArray*)items {
    BOOL gap = NO;
    for (id it in items) {
        if ([it isKindOfClass:NSString.class]) { gap = menu.numberOfItems > 0; continue; }
        if (![it isKindOfClass:NSDictionary.class]) continue;
        NSMenuItem* i = nil;
        if ([it[@"native"] isKindOfClass:NSString.class] && [it[@"native"] isEqualToString:@"tabNumbers"]) {
            // Cmd+1 to Cmd+8: the project tab at that place, not in the menu (as in Safari).
            if (!_studio.pageTabs) continue;
            for (int n = 1; n <= 8; n++) {
                NSMenuItem* x = [[NSMenuItem alloc] initWithTitle:[NSString stringWithFormat:@"Tab %d", n] action:@selector(selectTab:)
                                                    keyEquivalent:[NSString stringWithFormat:@"%d", n]];
                x.target = self;
                x.tag = n - 1;
                x.hidden = YES;
                x.allowsKeyEquivalentWhenHidden = YES;
                [menu addItem:x];
            }
            continue;
        }
        if ([it[@"native"] isKindOfClass:NSString.class]) {
            i = [self nativeItem:it[@"native"]];
            if (i) _nativeState[it[@"native"]] = it;
        } else if ([it[@"id"] isKindOfClass:NSString.class] && [it[@"label"] isKindOfClass:NSString.class]) {
            if ([it[@"items"] isKindOfClass:NSArray.class]) {
                i = [[NSMenuItem alloc] initWithTitle:it[@"label"] action:nil keyEquivalent:@""];
                NSMenu* sub = [[NSMenu alloc] initWithTitle:it[@"label"]];
                [self fill:sub with:it[@"items"]];
                i.submenu = sub;
                _pageItems[it[@"id"]] = i;
            } else {
                i = [[NSMenuItem alloc] initWithTitle:it[@"label"] action:@selector(pageCommand:) keyEquivalent:@""];
                i.target = self;
                i.representedObject = it[@"id"];
                _pageItems[it[@"id"]] = i;
                [self apply:it to:i];
            }
        }
        if (!i) continue;
        if (gap) [menu addItem:NSMenuItem.separatorItem];
        gap = NO;
        [menu addItem:i];
    }
}

// A page item's label, shortcut, check mark and whether it can run.
- (void)apply:(NSDictionary*)it to:(NSMenuItem*)i {
    NSString* label = it[@"label"];
    NSDictionary* key = [it[@"key"] isKindOfClass:NSDictionary.class] ? it[@"key"] : nil;
    NSString* keys = [it[@"keys"] isKindOfClass:NSString.class] ? it[@"keys"] : @"";
    i.attributedTitle = nil;
    i.title = label;
    i.keyEquivalent = @"";
    i.keyEquivalentModifierMask = 0;
    [_keyText removeObjectForKey:i];
    if (key && [key[@"k"] isKindOfClass:NSString.class] && [key[@"m"] isKindOfClass:NSArray.class]) {
        // A Cmd chord: in the shortcut column, the Mac's way. The page takes the
        // key itself (pageCommand: skips a key from the Togeda window), unless
        // it's marked `own`: then this item is how the key runs.
        NSEventModifierFlags f = 0;
        for (NSString* m in key[@"m"]) {
            if ([m isEqualToString:@"cmd"]) f |= NSEventModifierFlagCommand;
            if ([m isEqualToString:@"shift"]) f |= NSEventModifierFlagShift;
            if ([m isEqualToString:@"alt"]) f |= NSEventModifierFlagOption;
            if ([m isEqualToString:@"ctrl"]) f |= NSEventModifierFlagControl;
        }
        i.keyEquivalent = key[@"k"];
        i.keyEquivalentModifierMask = f;
    } else if (NSMenuItem* twin = [_twins objectForKey:i]) {
        // No Cmd chord any more (another key set): its twin goes.
        [twin.menu removeItem:twin];
        [_twins removeObjectForKey:i];
    }
    if (!key && keys.length) {
        // Any other key: only written beside it (shown, not taken; layoutKeys:), so
        // a plain letter never stops typing in a text field or a plug-in window.
        [_keyText setObject:@[ label, keys ] forKey:i];
    }
    if ([it[@"own"] isKindOfClass:NSNumber.class] && [it[@"own"] boolValue]) [_pageOwnKeys addObject:it[@"id"]];
    else [_pageOwnKeys removeObject:it[@"id"]];
    i.state = [it[@"checked"] isKindOfClass:NSNumber.class] && [it[@"checked"] boolValue] ? NSControlStateValueOn : NSControlStateValueOff;
    _pageEnabled[it[@"id"]] = [it[@"enabled"] isKindOfClass:NSNumber.class] ? it[@"enabled"] : @YES;
}

// The same shape again: labels, check marks and enabled change in place.
- (void)update:(NSArray*)items {
    for (id it in items) {
        if (![it isKindOfClass:NSDictionary.class]) continue;
        if ([it[@"native"] isKindOfClass:NSString.class]) { _nativeState[it[@"native"]] = it; continue; }
        NSMenuItem* i = [it[@"id"] isKindOfClass:NSString.class] ? _pageItems[it[@"id"]] : nil;
        if (!i || ![it[@"label"] isKindOfClass:NSString.class]) continue;
        if ([it[@"items"] isKindOfClass:NSArray.class]) {
            i.title = it[@"label"];
            i.submenu.title = it[@"label"];
            [self update:it[@"items"]];
        } else {
            [self apply:it to:i];
        }
    }
}

// The shortcut column (Leo 2026-11-10, "looks shifted and oversized"). Keys the
// menu mustn't take (plain letters, Control, the keypad) can't sit in the Mac's
// own column, so a menu with any of them writes every shortcut itself, right
// aligned just past its longest name, as the Mac would: one column, no wider
// than it needs. Its Cmd chords move to hidden twins that still take the key.
// A menu with only Cmd chords (Window, the app menu) keeps the Mac's column.
static NSString* keyGlyphs(NSString* k, NSEventModifierFlags m) {
    if (!k.length) return @"";
    const unichar c = [k characterAtIndex:0];
    if ([NSCharacterSet.uppercaseLetterCharacterSet characterIsMember:c]) m |= NSEventModifierFlagShift;  // "Z" is Shift+Z
    NSMutableString* s = [NSMutableString new];
    if (m & NSEventModifierFlagControl) [s appendString:@"⌃"];
    if (m & NSEventModifierFlagOption) [s appendString:@"⌥"];
    if (m & NSEventModifierFlagShift) [s appendString:@"⇧"];
    if (m & NSEventModifierFlagCommand) [s appendString:@"⌘"];
    NSString* name = nil;
    switch (c) {
        case '\r': name = @"↩"; break;
        case '\t': name = @"⇥"; break;
        case 0x1b: name = @"⎋"; break;
        case '\b': case 0x7f: name = @"⌫"; break;
        case ' ': name = @"Space"; break;
        case NSUpArrowFunctionKey: name = @"↑"; break;
        case NSDownArrowFunctionKey: name = @"↓"; break;
        case NSLeftArrowFunctionKey: name = @"←"; break;
        case NSRightArrowFunctionKey: name = @"→"; break;
        case NSHomeFunctionKey: name = @"↖"; break;
        case NSEndFunctionKey: name = @"↘"; break;
        case NSPageUpFunctionKey: name = @"⇞"; break;
        case NSPageDownFunctionKey: name = @"⇟"; break;
        case NSDeleteFunctionKey: name = @"⌦"; break;
        default: name = k.uppercaseString;
    }
    [s appendString:name];
    return s;
}

- (void)layoutKeys:(NSMenu*)menu {
    BOOL own = NO;
    for (NSMenuItem* i in menu.itemArray) {
        if (i.submenu) [self layoutKeys:i.submenu];
        if (!i.hidden && [_keyText objectForKey:i]) own = YES;
    }
    if (!own) return;
    NSMutableSet* twins = [NSMutableSet new];
    for (NSMenuItem* t in _twins.objectEnumerator) [twins addObject:t];
    NSArray* items = menu.itemArray;
    for (NSMenuItem* i in items) {
        if (i.hidden || i.separatorItem || i.submenu || !i.keyEquivalent.length || [twins containsObject:i]) continue;
        NSString* label = [_keyText objectForKey:i].firstObject ?: i.title;
        NSMenuItem* twin = [_twins objectForKey:i] ?: [NSMenuItem new];
        twin.title = label;
        twin.action = i.action;
        twin.target = i.target;
        twin.representedObject = i.representedObject;
        twin.keyEquivalent = i.keyEquivalent;
        twin.keyEquivalentModifierMask = i.keyEquivalentModifierMask;
        twin.hidden = YES;
        twin.allowsKeyEquivalentWhenHidden = YES;
        [_twins setObject:twin forKey:i];
        if (twin.menu != menu) {
            [twin.menu removeItem:twin];
            [menu insertItem:twin atIndex:[menu indexOfItem:i] + 1];
        }
        [_keyText setObject:@[ label, keyGlyphs(i.keyEquivalent, i.keyEquivalentModifierMask) ] forKey:i];
        i.keyEquivalent = @"";
        i.keyEquivalentModifierMask = 0;
    }
    NSFont* font = [NSFont menuFontOfSize:0];
    NSDictionary* plain = @{NSFontAttributeName : font};
    NSDictionary* keyLook = @{NSFontAttributeName : font, NSKernAttributeName : @1.5};
    CGFloat names = 0, keys = 0;
    for (NSMenuItem* i in menu.itemArray) {
        if (i.hidden || i.separatorItem) continue;
        NSArray<NSString*>* t = [_keyText objectForKey:i];
        names = MAX(names, [(t ? t[0] : i.title) sizeWithAttributes:plain].width);
        if (t) keys = MAX(keys, [t[1] sizeWithAttributes:keyLook].width);
    }
    NSMutableParagraphStyle* ps = [NSMutableParagraphStyle new];
    ps.tabStops = @[ [[NSTextTab alloc] initWithTextAlignment:NSTextAlignmentRight location:ceil(names + 28 + keys) options:@{}] ];
    for (NSMenuItem* i in menu.itemArray) {
        NSArray<NSString*>* t = [_keyText objectForKey:i];
        if (!t || i.hidden) continue;
        NSMutableAttributedString* s = [[NSMutableAttributedString alloc]
            initWithString:t[0] attributes:@{NSFontAttributeName : font, NSParagraphStyleAttributeName : ps}];
        [s appendAttributedString:[[NSAttributedString alloc] initWithString:[@"\t" stringByAppendingString:t[1]] attributes:@{
            NSFontAttributeName : font, NSParagraphStyleAttributeName : ps, NSKernAttributeName : @1.5,
            NSForegroundColorAttributeName : NSColor.secondaryLabelColor}]];
        i.attributedTitle = s;
    }
}

// A name that changes while the menu shows it (Undo Split, Exit Full Screen): its column again.
- (void)relabel:(NSMenuItem*)i to:(NSString*)label {
    NSArray<NSString*>* t = [_keyText objectForKey:i];
    if (!t) { i.title = label; return; }
    if ([t[0] isEqualToString:label]) return;
    [_keyText setObject:@[ label, t[1] ] forKey:i];
    [self layoutKeys:i.menu];
}

- (void)fullScreen:(id)sender {
    [(NSApp.keyWindow ?: _studio.window) toggleFullScreen:nil];
}

- (void)pageCommand:(NSMenuItem*)item {
    if (!_studio) return;
    NSString* cmd = item.representedObject;
    // A key pressed in the Togeda window went to the page first, which ran it;
    // the menu only shows it (and flashes). Pressed in a plug-in window, the
    // page never saw it: the menu runs it.
    // Only the item's own chord counts: the last event can be an older key (the
    // test driver's menu op, headless agents), and then the menu still runs it.
    NSEvent* e = NSApp.currentEvent;
    // A key rebound in App Shortcuts (AppKit puts it on the item itself) is in the page's key map too.
    const bool chord = e.type == NSEventTypeKeyDown &&
                       ((item.keyEquivalent.length &&
                         [e.charactersIgnoringModifiers.lowercaseString isEqualToString:item.keyEquivalent.lowercaseString]) ||
                        [_keyMap[comboOf(e)] isEqualToString:cmd]);
    if (chord && e.window == _studio.window && ![_pageOwnKeys containsObject:cmd]) return;
    if (!_studio.open) [self showStudio:nil];
    [_studio runCommand:cmd];
}

// Edit's Undo, Copy and so on: Togeda's own in the Togeda window, else (a
// plug-in window, a text field in the page) the usual ones.
- (void)editProxy:(NSMenuItem*)item {
    NSString* cmd = item.representedObject;
    // Cut, Copy and Paste go to the page as a browser's would (its copy and
    // paste events): that's how files copied in the Finder and the page's own
    // clip clipboard arrive (found by the app tests: Cmd+V with Finder files
    // ran Togeda's Paste with nothing in it).
    const bool clip = [cmd isEqualToString:@"cut"] || [cmd isEqualToString:@"copy"] || [cmd isEqualToString:@"paste"];
    if (_studio.key && !_pageEditing && !clip) return [_studio runCommand:cmd];
    NSDictionary* sel = @{@"undo" : @"undo:", @"redo" : @"redo:", @"cut" : @"cut:", @"copy" : @"copy:", @"paste" : @"paste:", @"select-all" : @"selectAll:"};
    // No key window (a test run's app in the back): the Togeda window's page is the one typing. Its web view doesn't
    // take undo: or redo: itself (sending them to it raised and quit the app, 2026-11-28: Cmd+Z in the hidden app):
    // then Togeda's own command, as in the Togeda window.
    const SEL action = NSSelectorFromString(sel[cmd]);
    id target = NSApp.keyWindow ? nil : (id)_studio.webView;
    if (target && ![target respondsToSelector:action]) {
        if (!clip) return [_studio runCommand:cmd];
        target = nil;
    }
    [NSApp sendAction:action to:target from:item];
}

- (void)studioMenus:(NSArray*)menus {
    NSMutableString* shape = [NSMutableString new];
    if (_studio.pageTabs) [shape appendString:@"tabs:"];  // the tab items come in once the page draws tabs
    for (NSDictionary* m in menus)
        if ([m isKindOfClass:NSDictionary.class] && [m[@"items"] isKindOfClass:NSArray.class]) {
            [shape appendFormat:@"%@{", m[@"title"]];
            shapeOf(m[@"items"], shape);
            [shape appendString:@"}"];
        }
    _pageMenus = menus;
    if (_pageItems && [shape isEqualToString:_pageShape ?: @""]) {
        for (NSDictionary* m in menus) if ([m isKindOfClass:NSDictionary.class]) [self update:m[@"items"]];
        for (NSMenuItem* top in NSApp.mainMenu.itemArray) if (top.submenu) [self layoutKeys:top.submenu];
        [self readUserKeys];
        return;
    }
    _pageShape = shape;
    // Rebuilding the bar while it's open would close the menu under the pointer.
    if (_menuOpen) _menusWaiting = YES;
    else [self buildMenu];
    [self readUserKeys];
}
- (void)studioEditing:(BOOL)on { _pageEditing = on; }

// ---------- Keys in the app (Leo 2026-11-30, "make shortcuts desktop native as well") ----------
//
// The page keeps its keys and sends the app its key map (combo: command, in the key set in use), what it
// needs for itself right now and where Play would start (web/src/arrange/appKeys.ts). With that the app
// 1) plays and stops Native at once on Play's keys, never waiting for a busy page, and tells the page after;
// 2) runs Togeda's keys pressed in a plug-in window (this process's and the helpers'), unless a text field
//    there has the keyboard or it's a key plug-ins move with (Keys.h pluginKeepsKey), as Logic and Live do;
// 5) reads keys set in System Settings › Keyboard › App Shortcuts for Togeda's menu items and hands them to
//    the page as those commands' keys (a key rebound without Cmd never reaches the menu, so typing still works).

- (void)studioKeyMap:(NSArray*)keys {
    NSMutableDictionary* map = [NSMutableDictionary new];
    for (NSArray* k in keys)
        if ([k isKindOfClass:NSArray.class] && k.count == 2 && [k[0] isKindOfClass:NSString.class] && [k[1] isKindOfClass:NSString.class] &&
            !map[k[0]])
            map[k[0]] = k[1];
    _keyMap = map;
    // The helpers hand back the keys a plug-in window doesn't keep: not Cut, Copy, Paste and Select All, which
    // stay a plug-in's own as in this process's windows (editProxy:).
    NSSet* edits = [NSSet setWithArray:@[ @"copy", @"cut", @"paste", @"select-all" ]];
    std::vector<std::string> helper;
    for (NSString* combo in map)
        if (!pluginKeepsKey(combo) && ![edits containsObject:map[combo]] && ![combo isEqualToString:@"Mod+W"]) helper.push_back(combo.UTF8String);
    std::sort(helper.begin(), helper.end());
    setPluginHelperKeys(helper);
}

- (void)studioKeyState:(NSDictionary*)msg {
    NSMutableSet* free = [NSMutableSet new];
    if ([msg[@"free"] isKindOfClass:NSArray.class])
        for (id k in msg[@"free"]) if ([k isKindOfClass:NSString.class]) [free addObject:k];
    _keyFree = free;
    _keyTake = [msg[@"take"] isKindOfClass:NSNumber.class] && [msg[@"take"] boolValue];
    NSDictionary* cue = [msg[@"cue"] isKindOfClass:NSDictionary.class] ? msg[@"cue"] : nil;
    _keyCue = cue && [cue[@"from"] isKindOfClass:NSNumber.class] ? cue : nil;
}

- (void)watchKeys {
    if (_keyMonitor || !_studio) return;
    __weak AppDelegate* weakSelf = self;
    _keyMonitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent*(NSEvent* e) {
      AppDelegate* me = weakSelf;
      return me ? [me keyDown:e] : e;
    }];
    onPluginHelperKey([weakSelf](const std::string& combo, bool repeat) {
        NSString* c = [NSString stringWithUTF8String:combo.c_str()];
        dispatch_async(dispatch_get_main_queue(), ^{ [weakSelf pluginKey:c repeat:repeat]; });
    });
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(readUserKeys) name:NSApplicationDidBecomeActiveNotification object:nil];
}

- (NSEvent*)keyDown:(NSEvent*)e {
    NSString* combo = comboOf(e);
    NSWindow* w = e.window;
    if (!combo || !w || !_studio) return e;
    const BOOL cmd = (e.modifierFlags & NSEventModifierFlagCommand) != 0;
    if (w == _studio.window) {
        // Play and Stop: in the app, now (1).
        if ([_keyMap[combo] isEqualToString:@"play"] && [_keyFree containsObject:combo] && !_pageEditing) {
            if (e.ARepeat || [self keyTransport]) return nil;
        }
        // A key rebound without Cmd goes to the page, which runs it (never to the menu, which would take it
        // from a text field).
        if (!cmd && [_userCombos containsObject:combo]) { [w sendEvent:e]; return nil; }
        return e;
    }
    if ([w.identifier isEqualToString:kPluginWindowId]) {
        // Typing in the plug-in: its own, never the menu's.
        if ([w.firstResponder isKindOfClass:NSText.class]) {
            if (cmd) return e;
            [w sendEvent:e];
            return nil;
        }
        if (cmd) return e;  // Cmd chords: the menu bar, as before
        return [self pluginKey:combo repeat:e.ARepeat] ? nil : e;
    }
    if (!cmd && [_userCombos containsObject:combo]) { [w sendEvent:e]; return nil; }  // Settings, sheets
    return e;
}

// One of Togeda's keys in a plug-in window: Togeda runs it (2). NO: the plug-in keeps it.
- (BOOL)pluginKey:(NSString*)combo repeat:(BOOL)repeat {
    NSString* cmd = _keyMap[combo];
    if (!cmd || !_studio || pluginKeepsKey(combo)) return NO;
    if ([cmd isEqualToString:@"play"]) {
        if (!repeat && ![self keyTransport]) [_studio runCommand:cmd];
        return YES;
    }
    [_studio runCommand:cmd];
    return YES;
}

// Play or Stop in the app's engine, then the page is told (it keeps the playhead, Follow and the rest).
// NO when the app can't (not Native, nothing to play from yet): the page runs it.
- (BOOL)keyTransport {
    if (!_bridge || !_keyTake) return NO;
    int64_t at = 0;
    if (_bridge->keyStop(at)) {
        [_studio appEvent:@{@"t" : @"transport", @"did" : @"stop", @"at" : @(at)}];
        return YES;
    }
    NSDictionary* c = _keyCue;
    if (!c) return NO;
    const double bpm = [c[@"bpm"] isKindOfClass:NSNumber.class] ? [c[@"bpm"] doubleValue] : 120;
    const int num = [c[@"num"] isKindOfClass:NSNumber.class] ? [c[@"num"] intValue] : 4;
    const int den = [c[@"den"] isKindOfClass:NSNumber.class] ? [c[@"den"] intValue] : 4;
    if (!_bridge->keyPlay([c[@"from"] longLongValue], bpm, num, den)) return NO;
    _keyCue = nil;  // the page says where the next Play starts
    [_studio appEvent:@{@"t" : @"transport", @"did" : @"play", @"at" : c[@"from"]}];
    return YES;
}

// App Shortcuts' keys for Togeda's menu items (5): by the item's name, or its menu path (ESC before each menu's
// name: "\033View\033Zoom In"), as System Settings writes them.
static void collectUserKeys(NSMenu* menu, NSString* path, NSDictionary* user, NSDictionary* ids, NSMapTable* names,
                            NSMutableDictionary* out) {
    for (NSMenuItem* i in menu.itemArray) {
        NSString* name = [names objectForKey:i] ?: i.title;
        NSString* here = [NSString stringWithFormat:@"%@\033%@", path, name];
        if (i.submenu) { collectUserKeys(i.submenu, here, user, ids, names, out); continue; }
        NSString* cmd = ids[[NSValue valueWithNonretainedObject:i]];
        if (!cmd || i.hidden) continue;
        NSString* combo = comboOfUserKey(user[here] ?: user[name]);
        if (combo) out[cmd] = combo;
    }
}

- (void)readUserKeys {
    if (!_studio || !_pageItems) return;
    NSDictionary* user = [NSUserDefaults.standardUserDefaults dictionaryForKey:@"NSUserKeyEquivalents"];
    NSMutableDictionary* out = [NSMutableDictionary new];
    if (user.count) {
        NSMutableDictionary* ids = [NSMutableDictionary new];
        for (NSString* cmd in _pageItems) ids[[NSValue valueWithNonretainedObject:_pageItems[cmd]]] = cmd;
        NSMapTable* names = [NSMapTable strongToStrongObjectsMapTable];
        for (NSMenuItem* i in _keyText) [names setObject:[_keyText objectForKey:i].firstObject forKey:i];
        for (NSMenuItem* top in NSApp.mainMenu.itemArray)
            if (top.submenu) collectUserKeys(top.submenu, [@"\033" stringByAppendingString:top.submenu.title], user, ids, names, out);
    }
    _userCombos = [NSSet setWithArray:out.allValues];
    if ([out isEqualToDictionary:_userKeys ?: @{}]) return;
    _userKeys = out;
    [_studio appEvent:@{@"t" : @"userKeys", @"keys" : out}];
}

- (BOOL)pluginWindowIsKey {
    return [NSApp.keyWindow.identifier isEqualToString:kPluginWindowId];
}

- (BOOL)validateMenuItem:(NSMenuItem*)item {
    if (item.action == @selector(reopenTab:)) return _studio.open && _studio.canReopenTab;
    if (item.action == @selector(nextTab:) || item.action == @selector(prevTab:)) return _studio.open && _studio.tabCount > 1;
    if (item.action == @selector(selectTab:)) return _studio.open && (NSUInteger)item.tag < _studio.tabCount;
    if (item.action == @selector(closeTab:)) return _studio.open;
    // AppKit asks as a menu opens and before a key runs it: the page's last word, no round trip.
    if (item.action == @selector(pageCommand:)) {
        NSNumber* on = _pageEnabled[item.representedObject];
        return _studio && (!on || on.boolValue);
    }
    if (item.action == @selector(editProxy:)) {
        // Togeda's own Undo (the page names its step, "Undo Split") and whether
        // Cut and Copy have something; in a text field or a plug-in window, the usual.
        NSDictionary* names = @{@"undo" : @"Undo", @"redo" : @"Redo", @"cut" : @"Cut", @"copy" : @"Copy", @"paste" : @"Paste", @"select-all" : @"Select All"};
        NSDictionary* natives = @{@"undo" : @"undo", @"redo" : @"redo", @"cut" : @"cut", @"copy" : @"copy", @"paste" : @"paste", @"select-all" : @"selectAll"};
        NSString* cmd = item.representedObject;
        NSDictionary* page = _nativeState[natives[cmd]];
        const bool togeda = _studio.key && !_pageEditing;
        NSString* label = togeda && [page[@"label"] isKindOfClass:NSString.class] ? page[@"label"] : names[cmd];
        if (item.hidden) item.title = label;
        else [self relabel:item to:label];
        if (togeda && [page[@"enabled"] isKindOfClass:NSNumber.class]) return [page[@"enabled"] boolValue];
        return YES;
    }
    if (item.action == @selector(fullScreen:)) {
        NSWindow* w = NSApp.keyWindow ?: _studio.window;
        NSString* label = w.styleMask & NSWindowStyleMaskFullScreen ? @"Exit Full Screen" : @"Enter Full Screen";
        if (item.hidden) item.title = label;
        else [self relabel:item to:label];
        return w && (w.collectionBehavior & NSWindowCollectionBehaviorFullScreenNone) == 0;
    }
    if (item.action == @selector(openDocument:)) return _studio != nil;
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
    _window.title = @"Togeda Plug-ins";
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
    _item.button.toolTip = @"Togeda: your plug-ins";
    _item.visible = NO;  // shown by refresh when Settings asks (rec 2)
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
        [self add:m title:@"Rescan Plug-ins" action:@selector(rescan:) key:@""];
        [self add:m title:@"Settings…" action:@selector(showSettings:) key:@""];
        if (_updater) [m addItemWithTitle:@"Check for Updates…" action:@selector(checkForUpdates:) keyEquivalent:@""].target = _updater;
        [m addItem:NSMenuItem.separatorItem];
        [self add:m title:@"About Togeda" action:@selector(about:) key:@""];
        [self add:m title:@"Togeda Guide" action:@selector(openGuide:) key:@""];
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
    img.accessibilityDescription = @"Togeda";
    _item.button.image = img;
}

- (void)panelAction:(PanelAction)a {
    switch (a) {
    case PanelAction::CopyCode: return [self copyCode];
    case PanelAction::NewCode: return [self newCode:nil];
    case PanelAction::OpenTogeda: [_popover performClose:nil]; return [self showStudio:nil];
    case PanelAction::TryAgain: _bridge->start(); return [self refresh];
    case PanelAction::ShowSkipped: return [self showSkipped];
    case PanelAction::Rescan: return [self rescan:nil];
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

- (void)frontAppChanged:(NSNotification*)n { [self showPluginWindowsForFront]; }

// Plug-in windows show while the app in front is Togeda or one of its helpers
// (a plug-in window with the keyboard); with any other app in front they hide,
// as Logic's and Live's do. Headless runs keep them as they are.
- (void)showPluginWindowsForFront {
    if (!_bridge || tbHeadless()) return;
    NSRunningApplication* front = NSWorkspace.sharedWorkspace.frontmostApplication;
    NSString* bundle = front.bundleIdentifier ?: @"";
    const bool shown = !front || front.processIdentifier == getpid() || [bundle hasPrefix:@"com.leonidstern.dawbridge"];
    if (shown == gPluginWindowsShown) return;
    showPluginWindows(shown);              // the app's own (in-process plug-ins)
    setPluginHelperSetting("shown", shown);  // and every plug-in helper's
}

- (void)refresh {
    if (!_bridge) return;
    [self showPluginWindowsForFront];
    [self installWhenIdle];
    const PanelInput in = [self input:NO];
    const BridgeStatus& st = in.st;
    const PanelView v = [self panel:NO];
    [_windowPanel show:v];
    if (_popover.shown) [_popoverPanel show:[self panel:YES]];
    const bool problem = !st.listening || st.pairingPaused || !st.skipped.empty() || !in.update.empty();
    [self setIcon:problem ? PanelDot::Problem : v.dot connected:pairedCount(st) > 0];

    // The menu bar icon: only when Settings asks (rec 2; no browsers pair since B3).
    _item.visible = [NSUserDefaults.standardUserDefaults boolForKey:kShowInMenuBar];

    // Pairing that paused while a page waits for the code (a dev user's)
    // shows the panel's window quietly.
    const bool stuck = st.pairingPaused && tabWaiting(st);
    if (stuck && !_shownForProblem) [self showWindowQuietly];
    _shownForProblem = stuck;
    if (_settings.visible) [self fillSettings:NO];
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

- (void)showSkipped {
    const BridgeStatus st = _bridge->status();
    if (st.skipped.empty()) return;
    NSAlert* a = [NSAlert new];
    a.messageText = st.skipped.size() == 1 ? @"1 plug-in didn't load"
                                           : [NSString stringWithFormat:@"%zu plug-ins didn't load", st.skipped.size()];
    a.informativeText = [ns(skippedReport(st))
        stringByAppendingString:@"\n\nTogeda skips them until you try again. Update or license them first if they need it."];
    [a addButtonWithTitle:@"Try Again"];
    [a addButtonWithTitle:@"Close"];
    [NSApp activateIgnoringOtherApps:YES];
    if ([a runModal] == NSAlertFirstButtonReturn) _bridge->rescan();
}

- (void)openGuide:(id)sender { [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:kGuide]]; }

- (void)about:(id)sender {
    [NSApp activateIgnoringOtherApps:YES];
    [NSApp orderFrontStandardAboutPanelWithOptions:@{
        NSAboutPanelOptionCredits : [TBAppBasics aboutCredits]
    }];
}

- (void)toggleInFront:(id)sender { [self setInFront:!_bridge->pluginWindowsInFront()]; }

- (void)setInFront:(BOOL)on {
    _bridge->setPluginWindowsInFront(on);
    gPluginWindowsInFront = on;
    setPluginHelperSetting("front", on);  // plug-in windows in Togeda Plug-ins.app
    for (NSWindow* w in NSApp.windows)
        if ([w.identifier isEqualToString:kPluginWindowId]) levelPluginWindow(w);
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

// From the menu bar panel, Settings or when idle: an update's restart never
// cuts off playback, recording or an export without asking (AppBasics.h).
- (void)installNow {
    if (!_installUpdate) return;
    if (!_studio.open) return [self installConfirmed];
    __weak AppDelegate* weakSelf = self;
    [_studio busyThen:^(NSArray<NSString*>* busy) {
      AppDelegate* s = weakSelf;
      if (!s) return;
      [TBAppBasics confirmStopping:busy uploads:0 title:@"Restart to update Togeda?" ok:@"Restart" cancel:@"Later"
                            window:s->_studio.window
                              then:^(BOOL go) {
                                if (go) [weakSelf installConfirmed];
                              }];
    }];
}

- (void)installConfirmed {
    if (!_installUpdate) return;
    void (^install)(void) = _installUpdate;
    _installUpdate = nil;
    _installing = YES;
    [_windowPanel show:[self panel:NO]];
    install();
}

// ---------- Settings (redesign rec 3: one window, four tabs: kSettingsTabs) ----------

- (void)showSettings:(id)sender {
    [_popover performClose:nil];
    if (!_settings) {
        _settings = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 460, 200)
                                                styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                                  backing:NSBackingStoreBuffered
                                                    defer:NO];
        _settings.title = @"Togeda Settings";
        _settings.releasedWhenClosed = NO;
        _settings.backgroundColor = colBg();
        _settingsStack = [NSStackView new];
        _settingsStack.orientation = NSUserInterfaceLayoutOrientationVertical;
        _settingsStack.alignment = NSLayoutAttributeLeading;
        _settingsStack.spacing = 6;
        _settingsStack.edgeInsets = NSEdgeInsetsMake(12, 16, 16, 16);
        _settings.contentView = _settingsStack;
        [_settingsStack.widthAnchor constraintEqualToConstant:460].active = YES;
        [_settings center];
    }
    _settingsTab = _settingsTab ?: @"General";
    [self fillSettings:YES];
    [_settings makeKeyAndOrderFront:nil];
    [_settings makeFirstResponder:nil];  // no focus ring until Tab is pressed
    [NSApp activateIgnoringOtherApps:YES];
}

- (void)showSettingsTab:(NSString*)tab {
    _settingsTab = tab;
    [self showSettings:nil];
}

- (void)tabChosen:(TBButton*)b {
    _settingsTab = kSettingsTabs[b.tag];
    [self fillSettings:YES];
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
    NSTextField* l = label(12, NSFontWeightRegular, secondary ? colText2() : colText(), 4);
    l.stringValue = t;
    l.preferredMaxLayoutWidth = 428;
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

- (NSString*)cpuText:(const BridgeStatus&)st {
    return [NSString stringWithFormat:@"%.0f%% of one core", st.cpu];
}

- (void)fillSettings:(BOOL)force {
    // What a tab lists; rebuilt only when that changes (the CPU line updates in place).
    const PanelInput in = [self input:NO];
    const BridgeStatus& st = in.st;
    std::string key = std::string(_settingsTab.UTF8String) + std::to_string(_bridge->pluginWindowsInFront()) +
                      std::to_string(st.plugins) + (st.scanning ? "s" : "") +
                      ([NSUserDefaults.standardUserDefaults boolForKey:kShowInMenuBar] ? "m" : "") + in.update;
    for (const auto& f : _bridge->formats()) key += f + (_bridge->formatShown(f) ? "1" : "0");
    for (const auto& p : _bridge->places()) key += p.id;
    for (const auto& m : st.midiOpen) key += m;
    for (const auto& k : st.skipped) key += k.name;
    if (@available(macOS 13.0, *)) key += std::to_string(int(SMAppService.mainAppService.status));
    if (!force && key == _settingsShown) {
        _cpuLabel.stringValue = [self cpuText:st];
        return;
    }
    _settingsShown = key;
    _cpuLabel = nil;
    for (NSView* v in _settingsStack.arrangedSubviews.copy) [_settingsStack removeView:v];
    NSStackView* s = _settingsStack;
    const auto gap = [s](CGFloat g) { [s setCustomSpacing:g afterView:s.arrangedSubviews.lastObject]; };

    // The tabs: a row of buttons, the chosen one blue (on or selected, nothing else).
    NSMutableArray* tabs = [NSMutableArray new];
    for (NSUInteger i = 0; i < kSettingsTabs.count; ++i) {
        TBButton* b = [TBButton new];
        b.primary = [kSettingsTabs[i] isEqualToString:_settingsTab];
        [b setText:kSettingsTabs[i]];
        b.target = self;
        b.action = @selector(tabChosen:);
        b.tag = NSInteger(i);
        [b.widthAnchor constraintEqualToConstant:[b fitWidth]].active = YES;
        [b.heightAnchor constraintEqualToConstant:22].active = YES;
        [tabs addObject:b];
    }
    NSStackView* tabRow = (NSStackView*)[self row:tabs];
    tabRow.spacing = 2;
    [s addArrangedSubview:tabRow];
    gap(16);

    if ([_settingsTab isEqualToString:@"General"]) {
        if (@available(macOS 13.0, *)) {
            [s addArrangedSubview:[self check:@"Open at login" on:SMAppService.mainAppService.status == SMAppServiceStatusEnabled
                                       action:@selector(loginToggled:)]];
            [s addArrangedSubview:[self text:@"Togeda starts in the background. Its window doesn't open." secondary:YES]];
            gap(10);
        }
        [s addArrangedSubview:[self check:@"Show in the menu bar" on:[NSUserDefaults.standardUserDefaults boolForKey:kShowInMenuBar]
                                   action:@selector(menuBarToggled:)]];
        [s addArrangedSubview:[self text:@"Your plug-ins, MIDI and updates at a glance." secondary:YES]];
        gap(10);
        NSString* version = NSBundle.mainBundle.infoDictionary[@"CFBundleShortVersionString"] ?: @"";
        if (_snapshotState) version = ns(in.version);
        NSMutableArray* vrow = [NSMutableArray arrayWithObject:[self text:[@"Version " stringByAppendingString:version] secondary:NO]];
        if (_updater) [vrow addObject:[self button:@"Check for Updates…" action:@selector(checkUpdates:) tag:0]];
        [s addArrangedSubview:[self row:vrow]];
        if (!in.update.empty())
            [s addArrangedSubview:[self row:@[ [self text:[NSString stringWithFormat:@"Version %@ is ready.", ns(in.update)] secondary:NO],
                                               [self button:@"Restart to Update" action:@selector(installFromSettings:) tag:0] ]]];
    } else if ([_settingsTab isEqualToString:@"Plug-ins"]) {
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
        [s addArrangedSubview:[self text:@"Plug-in windows stay above Togeda, and open where you left them." secondary:YES]];
        gap(10);
        NSString* found = st.scanning ? [NSString stringWithFormat:@"Looking for plug-ins… %d found", st.plugins]
                                      : [NSString stringWithFormat:@"%d plug-ins found", st.plugins];
        [s addArrangedSubview:[self row:@[ [self text:found secondary:NO], [self button:@"Rescan" action:@selector(rescan:) tag:0] ]]];
        if (!st.skipped.empty()) {
            gap(10);
            [s addArrangedSubview:[self row:@[ [self text:[NSString stringWithFormat:@"%zu didn't load:", st.skipped.size()] secondary:NO],
                                               [self button:@"Try Again" action:@selector(rescan:) tag:0] ]]];
            for (const auto& k : st.skipped)
                [s addArrangedSubview:[self text:ns(k.name + " (" + k.format + "): " +
                                                     (k.hung ? "took more than a minute to load" : "crashed while loading"))
                                       secondary:YES]];
        }
        gap(10);
        _cpuLabel = [self text:[self cpuText:st] secondary:NO];
        [s addArrangedSubview:[self row:@[ [self text:@"CPU" secondary:YES], _cpuLabel ]]];
    } else if ([_settingsTab isEqualToString:@"MIDI"]) {
        if (st.midiOpen.empty()) [s addArrangedSubview:[self text:@"No controllers in use." secondary:YES]];
        for (const auto& m : st.midiOpen) [s addArrangedSubview:[self text:ns(m) secondary:NO]];
        gap(10);
        [s addArrangedSubview:[self text:@"Turn controllers on or off in Togeda's Audio menu, and map them in MIDI Map mode." secondary:YES]];
    } else {
        if (_bridge->places().empty())
            [s addArrangedSubview:[self text:@"No folders. Add them from Places in Togeda's browser panel." secondary:YES]];
        NSInteger i = 0;
        for (const auto& p : _bridge->places())
            [s addArrangedSubview:[self row:@[ [self text:ns(p.path.string()) secondary:NO],
                                               [self button:@"Remove" action:@selector(removePlace:) tag:i++] ]]];
        gap(10);
        [s addArrangedSubview:[self text:@"Folders of samples and stems Togeda lists under Places." secondary:YES]];
    }

    [_settings makeFirstResponder:nil];
    for (NSView* v in s.arrangedSubviews) [v.widthAnchor constraintLessThanOrEqualToConstant:428].active = YES;
    [s layoutSubtreeIfNeeded];
    NSRect f = _settings.frame;
    const NSSize fit = s.fittingSize;
    const NSRect content = NSMakeRect(0, 0, 460, std::max<CGFloat>(fit.height, 220));
    const NSRect frame = [_settings frameRectForContentRect:content];
    _settings.contentMinSize = content.size;
    [_settings setFrame:NSMakeRect(f.origin.x, NSMaxY(f) - frame.size.height, frame.size.width, frame.size.height) display:YES];
}

- (void)menuBarToggled:(NSButton*)b {
    [NSUserDefaults.standardUserDefaults setBool:b.state == NSControlStateValueOn forKey:kShowInMenuBar];
    [self refresh];
}
- (void)installFromSettings:(id)sender {
    if (!_studio.open) return [self installNow];
    [_studio flushThen:^{ [self installNow]; }];
}

- (void)formatToggled:(NSButton*)b {
    _bridge->setFormatShown(b.identifier.UTF8String, b.state == NSControlStateValueOn);
}
- (void)inFrontToggled:(NSButton*)b { [self setInFront:b.state == NSControlStateValueOn]; }
- (void)checkUpdates:(id)sender { [_updater checkForUpdates:sender]; }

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

// "Add Folder…" in a page's Places: the folder is picked here, never by the page.
- (void)pickFolder:(std::function<void(std::string)>)done {
    auto answer = std::make_shared<std::function<void(std::string)>>(std::move(done));
    dispatch_async(dispatch_get_main_queue(), ^{
      NSOpenPanel* panel = [NSOpenPanel openPanel];
      panel.canChooseDirectories = YES;
      panel.canChooseFiles = NO;
      panel.allowsMultipleSelection = NO;
      panel.prompt = @"Add to Places";
      panel.message = @"Choose a folder of samples or stems. Togeda can list and read the audio files in it.";
      [NSApp activateIgnoringOtherApps:YES];
      const bool ok = [panel runModal] == NSModalResponseOK && panel.URL.path;
      (*answer)(ok ? std::string(panel.URL.path.UTF8String) : std::string());
    });
}

// ---------- CI screenshots ----------

// DAW_BRIDGE_SNAPSHOT=<file.png> saves a picture and quits.
// DAW_BRIDGE_SNAPSHOT_STATE: a Panel.cpp state (ready, connected, paused, …)
// for the panel's window, "menu-<state>" for the menu-bar panel, or "settings"
// or "settings-<tab>" (plugins, midi, places) for Settings. DAW_BRIDGE_DATA points at a made-up data folder.
- (void)snapshot {
    __weak AppDelegate* weakSelf = self;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
      AppDelegate* s = weakSelf;
      if (!s) return;
      NSString* state = s->_snapshotState ?: @"ready";
      NSView* v = nil;
      if ([state hasPrefix:@"settings"]) {
          // settings (General) or settings-plugins, -midi, -places
          NSString* tab = [state hasPrefix:@"settings-"] ? [state substringFromIndex:9] : @"general";
          for (NSString* t in kSettingsTabs)
              if ([[t.lowercaseString stringByReplacingOccurrencesOfString:@"-" withString:@""] isEqualToString:
                      [tab stringByReplacingOccurrencesOfString:@"-" withString:@""]])
                  s->_settingsTab = t;
          s->_snapshotState = [tab isEqualToString:@"plugins"] ? @"skipped" : @"connected";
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
        // A scan helper (Scan.h), only when the app's Togeda Helper.app
        // is missing: run from here, each helper shows in the Dock.
        if (runScanHelper(argc, argv, rc)) return rc;
        NSApplication* app = [NSApplication sharedApplication];
        // A normal Mac app with a Dock icon (redesign rec 1); a headless run (agents) has none.
        app.activationPolicy = tbHeadless() ? NSApplicationActivationPolicyAccessory : NSApplicationActivationPolicyRegular;
        AppDelegate* d = [AppDelegate new];
        app.delegate = d;
        [app run];
    }
    return 0;
}
