#include "PluginWindow.h"

#include "Util.h"

namespace bridge {

namespace {

constexpr const wchar_t* kClass = L"TogedaBridgePluginWindow";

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
    const int x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2, y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;
    HWND hwnd = CreateWindowExW(0, kClass, toWide(title).c_str(), style, x > 0 ? x : 0, y > 0 ? y : 0, w, h, nullptr,
                                nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!hwnd) return nullptr;
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(new State{std::move(events)}));
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    return hwnd;
}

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
