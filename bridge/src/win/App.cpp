// Togeda for Windows (called just Togeda since Leo 2026-11-09, no more
// "Togeda Bridge"; registry keys, the data folder and window classes keep the
// old name so settings carry over): an icon in the notification area (Leo
// 2026-10-28, option B of the design review). Clicking it opens a flyout with
// the pairing code or the connected browsers, plug-ins, MIDI and updates
// (core/Panel.h); the same panel is the window that opens at start, when a
// tab waits for the code, and when pairing pauses or the bridge can't start.
// Closing the window hides it: plug-ins keep running until Exit (the tray
// menu, the flyout or the window's system menu). Settings has the formats
// Togeda lists, plug-in windows, paired browsers, Places folders, MIDI and
// Open at Login. Dark like Togeda, square corners.
//
// Browsers on Windows reach ws://127.0.0.1 from https pages, so there is no
// certificate step like Safari's.
#include <windows.h>
#include <commctrl.h>
#include <dwmapi.h>
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <propvarutil.h>  // after shobjidl.h
#include <windowsx.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include <nlohmann/json.hpp>

#include "AppServer.h"
#include "Bridge.h"
#include "ClapHost.h"
#include "Panel.h"
#include "PluginWindow.h"
#include "RemoteHost.h"
#include "Scan.h"
#include "Studio.h"
#include "Updater.h"
#include "Vst3Host.h"
#include "WebPack.h"
#include "WebUpdate.h"

using namespace bridge;

namespace {

constexpr const wchar_t* kClass = L"TogedaBridgeWindow";
constexpr const wchar_t* kPanelClass = L"TogedaBridgePanel";
constexpr const wchar_t* kFlyoutClass = L"TogedaBridgeFlyout";
constexpr const wchar_t* kSettingsClass = L"TogedaBridgeSettings";
constexpr const wchar_t* kKey = L"Software\\Togeda Bridge";
constexpr const wchar_t* kGuide = L"https://togeda.app/docs/togeda-app";
constexpr UINT kRun = WM_APP + 1;   // only wakes the thread: the functions wait in a RunQueue (a message's lParam is anyone's to send)
constexpr UINT kTray = WM_APP + 2;  // the notification-area icon
constexpr UINT kShow = WM_APP + 3;  // a second start asks this one to show its window
constexpr UINT_PTR kRefreshTimer = 1, kSnapshotTimer = 2, kCaptureTimer = 3;
enum : UINT { kNewCode = 100, kRescan, kSettings, kExit, kShowWindow, kGuideItem, kShowStudio };
enum : UINT { kSysSettings = 0x1010, kSysExit = 0x1020 };  // system-menu items: below 0xF000, multiples of 16
constexpr UINT kButtonBase = 300;  // panel buttons; settings controls from 600

// Togeda's dark grays (web/src/theme.css).
constexpr COLORREF cBg = RGB(30, 30, 30), cSheet = RGB(44, 44, 46), cText = RGB(229, 229, 231),
                   cText2 = RGB(161, 161, 166), cCtl = RGB(72, 72, 74), cCtlDown = RGB(99, 99, 102),
                   cAccent = RGB(10, 132, 255), cAccentDown = RGB(8, 99, 191), cLine = RGB(0, 0, 0);

COLORREF dotColor(PanelDot d) {
    switch (d) {
    case PanelDot::Attention: return cAccent;
    case PanelDot::Ok: return RGB(48, 209, 88);
    case PanelDot::Problem: return RGB(255, 69, 58);
    default: return cText2;
    }
}

std::atomic<HWND> gWindow{nullptr};  // set and cleared on the main thread, read by postMain and the watchdog
HWND gFlyout = nullptr, gSettings = nullptr;
std::unique_ptr<Bridge> gBridge;
std::unique_ptr<Updater> gUpdater;
int gDpi = 96;
HFONT gStatusFont, gCodeFont, gTitleFont, gMessageFont, gBigFont, gSmallFont, gHeadFont;
HBRUSH gBgBrush, gSheetBrush;
UINT gTaskbarCreated = 0;
NOTIFYICONDATAW gTrayIcon{};
int gIconLevel = -1;
bool gPairAnother = false, gShownForTab = false, gShownForProblem = false, gInstalling = false;
ULONGLONG gCopiedUntil = 0;
std::string gSnapshot;  // DAW_BRIDGE_SNAPSHOT_STATE

int px(int v) { return MulDiv(v, gDpi, 96); }

HFONT font(int size, int weight = FW_NORMAL) {
    return CreateFontW(-px(size), 0, 0, 0, weight, FALSE, FALSE, FALSE, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                       CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_PITCH, L"Segoe UI");
}

// Functions for another thread's message loop. They wait here, in this process, and kRun
// only wakes the loop: a pointer in a window message could come from any process on the desktop.
struct RunQueue {
    std::mutex mu;
    std::deque<std::function<void()>> items;

    void add(std::function<void()> fn) {
        std::lock_guard<std::mutex> lock(mu);
        items.push_back(std::move(fn));
    }
    // Everything waiting runs, outside the lock; what those functions post comes with its own wake.
    void runAll() {
        std::deque<std::function<void()>> now;
        {
            std::lock_guard<std::mutex> lock(mu);
            now.swap(items);
        }
        for (auto& fn : now) fn();
    }
    void drop() {
        std::deque<std::function<void()>> gone;
        std::lock_guard<std::mutex> lock(mu);
        gone.swap(items);
    }
};
RunQueue gMainRuns;

void postMain(std::function<void()> fn) {
    const HWND h = gWindow.load();
    if (!h) return;
    {
        std::lock_guard<std::mutex> lock(gMainRuns.mu);
        if (!gWindow.load()) return;  // the window is gone (WM_DESTROY clears the queue after clearing this)
        gMainRuns.items.push_back(std::move(fn));
    }
    PostMessageW(h, kRun, 0, 0);
}

std::wstring w(const std::string& s) { return toWide(s); }

void setText(HWND h, const std::wstring& text) {
    wchar_t now[1024];
    GetWindowTextW(h, now, 1024);
    if (text != now) SetWindowTextW(h, text.c_str());
}

void place(HWND h, int x, int y, int width, int height) {
    SetWindowPos(h, nullptr, px(x), px(y), px(width), px(height), SWP_NOZORDER | SWP_NOACTIVATE);
}

int textWidth(HWND h, HFONT f, const std::wstring& s) {
    HDC dc = GetDC(h);
    SelectObject(dc, f);
    SIZE size{};
    GetTextExtentPoint32W(dc, s.c_str(), int(s.size()), &size);
    ReleaseDC(h, dc);
    return MulDiv(size.cx, 96, gDpi);  // in dips
}

bool regFlag(const wchar_t* name) {
    DWORD v = 0, size = sizeof v;
    return RegGetValueW(HKEY_CURRENT_USER, kKey, name, RRF_RT_REG_DWORD, nullptr, &v, &size) == ERROR_SUCCESS && v;
}
void setRegFlag(const wchar_t* name) {
    const DWORD v = 1;
    RegSetKeyValueW(HKEY_CURRENT_USER, kKey, name, REG_DWORD, &v, sizeof v);
}

// Dark title bar and square corners (Windows 11 rounds them otherwise).
void darkFrame(HWND h) {
    const BOOL dark = TRUE;
    if (FAILED(DwmSetWindowAttribute(h, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark)))
        DwmSetWindowAttribute(h, 19, &dark, sizeof dark);  // Windows 10 before 20H1
    const DWORD square = 1;  // DWMWCP_DONOTROUND
    DwmSetWindowAttribute(h, 33 /* DWMWA_WINDOW_CORNER_PREFERENCE */, &square, sizeof square);
}

// ---------- Buttons: owner-drawn, square, in Togeda's colors ----------

struct Look {
    bool primary = false, link = false;
};
std::map<HWND, Look> gLooks;

HWND makeButton(HWND parent, UINT id) {
    HWND b = CreateWindowExW(0, L"BUTTON", L"", WS_CHILD | WS_TABSTOP | BS_OWNERDRAW, 0, 0, 10, 10, parent,
                             reinterpret_cast<HMENU>(UINT_PTR(id)), GetModuleHandleW(nullptr), nullptr);
    SendMessageW(b, WM_SETFONT, reinterpret_cast<WPARAM>(gSmallFont), TRUE);
    return b;
}

int buttonWidth(HWND b, const std::wstring& title, bool link) { return textWidth(b, gSmallFont, title) + (link ? 2 : 20); }

void drawButton(const DRAWITEMSTRUCT* d) {
    const Look look = gLooks[d->hwndItem];
    const bool down = d->itemState & ODS_SELECTED;
    HWND parent = GetParent(d->hwndItem);
    wchar_t cls[64];
    GetClassNameW(parent, cls, 64);
    const bool sheet = wcscmp(cls, kPanelClass) == 0 && GetParent(parent) == gFlyout;
    COLORREF fill = look.link ? (sheet ? cSheet : cBg) : look.primary ? (down ? cAccentDown : cAccent) : (down ? cCtlDown : cCtl);
    HBRUSH b = CreateSolidBrush(fill);
    FillRect(d->hDC, &d->rcItem, b);
    DeleteObject(b);
    wchar_t text[128];
    GetWindowTextW(d->hwndItem, text, 128);
    SetBkMode(d->hDC, TRANSPARENT);
    SetTextColor(d->hDC, look.link ? cAccent : look.primary ? RGB(255, 255, 255) : cText);
    SelectObject(d->hDC, gSmallFont);
    RECT r = d->rcItem;
    DrawTextW(d->hDC, text, -1, &r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | (look.link ? DT_LEFT : DT_CENTER));
    if (d->itemState & ODS_FOCUS) {  // keyboard focus: a 1 px ring in the accent
        HBRUSH ring = CreateSolidBrush(look.primary ? RGB(255, 255, 255) : cAccent);
        FrameRect(d->hDC, &d->rcItem, ring);
        DeleteObject(ring);
    }
}

// Settings' checkboxes stay real checkboxes (Narrator reads them), drawn dark.
LRESULT drawCheck(NMCUSTOMDRAW* cd) {
    if (cd->dwDrawStage != CDDS_PREPAINT) return CDRF_DODEFAULT;
    FillRect(cd->hdc, &cd->rc, gBgBrush);
    const bool on = SendMessageW(cd->hdr.hwndFrom, BM_GETCHECK, 0, 0) == BST_CHECKED;
    const int s = px(14), top = (cd->rc.top + cd->rc.bottom - s) / 2;
    RECT box{cd->rc.left, top, cd->rc.left + s, top + s};
    HBRUSH fill = CreateSolidBrush(on ? cAccent : cBg), edge = CreateSolidBrush(on ? cAccent : cCtlDown);
    FillRect(cd->hdc, &box, fill);
    FrameRect(cd->hdc, &box, edge);
    DeleteObject(fill);
    DeleteObject(edge);
    if (on) {
        HPEN pen = CreatePen(PS_SOLID, std::max(1, px(2)), RGB(255, 255, 255));
        HGDIOBJ old = SelectObject(cd->hdc, pen);
        MoveToEx(cd->hdc, box.left + px(3), box.top + px(7), nullptr);
        LineTo(cd->hdc, box.left + px(6), box.top + px(10));
        LineTo(cd->hdc, box.left + px(11), box.top + px(4));
        SelectObject(cd->hdc, old);
        DeleteObject(pen);
    }
    wchar_t text[256];
    GetWindowTextW(cd->hdr.hwndFrom, text, 256);
    RECT t = cd->rc;
    t.left += s + px(8);
    SetBkMode(cd->hdc, TRANSPARENT);
    SetTextColor(cd->hdc, cText);
    SelectObject(cd->hdc, gSmallFont);
    DrawTextW(cd->hdc, text, -1, &t, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
    if (cd->uItemState & CDIS_FOCUS) {
        HBRUSH ring = CreateSolidBrush(cAccent);
        FrameRect(cd->hdc, &cd->rc, ring);
        DeleteObject(ring);
    }
    return CDRF_SKIPDEFAULT;
}

// ---------- The panel (core/Panel.h): the window's content and the tray flyout's ----------

constexpr int kW = 300, kM = 16, kStatus = 18, kHero = 56, kButtons = 22, kInstruction = 30, kRow = 20, kFooter = 30;
int panelHeight(int top) {
    return top + kStatus + 8 + kHero + 6 + kButtons + 8 + kInstruction + 10 + 1 + 8 + 3 * kRow + 4 + 8 + 1 + 8 + kFooter + 12;
}

struct Panel {
    HWND hwnd = nullptr;
    bool menu = false;
    int top = 14;
    HWND status, code, codeNote, b1, b1d, b2, b2d, more, message, instruction, footer;
    HWND rowLabel[3], rowValue[3], rowLink[3];
    std::vector<HWND> buttons, footerButtons;
    std::vector<PanelAction> actions;  // by control id - kButtonBase
    std::map<HWND, COLORREF> colors;
    COLORREF dot = cText2, barColor = cAccent;
    RECT dotRect{}, barRect{}, line1{}, line2{};
    double bar = -1;
    std::string lastStatus;
};
Panel gWindowPanel, gFlyoutPanel;

Panel* panelOf(HWND h) { return h == gWindowPanel.hwnd ? &gWindowPanel : h == gFlyoutPanel.hwnd ? &gFlyoutPanel : nullptr; }

HWND makeText(Panel& p, HFONT f, COLORREF color, bool wrap) {
    HWND h = CreateWindowExW(0, L"STATIC", L"",
                             WS_CHILD | WS_VISIBLE | SS_NOPREFIX | (wrap ? SS_LEFT : SS_LEFTNOWORDWRAP | SS_ENDELLIPSIS), 0, 0,
                             10, 10, p.hwnd, nullptr, GetModuleHandleW(nullptr), nullptr);
    SendMessageW(h, WM_SETFONT, reinterpret_cast<WPARAM>(f), TRUE);
    p.colors[h] = color;
    return h;
}

void buildPanel(Panel& p, HWND parent, bool menu) {
    p.menu = menu;
    p.top = 14;
    p.hwnd = CreateWindowExW(WS_EX_CONTROLPARENT, kPanelClass, L"", WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, 0, 0,
                             px(kW), px(panelHeight(p.top)), parent, nullptr, GetModuleHandleW(nullptr), nullptr);
    p.status = makeText(p, gStatusFont, cText, false);
    p.code = makeText(p, gCodeFont, cText, false);
    p.codeNote = makeText(p, gSmallFont, cText2, false);
    p.b1 = makeText(p, gTitleFont, cText, false);
    p.b1d = makeText(p, gSmallFont, cText2, false);
    p.b2 = makeText(p, gTitleFont, cText, false);
    p.b2d = makeText(p, gSmallFont, cText2, false);
    p.more = makeText(p, gSmallFont, cText2, false);
    p.message = makeText(p, gMessageFont, cText, true);
    p.instruction = makeText(p, gSmallFont, cText2, true);
    p.footer = makeText(p, gSmallFont, cText2, true);
    for (int i = 0; i < 3; ++i) {
        p.rowLabel[i] = makeText(p, gSmallFont, cText2, false);
        p.rowValue[i] = makeText(p, gSmallFont, cText, false);
        p.rowLink[i] = makeButton(p.hwnd, kButtonBase + 90 + i);
        gLooks[p.rowLink[i]] = {false, true};
    }
}

void setButtons(Panel& p, std::vector<HWND>& list, const std::vector<PanelButton>& want, UINT firstId) {
    while (list.size() < want.size()) list.push_back(makeButton(p.hwnd, firstId + UINT(list.size())));
    for (size_t i = 0; i < list.size(); ++i) {
        const bool on = i < want.size();
        ShowWindow(list[i], on ? SW_SHOWNA : SW_HIDE);
        if (!on) continue;
        gLooks[list[i]] = {want[i].primary, false};
        setText(list[i], w(want[i].title));
        const UINT id = firstId + UINT(i) - kButtonBase;
        if (p.actions.size() <= id) p.actions.resize(id + 1, PanelAction::Help);
        p.actions[id] = want[i].action;
        InvalidateRect(list[i], nullptr, FALSE);
    }
}

void showPanel(Panel& p, const PanelView& v) {
    const int width = kW - 2 * kM;
    int y = p.top;
    p.dot = dotColor(v.dot);
    p.dotRect = {px(kM), px(y + 5), px(kM + 8), px(y + 13)};
    setText(p.status, w(v.status));
    place(p.status, kM + 14, y, width - 14, kStatus);
    if (!p.lastStatus.empty() && p.lastStatus != v.status)  // Narrator says the new status
        NotifyWinEvent(EVENT_OBJECT_NAMECHANGE, p.status, OBJID_CLIENT, CHILDID_SELF);
    p.lastStatus = v.status;
    y += kStatus + 8;

    const bool code = v.hero == PanelHero::Code, browsers = v.hero == PanelHero::Browsers, message = v.hero == PanelHero::Message;
    for (HWND h : {p.code, p.codeNote}) ShowWindow(h, code ? SW_SHOWNA : SW_HIDE);
    const bool two = browsers && v.browsers.size() > 1;
    for (HWND h : {p.b1, p.b1d}) ShowWindow(h, browsers ? SW_SHOWNA : SW_HIDE);
    for (HWND h : {p.b2, p.b2d}) ShowWindow(h, two ? SW_SHOWNA : SW_HIDE);
    ShowWindow(p.more, two && !v.moreBrowsers.empty() ? SW_SHOWNA : SW_HIDE);
    ShowWindow(p.message, message ? SW_SHOWNA : SW_HIDE);
    p.bar = -1;
    if (code) {
        setText(p.code, w(v.code));
        place(p.code, kM - 1, y, width, 40);
        if (v.codeLeft >= 0) {
            p.bar = v.codeLeft;
            p.barColor = v.codeEnding ? RGB(255, 214, 10) : cAccent;
            p.barRect = {px(kM), px(y + 44), px(kM + width), px(y + 46)};
        }
        setText(p.codeNote, w(v.codeNote));
        SetWindowLongW(p.codeNote, GWL_STYLE, (GetWindowLongW(p.codeNote, GWL_STYLE) & ~SS_LEFTNOWORDWRAP) | SS_RIGHT);
        place(p.codeNote, kW / 2, y + 12, width / 2, 16);
    } else if (browsers) {
        HWND fields[] = {p.b1, p.b1d, p.b2, p.b2d};
        for (int i = 0; i < 2; ++i) {
            const bool has = i < int(v.browsers.size());
            setText(fields[i * 2], has ? w(v.browsers[i].title) : L"");
            setText(fields[i * 2 + 1], has ? w(v.browsers[i].detail) : L"");
        }
        place(p.b1, kM, y + (two ? 0 : 10), width, 17);
        place(p.b1d, kM, y + (two ? 16 : 27), width, 14);
        place(p.b2, kM, y + 30, width * 7 / 10, 17);
        place(p.b2d, kM, y + 46, width * 7 / 10, 14);
        setText(p.more, w(v.moreBrowsers));
        place(p.more, kM + width * 6 / 10, y + 46, width * 4 / 10, 14);
    } else {
        setText(p.message, w(v.message));
        const bool big = v.message.size() < 24;
        SendMessageW(p.message, WM_SETFONT, reinterpret_cast<WPARAM>(big ? gBigFont : gMessageFont), TRUE);
        place(p.message, kM, y + (big ? 14 : 2), width, big ? 28 : 52);
    }
    y += kHero + 6;

    setButtons(p, p.buttons, v.buttons, kButtonBase);
    int x = kM;
    for (size_t i = 0; i < v.buttons.size(); ++i) {
        const int bw = buttonWidth(p.buttons[i], w(v.buttons[i].title), false);
        place(p.buttons[i], x, y, bw, kButtons);
        x += bw + 8;
    }
    y += kButtons + 8;

    setText(p.instruction, w(v.instruction));
    place(p.instruction, kM, y, width, kInstruction);
    y += kInstruction + 10;
    p.line1 = {0, px(y), px(kW), px(y + 1)};
    y += 1 + 8;

    for (int i = 0; i < 3; ++i) {
        const PanelRow& r = v.rows[i];
        setText(p.rowLabel[i], w(r.label));
        place(p.rowLabel[i], kM, y + 2, 64, 16);
        setText(p.rowValue[i], w(r.value));
        int linkW = 0;
        ShowWindow(p.rowLink[i], r.hasLink ? SW_SHOWNA : SW_HIDE);
        if (r.hasLink) {
            setText(p.rowLink[i], w(r.link.title));
            linkW = buttonWidth(p.rowLink[i], w(r.link.title), true);
            const UINT id = 90 + i;
            if (p.actions.size() <= id) p.actions.resize(id + 1, PanelAction::Help);
            p.actions[id] = r.link.action;
        }
        const int valW = std::min(textWidth(p.rowValue[i], gSmallFont, w(r.value)) + 4, width - 70 - (linkW ? linkW + 10 : 0));
        place(p.rowValue[i], kM + 70, y + 2, valW, 16);
        place(p.rowLink[i], kM + 70 + valW + 6, y, linkW, kRow);
        y += kRow + 2;
    }
    y += 8 - 2;
    p.line2 = {0, px(y), px(kW), px(y + 1)};
    y += 1 + 8;

    setButtons(p, p.footerButtons, v.footerButtons, kButtonBase + 50);
    int right = kW - kM;
    for (size_t i = v.footerButtons.size(); i-- > 0;) {
        const int bw = buttonWidth(p.footerButtons[i], w(v.footerButtons[i].title), false);
        right -= bw;
        place(p.footerButtons[i], right, y + (kFooter - kButtons) / 2, bw, kButtons);
        right -= 8;
    }
    setText(p.footer, w(v.footer));
    place(p.footer, kM, y + (v.footer.size() > 40 ? 0 : 7), right - kM - 4, kFooter);
    InvalidateRect(p.hwnd, nullptr, TRUE);
}

void paintPanel(Panel& p, HDC dc) {
    RECT client;
    GetClientRect(p.hwnd, &client);
    FillRect(dc, &client, p.menu ? gSheetBrush : gBgBrush);
    const auto fill = [&](RECT r, COLORREF c) {
        HBRUSH b = CreateSolidBrush(c);
        FillRect(dc, &r, b);
        DeleteObject(b);
    };
    fill(p.line1, cLine);
    fill(p.line2, cLine);
    fill(p.dotRect, p.dot);
    if (p.bar >= 0) {
        fill(p.barRect, cCtl);
        RECT done = p.barRect;
        done.right = done.left + LONG(std::lround((p.barRect.right - p.barRect.left) * p.bar));
        fill(done, p.barColor);
    }
}

// ---------- State ----------

PanelInput input(bool menu) {
    PanelInput in;
    in.st = gBridge->status();
    in.mac = false;
    in.menu = menu;
    in.pairAnother = gPairAnother;
    in.version = DAW_BRIDGE_VERSION;
    if (gUpdater && gUpdater->ready()) in.update = gUpdater->version();
    in.installing = gInstalling;
    if (!gSnapshot.empty()) fakePanelState(gSnapshot, in);
    return in;
}

PanelView panel(bool menu) {
    PanelView v = makePanel(input(menu));
    if (GetTickCount64() < gCopiedUntil)
        for (auto& b : v.buttons)
            if (b.action == PanelAction::CopyCode) b.title = "Copied";
    return v;
}

void refresh();
void showSettings();
void showStudio();
void quitTogeda();
void studioRefresh(const BridgeStatus& st);
std::unique_ptr<Studio> gStudio;  // the Togeda window (win/Studio.h); null without a web build

// ---------- Notification-area icon ----------

// The mark (Leo picks the final one): a deck with a round arch cut out. White
// on a dark taskbar, black on a light one; dim while nothing is connected,
// with a square when something needs a look.
HICON makeIcon(int level) {
    const int s = GetSystemMetrics(SM_CXSMICON);
    DWORD light = 0, size = sizeof light;
    RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
                 L"SystemUsesLightTheme", RRF_RT_REG_DWORD, nullptr, &light, &size);
    const uint8_t ink = light ? 0 : 255;
    BITMAPV5HEADER h{};
    h.bV5Size = sizeof h;
    h.bV5Width = s;
    h.bV5Height = -s;
    h.bV5Planes = 1;
    h.bV5BitCount = 32;
    h.bV5Compression = BI_BITFIELDS;
    h.bV5RedMask = 0x00FF0000;
    h.bV5GreenMask = 0x0000FF00;
    h.bV5BlueMask = 0x000000FF;
    h.bV5AlphaMask = 0xFF000000;
    void* bits = nullptr;
    HDC screen = GetDC(nullptr);
    HBITMAP color = CreateDIBSection(screen, reinterpret_cast<BITMAPINFO*>(&h), DIB_RGB_COLORS, &bits, nullptr, 0);
    ReleaseDC(nullptr, screen);
    auto* px32 = static_cast<uint32_t*>(bits);
    const double dim = (level & 1) ? 1.0 : 0.45;
    for (int y = 0; y < s; ++y)
        for (int x = 0; x < s; ++x) {
            int hits = 0, badge = 0;
            for (int sy = 0; sy < 4; ++sy)
                for (int sx = 0; sx < 4; ++sx) {
                    const double u = (x + (sx + 0.5) / 4) / s, v = (y + (sy + 0.5) / 4) / s;
                    const bool deck = u > 0.05 && u < 0.95 && v > 0.22 && v < 0.78;
                    const double du = (u - 0.5) / 0.2, dv = (v - 0.80) / 0.28;
                    const bool arch = du * du + dv * dv < 1;
                    const bool mark = (level & 2) && u > 0.72 && v < 0.28;
                    if (mark) ++badge;
                    else if (deck && !arch) ++hits;
                }
            const double a = std::min(1.0, hits / 16.0 * dim + badge / 16.0);
            const uint32_t al = uint32_t(std::lround(a * 255)), c = uint32_t(std::lround(ink * a));  // premultiplied
            px32[y * s + x] = (al << 24) | (c << 16) | (c << 8) | c;
        }
    HBITMAP mask = CreateBitmap(s, s, 1, 1, nullptr);
    ICONINFO info{TRUE, 0, 0, mask, color};
    HICON icon = CreateIconIndirect(&info);
    DeleteObject(mask);
    DeleteObject(color);
    return icon;
}

void addTrayIcon() {
    gTrayIcon = {};
    gTrayIcon.cbSize = sizeof gTrayIcon;
    gTrayIcon.hWnd = gWindow;
    gTrayIcon.uID = 1;
    gTrayIcon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    gTrayIcon.uCallbackMessage = kTray;
    gIconLevel = 0;
    gTrayIcon.hIcon = makeIcon(gIconLevel);
    wcscpy_s(gTrayIcon.szTip, L"Togeda");
    Shell_NotifyIconW(NIM_ADD, &gTrayIcon);
    gTrayIcon.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &gTrayIcon);
}

void updateTrayIcon(int level, const std::wstring& tip) {
    gTrayIcon.uFlags = NIF_TIP | NIF_SHOWTIP;
    if (level != gIconLevel) {
        gIconLevel = level;
        if (gTrayIcon.hIcon) DestroyIcon(gTrayIcon.hIcon);
        gTrayIcon.hIcon = makeIcon(level);
        gTrayIcon.uFlags |= NIF_ICON;
    }
    wcsncpy_s(gTrayIcon.szTip, tip.c_str(), _TRUNCATE);
    Shell_NotifyIconW(NIM_MODIFY, &gTrayIcon);
}

// Once: the window is closed but Bridge keeps running, and where to find it
// (Windows 11 puts new icons under ^).
void trayHint() {
    if (regFlag(L"TrayHintShown")) return;
    setRegFlag(L"TrayHintShown");
    NOTIFYICONDATAW n = gTrayIcon;
    n.uFlags = NIF_INFO;
    n.dwInfoFlags = NIIF_NONE;
    wcscpy_s(n.szInfoTitle, L"Togeda is still running");
    wcscpy_s(n.szInfo, L"Your plug-ins keep playing. Togeda is next to the clock. If you don't see it, click ^ "
                       L"and drag it onto the taskbar.");
    Shell_NotifyIconW(NIM_MODIFY, &n);
}

void showFlyout() {
    showPanel(gFlyoutPanel, panel(true));
    NOTIFYICONIDENTIFIER id{sizeof id, gWindow, 1};
    RECT icon{};
    POINT at{};
    GetCursorPos(&at);
    if (SUCCEEDED(Shell_NotifyIconGetRect(&id, &icon))) at = {(icon.left + icon.right) / 2, icon.top};
    MONITORINFO mi{sizeof mi};
    GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY), &mi);
    RECT r{0, 0, px(kW), px(panelHeight(gFlyoutPanel.top))};
    AdjustWindowRectEx(&r, DWORD(GetWindowLongW(gFlyout, GWL_STYLE)), FALSE, DWORD(GetWindowLongW(gFlyout, GWL_EXSTYLE)));
    const int fw = r.right - r.left, fh = r.bottom - r.top;
    const RECT& wa = mi.rcWork;
    int x = at.x - fw / 2, y = at.y - fh - px(8);
    if (icon.top < wa.top + (wa.bottom - wa.top) / 2) y = icon.bottom + px(8);  // taskbar at the top
    x = std::max<int>(wa.left + px(8), std::min<int>(x, wa.right - fw - px(8)));
    y = std::max<int>(wa.top + px(8), std::min<int>(y, wa.bottom - fh - px(8)));
    SetWindowPos(gFlyout, HWND_TOPMOST, x, y, fw, fh, SWP_SHOWWINDOW);
    SetForegroundWindow(gFlyout);
    if (!gFlyoutPanel.buttons.empty()) SetFocus(gFlyoutPanel.buttons[0]);
}

void trayMenu(POINT at) {
    HMENU m = CreatePopupMenu();
    if (gStudio) {
        AppendMenuW(m, MF_STRING, kShowStudio, L"Open Togeda");
        AppendMenuW(m, MF_STRING, kShowWindow, L"Pairing and Plug-ins");
    } else {
        AppendMenuW(m, MF_STRING, kShowWindow, L"Show Togeda");
    }
    AppendMenuW(m, MF_STRING, kNewCode, L"New Pairing Code");
    AppendMenuW(m, MF_STRING, kRescan, L"Rescan Plug-ins");
    AppendMenuW(m, MF_STRING, kSettings, L"Settings…");
    AppendMenuW(m, MF_STRING, kGuideItem, L"Togeda Guide");
    AppendMenuW(m, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(m, MF_STRING, kExit, L"Exit");
    SetForegroundWindow(gWindow);
    TrackPopupMenuEx(m, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, at.x, at.y, gWindow, nullptr);
    PostMessageW(gWindow, WM_NULL, 0, 0);
    DestroyMenu(m);
}

// ---------- The window ----------

void showWindow() {
    ShowWindow(gFlyout, SW_HIDE);
    ShowWindow(gWindow, IsIconic(gWindow) ? SW_RESTORE : SW_SHOW);
    SetForegroundWindow(gWindow);
    if (!gWindowPanel.buttons.empty()) SetFocus(gWindowPanel.buttons[0]);
}

// Without taking the keyboard from the browser: a tab waits for the code, or something needs a look.
void showWindowQuietly() {
    if (IsWindowVisible(gWindow) && !IsIconic(gWindow)) return;
    if (IsWindowVisible(gFlyout)) return;
    ShowWindow(gWindow, IsIconic(gWindow) ? SW_SHOWNOACTIVATE : SW_SHOWNA);
    FLASHWINFO f{sizeof f, gWindow, FLASHW_TRAY | FLASHW_TIMERNOFG, 0, 0};
    FlashWindowEx(&f);
}

void copyCode() {
    const std::wstring code = w(gBridge->status().code);
    if (code.empty() || !OpenClipboard(gWindow)) return;
    EmptyClipboard();
    if (HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, (code.size() + 1) * sizeof(wchar_t))) {
        std::memcpy(GlobalLock(mem), code.c_str(), (code.size() + 1) * sizeof(wchar_t));
        GlobalUnlock(mem);
        if (!SetClipboardData(CF_UNICODETEXT, mem)) GlobalFree(mem);
    }
    CloseClipboard();
    gCopiedUntil = GetTickCount64() + 1500;  // the button reads Copied for a moment
    refresh();
}

void showSkipped() {
    const BridgeStatus st = gBridge->status();
    if (st.skipped.empty()) return;
    char title[64];
    std::snprintf(title, sizeof title, st.skipped.size() == 1 ? "%zu plug-in didn't load" : "%zu plug-ins didn't load",
                  st.skipped.size());
    const std::wstring text = w(skippedReport(st)) +
                              L"\n\nTogeda skips them until you try again. Update or license them first if they "
                              L"need it.\n\nTry again now?";
    if (MessageBoxW(gWindow, text.c_str(), w(title).c_str(), MB_RETRYCANCEL | MB_ICONINFORMATION) == IDRETRY)
        gBridge->rescan();
}

void exitBridge() {
    if (gStudio && gStudio->open()) gStudio->closeNow();
    DestroyWindow(gWindow);
}

void installNow() {
    if (!gUpdater || !gUpdater->ready()) return;
    gInstalling = true;
    if (gUpdater->install()) exitBridge();
    else gInstalling = false;
}

void act(PanelAction a) {
    switch (a) {
    case PanelAction::CopyCode: return copyCode();
    case PanelAction::NewCode: return gBridge->newCode();
    case PanelAction::PairAnother: gPairAnother = true; return refresh();
    case PanelAction::Done: gPairAnother = false; return refresh();
    case PanelAction::TryAgain: gBridge->start(); return refresh();
    case PanelAction::ShowSkipped: return showSkipped();
    case PanelAction::Rescan: return gBridge->rescan();
    case PanelAction::SetUpSafari: return;
    case PanelAction::Settings: ShowWindow(gFlyout, SW_HIDE); return showSettings();
    case PanelAction::InstallUpdate: return installNow();
    case PanelAction::Help: ShellExecuteW(nullptr, L"open", kGuide, nullptr, nullptr, SW_SHOWNORMAL); return;
    case PanelAction::Quit: return quitTogeda();
    }
}

void refresh() {
    if (!gBridge || !gWindow) return;
    const PanelInput in = input(false);
    const BridgeStatus& st = in.st;
    // A downloaded update goes in when no browser is connected (Updater.h).
    if (gUpdater && gUpdater->ready() && st.clients.empty() && gSnapshot.empty()) return installNow();
    if (!pairedCount(st)) gPairAnother = false;
    const PanelView v = panel(false);
    showPanel(gWindowPanel, v);
    if (IsWindowVisible(gFlyout)) showPanel(gFlyoutPanel, panel(true));
    const bool problem = !st.listening || st.pairingPaused || !st.skipped.empty() || !in.update.empty();
    const bool attention = problem || v.dot == PanelDot::Attention;
    studioRefresh(st);
    updateTrayIcon((pairedCount(st) ? 1 : 0) | (attention ? 2 : 0), w("Togeda: " + v.status));

    // The window comes up, without taking focus, when a tab waits for the code
    // or pairing paused or the bridge can't start; once each time.
    const bool tab = tabWaiting(st);
    if (tab && !gShownForTab) showWindowQuietly();
    gShownForTab = tab;
    const bool stuck = !st.listening || st.pairingPaused;
    if (stuck && !gShownForProblem) showWindowQuietly();
    gShownForProblem = stuck;
    if (gSettings && IsWindowVisible(gSettings)) PostMessageW(gSettings, WM_APP, 0, 0);  // refill if anything changed
}

// ---------- Settings ----------

std::string gSettingsShown;
std::vector<std::string> gSettingsFormats, gSettingsPairings, gSettingsPlaces;
enum : UINT { kFormatBox = 600, kInFront = 650, kLogin, kRescanButton, kForgetBase = 700, kRemoveBase = 800 };

std::wstring runCommand() {
    std::wstring exe(MAX_PATH, L'\0');
    exe.resize(GetModuleFileNameW(nullptr, exe.data(), DWORD(exe.size())));
    return L"\"" + exe + L"\" --background";
}
constexpr const wchar_t* kRunKey = L"Software\\Microsoft\\Windows\\CurrentVersion\\Run";
bool opensAtLogin() {
    return RegGetValueW(HKEY_CURRENT_USER, kRunKey, L"Togeda Bridge", RRF_RT_REG_SZ, nullptr, nullptr, nullptr) == ERROR_SUCCESS;
}
void setOpenAtLogin(bool on) {
    HKEY k;
    if (RegOpenKeyExW(HKEY_CURRENT_USER, kRunKey, 0, KEY_SET_VALUE, &k) != ERROR_SUCCESS) return;
    if (on) {
        const std::wstring cmd = runCommand();
        RegSetValueExW(k, L"Togeda Bridge", 0, REG_SZ, reinterpret_cast<const BYTE*>(cmd.c_str()),
                       DWORD((cmd.size() + 1) * sizeof(wchar_t)));
    } else {
        RegDeleteValueW(k, L"Togeda Bridge");
    }
    RegCloseKey(k);
}

void fillSettings(bool force) {
    const BridgeStatus st = gBridge->status();
    std::string key = std::to_string(gBridge->pluginWindowsInFront()) + std::to_string(opensAtLogin());
    for (const auto& f : gBridge->formats()) key += f + (gBridge->formatShown(f) ? "1" : "0");
    for (const auto& p : gBridge->pairings()) key += p.id;
    for (const auto& p : gBridge->places()) key += p.id;
    for (const auto& m : st.midiOpen) key += m;
    if (!force && key == gSettingsShown) return;
    gSettingsShown = key;
    while (HWND child = GetWindow(gSettings, GW_CHILD)) DestroyWindow(child);
    gSettingsFormats.clear();
    gSettingsPairings.clear();
    gSettingsPlaces.clear();

    constexpr int W = 380, M = 16, inner = W - 2 * M;
    int y = M;
    HINSTANCE inst = GetModuleHandleW(nullptr);
    const auto text = [&](const std::wstring& s, HFONT f, COLORREF c, int x, int width, int lines = 1) {
        HWND h = CreateWindowExW(0, L"STATIC", s.c_str(), WS_CHILD | WS_VISIBLE | SS_NOPREFIX | SS_LEFT, px(x), px(y),
                                 px(width), px(16 * lines), gSettings, nullptr, inst, nullptr);
        SendMessageW(h, WM_SETFONT, reinterpret_cast<WPARAM>(f), TRUE);
        SetPropW(h, L"color", reinterpret_cast<HANDLE>(uintptr_t(c)));
        return h;
    };
    const auto heading = [&](const wchar_t* s) {
        text(s, gHeadFont, cText2, M, inner);
        y += 22;
    };
    const auto note = [&](const std::wstring& s, int lines = 1) {
        text(s, gSmallFont, cText2, M, inner, lines);
        y += 16 * lines + 4;
    };
    const auto check = [&](const std::wstring& s, bool on, UINT id, int x, int width) {
        HWND b = CreateWindowExW(0, L"BUTTON", s.c_str(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX, px(x), px(y),
                                 px(width), px(20), gSettings, reinterpret_cast<HMENU>(UINT_PTR(id)), inst, nullptr);
        SendMessageW(b, WM_SETFONT, reinterpret_cast<WPARAM>(gSmallFont), TRUE);
        SendMessageW(b, BM_SETCHECK, on ? BST_CHECKED : BST_UNCHECKED, 0);
    };
    const auto button = [&](const std::wstring& s, UINT id, int x) {
        HWND b = makeButton(gSettings, id);
        SetWindowTextW(b, s.c_str());
        gLooks[b] = {false, false};
        const int bw = buttonWidth(b, s, false);
        place(b, x, y, bw, 22);
        ShowWindow(b, SW_SHOWNA);
        return bw;
    };

    heading(L"PLUG-INS");
    text(L"List in Togeda:", gSmallFont, cText, M, 100);
    int x = M + 100;
    UINT i = 0;
    for (const auto& f : gBridge->formats()) {
        if (f == "Test") continue;
        gSettingsFormats.push_back(f);
        check(w(f), gBridge->formatShown(f), kFormatBox + i++, x, 64);
        x += 70;
    }
    y += 24;
    note(L"Projects that already use a format you turn off still load its plug-ins.", 2);
    y += 6;
    check(L"Keep plug-in windows in front", gBridge->pluginWindowsInFront(), kInFront, M, inner);
    y += 24;
    note(L"Plug-in windows stay above the browser, and open where you left them.", 2);
    y += 4;
    button(L"Rescan Plug-ins", kRescanButton, M);
    y += 22 + 18;

    heading(L"BROWSERS");
    const auto pairings = gBridge->pairings();
    if (pairings.empty()) note(L"No browsers paired yet.");
    i = 0;
    for (const auto& p : pairings) {
        gSettingsPairings.push_back(p.id);
        text(w((p.name.empty() ? "Browser" : p.name) + " \xC2\xB7 " + hostOf(p.origin)), gSmallFont, cText, M, inner - 80);
        const int bw = buttonWidth(gSettings, L"Forget", false);
        y -= 3;
        button(L"Forget", kForgetBase + i++, W - M - bw);
        y += 28;
    }
    y += 12;

    heading(L"PLACES");
    if (gBridge->places().empty()) note(L"No folders. Add them from Places in Togeda's browser.");
    i = 0;
    for (const auto& p : gBridge->places()) {
        gSettingsPlaces.push_back(p.id);
        text(p.path.wstring(), gSmallFont, cText, M, inner - 80);
        const int bw = buttonWidth(gSettings, L"Remove", false);
        y -= 3;
        button(L"Remove", kRemoveBase + i++, W - M - bw);
        y += 28;
    }
    y += 12;

    heading(L"MIDI");
    std::string ports;
    for (const auto& m : st.midiOpen) ports += (ports.empty() ? "" : ", ") + m;
    if (ports.empty()) {
        note(L"No controllers open.");
    } else {
        text(w("Open: " + ports), gSmallFont, cText, M, inner, 2);
        y += 36;
    }
    note(L"Turn controllers on or off in Togeda's Audio menu.");
    y += 14;

    heading(L"GENERAL");
    check(L"Open at sign-in", opensAtLogin(), kLogin, M, inner);
    y += 26;
    note(w("Version " + std::string(DAW_BRIDGE_VERSION) + ". Updates install by themselves when no browser is connected."), 2);
    y += M - 4;

    RECT r{0, 0, px(W), px(y)};
    AdjustWindowRectEx(&r, DWORD(GetWindowLongW(gSettings, GWL_STYLE)), FALSE, 0);
    SetWindowPos(gSettings, nullptr, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    InvalidateRect(gSettings, nullptr, TRUE);
}

LRESULT CALLBACK settingsProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_APP:
        fillSettings(false);
        return 0;
    case WM_CTLCOLORSTATIC: {
        HDC dc = reinterpret_cast<HDC>(wp);
        SetTextColor(dc, COLORREF(reinterpret_cast<uintptr_t>(GetPropW(reinterpret_cast<HWND>(lp), L"color"))));
        SetBkColor(dc, cBg);
        return reinterpret_cast<LRESULT>(gBgBrush);
    }
    case WM_CTLCOLORBTN:
        return reinterpret_cast<LRESULT>(gBgBrush);
    case WM_NOTIFY: {
        auto* cd = reinterpret_cast<NMCUSTOMDRAW*>(lp);
        if (cd->hdr.code == NM_CUSTOMDRAW) {
            wchar_t cls[16];
            GetClassNameW(cd->hdr.hwndFrom, cls, 16);
            if ((GetWindowLongW(cd->hdr.hwndFrom, GWL_STYLE) & BS_TYPEMASK) == BS_AUTOCHECKBOX) return drawCheck(cd);
        }
        return 0;
    }
    case WM_DRAWITEM:
        drawButton(reinterpret_cast<DRAWITEMSTRUCT*>(lp));
        return TRUE;
    case WM_COMMAND: {
        const UINT id = LOWORD(wp);
        HWND from = reinterpret_cast<HWND>(lp);
        const bool on = from && SendMessageW(from, BM_GETCHECK, 0, 0) == BST_CHECKED;
        if (id >= kFormatBox && id < kFormatBox + gSettingsFormats.size()) {
            gBridge->setFormatShown(gSettingsFormats[id - kFormatBox], on);
        } else if (id == kInFront) {
            gBridge->setPluginWindowsInFront(on);
            gPluginWindowsInFront = on;
            levelPluginWindows();
            setPluginHelperSetting("front", on);  // plug-in windows in their helpers
        } else if (id == kLogin) {
            setOpenAtLogin(on);
        } else if (id == kRescanButton) {
            gBridge->rescan();
        } else if (id >= kForgetBase && id < kForgetBase + gSettingsPairings.size()) {
            const std::string pid = gSettingsPairings[id - kForgetBase];
            for (const auto& p : gBridge->pairings())
                if (p.id == pid) {
                    const std::wstring q = w("Forget " + (p.name.empty() ? std::string("this browser") : p.name) + " at " +
                                             hostOf(p.origin) + "?\n\nIt disconnects now and needs a new pairing code to "
                                                                "connect again.");
                    if (MessageBoxW(hwnd, q.c_str(), L"Togeda", MB_OKCANCEL | MB_ICONWARNING) == IDOK)
                        gBridge->forgetPairing(pid);
                }
        } else if (id >= kRemoveBase && id < kRemoveBase + gSettingsPlaces.size()) {
            gBridge->removePlace(gSettingsPlaces[id - kRemoveBase]);
        }
        fillSettings(false);
        return 0;
    }
    case WM_ERASEBKGND: {
        RECT r;
        GetClientRect(hwnd, &r);
        FillRect(reinterpret_cast<HDC>(wp), &r, gBgBrush);
        return 1;
    }
    case WM_CLOSE:
        ShowWindow(hwnd, SW_HIDE);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

void showSettings() {
    if (!gSettings) {
        gSettings = CreateWindowExW(WS_EX_CONTROLPARENT, kSettingsClass, L"Togeda Settings",
                                    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT,
                                    px(400), px(400), nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
        darkFrame(gSettings);
    }
    fillSettings(true);
    RECT r;
    GetWindowRect(gSettings, &r);
    MONITORINFO mi{sizeof mi};
    GetMonitorInfoW(MonitorFromWindow(gWindow, MONITOR_DEFAULTTOPRIMARY), &mi);
    const int ww = r.right - r.left, wh = r.bottom - r.top;
    SetWindowPos(gSettings, nullptr, (mi.rcWork.left + mi.rcWork.right - ww) / 2, (mi.rcWork.top + mi.rcWork.bottom - wh) / 2,
                 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    ShowWindow(gSettings, SW_SHOW);
    SetForegroundWindow(gSettings);
}

// ---------- Places ----------

// "Add Folder…" in a page's Places: the folder is picked here, never by the page.
void pickFolder(std::function<void(std::string)> done) {
    postMain([done = std::move(done)] {
        std::string picked;
        IFileOpenDialog* dialog = nullptr;
        if (SUCCEEDED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog)))) {
            DWORD options = 0;
            dialog->GetOptions(&options);
            dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
            dialog->SetTitle(L"Choose a folder of samples or stems. Browsers paired with Togeda can list and "
                             L"read the audio files in it.");
            dialog->SetOkButtonLabel(L"Add to Places");
            SetForegroundWindow(gWindow);
            IShellItem* item = nullptr;
            if (SUCCEEDED(dialog->Show(gWindow)) && SUCCEEDED(dialog->GetResult(&item))) {
                PWSTR path = nullptr;
                if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &path))) {
                    picked = toUtf8(path);
                    CoTaskMemFree(path);
                }
                item->Release();
            }
            dialog->Release();
        }
        done(picked);
    });
}

// ---------- CI screenshots ----------

// DAW_BRIDGE_SNAPSHOT=<file.bmp> saves a window and quits.
// DAW_BRIDGE_SNAPSHOT_STATE: a Panel.cpp state (waiting, connected, paused, …)
// for the window, "menu-<state>" for the tray flyout, or "settings".
void saveSnapshot(HWND hwnd, const std::string& path) {
    RECT r;
    GetWindowRect(hwnd, &r);
    const int width = r.right - r.left, height = r.bottom - r.top;
    BITMAPINFOHEADER info{};
    info.biSize = sizeof info;
    info.biWidth = width;
    info.biHeight = height;  // bottom-up, as .bmp files store it
    info.biPlanes = 1;
    info.biBitCount = 32;
    info.biCompression = BI_RGB;
    void* bits = nullptr;
    HDC screen = GetDC(nullptr), mem = CreateCompatibleDC(screen);
    HBITMAP bmp = CreateDIBSection(screen, reinterpret_cast<BITMAPINFO*>(&info), DIB_RGB_COLORS, &bits, nullptr, 0);
    HGDIOBJ old = SelectObject(mem, bmp);
    PrintWindow(hwnd, mem, 2 /* PW_RENDERFULLCONTENT */);
    GdiFlush();
    const DWORD size = DWORD(width) * height * 4;
    BITMAPFILEHEADER file{};
    file.bfType = 0x4d42;  // "BM"
    file.bfOffBits = sizeof file + sizeof info;
    file.bfSize = file.bfOffBits + size;
    std::string data(reinterpret_cast<const char*>(&file), sizeof file);
    data.append(reinterpret_cast<const char*>(&info), sizeof info);
    data.append(static_cast<const char*>(bits), size);
    writeFile(fs::path(w(path)), data);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(nullptr, screen);
}

HWND gSnapshotTarget = nullptr;

void snapshot() {
    const std::string state = gSnapshot;
    HWND target = gWindow;
    if (state == "settings") {
        gSnapshot = "connected";
        showSettings();
        target = gSettings;
    } else if (state.rfind("menu-", 0) == 0) {
        gSnapshot = state.substr(5);
        showFlyout();
        target = gFlyout;
    } else {
        refresh();
    }
    gSnapshotTarget = target;
    // A window just shown has nothing on screen yet for PrintWindow: wait a moment.
    SetTimer(gWindow, kCaptureTimer, 700, nullptr);
}

void capture() {
    RedrawWindow(gSnapshotTarget, nullptr, nullptr, RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN);
    if (const char* shot = std::getenv("DAW_BRIDGE_SNAPSHOT")) saveSnapshot(gSnapshotTarget, shot);
    DestroyWindow(gWindow);
}

// ---------- The Togeda window (win/Studio.h; Leo 2026-11-10, "go recs" on the Windows spec) ----------
//
// Togeda itself in a WebView2 window, served from 127.0.0.1:47801 (AppServer)
// out of the web build packed into Togeda.exe (core/WebPack.h), or a newer one
// downloaded from studio.togeda.app (core/WebUpdate.h). Closing it quits,
// unless a browser uses Togeda's plug-ins: then Togeda stays next to the clock
// (rec 3a). Its songs live in Music\Togeda, or C:\Users\<you>\Togeda when
// OneDrive syncs Music (rec 10a).

constexpr int kWebPackResource = 2;  // RCDATA: the web build (tools/pack-web.py, web-pack.rc)
constexpr UINT_PTR kRecentTimer = 4;
constexpr ULONG_PTR kArgsCopy = 0x54474441;  // WM_COPYDATA from a second start: its arguments, "\n" between them

std::unique_ptr<AppServer> gAppServer;
std::unique_ptr<WebUpdater> gWebUpdater;
fs::path gDataDir;
fs::path gWebPending;      // a newer web build, used at the bar's Restart
std::string gSongFolder;   // the song open in the window (core/SongFolders.h)
std::string gRecentFolder; // a song folder whose .togeda goes in the recents in a moment
std::vector<std::string> gPendingOpens;
bool gToldUpdate = false, gTrayShown = false;

bool hasExt(const std::string& path, const char* ext) {
    std::string e = toUtf8(fs::u8path(path).extension().wstring());
    std::transform(e.begin(), e.end(), e.begin(), [](unsigned char c) { return char(std::tolower(c)); });
    return e == ext;
}
bool songFile(const std::string& path) { return hasExt(path, ".togeda") || hasExt(path, ".dawproject"); }

// ---------- Recent projects (File › Open Recent, the Jump List) ----------

fs::path recentFile() { return gDataDir / "recent.json"; }

std::vector<std::string> recents() {
    std::vector<std::string> out;
    const auto j = nlohmann::json::parse(readFile(recentFile()), nullptr, false);
    std::error_code ec;
    if (j.is_array())
        for (const auto& p : j)
            if (p.is_string() && fs::is_regular_file(fs::u8path(p.get<std::string>()), ec)) out.push_back(p.get<std::string>());
    return out;
}

void noteSong(const std::string& path) {
    if (!gSnapshot.empty() || std::getenv("DAW_BRIDGE_STUDIO_SHOT")) return;  // test runs stay out of the person's recents
    const auto same = [&](const std::string& p) { return lstrcmpiW(w(p).c_str(), w(path).c_str()) == 0; };
    std::vector<std::string> list = recents();
    list.erase(std::remove_if(list.begin(), list.end(), same), list.end());
    list.insert(list.begin(), path);
    if (list.size() > 10) list.resize(10);
    writeFile(recentFile(), nlohmann::json(list).dump());
    SHAddToRecentDocs(SHARD_PATHW, w(path).c_str());  // the Jump List's Recent
    if (gStudio) gStudio->recentsChanged();
}

// The taskbar button's Jump List: recent projects (Windows keeps them, the
// file types are ours) and New Project.
void buildJumpList(const std::wstring& exe) {
    ICustomDestinationList* list = nullptr;
    if (FAILED(CoCreateInstance(CLSID_DestinationList, nullptr, CLSCTX_INPROC_SERVER, IID_ICustomDestinationList,
                                reinterpret_cast<void**>(&list))))
        return;
    UINT max = 0;
    IObjectArray* removed = nullptr;
    IObjectCollection* tasks = nullptr;
    IShellLinkW* link = nullptr;
    if (SUCCEEDED(list->BeginList(&max, IID_IObjectArray, reinterpret_cast<void**>(&removed)))) {
        list->AppendKnownCategory(KDC_RECENT);
        if (SUCCEEDED(CoCreateInstance(CLSID_EnumerableObjectCollection, nullptr, CLSCTX_INPROC_SERVER, IID_IObjectCollection,
                                       reinterpret_cast<void**>(&tasks))) &&
            SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_IShellLinkW, reinterpret_cast<void**>(&link)))) {
            link->SetPath(exe.c_str());
            link->SetArguments(L"--new-project");
            link->SetIconLocation(exe.c_str(), 0);
            IPropertyStore* props = nullptr;
            if (SUCCEEDED(link->QueryInterface(IID_IPropertyStore, reinterpret_cast<void**>(&props)))) {
                PROPVARIANT v;
                if (SUCCEEDED(InitPropVariantFromString(L"New Project", &v))) {
                    // PKEY_Title (FMTID_SummaryInformation, 2): the task's words.
                    const PROPERTYKEY title{{0xF29F85E0, 0x4FF9, 0x1068, {0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9}}, 2};
                    props->SetValue(title, v);
                    props->Commit();
                    PropVariantClear(&v);
                }
                props->Release();
            }
            tasks->AddObject(link);
            IObjectArray* arr = nullptr;
            if (SUCCEEDED(tasks->QueryInterface(IID_IObjectArray, reinterpret_cast<void**>(&arr)))) {
                list->AddUserTasks(arr);
                arr->Release();
            }
        }
        list->CommitList();
    }
    if (link) link->Release();
    if (tasks) tasks->Release();
    if (removed) removed->Release();
    list->Release();
}

// ---------- Installing (rec 8a: one Togeda.exe that installs itself) ----------

fs::path knownFolder(REFKNOWNFOLDERID id) {
    PWSTR p = nullptr;
    fs::path out;
    if (SUCCEEDED(SHGetKnownFolderPath(id, 0, nullptr, &p))) out = p;
    CoTaskMemFree(p);
    return out;
}

fs::path ownExe() {
    std::wstring buf(MAX_PATH, L'\0');
    for (;;) {
        const DWORD n = GetModuleFileNameW(nullptr, buf.data(), DWORD(buf.size()));
        if (n < buf.size()) return fs::path(buf.substr(0, n));
        buf.resize(buf.size() * 2);
    }
}

fs::path installDir() { return knownFolder(FOLDERID_LocalAppData) / "Programs" / "Togeda"; }
fs::path startMenuLink() { return knownFolder(FOLDERID_Programs) / "Togeda.lnk"; }
constexpr const wchar_t* kUninstallKey = L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Togeda";

bool installed() {
    std::error_code ec;
    return fs::equivalent(ownExe().parent_path(), installDir(), ec);
}

void setValue(const std::wstring& key, const wchar_t* name, const std::wstring& data) {
    RegSetKeyValueW(HKEY_CURRENT_USER, key.c_str(), name, REG_SZ, data.c_str(), DWORD((data.size() + 1) * sizeof(wchar_t)));
}

// File types and links, for this user (no admin), at every start so they follow the .exe:
// .togeda and .dawproject open here, togeda:// brings Google sign-in back.
void registerTypes(const std::wstring& exe) {
    const std::wstring open = L"\"" + exe + L"\" \"%1\"", icon = L"\"" + exe + L"\",0";
    const std::wstring c = L"Software\\Classes\\";
    setValue(c + L"Togeda.Project", nullptr, L"Togeda Project");
    setValue(c + L"Togeda.Project\\DefaultIcon", nullptr, icon);
    setValue(c + L"Togeda.Project\\shell\\open\\command", nullptr, open);
    setValue(c + L".togeda", nullptr, L"Togeda.Project");
    setValue(c + L".togeda\\OpenWithProgids", L"Togeda.Project", L"");
    setValue(c + L"Togeda.DAWproject", nullptr, L"DAWproject");
    setValue(c + L"Togeda.DAWproject\\DefaultIcon", nullptr, icon);
    setValue(c + L"Togeda.DAWproject\\shell\\open\\command", nullptr, open);
    setValue(c + L".dawproject\\OpenWithProgids", L"Togeda.DAWproject", L"");
    // .dawproject is every DAW's: Togeda takes it only when nothing else has.
    if (RegGetValueW(HKEY_CURRENT_USER, (c + L".dawproject").c_str(), nullptr, RRF_RT_REG_SZ, nullptr, nullptr, nullptr) != ERROR_SUCCESS)
        setValue(c + L".dawproject", nullptr, L"Togeda.DAWproject");
    setValue(c + L"togeda", nullptr, L"URL:Togeda");
    setValue(c + L"togeda", L"URL Protocol", L"");
    setValue(c + L"togeda\\shell\\open\\command", nullptr, open);
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, nullptr, nullptr);
}

// The Start menu's Togeda and Settings › Apps' entry (with Uninstall), for the installed copy.
void registerInstall(const std::wstring& exe) {
    IShellLinkW* link = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_ShellLink, nullptr, CLSCTX_INPROC_SERVER, IID_IShellLinkW, reinterpret_cast<void**>(&link)))) {
        link->SetPath(exe.c_str());
        link->SetDescription(L"Togeda");
        IPersistFile* file = nullptr;
        if (SUCCEEDED(link->QueryInterface(IID_IPersistFile, reinterpret_cast<void**>(&file)))) {
            file->Save(startMenuLink().wstring().c_str(), TRUE);
            file->Release();
        }
        link->Release();
    }
    setValue(kUninstallKey, L"DisplayName", L"Togeda");
    setValue(kUninstallKey, L"DisplayVersion", w(DAW_BRIDGE_VERSION));
    setValue(kUninstallKey, L"Publisher", L"Leonid Stern");
    setValue(kUninstallKey, L"DisplayIcon", L"\"" + exe + L"\",0");
    setValue(kUninstallKey, L"InstallLocation", installDir().wstring());
    setValue(kUninstallKey, L"UninstallString", L"\"" + exe + L"\" --uninstall");
    setValue(kUninstallKey, L"URLInfoAbout", L"https://togeda.app");
    const DWORD one = 1;
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstallKey, L"NoModify", REG_DWORD, &one, sizeof one);
    RegSetKeyValueW(HKEY_CURRENT_USER, kUninstallKey, L"NoRepair", REG_DWORD, &one, sizeof one);
}

// A downloaded Togeda.exe started from anywhere (Downloads): it copies itself
// to %LOCALAPPDATA%\Programs\Togeda and starts from there. Local builds and
// --portable run where they are.
// `single` is the one-bridge mutex this start owns: released just before the installed copy starts
// (which takes it), and taken again if that start fails. True when this start should end.
bool installAndRestart(const std::vector<std::string>& args, HANDLE& single) {
    if (DAW_BRIDGE_BUILD_NUMBER == 0 || installed() || std::getenv("DAW_BRIDGE_WEB_DIR") || std::getenv("DAW_BRIDGE_SNAPSHOT") ||
        std::getenv("DAW_BRIDGE_STUDIO_SHOT") || std::find(args.begin(), args.end(), "--portable") != args.end())
        return false;
    std::error_code ec;
    const fs::path dir = installDir(), target = dir / "Togeda.exe";
    fs::create_directories(dir, ec);
    if (!CopyFileW(ownExe().c_str(), target.c_str(), FALSE)) return false;
    std::wstring cmd = L"\"" + target.wstring() + L"\"";
    for (size_t i = 1; i < args.size(); i++) cmd += L" \"" + w(args[i]) + L"\"";
    STARTUPINFOW si{sizeof si};
    PROCESS_INFORMATION pi{};
    ReleaseMutex(single);
    CloseHandle(single);
    single = nullptr;
    if (!CreateProcessW(target.c_str(), cmd.data(), nullptr, nullptr, FALSE, 0, nullptr, dir.c_str(), &si, &pi)) {
        single = CreateMutexW(nullptr, TRUE, L"Local\\TogedaBridge");
        if (single && GetLastError() == ERROR_ALREADY_EXISTS) {  // another start took it meanwhile: it runs, this one ends
            CloseHandle(single);
            single = nullptr;
            if (HWND other = FindWindowW(kClass, nullptr)) PostMessageW(other, kShow, 0, 0);
            return true;
        }
        return false;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return true;
}

// Settings › Apps › Togeda › Uninstall. Projects, the working copy and
// settings stay (Music\Togeda and %LOCALAPPDATA%\Togeda Bridge).
int uninstall() {
    if (MessageBoxW(nullptr, L"Uninstall Togeda?\n\nYour projects stay where they are.", L"Togeda",
                    MB_OKCANCEL | MB_ICONQUESTION) != IDOK)
        return 0;
    const std::wstring c = L"Software\\Classes\\";
    for (const wchar_t* k : {L"Togeda.Project", L"Togeda.DAWproject", L"togeda", L"togeda-bridge"}) RegDeleteTreeW(HKEY_CURRENT_USER, (c + k).c_str());
    RegDeleteKeyValueW(HKEY_CURRENT_USER, (c + L".togeda\\OpenWithProgids").c_str(), L"Togeda.Project");
    RegDeleteKeyValueW(HKEY_CURRENT_USER, (c + L".dawproject\\OpenWithProgids").c_str(), L"Togeda.DAWproject");
    wchar_t now[64] = L"";
    DWORD size = sizeof now;
    if (RegGetValueW(HKEY_CURRENT_USER, (c + L".togeda").c_str(), nullptr, RRF_RT_REG_SZ, nullptr, now, &size) == ERROR_SUCCESS &&
        std::wstring(now) == L"Togeda.Project")
        RegDeleteTreeW(HKEY_CURRENT_USER, (c + L".togeda").c_str());
    size = sizeof now;
    if (RegGetValueW(HKEY_CURRENT_USER, (c + L".dawproject").c_str(), nullptr, RRF_RT_REG_SZ, nullptr, now, &size) == ERROR_SUCCESS &&
        std::wstring(now) == L"Togeda.DAWproject")
        RegDeleteKeyValueW(HKEY_CURRENT_USER, (c + L".dawproject").c_str(), nullptr);
    RegDeleteKeyValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Run", L"Togeda Bridge");
    RegDeleteTreeW(HKEY_CURRENT_USER, kUninstallKey);
    std::error_code ec;
    fs::remove(startMenuLink(), ec);
    SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, nullptr, nullptr);
    // The program folder goes once this process has ended.
    if (installed()) {
        std::wstring cmd = L"cmd.exe /c ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"" + installDir().wstring() + L"\"";
        STARTUPINFOW si{sizeof si};
        PROCESS_INFORMATION pi{};
        if (CreateProcessW(nullptr, cmd.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) {
            CloseHandle(pi.hThread);
            CloseHandle(pi.hProcess);
        }
    }
    return 0;
}

// ---------- Where projects live (rec 10a) ----------

fs::path songsDir() {
    wchar_t chosen[MAX_PATH * 2];
    DWORD size = sizeof chosen;
    if (RegGetValueW(HKEY_CURRENT_USER, kKey, L"ProjectsFolder", RRF_RT_REG_SZ, nullptr, chosen, &size) == ERROR_SUCCESS && chosen[0])
        return chosen;
    const fs::path music = knownFolder(FOLDERID_Music);
    // OneDrive syncing Music would upload and evict gigabytes of audio while it plays.
    const auto under = [&](const char* var) {
        const char* od = std::getenv(var);
        if (!od || !*od || music.empty()) return false;
        const std::wstring m = music.wstring(), o = w(od);
        return m.size() >= o.size() && CompareStringOrdinal(m.c_str(), int(o.size()), o.c_str(), int(o.size()), TRUE) == CSTR_EQUAL;
    };
    if (music.empty() || under("OneDrive") || under("OneDriveConsumer") || under("OneDriveCommercial"))
        return knownFolder(FOLDERID_Profile) / "Togeda";
    return music / "Togeda";
}

// ---------- Questions ----------

// Quitting or an update's restart while something runs on the page
// ("An export", "Playback"): asked first, as on the Mac (mac/AppBasics.mm).
bool confirmStopping(const std::vector<std::string>& busy, const wchar_t* title, const wchar_t* ok, const wchar_t* cancel) {
    if (busy.empty()) return true;
    std::string what = busy.back();
    if (busy.size() > 1) {
        std::string head;
        for (size_t i = 0; i + 1 < busy.size(); i++) head += (i ? ", " : "") + busy[i];
        what = head + " and " + busy.back();
    }
    const std::wstring text = w(what + (busy.size() == 1 ? " is" : " are") + " still running, and this stops " + (busy.size() == 1 ? "it." : "them."));
    TASKDIALOG_BUTTON buttons[] = {{IDOK, ok}, {IDCANCEL, cancel}};
    TASKDIALOGCONFIG c{sizeof c};
    c.hwndParent = gStudio && gStudio->open() ? gStudio->hwnd() : nullptr;
    c.dwFlags = TDF_POSITION_RELATIVE_TO_WINDOW | TDF_ALLOW_DIALOG_CANCELLATION;
    c.pszWindowTitle = L"Togeda";
    c.pszMainInstruction = title;
    c.pszContent = text.c_str();
    c.cButtons = 2;
    c.pButtons = buttons;
    c.nDefaultButton = IDCANCEL;
    int pressed = IDCANCEL;
    if (FAILED(TaskDialogIndirect(&c, &pressed, nullptr, nullptr))) {
        // No dialog is no consent: ask the plain way, with Cancel as the default.
        const std::wstring plain = std::wstring(title) + L"\n\n" + text;
        return MessageBoxW(c.hwndParent, plain.c_str(), L"Togeda", MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING) == IDOK;
    }
    return pressed == IDOK;
}

// ---------- Opening projects ----------

void showStudio() {
    if (!gStudio) return showWindow();
    ShowWindow(gFlyout, SW_HIDE);
    gStudio->show();
    if (!gStudio->failure().empty()) {
        const std::wstring text = w(gStudio->failure()) + L"\n\nInstall the Microsoft Edge WebView2 Runtime from microsoft.com, then open Togeda again.";
        MessageBoxW(nullptr, text.c_str(), L"Togeda", MB_OK | MB_ICONWARNING);
        return;
    }
    if (gWebUpdater) gWebUpdater->checkNow();
}

// .togeda and .dawproject files: the window opens and Bridge offers each to its page (Bridge::offerFile).
void offerPendingOpens() {
    if (!gBridge || !gStudio || gPendingOpens.empty()) return;
    showStudio();
    for (const auto& f : gPendingOpens) {
        noteSong(f);
        gBridge->offerFile(fs::u8path(f));
    }
    gPendingOpens.clear();
}

// File › Open… (Ctrl+O).
void openDialog() {
    IFileOpenDialog* dlg = nullptr;
    if (FAILED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_IFileOpenDialog, reinterpret_cast<void**>(&dlg))))
        return;
    const COMDLG_FILTERSPEC types[] = {{L"Togeda projects and DAWprojects", L"*.togeda;*.dawproject"}};
    dlg->SetFileTypes(1, types);
    dlg->SetTitle(L"Open a Togeda Project or DAWproject");
    const fs::path songs = gBridge ? songsDir() : fs::path();
    IShellItem* folder = nullptr;
    std::error_code ec;
    if (!songs.empty() && fs::is_directory(songs, ec) &&
        SUCCEEDED(SHCreateItemFromParsingName(songs.c_str(), nullptr, IID_IShellItem, reinterpret_cast<void**>(&folder)))) {
        dlg->SetDefaultFolder(folder);
        folder->Release();
    }
    if (SUCCEEDED(dlg->Show(gStudio && gStudio->open() ? gStudio->hwnd() : nullptr))) {
        IShellItem* item = nullptr;
        PWSTR path = nullptr;
        if (SUCCEEDED(dlg->GetResult(&item)) && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &path)) && path) {
            gPendingOpens.push_back(toUtf8(path));
            offerPendingOpens();
        }
        CoTaskMemFree(path);
        if (item) item->Release();
    }
    dlg->Release();
}

// A project's page from a browser's Open in Togeda (the listen view, web/src/arrange/ui/Listen.tsx):
// togeda-bridge://open/p/<project id> is "/p/<id>"; anything else is "".
static std::string projectPage(const std::string& a) {
    const std::string pre = "togeda-bridge://open/p/";
    if (a.rfind(pre, 0) != 0) return "";
    std::string id = a.substr(pre.size());
    while (!id.empty() && id.back() == '/') id.pop_back();
    if (id.size() != 36) return "";
    for (size_t i = 0; i < id.size(); i++) {
        char& c = id[i];
        if (c >= 'A' && c <= 'F') c = char(c - 'A' + 'a');
        const bool dash = i == 8 || i == 13 || i == 18 || i == 23;
        if (dash ? c != '-' : !((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return "";
    }
    return "/p/" + id;
}

// What a start was asked to do (its own arguments, or a second start's): open
// files, finish Google sign-in, New Project from the Jump List, or show the
// window (not for a browser's Open Togeda App or Open at Login).
void handleArgs(const std::vector<std::string>& args) {
    bool quiet = false;
    for (size_t i = 1; i < args.size(); i++) {
        const std::string& a = args[i];
        if (a.rfind("togeda://auth", 0) == 0) {
            if (gStudio) gStudio->signInReturned(a);
            quiet = true;
        } else if (a == "--new-project") {
            showStudio();
            if (gStudio) gStudio->command("file:new");
            quiet = true;
        } else if (songFile(a)) {
            gPendingOpens.push_back(a);
            quiet = true;
        } else if (const std::string page = projectPage(a); !page.empty()) {
            if (gStudio) gStudio->openPage(page);  // and the window shows (not quiet)
        } else if (a.rfind("togeda-bridge:", 0) == 0 || a == "--background" || a == "--updated") {
            quiet = quiet || a != "--updated";  // a browser's Open Togeda App, or Open at Login: nothing comes up
        }
    }
    offerPendingOpens();
    if (!quiet) showStudio();
}

// Sends this start's arguments to the Togeda already running.
bool forwardArgs(HWND other, const std::vector<std::string>& args) {
    std::string all;
    for (size_t i = 0; i < args.size(); i++) all += (i ? "\n" : "") + args[i];
    COPYDATASTRUCT cd{kArgsCopy, DWORD(all.size()), all.data()};
    DWORD_PTR r = 0;
    return SendMessageTimeoutW(other, WM_COPYDATA, 0, reinterpret_cast<LPARAM>(&cd), SMTO_ABORTIFHUNG, 5000, &r) != 0;
}

// ---------- Closing, quitting, updating ----------

// File › Exit, the tray's Exit: asks what would stop, the page's edits to disk, then quits.
void quitTogeda() {
    if (!gStudio || !gStudio->open()) return exitBridge();
    gStudio->busyThen([](std::vector<std::string> busy) {
        postMain([busy] {
            if (!confirmStopping(busy, L"Quit Togeda?", L"Quit", L"Cancel")) return;
            if (gStudio) gStudio->flushThen([] { postMain(exitBridge); });
        });
    });
}

// The window's ✕, Alt+F4, File › Close (rec 3a): quits, unless a browser uses
// Togeda's plug-ins; then Togeda keeps running next to the clock.
void closeStudioAsked() {
    if (!gStudio) return;
    gStudio->busyThen([](std::vector<std::string> busy) {
        postMain([busy] {
            const bool stay = gBridge && pairedCount(gBridge->status()) > 0;
            if (!confirmStopping(busy, stay ? L"Close Togeda?" : L"Quit Togeda?", stay ? L"Close" : L"Quit", L"Cancel")) return;
            if (gStudio) gStudio->flushThen([stay] {
                postMain([stay] {
                    if (!stay) return exitBridge();
                    if (gStudio) gStudio->closeNow();
                    refresh();  // the tray icon comes
                    trayHint();
                });
            });
        });
    });
}

// An app update is downloaded (Updater.h): with the window open its bar shows
// Restart; closed, it goes in once no browser uses plug-ins (refresh).
void installAsked() {
    if (gUpdater && gUpdater->ready()) {
        if (!gStudio || !gStudio->open()) return installNow();
        return gStudio->busyThen([](std::vector<std::string> busy) {
            postMain([busy] {
                if (!confirmStopping(busy, L"Restart to update Togeda?", L"Restart", L"Later")) return;
                if (gStudio) gStudio->flushThen([] { postMain(installNow); });
            });
        });
    }
    // A newer Togeda page only: the window reloads on it.
    if (gWebPending.empty() || !gAppServer) return;
    gAppServer->setRoot(gWebPending);
    if (gWebUpdater) gWebUpdater->serving(gWebPending);
    gWebPending.clear();
    if (gStudio) gStudio->reloadPage();
}

void webReady(const fs::path& root) {
    if (!gStudio || !gStudio->open()) {
        if (gAppServer) gAppServer->setRoot(root);
        if (gWebUpdater) gWebUpdater->serving(root);
        gWebPending.clear();
        return;
    }
    gWebPending = root;
    gStudio->updateReady("Togeda");
}

// Each second (refresh): the tray icon only while a browser uses Togeda's
// plug-ins, the window is closed, or Settings asks; an app update told to the page once.
void studioRefresh(const BridgeStatus& st) {
    if (!gStudio) return;
    const bool tray = pairedCount(st) > 0 || !gStudio->open() || regFlag(L"ShowInNotificationArea");
    if (tray != gTrayShown) {
        gTrayShown = tray;
        if (tray) addTrayIcon();
        else Shell_NotifyIconW(NIM_DELETE, &gTrayIcon);
    }
    if (gUpdater && gUpdater->ready() && gStudio->open() && !gToldUpdate) {
        gToldUpdate = true;
        gStudio->updateReady(gUpdater->version());
    }
}

// Platform::reveal: File › Show in File Explorer.
void reveal(const std::string& path) {
    PIDLIST_ABSOLUTE item = nullptr;
    if (SUCCEEDED(SHParseDisplayName(w(path).c_str(), nullptr, &item, 0, nullptr))) {
        SHOpenFolderAndSelectItems(item, 0, nullptr, 0);
        CoTaskMemFree(item);
    }
}

// Platform::trash: the Recycle Bin (an alternative deleted for good, what Combine into One Project leaves).
bool toRecycleBin(const fs::path& path) {
    std::wstring from = path.wstring();
    from.push_back(L'\0');  // a list of paths, ended by an empty one
    SHFILEOPSTRUCTW op{};
    op.wFunc = FO_DELETE;
    op.pFrom = from.c_str();
    op.fFlags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
    return SHFileOperationW(&op) == 0 && !op.fAnyOperationsAborted;
}

// The main thread didn't answer for 4 s: a line in hangs.log (as the Mac's watchdog).
// Stopped and joined at exit (stopWatchdog): its wait ends at once on the event.
std::thread gWatchdog;
HANDLE gWatchdogStop = nullptr;

void stopWatchdog() {
    if (gWatchdogStop) SetEvent(gWatchdogStop);
    if (gWatchdog.joinable()) gWatchdog.join();
    if (gWatchdogStop) CloseHandle(gWatchdogStop);
    gWatchdogStop = nullptr;
}

void startWatchdog(fs::path dir) {
    gWatchdogStop = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    gWatchdog = std::thread([dir] {
        bool hung = false;
        for (;;) {
            if (WaitForSingleObject(gWatchdogStop, 1000) != WAIT_TIMEOUT) return;
            HWND h = gWindow.load();
            if (!h) return;
            DWORD_PTR r = 0;
            const bool answered = SendMessageTimeoutW(h, WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 4000, &r) != 0;
            if (!answered && !hung && IsWindow(h)) {
                SYSTEMTIME t;
                GetLocalTime(&t);
                char line[128];
                std::snprintf(line, sizeof line, "%04d-%02d-%02d %02d:%02d:%02d main thread didn't answer for 4 s (" DAW_BRIDGE_VERSION ")\n",
                              t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
                if (FILE* f = _wfopen((dir / "hangs.log").c_str(), L"ab")) {
                    std::fputs(line, f);
                    std::fclose(f);
                }
            }
            hung = !answered;
        }
    });
}

// ---------- Window procedures ----------

LRESULT CALLBACK panelProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    Panel* p = panelOf(hwnd);
    switch (msg) {
    case WM_CTLCOLORSTATIC: {
        HDC dc = reinterpret_cast<HDC>(wp);
        SetTextColor(dc, p ? p->colors[reinterpret_cast<HWND>(lp)] : cText);
        SetBkColor(dc, p && p->menu ? cSheet : cBg);
        return reinterpret_cast<LRESULT>(p && p->menu ? gSheetBrush : gBgBrush);
    }
    case WM_DRAWITEM:
        drawButton(reinterpret_cast<DRAWITEMSTRUCT*>(lp));
        return TRUE;
    case WM_COMMAND:
        if (p && HIWORD(wp) == BN_CLICKED && LOWORD(wp) >= kButtonBase && LOWORD(wp) - kButtonBase < p->actions.size())
            act(p->actions[LOWORD(wp) - kButtonBase]);
        return 0;
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        if (p) paintPanel(*p, dc);
        EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

LRESULT CALLBACK flyoutProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_ACTIVATE:
        if (LOWORD(wp) == WA_INACTIVE && gSnapshot.empty()) ShowWindow(hwnd, SW_HIDE);
        return 0;
    case WM_COMMAND:  // Enter: the panel's main button
        if (LOWORD(wp) == IDOK && !gFlyoutPanel.buttons.empty()) act(gFlyoutPanel.actions[0]);
        if (LOWORD(wp) == IDCANCEL) ShowWindow(hwnd, SW_HIDE);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == gTaskbarCreated && gTaskbarCreated) {  // Explorer restarted: the icon again
        addTrayIcon();
        gIconLevel = -1;
        refresh();
        return 0;
    }
    switch (msg) {
    case kRun:
        gMainRuns.runAll();
        return 0;
    case kShow:
        showStudio();
        return 0;
    case WM_COPYDATA: {
        const auto* cd = reinterpret_cast<const COPYDATASTRUCT*>(lp);
        if (!cd || cd->dwData != kArgsCopy || cd->cbData > 64 * 1024) return FALSE;
        const std::string all(static_cast<const char*>(cd->lpData), cd->cbData);
        std::vector<std::string> args;
        for (size_t at = 0; at <= all.size();) {
            const size_t end = std::min(all.find('\n', at), all.size());
            args.push_back(all.substr(at, end - at));
            at = end + 1;
        }
        postMain([args] { handleArgs(args); });  // after the other start's SendMessage returns
        return TRUE;
    }
    case kTray:
        switch (LOWORD(lp)) {
        case NIN_SELECT:
        case NIN_KEYSELECT:
            if (gStudio && !gStudio->open() && !pairedCount(gBridge->status())) showStudio();  // nothing to pair: the window
            else if (IsWindowVisible(gFlyout)) ShowWindow(gFlyout, SW_HIDE);
            else showFlyout();
            break;
        case WM_CONTEXTMENU:
            trayMenu({GET_X_LPARAM(wp), GET_Y_LPARAM(wp)});
            break;
        }
        return 0;
    case WM_TIMER:
        if (wp == kRefreshTimer) refresh();
        if (wp == kSnapshotTimer) {
            KillTimer(hwnd, kSnapshotTimer);
            snapshot();
        }
        if (wp == kCaptureTimer) {
            KillTimer(hwnd, kCaptureTimer);
            capture();
        }
        if (wp == kRecentTimer) {  // the song file is written a few seconds after the song opens
            KillTimer(hwnd, kRecentTimer);
            std::error_code ec;
            for (const auto& e : fs::directory_iterator(fs::u8path(gRecentFolder), ec))
                if (hasExt(toUtf8(e.path().wstring()), ".togeda")) {
                    noteSong(toUtf8(e.path().wstring()));
                    break;
                }
        }
        return 0;
    case WM_COMMAND:
        switch (LOWORD(wp)) {
        case IDOK:  // Enter: the panel's main button
            if (!gWindowPanel.buttons.empty()) act(gWindowPanel.actions[0]);
            break;
        case IDCANCEL:
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
            break;
        case kNewCode: gBridge->newCode(); break;
        case kRescan: gBridge->rescan(); break;
        case kSettings: showSettings(); break;
        case kShowWindow: showWindow(); break;
        case kShowStudio: showStudio(); break;
        case kGuideItem: act(PanelAction::Help); break;
        case kExit: quitTogeda(); break;
        }
        return 0;
    case WM_SYSCOMMAND:
        if ((wp & 0xFFF0) == kSysSettings) return showSettings(), 0;
        if ((wp & 0xFFF0) == kSysExit) return quitTogeda(), 0;
        break;
    case WM_CLOSE:  // keeps running for Togeda; Exit is in the tray menu
        ShowWindow(hwnd, SW_HIDE);
        trayHint();
        return 0;
    case WM_DESTROY:
        KillTimer(hwnd, kRefreshTimer);
        Shell_NotifyIconW(NIM_DELETE, &gTrayIcon);
        gWindow = nullptr;  // postMain drops what comes in while the bridge stops
        gMainRuns.drop();
        gBridge.reset();
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

fs::path dataDir() {
    PWSTR local = nullptr;
    fs::path dir = "Togeda Bridge";
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &local))) dir = fs::path(local) / dir;
    CoTaskMemFree(local);
    return dir;
}

void registerClass(const wchar_t* name, WNDPROC proc, HBRUSH bg) {
    WNDCLASSEXW wc{};
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = proc;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.hIcon = LoadIconW(wc.hInstance, MAKEINTRESOURCEW(1));
    wc.hbrBackground = bg;
    wc.lpszClassName = name;
    RegisterClassExW(&wc);
}

}  // namespace

// The page's "Open Togeda App" button opens togeda-bridge://open
// (web/src/arrange/bridge/client.ts). Registered for this user at every
// start, so it follows the .exe when it moves.
void registerLink() {
    std::wstring exe(MAX_PATH, L'\0');
    exe.resize(GetModuleFileNameW(nullptr, exe.data(), DWORD(exe.size())));
    const std::wstring key = L"Software\\Classes\\togeda-bridge";
    const std::wstring name = L"URL:Togeda", command = L"\"" + exe + L"\" \"%1\"";
    const auto set = [](const std::wstring& k, const wchar_t* value, const std::wstring& data) {
        RegSetKeyValueW(HKEY_CURRENT_USER, k.c_str(), value, REG_SZ, data.c_str(), DWORD((data.size() + 1) * sizeof(wchar_t)));
    };
    set(key, nullptr, name);
    set(key, L"URL Protocol", L"");
    set(key + L"\\shell\\open\\command", nullptr, command);
}

// Plug-ins in their own process (core/RemoteHost.h, W2 of the Windows spec,
// Leo 2026-11-10 rec 6a): Togeda.exe started with --plugins is a helper with
// no window of its own, only the plug-ins' editors; one per plug-in, so a
// crashing plug-in stops its own card and never the window or the song.
bool runPluginsHere(HINSTANCE instance, int argc, const char* const* argv, int& rc) {
    if (argc < 2 || std::strcmp(argv[1], "--plugins") != 0) return false;
    static HWND runner = nullptr;  // runs posted functions on this thread, as postMain does for the app
    static RunQueue runs;
    WNDCLASSEXW wc{sizeof wc};
    wc.lpfnWndProc = [](HWND h, UINT msg, WPARAM wp, LPARAM lp) -> LRESULT {
        if (msg == kRun) {
            runs.runAll();
            return 0;
        }
        return DefWindowProcW(h, msg, wp, lp);
    };
    wc.hInstance = instance;
    wc.lpszClassName = L"TogedaPluginsRunner";
    RegisterClassExW(&wc);
    runner = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, instance, nullptr);
    HelperHooks hooks;
    hooks.makeHost = [](const std::string& format, const fs::path& dataDir) -> std::unique_ptr<Host> {
        if (format == "VST3") return makeVst3Host(dataDir, {});
        if (format == "CLAP") return makeClapHost(dataDir, {}, [](std::function<void()> fn) {
            runs.add(std::move(fn));
            PostMessageW(runner, kRun, 0, 0);
        });
        if (format == "Test") return makeTestHost();
        return nullptr;
    };
    hooks.post = [](std::function<void()> fn) {
        runs.add(std::move(fn));
        PostMessageW(runner, kRun, 0, 0);
    };
    hooks.runMain = [](const std::function<void(std::function<void()>)>& setQuit) {
        setQuit([] { PostQuitMessage(0); });
        MSG m;
        while (GetMessageW(&m, nullptr, 0, 0) > 0) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    };
    hooks.setting = [](const std::string& name, bool on) {
        if (name != "front") return;
        gPluginWindowsInFront = on;
        levelPluginWindows();
    };
    return runPluginHelper(argc, argv, rc, hooks);
}

int WINAPI WinMain(HINSTANCE instance, HINSTANCE, LPSTR, int) {
    // UTF-8 arguments, for the scan helper (Scan.h), which runs first.
    int argc = 0;
    LPWSTR* wargv = CommandLineToArgvW(GetCommandLineW(), &argc);
    std::vector<std::string> args;
    for (int i = 0; i < argc; ++i) args.push_back(toUtf8(wargv[i]));
    LocalFree(wargv);
    std::vector<const char*> argv;
    for (const auto& a : args) argv.push_back(a.c_str());
    OleInitialize(nullptr);  // plug-in editors (drag and drop) and the folder dialog
    if (int rc = 0; runScanHelper(argc, argv.data(), rc)) return rc;
    if (int rc = 0; runPluginsHere(instance, argc, argv.data(), rc)) return rc;

    const auto has = [&](const char* a) { return std::find(args.begin(), args.end(), a) != args.end(); };
    if (has("--uninstall")) {
        // Togeda must not be running: it's asked to quit (its window's questions come first).
        if (HWND other = FindWindowW(kClass, nullptr)) {
            PostMessageW(other, WM_COMMAND, kExit, 0);
            // Only a confirmed exit goes on: a canceled quit question, a timeout or a failed wait leaves it installed.
            bool gone = false;
            HANDLE running = OpenMutexW(SYNCHRONIZE, FALSE, L"Local\\TogedaBridge");
            if (running) {
                const DWORD r = WaitForSingleObject(running, 60000);
                if (r == WAIT_OBJECT_0 || r == WAIT_ABANDONED) {
                    gone = true;
                    ReleaseMutex(running);
                }
                CloseHandle(running);
            } else {
                gone = GetLastError() == ERROR_FILE_NOT_FOUND;  // no mutex: nothing runs
            }
            if (!gone) {
                MessageBoxW(nullptr, L"Togeda is still running, so it wasn't uninstalled.\n\nQuit Togeda, then choose Uninstall again.", L"Togeda",
                            MB_OK | MB_ICONINFORMATION);
                return 1;
            }
        }
        return uninstall();
    }
    // Opened by the page's link: the page only needs Bridge running; the
    // window comes up when the page waits for the code (refresh).
    const bool fromLink = std::any_of(args.begin(), args.end(), [](const std::string& a) { return a.rfind("togeda-bridge:", 0) == 0; });
    const bool background = has("--background") || fromLink;  // also at sign-in (Open at sign-in)

    // One bridge per user: a second start shows the first one's window. After an
    // update (--updated) the new version waits for the old one to quit.
    const bool updated = has("--updated");
    HANDLE single = CreateMutexW(nullptr, TRUE, L"Local\\TogedaBridge");
    const auto oldQuit = [&] {
        const DWORD r = WaitForSingleObject(single, 20000);
        return r == WAIT_OBJECT_0 || r == WAIT_ABANDONED;
    };
    if (GetLastError() == ERROR_ALREADY_EXISTS && !(updated && oldQuit())) {
        if (background) return 0;
        // Files to open, Google sign-in coming back, New Project: the running one does it.
        if (HWND other = FindWindowW(kClass, nullptr)) {
            DWORD pid = 0;
            GetWindowThreadProcessId(other, &pid);
            AllowSetForegroundWindow(pid);  // this start is in front; the other may take it
            if (!forwardArgs(other, args)) PostMessageW(other, kShow, 0, 0);
        }
        return 0;
    }
    // A downloaded Togeda.exe installs itself and starts from there (rec 8a): it lets go of
    // the one-bridge mutex only at that handoff, so a start that stays here keeps it throughout.
    if (installAndRestart(args, single)) return 0;

    INITCOMMONCONTROLSEX cc{sizeof cc, ICC_STANDARD_CLASSES};
    InitCommonControlsEx(&cc);
    HDC screen = GetDC(nullptr);
    gDpi = GetDeviceCaps(screen, LOGPIXELSY);
    ReleaseDC(nullptr, screen);
    // Regular weight only (Leo): sizes carry the hierarchy.
    gStatusFont = font(13);
    gCodeFont = font(30);
    gTitleFont = font(13);
    gMessageFont = font(13);
    gBigFont = font(20);
    gSmallFont = font(11);
    gHeadFont = font(10);
    gBgBrush = CreateSolidBrush(cBg);
    gSheetBrush = CreateSolidBrush(cSheet);
    if (const char* s = std::getenv("DAW_BRIDGE_SNAPSHOT_STATE"); s && std::getenv("DAW_BRIDGE_SNAPSHOT")) gSnapshot = s;
    if (std::getenv("DAW_BRIDGE_SNAPSHOT") && gSnapshot.empty()) gSnapshot = "waiting";

    registerClass(kClass, windowProc, gBgBrush);
    registerClass(kPanelClass, panelProc, nullptr);
    registerClass(kFlyoutClass, flyoutProc, gSheetBrush);
    registerClass(kSettingsClass, settingsProc, gBgBrush);
    gTaskbarCreated = RegisterWindowMessageW(L"TaskbarCreated");

    const DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    RECT r{0, 0, px(kW), px(panelHeight(14))};
    AdjustWindowRectEx(&r, style, FALSE, WS_EX_CONTROLPARENT);
    const int ww = r.right - r.left, wh = r.bottom - r.top;
    gWindow = CreateWindowExW(WS_EX_CONTROLPARENT, kClass, L"Togeda", style, (GetSystemMetrics(SM_CXSCREEN) - ww) / 2,
                              (GetSystemMetrics(SM_CYSCREEN) - wh) / 2, ww, wh, nullptr, nullptr, instance, nullptr);
    darkFrame(gWindow);
    HMENU sys = GetSystemMenu(gWindow, FALSE);
    AppendMenuW(sys, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(sys, MF_STRING, kSysSettings, L"Settings…");
    AppendMenuW(sys, MF_STRING, kSysExit, L"Exit Togeda");
    buildPanel(gWindowPanel, gWindow, false);

    RECT fr{0, 0, px(kW), px(panelHeight(14))};
    AdjustWindowRectEx(&fr, WS_POPUP | WS_BORDER, FALSE, WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_CONTROLPARENT);
    gFlyout = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_CONTROLPARENT, kFlyoutClass, L"Togeda",
                              WS_POPUP | WS_BORDER | WS_CLIPCHILDREN, 0, 0, fr.right - fr.left, fr.bottom - fr.top, nullptr,
                              nullptr, instance, nullptr);
    darkFrame(gFlyout);
    buildPanel(gFlyoutPanel, gFlyout, true);

    BridgeOptions o;
    o.dataDir = dataDir();
    if (const char* d = std::getenv("DAW_BRIDGE_DATA")) o.dataDir = d;  // test runs: their own pairings and working copy
    if (const char* port = std::getenv("DAW_BRIDGE_PORT"); port && std::atoi(port)) o.port = std::atoi(port);
    gDataDir = o.dataDir;
    if (const char* extra = std::getenv("DAW_BRIDGE_ORIGINS")) o.extraOrigins.push_back(extra);
    const bool snapshot = !gSnapshot.empty();

    // The Togeda window's page: the web build inside Togeda.exe, a newer
    // download of it, or DAW_BRIDGE_WEB_DIR for a local build.
    fs::path web;
    if (const char* dir = std::getenv("DAW_BRIDGE_WEB_DIR")) {
        web = fs::u8path(dir);
    } else if (!snapshot) {
        if (HRSRC res = FindResourceW(nullptr, MAKEINTRESOURCEW(kWebPackResource), MAKEINTRESOURCEW(10) /* RT_RCDATA */)) {
            const auto* data = static_cast<const uint8_t*>(LockResource(LoadResource(nullptr, res)));
            const fs::path bundled = data ? ensureWebUnpacked(data, SizeofResource(nullptr, res), o.dataDir / "Web") : fs::path();
            if (!bundled.empty()) {
                const char* source = std::getenv("DAW_BRIDGE_WEB_SOURCE");
                HttpGet get = [](const std::string& url, std::string& body, size_t max) {
                    std::vector<uint8_t> bytes;
                    if (!httpGet(url, bytes, max)) return false;
                    body.assign(bytes.begin(), bytes.end());
                    return true;
                };
                gWebUpdater = std::make_unique<WebUpdater>(bundled, o.dataDir / "Web", source ? source : "https://studio.togeda.app/", get, postMain);
                web = gWebUpdater->bestRoot();
            }
        }
    }
    if (!web.empty() && !snapshot) {
        const char* appPort = std::getenv("DAW_APP_PORT");
        gAppServer = std::make_unique<AppServer>(web, appPort && std::atoi(appPort) ? std::atoi(appPort) : kAppPort);
        if (gAppServer->start()) {
            o.appOrigin = gAppServer->origin();
            o.songsDir = songsDir();
            if (const char* songs = std::getenv("DAW_BRIDGE_SONGS")) o.songsDir = fs::u8path(songs);
        } else {
            gAppServer.reset();
        }
    }

    Platform p;
    p.postMain = postMain;
    p.changed = [] { refresh(); };
    p.pickFolder = pickFolder;
    p.reveal = reveal;
    p.trash = toRecycleBin;
    p.songFolder = [](const std::string& path) {
        gSongFolder = path;
        if (path.empty() || !gWindow) return;
        gRecentFolder = path;  // File › Open Recent and the Jump List, once its .togeda is written
        SetTimer(gWindow, kRecentTimer, 6000, nullptr);
    };
    p.opened = [] { showStudio(); };  // a file with no window to tell: the window opens and asks for it
    gBridge = std::make_unique<Bridge>(o, p);
    // Plug-ins in their own process, Togeda.exe started again as their helper
    // (runPluginsHere); DAW_BRIDGE_PLUGIN_PROCESS=off keeps them in this one.
    const std::string self = toUtf8(ownExe().wstring());
    gBridge->addHost(makeRemoteHost(makeVst3Host(o.dataDir, {}), self, o.dataDir));
    gBridge->addHost(makeRemoteHost(makeClapHost(o.dataDir, {}, postMain), self, o.dataDir));
    if (const char* f = std::getenv("DAW_BRIDGE_FORMATS"); f && std::strstr(f, "test"))
        gBridge->addHost(makeRemoteHost(makeTestHost(), self, o.dataDir));  // CI: the built-in Test Gain and Test Delay
    gBridge->setMidi(makeSystemMidi());
    gPluginWindowsInFront = gBridge->pluginWindowsInFront();
    setPluginHelperSetting("front", gPluginWindowsInFront);
    gBridge->start();
    const std::wstring exe = ownExe().wstring();
    if (!snapshot) {
        registerLink();
        if (gAppServer) {
            registerTypes(exe);
            if (installed()) registerInstall(exe);
            buildJumpList(exe);
        } else {
            addTrayIcon();
        }
        startWatchdog(o.dataDir);
    }
    if (Updater::enabled() && !snapshot) gUpdater = std::make_unique<Updater>();
    if (gAppServer) {
        const auto [pid, token] = gBridge->appPairing();
        Studio::Host h;
        h.checkUpdates = [] { if (gWebUpdater) gWebUpdater->checkNow(); };
        h.installUpdate = [] { postMain(installAsked); };
        h.pendingUpdate = [] {
            return gUpdater && gUpdater->ready() ? gUpdater->version() : !gWebPending.empty() ? std::string("Togeda") : std::string();
        };
        h.songFolder = [] { return gSongFolder; };
        h.openDialog = [] { postMain(openDialog); };
        h.openPath = [](const std::string& path) { postMain([path] { gPendingOpens.push_back(path); offerPendingOpens(); }); };
        h.recents = recents;
        h.closeAsked = [] { postMain(closeStudioAsked); };
        h.quitAsked = [] { postMain(quitTogeda); };
        h.closed = [] { refresh(); };
        const char* first = std::getenv("DAW_BRIDGE_STUDIO_PATH");  // tests: another page first
        gStudio = std::make_unique<Studio>(gAppServer->origin() + (first ? first : "/"), pid, token, o.dataDir / "WebView2", std::move(h));
        if (gWebUpdater) {
            gWebUpdater->onReady = webReady;
            gWebUpdater->start(web);
            gWebUpdater->serving(web);  // older downloads go
        }
    }
    if (gStudio) handleArgs(args);  // the window, files that opened the app, New Project
    refresh();
    SetTimer(gWindow, kRefreshTimer, 1000, nullptr);
    if (snapshot) SetTimer(gWindow, kSnapshotTimer, 2000, nullptr);
    if (!gStudio && (!background || snapshot)) showWindow();

    ACCEL keys[] = {{FCONTROL | FVIRTKEY, 'N', kNewCode}, {FCONTROL | FVIRTKEY, 'R', kRescan}};
    HACCEL accel = CreateAcceleratorTableW(keys, 2);
    MSG msg;
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        // The shortcuts only in this window: plug-in editors get their own keys.
        HWND root = GetAncestor(msg.hwnd, GA_ROOT);
        if (root == gWindow && TranslateAcceleratorW(gWindow, accel, &msg)) continue;
        // Tab, Space and Enter move between and press the controls.
        if ((root == gWindow || root == gFlyout || (gSettings && root == gSettings)) && IsDialogMessageW(root, &msg)) continue;
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    stopWatchdog();
    gStudio.reset();
    gWebUpdater.reset();
    gAppServer.reset();
    gUpdater.reset();
    OleUninitialize();
    return 0;
}
