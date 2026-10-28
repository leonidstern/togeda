#include "PluginWindow.h"

#include <algorithm>
#include <cwchar>

#include "Util.h"

namespace bridge {

std::atomic<bool> gPluginWindowsInFront{true};

namespace {

constexpr const wchar_t* kClass = L"TogedaBridgePluginWindow";
// Where each plug-in's window was left, by title: HKCU\Software\Togeda Bridge\Plug-in Windows.
constexpr const wchar_t* kPlacesKey = L"Software\\Togeda Bridge\\Plug-in Windows";

bool savedOrigin(const std::wstring& title, POINT& p) {
    wchar_t buf[64]{};
    DWORD size = sizeof buf;
    if (RegGetValueW(HKEY_CURRENT_USER, kPlacesKey, title.c_str(), RRF_RT_REG_SZ, nullptr, buf, &size) != ERROR_SUCCESS)
        return false;
    return swscanf_s(buf, L"%ld,%ld", &p.x, &p.y) == 2;
}

void saveOrigin(HWND hwnd) {
    RECT r;
    wchar_t title[512]{};
    if (IsIconic(hwnd) || !GetWindowRect(hwnd, &r) || !GetWindowTextW(hwnd, title, 512)) return;
    wchar_t buf[64];
    swprintf_s(buf, L"%ld,%ld", r.left, r.top);
    RegSetKeyValueW(HKEY_CURRENT_USER, kPlacesKey, title, REG_SZ, buf, DWORD((wcslen(buf) + 1) * sizeof(wchar_t)));
}

BOOL CALLBACK countOpen(HWND hwnd, LPARAM lp) {
    wchar_t cls[64];
    if (IsWindowVisible(hwnd) && GetClassNameW(hwnd, cls, 64) && wcscmp(cls, kClass) == 0) ++*reinterpret_cast<int*>(lp);
    return TRUE;
}

BOOL CALLBACK level(HWND hwnd, LPARAM) {
    wchar_t cls[64];
    if (GetClassNameW(hwnd, cls, 64) && wcscmp(cls, kClass) == 0)
        SetWindowPos(hwnd, gPluginWindowsInFront ? HWND_TOPMOST : HWND_NOTOPMOST, 0, 0, 0, 0,
                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    return TRUE;
}

struct State {
    PluginWindowEvents events;
    bool resizingFromPlugin = false;
};

LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    auto* st = reinterpret_cast<State*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    switch (msg) {
    case WM_CLOSE:
        if (st) {
            auto closed = std::move(st->events.closedByUser);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DestroyWindow(hwnd);
            delete st;
            if (closed) closed();
        }
        return 0;
    case WM_EXITSIZEMOVE:
        saveOrigin(hwnd);
        return 0;
    case WM_SIZE:
        if (st && !st->resizingFromPlugin && st->events.resized && wp != SIZE_MINIMIZED)
            st->events.resized(LOWORD(lp), HIWORD(lp));
        return 0;
    case WM_ERASEBKGND:
        return 1;  // the editor paints everything
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

DWORD styleFor(bool resizable) {
    DWORD s = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    if (resizable) s |= WS_THICKFRAME | WS_MAXIMIZEBOX;
    return s;
}

}  // namespace

HWND openPluginWindow(const std::string& title, int width, int height, bool resizable, PluginWindowEvents events) {
    static const bool registered = [] {
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof wc;
        wc.lpfnWndProc = windowProc;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hIcon = LoadIconW(GetModuleHandleW(nullptr), MAKEINTRESOURCEW(1));
        wc.lpszClassName = kClass;
        return RegisterClassExW(&wc) != 0;
    }();
    if (!registered) return nullptr;
    const DWORD style = styleFor(resizable);
    RECT r{0, 0, width, height};
    AdjustWindowRectEx(&r, style, FALSE, 0);
    const int w = r.right - r.left, h = r.bottom - r.top;
    const std::wstring wtitle = toWide(title);
    POINT at{};
    MONITORINFO mi{sizeof mi};
    if (savedOrigin(wtitle, at) && MonitorFromPoint({at.x + 40, at.y + 10}, MONITOR_DEFAULTTONULL)) {
        // where it was left
    } else {
        POINT cursor{};
        GetCursorPos(&cursor);
        GetMonitorInfoW(MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY), &mi);
        const RECT& wa = mi.rcWork;
        int open = 0;
        EnumThreadWindows(GetCurrentThreadId(), countOpen, reinterpret_cast<LPARAM>(&open));
        at.x = (wa.left + wa.right - w) / 2 + 24 * open;
        at.y = (wa.top + wa.bottom - h) / 2 + 24 * open;
        at.x = std::max<long>(wa.left, std::min<long>(at.x, wa.right - w));
        at.y = std::max<long>(wa.top, std::min<long>(at.y, wa.bottom - h));
    }
    HWND hwnd = CreateWindowExW(gPluginWindowsInFront ? WS_EX_TOPMOST : 0, kClass, wtitle.c_str(), style, at.x, at.y, w, h,
                                nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!hwnd) return nullptr;
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(new State{std::move(events)}));
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    return hwnd;
}

void levelPluginWindows() { EnumThreadWindows(GetCurrentThreadId(), level, 0); }

void resizePluginWindow(HWND hwnd, int width, int height) {
    if (!hwnd) return;
    auto* st = reinterpret_cast<State*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    RECT r{0, 0, width, height};
    AdjustWindowRectEx(&r, DWORD(GetWindowLongPtrW(hwnd, GWL_STYLE)), FALSE, 0);
    if (st) st->resizingFromPlugin = true;
    SetWindowPos(hwnd, nullptr, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    if (st) st->resizingFromPlugin = false;
}

double pluginScale() {
    HDC dc = GetDC(nullptr);
    const int dpi = dc ? GetDeviceCaps(dc, LOGPIXELSX) : 96;
    if (dc) ReleaseDC(nullptr, dc);
    return dpi > 0 ? dpi / 96.0 : 1.0;
}

void focusPluginWindow(HWND hwnd) {
    if (!hwnd) return;
    if (IsIconic(hwnd)) ShowWindow(hwnd, SW_RESTORE);
    SetForegroundWindow(hwnd);
}

void closePluginWindow(HWND hwnd) {
    if (!hwnd) return;
    delete reinterpret_cast<State*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    DestroyWindow(hwnd);
}

}  // namespace bridge
