// Togeda's keys in the app (Leo 2026-11-30, "make shortcuts desktop native as well"): a Mac key press in the
// page's own words (web/src/arrange/keys.ts: "Space", "Mod+Shift+L", "Ctl+Alt+.", "Num0"), so the app can look
// it up in the page's key map, in the app and in the plug-in helpers. Letters and digits by where the key is
// (a US layout's places), as the page matches them. Modifiers always in the order Mod, Ctl, Alt, Shift
// (web/src/arrange/appKeys.ts (deleted with the web editor) writes the map the same way).
#pragma once
#import <AppKit/AppKit.h>

namespace bridge {

inline NSString* keyNameOf(unsigned short code) {
    static NSDictionary<NSNumber*, NSString*>* names = @{
        @0 : @"A", @1 : @"S", @2 : @"D", @3 : @"F", @4 : @"H", @5 : @"G", @6 : @"Z", @7 : @"X", @8 : @"C", @9 : @"V",
        @11 : @"B", @12 : @"Q", @13 : @"W", @14 : @"E", @15 : @"R", @16 : @"Y", @17 : @"T", @18 : @"1", @19 : @"2",
        @20 : @"3", @21 : @"4", @22 : @"6", @23 : @"5", @24 : @"=", @25 : @"9", @26 : @"7", @27 : @"-", @28 : @"8",
        @29 : @"0", @30 : @"]", @31 : @"O", @32 : @"U", @33 : @"[", @34 : @"I", @35 : @"P", @36 : @"Return", @37 : @"L",
        @38 : @"J", @39 : @"'", @40 : @"K", @41 : @";", @42 : @"\\", @43 : @",", @44 : @"/", @45 : @"N", @46 : @"M",
        @47 : @".", @48 : @"Tab", @49 : @"Space", @50 : @"`", @51 : @"Delete", @53 : @"Escape",
        @65 : @"NumDecimal", @67 : @"NumMul", @69 : @"NumAdd", @75 : @"NumDiv", @76 : @"NumEnter", @78 : @"NumSub",
        @81 : @"NumEq", @82 : @"Num0", @83 : @"Num1", @84 : @"Num2", @85 : @"Num3", @86 : @"Num4", @87 : @"Num5",
        @88 : @"Num6", @89 : @"Num7", @91 : @"Num8", @92 : @"Num9",
        @96 : @"F5", @97 : @"F6", @98 : @"F7", @99 : @"F3", @100 : @"F8", @101 : @"F9", @103 : @"F11", @109 : @"F10",
        @111 : @"F12", @118 : @"F4", @120 : @"F2", @122 : @"F1",
        @115 : @"Home", @116 : @"PageUp", @117 : @"Delete", @119 : @"End", @121 : @"PageDown",
        @123 : @"ArrowLeft", @124 : @"ArrowRight", @125 : @"ArrowDown", @126 : @"ArrowUp",
    };
    return names[@(code)];
}

inline NSString* comboWith(NSEventModifierFlags m, NSString* key) {
    if (!key) return nil;
    NSMutableString* s = [NSMutableString new];
    if (m & NSEventModifierFlagCommand) [s appendString:@"Mod+"];
    if (m & NSEventModifierFlagControl) [s appendString:@"Ctl+"];
    if (m & NSEventModifierFlagOption) [s appendString:@"Alt+"];
    if (m & NSEventModifierFlagShift) [s appendString:@"Shift+"];
    [s appendString:key];
    return s;
}

// A key press in the page's words; nil for a key Togeda has no name for (a modifier alone, the fn key).
inline NSString* comboOf(NSEvent* e) {
    if (e.type != NSEventTypeKeyDown) return nil;
    return comboWith(e.modifierFlags, keyNameOf(e.keyCode));
}

// A shortcut from System Settings › Keyboard › App Shortcuts (NSUserKeyEquivalents: "@$k" is Cmd+Shift+K;
// @ Cmd, ^ Control, ~ Option, $ Shift, then the key) in the page's words; nil for a key it can't name.
inline NSString* comboOfUserKey(NSString* s) {
    if (![s isKindOfClass:NSString.class] || !s.length) return nil;
    NSEventModifierFlags m = 0;
    NSUInteger i = 0;
    for (; i + 1 < s.length; ++i) {
        const unichar c = [s characterAtIndex:i];
        if (c == '@') m |= NSEventModifierFlagCommand;
        else if (c == '^') m |= NSEventModifierFlagControl;
        else if (c == '~') m |= NSEventModifierFlagOption;
        else if (c == '$') m |= NSEventModifierFlagShift;
        else break;
    }
    if (i + 1 != s.length) return nil;
    const unichar c = [s characterAtIndex:i];
    NSString* key = nil;
    if (c >= 'a' && c <= 'z') key = [NSString stringWithFormat:@"%C", (unichar)(c - 32)];
    else if (c >= 'A' && c <= 'Z') { key = [NSString stringWithFormat:@"%C", c]; m |= NSEventModifierFlagShift; }
    else if ((c >= '0' && c <= '9') || [@",./';=-[]\\`" rangeOfString:[NSString stringWithFormat:@"%C", c]].location != NSNotFound)
        key = [NSString stringWithFormat:@"%C", c];
    else if (c >= NSF1FunctionKey && c <= NSF12FunctionKey) key = [NSString stringWithFormat:@"F%d", int(c - NSF1FunctionKey) + 1];
    else switch (c) {
            case ' ': key = @"Space"; break;
            case '\r': key = @"Return"; break;
            case '\t': key = @"Tab"; break;
            case 0x1b: key = @"Escape"; break;
            case 0x08: case 0x7f: case NSDeleteFunctionKey: key = @"Delete"; break;
            case NSUpArrowFunctionKey: key = @"ArrowUp"; break;
            case NSDownArrowFunctionKey: key = @"ArrowDown"; break;
            case NSLeftArrowFunctionKey: key = @"ArrowLeft"; break;
            case NSRightArrowFunctionKey: key = @"ArrowRight"; break;
            case NSHomeFunctionKey: key = @"Home"; break;
            case NSEndFunctionKey: key = @"End"; break;
            case NSPageUpFunctionKey: key = @"PageUp"; break;
            case NSPageDownFunctionKey: key = @"PageDown"; break;
            default: break;
        }
    return comboWith(m, key);
}

// Keys a plug-in's own window keeps even with no text field (its lists, menus and focus move with them).
inline bool pluginKeepsKey(NSString* combo) {
    NSString* key = [combo componentsSeparatedByString:@"+"].lastObject;
    return [@[ @"ArrowLeft", @"ArrowRight", @"ArrowUp", @"ArrowDown", @"Tab", @"Escape", @"Delete" ] containsObject:key];
}

}  // namespace bridge
