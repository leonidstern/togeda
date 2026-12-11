// Togeda's keys on Linux in Keys.h's words ("Space", "Mod+Shift+Z", "Num0"), for plug-in windows (WindowX11.cpp):
// which X key and modifiers a combo is, and back. Keys by where they are (a US layout's places), as Keys.h names a
// Mac's: X key codes are the kernel's (evdev) codes plus 8, under X11 and XWayland alike. Mod is Ctrl and Ctl is
// Super, as the app swaps them (crates/app app/zoom.rs os_keys). No X headers: the masks are the protocol's.
#pragma once

#include <string>
#include <utility>
#include <vector>

namespace bridge::x11keys {

enum : unsigned { kShift = 1u << 0, kLock = 1u << 1, kControl = 1u << 2, kMod1 = 1u << 3, kMod2 = 1u << 4, kMod4 = 1u << 6 };
// The modifiers a combo is made of; Caps Lock and Num Lock (kLock, kMod2) don't count.
inline constexpr unsigned kCombo = kShift | kControl | kMod1 | kMod4;

// Each name with the evdev code(s) of its key. "Delete" is Backspace and Delete, as on a Mac (Keys.h).
inline const std::vector<std::pair<const char*, std::vector<unsigned>>>& keyTable() {
    static const std::vector<std::pair<const char*, std::vector<unsigned>>> t = {
        {"Escape", {1}},   {"1", {2}},       {"2", {3}},       {"3", {4}},       {"4", {5}},        {"5", {6}},
        {"6", {7}},        {"7", {8}},       {"8", {9}},       {"9", {10}},      {"0", {11}},       {"-", {12}},
        {"=", {13}},       {"Delete", {14, 111}}, {"Tab", {15}}, {"Q", {16}},    {"W", {17}},       {"E", {18}},
        {"R", {19}},       {"T", {20}},      {"Y", {21}},      {"U", {22}},      {"I", {23}},       {"O", {24}},
        {"P", {25}},       {"[", {26}},      {"]", {27}},      {"Return", {28}}, {"A", {30}},       {"S", {31}},
        {"D", {32}},       {"F", {33}},      {"G", {34}},      {"H", {35}},      {"J", {36}},       {"K", {37}},
        {"L", {38}},       {";", {39}},      {"'", {40}},      {"`", {41}},      {"\\", {43}},      {"Z", {44}},
        {"X", {45}},       {"C", {46}},      {"V", {47}},      {"B", {48}},      {"N", {49}},       {"M", {50}},
        {",", {51}},       {".", {52}},      {"/", {53}},      {"NumMul", {55}}, {"Space", {57}},   {"F1", {59}},
        {"F2", {60}},      {"F3", {61}},     {"F4", {62}},     {"F5", {63}},     {"F6", {64}},      {"F7", {65}},
        {"F8", {66}},      {"F9", {67}},     {"F10", {68}},    {"Num7", {71}},   {"Num8", {72}},    {"Num9", {73}},
        {"NumSub", {74}},  {"Num4", {75}},   {"Num5", {76}},   {"Num6", {77}},   {"NumAdd", {78}},  {"Num1", {79}},
        {"Num2", {80}},    {"Num3", {81}},   {"Num0", {82}},   {"NumDecimal", {83}}, {"F11", {87}}, {"F12", {88}},
        {"NumEnter", {96}}, {"NumDiv", {98}}, {"Home", {102}}, {"ArrowUp", {103}}, {"PageUp", {104}},
        {"ArrowLeft", {105}}, {"ArrowRight", {106}}, {"End", {107}}, {"ArrowDown", {108}}, {"PageDown", {109}},
        {"NumEq", {117}},
    };
    return t;
}

struct Key {
    unsigned code = 0;  // the X key code
    unsigned mods = 0;  // kShift, kControl, kMod1, kMod4
    bool operator==(const Key& o) const { return code == o.code && mods == o.mods; }
};

// The X keys a combo is ("Mod+Shift+Z": Z with Control and Shift); none for one it can't name.
inline std::vector<Key> keysOf(const std::string& combo) {
    // "Mod+," ends in the key itself; the last part is the key, the ones before it modifiers.
    std::vector<std::string> parts;
    size_t from = 0;
    for (size_t at; (at = combo.find('+', from)) != std::string::npos; from = at + 1) parts.push_back(combo.substr(from, at - from));
    parts.push_back(combo.substr(from));
    if (parts.size() >= 2 && parts.back().empty() && parts[parts.size() - 2].empty()) {  // "Mod++": the + key
        parts.pop_back();
        parts.back() = "+";
    }
    const std::string key = parts.back();
    if (key.empty()) return {};
    unsigned mods = 0;
    for (size_t i = 0; i + 1 < parts.size(); ++i) {
        if (parts[i] == "Mod") mods |= kControl;
        else if (parts[i] == "Ctl") mods |= kMod4;
        else if (parts[i] == "Alt") mods |= kMod1;
        else if (parts[i] == "Shift") mods |= kShift;
        else return {};
    }
    std::vector<Key> out;
    for (const auto& [n, codes] : keyTable())
        if (key == n)
            for (unsigned c : codes) out.push_back({c + 8, mods});
    return out;
}

// A press of X key `code` with modifier `state` in Keys.h's words; empty for a key it has no name for.
inline std::string comboOf(unsigned code, unsigned state) {
    if (code < 8) return {};
    const char* key = nullptr;
    for (const auto& [n, codes] : keyTable())
        for (unsigned c : codes)
            if (c + 8 == code) key = n;
    if (!key) return {};
    std::string s;
    if (state & kControl) s += "Mod+";
    if (state & kMod4) s += "Ctl+";
    if (state & kMod1) s += "Alt+";
    if (state & kShift) s += "Shift+";
    return s + key;
}

}  // namespace bridge::x11keys
