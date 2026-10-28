// Togeda Bridge for Windows: the same small window as the Mac app (mac/App.mm).
// It shows the pairing code or who is connected, which plug-in formats the DAW
// lists, and a footer with the plug-in count and CPU. New code, rescan, forget
// browsers and quit are in the Bridge menu. Closing the window minimizes it:
// the DAW's plug-ins keep running until Quit.
//
// Browsers on Windows reach ws://127.0.0.1 from https pages, so there is no
// certificate step like Safari's.
#include <windows.h>
#include <commctrl.h>
#include <ole2.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shobjidl.h>

#include <algorithm>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

#include "Bridge.h"
#include "ClapHost.h"
#include "Scan.h"
#include "Updater.h"
#include "Vst3Host.h"

using namespace bridge;

namespace {

constexpr const wchar_t* kClass = L"TogedaBridgeWindow";
constexpr UINT kRun = WM_APP + 1;  // lParam: a std::function<void()>* from postMain
constexpr UINT_PTR kRefreshTimer = 1, kSnapshotTimer = 2, kCopiedTimer = 3;
enum : UINT { kNewCode = 100, kRescan, kForget, kQuit, kCopyCode, kRetry, kFormatBase = 200 };

HWND gWindow = nullptr;
std::unique_ptr<Bridge> gBridge;
std::unique_ptr<Updater> gUpdater;
std::vector<std::pair<HWND, std::string>> gFormats;  // checkbox, format
int gDpi = 96;
HWND gCopy = nullptr, gRetry = nullptr;
HFONT gStateFont, gCodeFont, gNameFont, gSmallFont, gFooterFont;

// What the window shows, from the last refresh.
struct View {
    std::wstring state, code, detail, footer;
    std::wstring skipped;  // plug-ins the scan skipped (Scan.h), with Try Again under them
    COLORREF dot = RGB(170, 170, 170);
    bool name = false;  // `code` holds the connected browser's name
} gView;

int px(int v) { return MulDiv(v, gDpi, 96); }

void fitHeight(bool skipped);

HFONT font(int size, int weight) {
    return CreateFontW(-px(size), 0, 0, 0, weight, FALSE, FALSE, FALSE, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                       CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, DEFAULT_PITCH, L"Segoe UI");
}

void postMain(std::function<void()> fn) {
    auto* heap = new std::function<void()>(std::move(fn));
    if (!gWindow || !PostMessageW(gWindow, kRun, 0, reinterpret_cast<LPARAM>(heap))) delete heap;
}

std::string host(const std::string& origin) {
    const auto p = origin.find("://");
    return p == std::string::npos ? origin : origin.substr(p + 3);
}

std::wstring wformat(const char* fmt, ...) {
    char buf[512];
    va_list args;
    va_start(args, fmt);
    std::vsnprintf(buf, sizeof buf, fmt, args);
    va_end(args);
    return toWide(buf);
}

void refresh() {
    if (!gBridge || !gWindow) return;
    // A downloaded update goes in while no audio is going through (Updater.h).
    if (gUpdater && gUpdater->ready() && !gBridge->status().playing && gUpdater->install()) {
        DestroyWindow(gWindow);
        return;
    }
    BridgeStatus st = gBridge->status();
    if (const char* fake = std::getenv("DAW_BRIDGE_SNAPSHOT_STATE"); fake && std::string(fake) == "connected") {
        BridgeStatus::Client c;
        c.origin = "https://studio.togeda.app";
        c.name = "Chrome";
        c.authed = true;
        c.tracks = 3;
        c.instances = 5;
        st.clients = {c};
    }
    int instances = 0;
    const BridgeStatus::Client* paired = nullptr;
    for (const auto& c : st.clients) {
        instances += c.instances;
        if (c.authed && !paired) paired = &c;
    }
    View v;
    if (!st.error.empty() || !st.listening) {
        v.dot = RGB(255, 59, 48);
        v.state = toWide(st.error.empty() ? "Not running" : st.error);
    } else if (paired) {
        v.dot = RGB(52, 199, 89);
        v.state = st.clients.size() > 1 ? wformat("%zu browsers connected", st.clients.size()) : L"Connected";
    } else {
        v.state = L"Waiting for the DAW";
    }
    if (paired) {
        v.name = true;
        v.code = toWide(paired->name.empty() ? "Browser" : paired->name);
        v.detail = instances ? wformat("%s\n%d plug-in%s running", host(paired->origin).c_str(), instances,
                                       instances == 1 ? "" : "s")
                             : toWide(host(paired->origin));
    } else if (st.pairingPaused) {
        // Wrong codes came in (Bridge.cpp kMaxWrongCodes): nothing pairs until a new code.
        v.name = true;
        v.code = L"Pairing paused";
        v.detail = L"Wrong codes were typed. Press Ctrl+N for a new code.";
    } else {
        v.code = toWide(st.code.size() == 6 ? st.code.substr(0, 3) + " " + st.code.substr(3) : st.code);
        v.detail = L"Enter this code in the DAW to connect.";
    }
    v.footer = wformat("%d plug-ins%s · CPU %.0f%%", st.plugins, st.scanning ? ", looking for more…" : "",
                       st.cpu);
    if (!st.skipped.empty() && !st.scanning) {
        std::string names;
        for (const auto& n : st.skipped) names += (names.empty() ? "" : ", ") + n;
        v.skipped = toWide("Skipped, crashed or didn't finish loading: " + names);
    }
    if (v.skipped.empty() != gView.skipped.empty()) fitHeight(!v.skipped.empty());
    gView = v;
    ShowWindow(gCopy, !paired && st.code.size() == 6 ? SW_SHOW : SW_HIDE);
    ShowWindow(gRetry, gView.skipped.empty() ? SW_HIDE : SW_SHOW);
    for (const auto& [box, format] : gFormats)
        SendMessageW(box, BM_SETCHECK, gBridge->formatShown(format) ? BST_CHECKED : BST_UNCHECKED, 0);
    InvalidateRect(gWindow, nullptr, TRUE);
}

// Layout, in 96-dpi pixels: status line, code, detail, format checkboxes,
// skipped plug-ins and Try Again (only when there are some), footer.
constexpr int kWidth = 300, kHeight = 224, kSkippedHeight = 76;
constexpr RECT kStateRow{0, 16, kWidth, 34}, kCode{0, 40, kWidth, 86}, kCopy{kWidth / 2 - 45, 88, kWidth / 2 + 45, 112},
    kDetail{20, 116, kWidth - 20, 152};
constexpr int kFormatsTop = 160, kFormatsHeight = 20;
constexpr RECT kSkipped{20, 188, kWidth - 20, 232}, kRetryRect{kWidth / 2 - 45, 236, kWidth / 2 + 45, 260};
constexpr RECT kFooter{0, 194, kWidth, 212};

RECT footerRect() {
    RECT r = kFooter;
    if (!gView.skipped.empty()) r.top += kSkippedHeight, r.bottom += kSkippedHeight;
    return r;
}

// The window grows by the skipped plug-ins' lines and Try Again while there are some.
void fitHeight(bool skipped) {
    RECT window, r{0, 0, px(kWidth), px(kHeight + (skipped ? kSkippedHeight : 0))};
    AdjustWindowRectEx(&r, DWORD(GetWindowLongW(gWindow, GWL_STYLE)), TRUE, 0);
    GetWindowRect(gWindow, &window);
    SetWindowPos(gWindow, nullptr, window.left, window.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
}

RECT scaled(RECT r) { return {px(r.left), px(r.top), px(r.right), px(r.bottom)}; }

void text(HDC dc, const std::wstring& s, RECT r, HFONT f, COLORREF color, UINT flags) {
    SelectObject(dc, f);
    SetTextColor(dc, color);
    DrawTextW(dc, s.c_str(), int(s.size()), &r, flags | DT_NOPREFIX);
}

void paint(HDC dc) {
    RECT client;
    GetClientRect(gWindow, &client);
    FillRect(dc, &client, GetSysColorBrush(COLOR_WINDOW));
    SetBkMode(dc, TRANSPARENT);
    const COLORREF secondary = RGB(96, 96, 100), tertiary = RGB(140, 140, 145);

    // Status line, centred: a dot and the state.
    SelectObject(dc, gStateFont);
    SIZE size{};
    GetTextExtentPoint32W(dc, gView.state.c_str(), int(gView.state.size()), &size);
    const RECT row = scaled(kStateRow);
    const int dot = px(7), gap = px(6);
    const int x = (client.right - (dot + gap + size.cx)) / 2, mid = (row.top + row.bottom) / 2;
    HBRUSH brush = CreateSolidBrush(gView.dot);
    HGDIOBJ oldBrush = SelectObject(dc, brush), oldPen = SelectObject(dc, GetStockObject(NULL_PEN));
    Ellipse(dc, x, mid - dot / 2, x + dot + 1, mid - dot / 2 + dot + 1);
    SelectObject(dc, oldBrush);
    SelectObject(dc, oldPen);
    DeleteObject(brush);
    text(dc, gView.state, {x + dot + gap, row.top, client.right, row.bottom}, gStateFont, secondary,
         DT_SINGLELINE | DT_VCENTER | DT_LEFT);

    text(dc, gView.code, scaled(kCode), gView.name ? gNameFont : gCodeFont, GetSysColor(COLOR_WINDOWTEXT),
         DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_END_ELLIPSIS);
    text(dc, gView.detail, scaled(kDetail), gSmallFont, secondary, DT_CENTER | DT_WORDBREAK);
    if (!gView.skipped.empty()) text(dc, gView.skipped, scaled(kSkipped), gSmallFont, secondary, DT_CENTER | DT_WORDBREAK);
    text(dc, gView.footer, scaled(footerRect()), gFooterFont, tertiary, DT_SINGLELINE | DT_VCENTER | DT_CENTER);
}

// Leo 2026-10-27: a button to copy the pairing code, to paste it in the DAW.
void buildCopy() {
    const RECT r = scaled(kCopy);
    gCopy = CreateWindowExW(0, L"BUTTON", L"Copy Code", WS_CHILD | WS_TABSTOP | BS_PUSHBUTTON, r.left, r.top,
                            r.right - r.left, r.bottom - r.top, gWindow, reinterpret_cast<HMENU>(UINT_PTR(kCopyCode)),
                            GetModuleHandleW(nullptr), nullptr);
    SendMessageW(gCopy, WM_SETFONT, reinterpret_cast<WPARAM>(gSmallFont), TRUE);
}

// Try Again under the skipped plug-ins: a rescan that tries them again.
void buildRetry() {
    const RECT r = scaled(kRetryRect);
    gRetry = CreateWindowExW(0, L"BUTTON", L"Try Again", WS_CHILD | WS_TABSTOP | BS_PUSHBUTTON, r.left, r.top,
                             r.right - r.left, r.bottom - r.top, gWindow, reinterpret_cast<HMENU>(UINT_PTR(kRetry)),
                             GetModuleHandleW(nullptr), nullptr);
    SendMessageW(gRetry, WM_SETFONT, reinterpret_cast<WPARAM>(gSmallFont), TRUE);
}

void copyCode() {
    const std::wstring code = toWide(gBridge->status().code);
    if (code.empty() || !OpenClipboard(gWindow)) return;
    EmptyClipboard();
    if (HGLOBAL mem = GlobalAlloc(GMEM_MOVEABLE, (code.size() + 1) * sizeof(wchar_t))) {
        std::memcpy(GlobalLock(mem), code.c_str(), (code.size() + 1) * sizeof(wchar_t));
        GlobalUnlock(mem);
        if (!SetClipboardData(CF_UNICODETEXT, mem)) GlobalFree(mem);
    }
    CloseClipboard();
    SetWindowTextW(gCopy, L"Copied");
    SetTimer(gWindow, kCopiedTimer, 1500, nullptr);
}

// Which plug-in formats the DAW lists, as a centred row of checkboxes.
void buildFormats() {
    HDC dc = GetDC(gWindow);
    SelectObject(dc, gSmallFont);
    std::vector<std::pair<std::string, int>> boxes;
    int total = 0;
    for (const auto& f : gBridge->formats()) {
        if (f == "Test") continue;
        SIZE size{};
        const std::wstring w = toWide(f);
        GetTextExtentPoint32W(dc, w.c_str(), int(w.size()), &size);
        const int width = size.cx + px(22);
        boxes.emplace_back(f, width);
        total += width + (boxes.size() > 1 ? px(12) : 0);
    }
    ReleaseDC(gWindow, dc);
    int x = (px(kWidth) - total) / 2;
    for (size_t i = 0; i < boxes.size(); ++i) {
        const auto& [format, width] = boxes[i];
        HWND box = CreateWindowExW(0, L"BUTTON", toWide(format).c_str(), WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX,
                                   x, px(kFormatsTop), width, px(kFormatsHeight), gWindow,
                                   reinterpret_cast<HMENU>(UINT_PTR(kFormatBase + i)), GetModuleHandleW(nullptr), nullptr);
        SendMessageW(box, WM_SETFONT, reinterpret_cast<WPARAM>(gSmallFont), TRUE);
        gFormats.emplace_back(box, format);
        x += width + px(12);
    }
}

// "Add Folder…" in a page's Places: the folder is picked here, never by the page.
void pickFolder(std::function<void(std::string)> done) {
    postMain([done = std::move(done)] {
        std::string picked;
        IFileOpenDialog* dialog = nullptr;
        if (SUCCEEDED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog)))) {
            DWORD options = 0;
            dialog->GetOptions(&options);
            dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
            dialog->SetTitle(L"Choose a folder of samples or stems. Browsers paired with Togeda Bridge can list and "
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

// CI: DAW_BRIDGE_SNAPSHOT=<file.bmp> saves the window and quits.
void saveSnapshot(const std::string& path) {
    RECT r;
    GetWindowRect(gWindow, &r);
    const int w = r.right - r.left, h = r.bottom - r.top;
    BITMAPINFOHEADER info{};
    info.biSize = sizeof info;
    info.biWidth = w;
    info.biHeight = h;  // bottom-up, as .bmp files store it
    info.biPlanes = 1;
    info.biBitCount = 32;
    info.biCompression = BI_RGB;
    void* bits = nullptr;
    HDC screen = GetDC(nullptr), mem = CreateCompatibleDC(screen);
    HBITMAP bmp = CreateDIBSection(screen, reinterpret_cast<BITMAPINFO*>(&info), DIB_RGB_COLORS, &bits, nullptr, 0);
    HGDIOBJ old = SelectObject(mem, bmp);
    PrintWindow(gWindow, mem, 2 /* PW_RENDERFULLCONTENT */);
    GdiFlush();
    const DWORD size = DWORD(w) * h * 4;
    BITMAPFILEHEADER file{};
    file.bfType = 0x4d42;  // "BM"
    file.bfOffBits = sizeof file + sizeof info;
    file.bfSize = file.bfOffBits + size;
    std::string data(reinterpret_cast<const char*>(&file), sizeof file);
    data.append(reinterpret_cast<const char*>(&info), sizeof info);
    data.append(static_cast<const char*>(bits), size);
    writeFile(fs::path(toWide(path)), data);
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    ReleaseDC(nullptr, screen);
}

LRESULT CALLBACK windowProc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case kRun: {
        std::unique_ptr<std::function<void()>> fn(reinterpret_cast<std::function<void()>*>(lp));
        (*fn)();
        return 0;
    }
    case WM_TIMER:
        if (wp == kRefreshTimer) refresh();
        if (wp == kCopiedTimer) {
            KillTimer(hwnd, kCopiedTimer);
            SetWindowTextW(gCopy, L"Copy Code");
        }
        if (wp == kSnapshotTimer) {
            KillTimer(hwnd, kSnapshotTimer);
            refresh();
            UpdateWindow(hwnd);
            if (const char* shot = std::getenv("DAW_BRIDGE_SNAPSHOT")) saveSnapshot(shot);
            DestroyWindow(hwnd);
        }
        return 0;
    case WM_COMMAND: {
        const UINT id = LOWORD(wp);
        if (id >= kFormatBase && id < kFormatBase + gFormats.size()) {
            const auto& [box, format] = gFormats[id - kFormatBase];
            gBridge->setFormatShown(format, SendMessageW(box, BM_GETCHECK, 0, 0) == BST_CHECKED);
        } else if (id == kCopyCode) {
            copyCode();
        } else if (id == kNewCode) {
            gBridge->newCode();
        } else if (id == kRescan || id == kRetry) {
            gBridge->rescan();
        } else if (id == kForget) {
            gBridge->forgetPairings();
        } else if (id == kQuit) {
            DestroyWindow(hwnd);
        }
        return 0;
    }
    case WM_CTLCOLORSTATIC:  // the checkboxes, on the window's background
        SetBkColor(reinterpret_cast<HDC>(wp), GetSysColor(COLOR_WINDOW));
        return reinterpret_cast<LRESULT>(GetSysColorBrush(COLOR_WINDOW));
    case WM_PAINT: {
        PAINTSTRUCT ps;
        HDC dc = BeginPaint(hwnd, &ps);
        paint(dc);
        EndPaint(hwnd, &ps);
        return 0;
    }
    case WM_ERASEBKGND:
        return 1;
    case WM_CLOSE:  // keeps running for the DAW; Quit is in the menu
        ShowWindow(hwnd, SW_MINIMIZE);
        return 0;
    case WM_DESTROY:
        KillTimer(hwnd, kRefreshTimer);
        gWindow = nullptr;  // postMain drops what comes in while the bridge stops
        gBridge.reset();
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

HMENU buildMenu() {
    HMENU bar = CreateMenu(), menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING, kNewCode, L"&New Pairing Code\tCtrl+N");
    AppendMenuW(menu, MF_STRING, kRescan, L"&Rescan Plug-ins\tCtrl+R");
    AppendMenuW(menu, MF_STRING, kForget, L"&Forget Paired Browsers");
    AppendMenuW(menu, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(menu, MF_STRING, kQuit, L"&Quit Togeda Bridge\tCtrl+Q");
    AppendMenuW(bar, MF_POPUP, reinterpret_cast<UINT_PTR>(menu), L"&Bridge");
    return bar;
}

fs::path dataDir() {
    PWSTR local = nullptr;
    fs::path dir = "Togeda Bridge";
    if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_LocalAppData, 0, nullptr, &local))) dir = fs::path(local) / dir;
    CoTaskMemFree(local);
    return dir;
}

}  // namespace

// The page's "Open Togeda Bridge" button opens togeda-bridge://open
// (web/src/arrange/bridge/client.ts). Registered for this user at every
// start, so it follows the .exe when it moves.
void registerLink() {
    std::wstring exe(MAX_PATH, L'\0');
    exe.resize(GetModuleFileNameW(nullptr, exe.data(), DWORD(exe.size())));
    const std::wstring key = L"Software\\Classes\\togeda-bridge";
    const std::wstring name = L"URL:Togeda Bridge", command = L"\"" + exe + L"\" \"%1\"";
    const auto set = [](const std::wstring& k, const wchar_t* value, const std::wstring& data) {
        RegSetKeyValueW(HKEY_CURRENT_USER, k.c_str(), value, REG_SZ, data.c_str(), DWORD((data.size() + 1) * sizeof(wchar_t)));
    };
    set(key, nullptr, name);
    set(key, L"URL Protocol", L"");
    set(key + L"\\shell\\open\\command", nullptr, command);
}

int WINAPI WinMain(HINSTANCE instance, HINSTANCE, LPSTR, int show) {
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

    // One bridge per user: a second start shows the first one's window. After an
    // update (--updated) the new version waits for the old one to quit.
    const bool updated = std::find(args.begin(), args.end(), "--updated") != args.end();
    HANDLE single = CreateMutexW(nullptr, TRUE, L"Local\\TogedaBridge");
    const auto oldQuit = [&] {
        const DWORD w = WaitForSingleObject(single, 20000);
        return w == WAIT_OBJECT_0 || w == WAIT_ABANDONED;
    };
    // Opened by the page's link: the page only needs Bridge running, not in front.
    const bool fromLink = std::any_of(args.begin(), args.end(), [](const std::string& a) { return a.rfind("togeda-bridge:", 0) == 0; });
    if (GetLastError() == ERROR_ALREADY_EXISTS && !(updated && oldQuit())) {
        if (fromLink) return 0;
        if (HWND other = FindWindowW(kClass, nullptr)) {
            ShowWindow(other, SW_RESTORE);
            SetForegroundWindow(other);
        }
        return 0;
    }

    INITCOMMONCONTROLSEX cc{sizeof cc, ICC_STANDARD_CLASSES};
    InitCommonControlsEx(&cc);
    HDC screen = GetDC(nullptr);
    gDpi = GetDeviceCaps(screen, LOGPIXELSY);
    ReleaseDC(nullptr, screen);
    gStateFont = font(12, FW_SEMIBOLD);
    gCodeFont = font(34, FW_LIGHT);
    gNameFont = font(22, FW_NORMAL);
    gSmallFont = font(11, FW_NORMAL);
    gFooterFont = font(10, FW_NORMAL);

    WNDCLASSEXW wc{};
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = windowProc;
    wc.hInstance = instance;
    wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    wc.hIcon = LoadIconW(instance, MAKEINTRESOURCEW(1));
    wc.lpszClassName = kClass;
    RegisterClassExW(&wc);
    const DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    RECT r{0, 0, px(kWidth), px(kHeight)};
    AdjustWindowRectEx(&r, style, TRUE, 0);
    const int w = r.right - r.left, h = r.bottom - r.top;
    gWindow = CreateWindowExW(0, kClass, L"Togeda Bridge", style, (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
                              (GetSystemMetrics(SM_CYSCREEN) - h) / 2, w, h, nullptr, buildMenu(), instance, nullptr);

    BridgeOptions o;
    o.dataDir = dataDir();
    if (const char* extra = std::getenv("DAW_BRIDGE_ORIGINS")) o.extraOrigins.push_back(extra);
    Platform p;
    p.postMain = postMain;
    p.changed = [] { refresh(); };
    p.pickFolder = pickFolder;
    gBridge = std::make_unique<Bridge>(o, p);
    gBridge->addHost(makeVst3Host(o.dataDir, {}));
    gBridge->addHost(makeClapHost(o.dataDir, {}, postMain));
    gBridge->setMidi(makeSystemMidi());
    buildCopy();
    buildRetry();
    buildFormats();
    gBridge->start();
    if (!std::getenv("DAW_BRIDGE_SNAPSHOT")) registerLink();
    if (Updater::enabled() && !std::getenv("DAW_BRIDGE_SNAPSHOT")) gUpdater = std::make_unique<Updater>();
    refresh();
    SetTimer(gWindow, kRefreshTimer, 1000, nullptr);
    if (std::getenv("DAW_BRIDGE_SNAPSHOT")) SetTimer(gWindow, kSnapshotTimer, 2000, nullptr);
    ShowWindow(gWindow, fromLink ? SW_SHOWMINNOACTIVE : show == SW_HIDE ? SW_SHOWNORMAL : show);

    ACCEL keys[] = {{FCONTROL | FVIRTKEY, 'N', kNewCode}, {FCONTROL | FVIRTKEY, 'R', kRescan},
                    {FCONTROL | FVIRTKEY, 'Q', kQuit}};
    HACCEL accel = CreateAcceleratorTableW(keys, 3);
    MSG msg;
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        // The shortcuts only in this window: plug-in editors get their own keys.
        if (GetAncestor(msg.hwnd, GA_ROOT) == gWindow && TranslateAcceleratorW(gWindow, accel, &msg)) continue;
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    gUpdater.reset();
    OleUninitialize();
    return 0;
}
