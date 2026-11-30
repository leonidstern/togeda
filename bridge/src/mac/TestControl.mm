#import "TestControl.h"

#import <WebKit/WebKit.h>
#import <objc/message.h>

#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>

#include <nlohmann/json.hpp>

#include "Server.h"
#import "Studio.h"

using nlohmann::json;
using namespace bridge;

bool tbTestMode() {
#if DAW_BRIDGE_BUILD_NUMBER == 0
    return getenv("DAW_TEST_CONTROL") != nullptr;
#else
    return false;  // release builds never take the test driver
#endif
}

bool tbHeadless() {
    const char* h = getenv("DAW_HEADLESS");
    return tbTestMode() && h && *h && strcmp(h, "0") != 0;
}

namespace {

NSString* ns(const std::string& s) { return [NSString stringWithUTF8String:s.c_str()] ?: @""; }
std::string str(NSString* s) { return s ? std::string(s.UTF8String) : std::string(); }

// Playwright's key names to macOS virtual key codes (Events.h kVK_*), the
// characters the key types, and its shifted characters.
struct Key {
    uint16_t code;
    NSString* chars;
    NSString* shifted;
};
const std::map<std::string, Key>& keys() {
    static const std::map<std::string, Key> k = [] {
        std::map<std::string, Key> m;
        const char* letters = "asdfhgzxcv bqweryt";  // codes 0x00..0x11 (0x0A is section sign: skipped)
        for (int i = 0; letters[i]; i++)
            if (letters[i] != ' ') {
                NSString* c = [NSString stringWithFormat:@"%c", letters[i]];
                m[std::string(1, letters[i])] = {uint16_t(i), c, c.uppercaseString};
            }
        const std::pair<const char*, uint16_t> more[] = {{"o", 0x1F}, {"u", 0x20}, {"i", 0x22}, {"p", 0x23}, {"l", 0x25},
                                                         {"j", 0x26}, {"k", 0x28}, {"n", 0x2D}, {"m", 0x2E}};
        for (auto [c, code] : more) m[c] = {code, ns(c), ns(c).uppercaseString};
        const std::tuple<const char*, uint16_t, NSString*> punct[] = {
            {"1", 0x12, @"!"}, {"2", 0x13, @"@"}, {"3", 0x14, @"#"}, {"4", 0x15, @"$"}, {"6", 0x16, @"^"},
            {"5", 0x17, @"%"}, {"=", 0x18, @"+"}, {"9", 0x19, @"("}, {"7", 0x1A, @"&"}, {"-", 0x1B, @"_"},
            {"8", 0x1C, @"*"}, {"0", 0x1D, @")"}, {"]", 0x1E, @"}"}, {"[", 0x21, @"{"}, {"'", 0x27, @"\""},
            {";", 0x29, @":"}, {"\\", 0x2A, @"|"}, {",", 0x2B, @"<"}, {"/", 0x2C, @"?"}, {".", 0x2F, @">"},
            {"`", 0x32, @"~"}};
        for (auto [c, code, sh] : punct) m[c] = {code, ns(c), sh};
        // KeyboardEvent.code names for the same keys.
        for (char c = 'a'; c <= 'z'; c++)
            if (m.count(std::string(1, c))) m[std::string("Key") + char(c - 32)] = m[std::string(1, c)];
        for (char c = '0'; c <= '9'; c++) m[std::string("Digit") + c] = m[std::string(1, c)];
        const std::pair<const char*, const char*> names[] = {{"Equal", "="}, {"Minus", "-"}, {"BracketRight", "]"},
                                                             {"BracketLeft", "["}, {"Quote", "'"}, {"Semicolon", ";"},
                                                             {"Backslash", "\\"}, {"Comma", ","}, {"Slash", "/"},
                                                             {"Period", "."}, {"Backquote", "`"}};
        for (auto [n, c] : names) m[n] = m[c];
        auto fn = [](unichar u) { return [NSString stringWithCharacters:&u length:1]; };
        m["Enter"] = {0x24, @"\r", @"\r"};
        m["Tab"] = {0x30, @"\t", @"\t"};
        m["Space"] = m[" "] = {0x31, @" ", @" "};
        m["Backspace"] = {0x33, fn(0x7F), fn(0x7F)};
        m["Escape"] = {0x35, fn(0x1B), fn(0x1B)};
        m["Delete"] = {0x75, fn(NSDeleteFunctionKey), fn(NSDeleteFunctionKey)};
        m["Home"] = {0x73, fn(NSHomeFunctionKey), fn(NSHomeFunctionKey)};
        m["End"] = {0x77, fn(NSEndFunctionKey), fn(NSEndFunctionKey)};
        m["PageUp"] = {0x74, fn(NSPageUpFunctionKey), fn(NSPageUpFunctionKey)};
        m["PageDown"] = {0x79, fn(NSPageDownFunctionKey), fn(NSPageDownFunctionKey)};
        m["ArrowLeft"] = {0x7B, fn(NSLeftArrowFunctionKey), fn(NSLeftArrowFunctionKey)};
        m["ArrowRight"] = {0x7C, fn(NSRightArrowFunctionKey), fn(NSRightArrowFunctionKey)};
        m["ArrowDown"] = {0x7D, fn(NSDownArrowFunctionKey), fn(NSDownArrowFunctionKey)};
        m["ArrowUp"] = {0x7E, fn(NSUpArrowFunctionKey), fn(NSUpArrowFunctionKey)};
        const uint16_t fcodes[] = {0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F};
        for (int i = 0; i < 12; i++) m["F" + std::to_string(i + 1)] = {fcodes[i], fn(NSF1FunctionKey + i), fn(NSF1FunctionKey + i)};
        const uint16_t pad[] = {0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5B, 0x5C};
        for (int i = 0; i < 10; i++) m["Numpad" + std::to_string(i)] = {pad[i], ns(std::to_string(i)), ns(std::to_string(i))};
        m["NumpadEnter"] = {0x4C, fn(0x03), fn(0x03)};
        m["NumpadAdd"] = {0x45, @"+", @"+"};
        m["NumpadSubtract"] = {0x4E, @"-", @"-"};
        m["NumpadMultiply"] = {0x43, @"*", @"*"};
        m["NumpadDivide"] = {0x4B, @"/", @"/"};
        m["NumpadDecimal"] = {0x41, @".", @"."};
        m["NumpadEqual"] = {0x51, @"=", @"="};
        return m;
    }();
    return k;
}

// Modifier names and their flag and key code (flagsChanged events).
const std::map<std::string, std::pair<NSEventModifierFlags, uint16_t>>& modifiers() {
    static const std::map<std::string, std::pair<NSEventModifierFlags, uint16_t>> m = {
        {"Meta", {NSEventModifierFlagCommand, 0x37}},       {"ControlOrMeta", {NSEventModifierFlagCommand, 0x37}},
        {"Shift", {NSEventModifierFlagShift, 0x38}},        {"Alt", {NSEventModifierFlagOption, 0x3A}},
        {"Control", {NSEventModifierFlagControl, 0x3B}},
    };
    return m;
}

}  // namespace

@interface TBTestControl : NSObject
@end

@implementation TBTestControl {
    std::unique_ptr<Server> _server;
    Connection::Ptr _conn;
    TBStudio* _studio;
    id<NSApplicationDelegate> _app;
    NSEventModifierFlags _held;  // modifiers held down (keyboard.down)
    NSInteger _buttonDown;       // -1 none, else the mouse button held (for drag events)
    NSPoint _last;               // the pointer, in window points
    NSView* _target;             // the view a held button went down on
    BOOL _announcedKey;
    NSMutableArray<NSDictionary*>* _messages;  // the page's messages to the app, since the last "messages"
    NSString* _signIn;                         // stubbed sign-in answer (togeda://auth?code=…) or nil
    void (^_chooser)(NSArray<NSURL*>*);        // a file input waits for files
}

- (instancetype)initWithStudio:(TBStudio*)studio app:(id<NSApplicationDelegate>)app {
    if ((self = [super init])) {
        _studio = studio;
        _app = app;
        _buttonDown = -1;
        _messages = [NSMutableArray new];
    }
    return self;
}

- (void)send:(json)j {
    if (_conn) _conn->sendText(j.dump(-1, ' ', false, json::error_handler_t::replace));
}

- (void)startOn:(int)port {
    __weak TBTestControl* weakSelf = self;
    ServerHandlers h;
    h.originAllowed = [](const std::string&) { return true; };  // test builds only, 127.0.0.1 only
    h.onOpen = [weakSelf](Connection::Ptr c) {
        dispatch_async(dispatch_get_main_queue(), ^{ if (TBTestControl* s = weakSelf) s->_conn = c; });
    };
    h.onClose = [weakSelf](Connection::Ptr c) {
        dispatch_async(dispatch_get_main_queue(), ^{
          TBTestControl* s = weakSelf;
          if (s && s->_conn == c) s->_conn = nullptr;
        });
    };
    h.onText = [weakSelf](Connection::Ptr, std::string&& text) {
        std::string t = std::move(text);
        dispatch_async(dispatch_get_main_queue(), ^{ [weakSelf handle:t]; });
    };
    h.onBinary = [](Connection::Ptr, std::vector<uint8_t>&&) {};
    _server = std::make_unique<Server>(h, nullptr);
    if (!_server->start(port)) NSLog(@"Togeda test control: port %d is taken", port);
    else NSLog(@"Togeda test control on 127.0.0.1:%d", port);

    // The page's messages: kept for "messages", and the stubs answer some.
    gStudioTest.message = ^BOOL(NSDictionary* msg, void (^reply)(NSDictionary*)) {
      TBTestControl* s = weakSelf;
      if (!s) return NO;
      [s->_messages addObject:msg];
      NSString* t = msg[@"t"];
      if ([t isEqualToString:@"signIn"] && s->_signIn) {
          reply(@{@"url" : s->_signIn});
          return YES;
      }
      // Updates are Sparkle's: a test sees the page ask, nothing installs or restarts.
      if ([t isEqualToString:@"installUpdate"] || [t isEqualToString:@"checkUpdates"]) return YES;
      return NO;
    };
    gStudioTest.openPanel = ^(BOOL multiple, BOOL dirs, void (^done)(NSArray<NSURL*>*)) {
      TBTestControl* s = weakSelf;
      if (!s) return done(nil);
      s->_chooser = done;
      [s send:{{"event", "filechooser"}, {"multiple", (bool)multiple}, {"directories", (bool)dirs}}];
    };
    gStudioTest.downloaded = ^(NSString* path) { [weakSelf send:{{"event", "download"}, {"path", str(path)}}]; };
}

- (NSWindow*)window { return _studio.window; }

// Page coordinates (CSS px from the web view's top left) to the window's (points, from the bottom left).
- (NSPoint)toWindow:(double)x y:(double)y {
    WKWebView* web = _studio.webView;
    NSPoint inView = web.isFlipped ? NSMakePoint(x, y) : NSMakePoint(x, NSHeight(web.bounds) - y);
    return [web convertPoint:inView toView:nil];
}

- (NSEventModifierFlags)mods:(const json&)j {
    NSEventModifierFlags f = _held;
    for (const auto& m : j.value("modifiers", json::array())) {
        auto it = modifiers().find(m.get<std::string>());
        if (it != modifiers().end()) f |= it->second.first;
    }
    return f;
}

- (void)post:(NSEvent*)e {
    // Straight to the window: the app need not be in front (tests run beside
    // other work, and macOS won't bring a background-started app forward).
    // The page keeps the keyboard, as after a click on it.
    NSWindow* w = self.window;
    if (!_announcedKey) {  // the page hears it's in front (TBTestWindow)
        _announcedKey = YES;
        [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidBecomeKeyNotification object:w];
        [NSNotificationCenter.defaultCenter postNotificationName:NSWindowDidBecomeMainNotification object:w];
    }
    NSResponder* r = w.firstResponder;
    if (![r isKindOfClass:NSView.class] || ![(NSView*)r isDescendantOf:_studio.webView]) [w makeFirstResponder:_studio.webView];
    [w sendEvent:e];
}

// A mouse event to the view under it, as NSWindow does after hit-testing. An
// inactive app's window would take a click only to come forward, so the
// test hands it on itself.
- (void)postMouse:(NSEvent*)e {
    NSWindow* w = self.window;
    NSView* root = w.contentView.superview;
    NSView* hit = [root hitTest:e.locationInWindow] ?: _studio.webView;
    if (e.type == NSEventTypeLeftMouseDown || e.type == NSEventTypeRightMouseDown) {
        _target = hit;
        if (![w.firstResponder isKindOfClass:NSView.class] || ![(NSView*)w.firstResponder isDescendantOf:_studio.webView])
            [w makeFirstResponder:_studio.webView];
    }
    NSView* to = (e.type == NSEventTypeMouseMoved) ? hit : (_target ?: hit);
    switch (e.type) {
        case NSEventTypeLeftMouseDown: [to mouseDown:e]; break;
        case NSEventTypeLeftMouseUp: [to mouseUp:e]; _target = nil; break;
        case NSEventTypeLeftMouseDragged: [to mouseDragged:e]; break;
        case NSEventTypeRightMouseDown: [to rightMouseDown:e]; break;
        case NSEventTypeRightMouseUp: [to rightMouseUp:e]; _target = nil; break;
        case NSEventTypeRightMouseDragged: [to rightMouseDragged:e]; break;
        default: [to mouseMoved:e]; break;
    }
}

- (void)mouse:(const json&)j {
    NSWindow* w = self.window;
    const std::string kind = j.value("kind", "click");
    const NSPoint at = [self toWindow:j.value("x", 0.0) y:j.value("y", 0.0)];
    const bool right = j.value("button", "left") == "right";
    const NSInteger clicks = j.value("clicks", 1);
    const NSEventModifierFlags f = [self mods:j];
    auto ev = [&](NSEventType t) {
        return [NSEvent mouseEventWithType:t location:at modifierFlags:f timestamp:NSProcessInfo.processInfo.systemUptime
                              windowNumber:w.windowNumber context:nil eventNumber:0 clickCount:clicks pressure:t == NSEventTypeLeftMouseUp || t == NSEventTypeRightMouseUp ? 0 : 1];
    };
    if (kind == "move") {
        NSEventType t = _buttonDown == 0 ? NSEventTypeLeftMouseDragged : _buttonDown == 1 ? NSEventTypeRightMouseDragged : NSEventTypeMouseMoved;
        [self postMouse:ev(t)];
    } else if (kind == "down") {
        _buttonDown = right ? 1 : 0;
        [self postMouse:ev(right ? NSEventTypeRightMouseDown : NSEventTypeLeftMouseDown)];
    } else if (kind == "up") {
        _buttonDown = -1;
        [self postMouse:ev(right ? NSEventTypeRightMouseUp : NSEventTypeLeftMouseUp)];
    }
    _last = at;
}

- (void)wheel:(const json&)j {
    // A precise (trackpad-like) scroll of dx, dy CSS px at x, y.
    const NSPoint at = [self toWindow:j.value("x", 0.0) y:j.value("y", 0.0)];
    CGEventRef cg = CGEventCreateScrollWheelEvent(nullptr, kCGScrollEventUnitPixel, 2, int32_t(-j.value("dy", 0.0)), int32_t(-j.value("dx", 0.0)));
    NSEvent* e = [NSEvent eventWithCGEvent:cg];
    CFRelease(cg);
    // Its place in the window: NSEvent takes it from the CGEvent's screen point.
    NSPoint screen = [self.window convertPointToScreen:at];
    CGEventRef placed = CGEventCreateCopy(e.CGEvent);
    CGEventSetLocation(placed, CGPointMake(screen.x, NSMaxY(NSScreen.screens.firstObject.frame) - screen.y));
    CGEventSetFlags(placed, CGEventFlags([self mods:j]));
    NSEvent* final = [NSEvent eventWithCGEvent:placed];
    CFRelease(placed);
    NSView* hit = [self.window.contentView.superview hitTest:at] ?: _studio.webView;
    [hit scrollWheel:final];
    (void)e;
}

// One key down or up (Playwright's name: "a", "Enter", "ArrowUp", "Meta", …).
- (void)key:(const std::string&)name down:(BOOL)down mods:(NSEventModifierFlags)extra {
    NSWindow* w = self.window;
    auto mod = modifiers().find(name);
    if (mod != modifiers().end()) {
        if (down) _held |= mod->second.first;
        else _held &= ~mod->second.first;
        NSEvent* e = [NSEvent keyEventWithType:NSEventTypeFlagsChanged location:_last modifierFlags:_held | extra
                                     timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber context:nil
                                    characters:@"" charactersIgnoringModifiers:@"" isARepeat:NO keyCode:mod->second.second];
        [self post:e];
        return;
    }
    const NSEventModifierFlags f = _held | extra;
    auto it = keys().find(name);
    if (it == keys().end()) {
        std::string lower = name;
        for (auto& c : lower) c = char(tolower(c));
        it = keys().find(lower);
    }
    NSString* chars;
    uint16_t code = 0;
    if (it != keys().end()) {
        code = it->second.code;
        chars = (f & NSEventModifierFlagShift) ? it->second.shifted : it->second.chars;
    } else {
        chars = ns(name);  // any other character: typed as is
    }
    NSString* plain = it != keys().end() ? it->second.chars : chars;
    NSEvent* e = [NSEvent keyEventWithType:down ? NSEventTypeKeyDown : NSEventTypeKeyUp location:_last modifierFlags:f
                                 timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:w.windowNumber context:nil
                                characters:(f & NSEventModifierFlagCommand) ? plain : chars
               charactersIgnoringModifiers:plain isARepeat:NO keyCode:code];
    // A shortcut goes the way AppKit sends one: the window's views first (the
    // web view hands it to the page), then the menu bar; a plain key types.
    if (down && (f & (NSEventModifierFlagCommand | NSEventModifierFlagControl))) {
        if ([w performKeyEquivalent:e]) return;
        if ([NSApp.mainMenu performKeyEquivalent:e]) return;
    }
    [self post:e];
}

- (NSMenuItem*)menuItem:(NSString*)path {
    NSMenu* menu = NSApp.mainMenu;
    NSMenuItem* found = nil;
    for (NSString* part in [path componentsSeparatedByString:@"/"]) {
        found = nil;
        for (NSMenuItem* i in menu.itemArray) {
            NSString* title = [[i.attributedTitle.string ?: i.title componentsSeparatedByString:@"\t"].firstObject
                stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceCharacterSet];
            if ([title isEqualToString:part] || [i.title isEqualToString:part] || [i.submenu.title isEqualToString:part]) {
                found = i;
                break;
            }
        }
        if (!found) return nil;
        menu = found.submenu;
    }
    return found;
}

- (json)chrome {
    NSWindow* w = self.window;
    WKWebView* web = _studio.webView;
    if (!w) return {{"open", false}};
    auto rect = [&](NSRect r) {  // window rect to page coordinates (top left origin, CSS px)
        NSRect v = [web convertRect:r fromView:nil];
        const double top = web.isFlipped ? NSMinY(v) : NSHeight(web.bounds) - NSMaxY(v);
        return json{{"x", NSMinX(v)}, {"y", top}, {"width", NSWidth(v)}, {"height", NSHeight(v)}};
    };
    json buttons = json::object();
    const std::pair<const char*, NSWindowButton> names[] = {{"close", NSWindowCloseButton}, {"minimize", NSWindowMiniaturizeButton}, {"zoom", NSWindowZoomButton}};
    for (auto [n, b] : names) {
        NSButton* btn = [w standardWindowButton:b];
        if (btn) buttons[n] = rect([btn convertRect:btn.bounds toView:nil]);
    }
    return {{"open", (bool)w.visible},
            {"key", (bool)w.isKeyWindow},
            {"fullScreen", (bool)(w.styleMask & NSWindowStyleMaskFullScreen)},
            {"zoomed", (bool)w.zoomed},
            {"miniaturized", (bool)w.miniaturized},
            {"frame", {{"x", NSMinX(w.frame)}, {"y", NSMinY(w.frame)}, {"width", NSWidth(w.frame)}, {"height", NSHeight(w.frame)}}},
            {"page", {{"width", NSWidth(web.bounds)}, {"height", NSHeight(web.bounds)}}},
            {"titleVisible", w.titleVisibility == NSWindowTitleVisible},
            {"transparentTitlebar", (bool)w.titlebarAppearsTransparent},
            {"buttons", buttons}};
}

- (void)handle:(const std::string&)text {
    json j;
    try {
        j = json::parse(text);
    } catch (...) {
        return;
    }
    const json rid = j.value("id", json());
    auto ok = [self, rid](json result) { [self send:{{"id", rid}, {"ok", true}, {"result", result}}]; };
    auto fail = [self, rid](const std::string& e) { [self send:{{"id", rid}, {"ok", false}, {"error", e}}]; };
    const std::string op = j.value("op", "");
    WKWebView* web = _studio.webView;
    // A test window under other windows still draws and runs its animation
    // frames (WebKit stops them for an occluded window), so tests run while
    // the person works in other apps, without bringing it to the front.
    static SEL occlusion = NSSelectorFromString(@"_setWindowOcclusionDetectionEnabled:");
    if (web && [web respondsToSelector:occlusion]) ((void (*)(id, SEL, BOOL))objc_msgSend)(web, occlusion, NO);
    // Input reaches the page's process after the call returns: answer once
    // the page has handled it (a script after it runs after it).
    // A typed key comes back once more (AppKit's text input), so two round trips.
    auto settled = [web, ok]() {
        [web evaluateJavaScript:@"0" completionHandler:^(id, NSError*) {
          dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(0.005 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{
            [web evaluateJavaScript:@"0" completionHandler:^(id, NSError*) { ok(nullptr); }];
          });
        }];
    };
    if (op != "window" && op != "quit" && op != "openFiles" && op != "menu" && (!web || !self.window)) return fail("the Togeda window isn't open");

    if (op == "eval") {
        // The body of an async function; its value comes back as JSON text.
        NSString* body = ns(j.value("js", ""));
        NSDictionary* args = @{@"arg" : ns(j.value("arg", json(nullptr)).dump())};
        [web callAsyncJavaScript:body arguments:args inFrame:nil inContentWorld:WKContentWorld.pageWorld
               completionHandler:^(id value, NSError* error) {
                 if (error) return fail(str(error.userInfo[@"WKJavaScriptExceptionMessage"] ?: error.localizedDescription));
                 if (![value isKindOfClass:NSString.class]) return ok(nullptr);
                 try {
                     ok(json::parse(str(value)));
                 } catch (...) {
                     ok(str(value));
                 }
               }];
    } else if (op == "mouse") {
        [self mouse:j];
        settled();
    } else if (op == "wheel") {
        [self wheel:j];
        settled();
    } else if (op == "key") {
        NSEventModifierFlags extra = 0;
        for (const auto& m : j.value("modifiers", json::array())) {
            auto it = modifiers().find(m.get<std::string>());
            if (it != modifiers().end()) extra |= it->second.first;
        }
        const std::string kind = j.value("kind", "press"), key = j.value("key", "");
        if (kind != "up") [self key:key down:YES mods:extra];
        if (kind != "down") [self key:key down:NO mods:extra];
        settled();
    } else if (op == "text") {
        NSString* t = ns(j.value("text", ""));
        for (NSUInteger i = 0; i < t.length; i++) {
            NSString* c = [t substringWithRange:NSMakeRange(i, 1)];
            std::string s = str(c);
            bool shifted = false;
            for (const auto& [name, k] : keys())
                if (name.size() == 1 && [k.shifted isEqualToString:c] && ![k.chars isEqualToString:c]) { s = name; shifted = true; break; }
            if (!shifted && c.length && [c.uppercaseString isEqualToString:c] && ![c.lowercaseString isEqualToString:c]) { s = str(c.lowercaseString); shifted = true; }
            NSEventModifierFlags f = shifted ? NSEventModifierFlagShift : 0;
            if (s == "\n") s = "Enter";
            [self key:s down:YES mods:f];
            [self key:s down:NO mods:f];
        }
        settled();
    } else if (op == "menu") {
        NSMenuItem* item = [self menuItem:ns(j.value("path", ""))];
        if (!item) return fail("no menu item " + j.value("path", ""));
        [item.menu update];  // enabled as the menu would show it now (validateMenuItem:)
        if (!item.enabled && item.action) return fail("menu item is off");
        [item.menu performActionForItemAtIndex:[item.menu indexOfItem:item]];
        ok(nullptr);
    } else if (op == "menus") {
        // The menu bar as titles (with each item's title and whether it's on).
        // Submenus inside ("items"), each item's key equivalent with its modifiers and check mark.
        std::function<json(NSMenu*)> list = [&](NSMenu* m) {
            [m update];
            json items = json::array();
            for (NSMenuItem* i in m.itemArray) {
                if (i.separatorItem) { items.push_back("-"); continue; }
                NSEventModifierFlags f = i.keyEquivalentModifierMask;
                std::string mods = std::string(f & NSEventModifierFlagFunction ? "fn+" : "") + (f & NSEventModifierFlagControl ? "ctrl+" : "") +
                                   (f & NSEventModifierFlagOption ? "alt+" : "") + (f & NSEventModifierFlagShift ? "shift+" : "") +
                                   (f & NSEventModifierFlagCommand ? "cmd+" : "");
                // An alternate shows in place of the item above it while its modifiers are held (AppKit's own: Dictation, Emoji & Symbols).
                json e = {{"title", str(i.attributedTitle.string ?: i.title)}, {"key", str(i.keyEquivalent)}, {"mods", i.keyEquivalent.length ? mods : ""},
                          {"enabled", (bool)i.enabled}, {"checked", i.state == NSControlStateValueOn}, {"alternate", (bool)i.alternate},
                          {"hidden", (bool)i.hidden}};
                if (i.submenu) e["items"] = list(i.submenu);
                items.push_back(e);
            }
            return items;
        };
        json out = json::array();
        for (NSMenuItem* top in NSApp.mainMenu.itemArray) out.push_back({{"title", str(top.submenu.title)}, {"items", list(top.submenu)}});
        ok(out);
    } else if (op == "openFiles") {
        NSMutableArray* paths = [NSMutableArray new];
        for (const auto& p : j.value("paths", json::array())) [paths addObject:ns(p.get<std::string>())];
        if ([_app respondsToSelector:@selector(application:openFiles:)]) [_app application:NSApp openFiles:paths];
        ok(nullptr);
    } else if (op == "shot") {
        WKSnapshotConfiguration* cfg = [WKSnapshotConfiguration new];
        if (j.contains("clip")) {
            const json& c = j["clip"];
            cfg.rect = NSMakeRect(c.value("x", 0.0), c.value("y", 0.0), c.value("width", 0.0), c.value("height", 0.0));
        }
        cfg.afterScreenUpdates = YES;
        NSString* path = ns(j.value("path", ""));
        [web takeSnapshotWithConfiguration:cfg completionHandler:^(NSImage* img, NSError* e) {
          if (!img) return fail(str(e.localizedDescription));
          CGImageRef cg = [img CGImageForProposedRect:nil context:nil hints:nil];
          NSData* png = [[[NSBitmapImageRep alloc] initWithCGImage:cg] representationUsingType:NSBitmapImageFileTypePNG properties:@{}];
          if (path.length) [png writeToFile:path atomically:YES];
          ok({{"bytes", (int)png.length}});
        }];
    } else if (op == "chrome") {
        ok([self chrome]);
    } else if (op == "window") {
        const std::string a = j.value("action", "");
        NSWindow* w = self.window;
        if (a == "show") [_studio show];
        else if (!w) return fail("the Togeda window isn't open");
        else if (a == "close") [w performClose:nil];
        else if (a == "zoom") [w performZoom:nil];
        else if (a == "fullScreen") [w toggleFullScreen:nil];
        else if (a == "key") [w makeKeyAndOrderFront:nil];
        else if (a == "size") {
            NSRect f = w.frame;
            f.size = NSMakeSize(j.value("width", NSWidth(f)), j.value("height", NSHeight(f)));
            [w setFrame:f display:YES];
        } else if (a == "move") {
            [w setFrameOrigin:NSMakePoint(j.value("x", NSMinX(w.frame)), j.value("y", NSMinY(w.frame)))];
        }
        // Full screen and closing animate: answer once they're done.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t((a == "fullScreen" ? 1.2 : 0.2) * NSEC_PER_SEC)), dispatch_get_main_queue(),
                       ^{ ok([self chrome]); });
    } else if (op == "load") {
        [web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:ns(j.value("url", ""))]]];
        ok(nullptr);
    } else if (op == "reload") {
        [web reload];
        ok(nullptr);
    } else if (op == "scripts") {
        NSMutableArray* list = [NSMutableArray new];
        for (const auto& s : j.value("list", json::array())) [list addObject:ns(s.get<std::string>())];
        gStudioTest.scripts = list;
        [_studio reloadScripts];
        ok(nullptr);
    } else if (op == "block") {
        // Requests to these addresses fail as with no network (fetch, XHR, WebSockets: WebKit's "raw" loads).
        WKUserContentController* ucc = web.configuration.userContentController;
        [ucc removeAllContentRuleLists];
        json rules = json::array();
        for (const auto& p : j.value("patterns", json::array()))
            rules.push_back({{"trigger", {{"url-filter", p}}}, {"action", {{"type", "block"}}}});
        if (rules.empty()) return ok(nullptr);
        [WKContentRuleListStore.defaultStore compileContentRuleListForIdentifier:@"togeda-test-block"
                                                         encodedContentRuleList:ns(rules.dump())
                                                              completionHandler:^(WKContentRuleList* list, NSError* e) {
                                                                if (!list) return fail(str(e.localizedDescription));
                                                                [ucc addContentRuleList:list];
                                                                ok(nullptr);
                                                              }];
    } else if (op == "stub") {
        if (j.contains("signIn")) _signIn = j["signIn"].is_string() ? ns(j["signIn"].get<std::string>()) : nil;
        ok(nullptr);
    } else if (op == "updateReady") {
        [_studio updateReady:ns(j.value("version", "9.9.9"))];
        ok(nullptr);
    } else if (op == "messages") {
        json out = json::array();
        for (NSDictionary* m in _messages) {
            NSData* d = [NSJSONSerialization dataWithJSONObject:m options:0 error:nil];
            try { out.push_back(json::parse(std::string((const char*)d.bytes, d.length))); } catch (...) {}
        }
        [_messages removeAllObjects];
        ok(out);
    } else if (op == "chooseFiles") {
        if (!_chooser) return fail("no file input is waiting");
        NSMutableArray* urls = [NSMutableArray new];
        for (const auto& p : j.value("paths", json::array())) [urls addObject:[NSURL fileURLWithPath:ns(p.get<std::string>())]];
        auto done = _chooser;
        _chooser = nil;
        done(urls.count ? urls : nil);
        ok(nullptr);
    } else if (op == "quit") {
        ok(nullptr);
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, int64_t(0.2 * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ [NSApp terminate:nil]; });
    } else {
        fail("unknown op " + op);
    }
}

@end

static TBTestControl* gControl;

void tbStartTestControl(int port, TBStudio* studio, id<NSApplicationDelegate> app) {
    gControl = [[TBTestControl alloc] initWithStudio:studio app:app];
    [gControl startOn:port];
}
