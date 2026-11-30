#include "Studio.h"

#include <dwmapi.h>
#include <objbase.h>
#include <shellapi.h>
#include <shlobj.h>
#include <shlwapi.h>
#include <shobjidl.h>
#include <windowsx.h>

#include <WebView2.h>

#include <algorithm>
#include <cstdlib>
#include <cwchar>
#include <map>
#include <memory>
#include <type_traits>

// What the page may ask (web/src/app.ts): hello, signIn, open, checkUpdates,
// installUpdate, and on Windows minimize, maximize, closeWindow, quit, fullScreen,
// openDialog, openRecent, recents and flushed; and the project tabs' tabInfo,
// tabOpen, tabSelect, tabClose, tabCloseOthers, tabCloseRight, tabReopen and
// tabMove (each tab is its own page). Songs in a folder go through
// Bridge's own socket instead (core/SongFolders.h). Answers go back through
// window.togedaApp.reply, events through window.togedaApp.event.

namespace bridge {

namespace {

constexpr const wchar_t* kStudioClass = L"TogedaStudioWindow";
constexpr const wchar_t* kKey = L"Software\\Togeda Bridge";
constexpr UINT_PTR kShotTimer = 3, kSignInTimer = 4, kMemoryTimer = 5;
constexpr int kMinW = 960, kMinH = 600;
constexpr COLORREF kBg = RGB(22, 22, 23);  // the menu row's grey (web/src/theme.css --color-well): no white flash before the page paints
constexpr int kResizeBand = 4;            // px at 96 dpi above the page: the window's top edge resizes there

// A COM pointer that releases what it holds.
template <typename T>
class Ptr {
public:
    Ptr() = default;
    Ptr(const Ptr& o) : p_(o.p_) { if (p_) p_->AddRef(); }
    Ptr& operator=(const Ptr& o) { if (this != &o) { reset(); p_ = o.p_; if (p_) p_->AddRef(); } return *this; }
    ~Ptr() { reset(); }
    void reset() { if (p_) p_->Release(); p_ = nullptr; }
    T** put() { reset(); return &p_; }
    T* get() const { return p_; }
    T* operator->() const { return p_; }
    explicit operator bool() const { return p_ != nullptr; }
    // AddRefs one it was handed (an event's sender or args).
    static Ptr keep(T* t) { Ptr r; r.p_ = t; if (t) t->AddRef(); return r; }
    template <typename U>
    Ptr<U> as(const IID& iid) const {
        Ptr<U> r;
        if (p_) p_->QueryInterface(iid, reinterpret_cast<void**>(r.put()));
        return r;
    }

private:
    T* p_ = nullptr;
};

// WebView2's callbacks are one-method COM objects: this makes one from a lambda.
template <typename I, typename... A>
class Callback final : public I {
public:
    Callback(const IID& iid, std::function<HRESULT(A...)> f) : iid_(iid), f_(std::move(f)) {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void** out) override {
        if (IsEqualIID(riid, IID_IUnknown) || IsEqualIID(riid, iid_)) {
            *out = static_cast<I*>(this);
            AddRef();
            return S_OK;
        }
        *out = nullptr;
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++ref_; }
    ULONG STDMETHODCALLTYPE Release() override {
        const ULONG r = --ref_;
        if (!r) delete this;
        return r;
    }
    HRESULT STDMETHODCALLTYPE Invoke(A... a) override { return f_ ? f_(a...) : S_OK; }

private:
    IID iid_;
    std::function<HRESULT(A...)> f_;
    ULONG ref_ = 1;
};

template <typename I, typename... A>
Ptr<I> callback(const IID& iid, HRESULT (STDMETHODCALLTYPE I::*)(A...), std::type_identity_t<std::function<HRESULT(A...)>> f) {
    Ptr<I> p;
    *p.put() = new Callback<I, A...>(iid, std::move(f));
    return p;
}
#define TB_CALLBACK(I, ...) callback(IID_##I, &I::Invoke, __VA_ARGS__)

std::wstring w(const std::string& s) { return toWide(s); }

std::string take(LPWSTR s) {  // a string WebView2 handed over (CoTaskMemFree)
    std::string out = s ? toUtf8(s) : std::string();
    CoTaskMemFree(s);
    return out;
}

bool outsideScheme(const std::string& u) {
    return u.rfind("http://", 0) == 0 || u.rfind("https://", 0) == 0 || u.rfind("mailto:", 0) == 0;
}

void openOutside(const std::string& u) {
    if (outsideScheme(u)) ShellExecuteW(nullptr, L"open", w(u).c_str(), nullptr, nullptr, SW_SHOWNORMAL);
}

int dpiOf(HWND h) {
    const UINT d = GetDpiForWindow(h);
    return d ? int(d) : 96;
}

// The window's place, kept per screen setup (the screens' places and sizes), as the Mac app does.
std::wstring placementName() {
    std::wstring key = L"Window";
    EnumDisplayMonitors(nullptr, nullptr, [](HMONITOR, HDC, LPRECT r, LPARAM p) -> BOOL {
        auto* k = reinterpret_cast<std::wstring*>(p);
        *k += L" " + std::to_wstring(r->left) + L"," + std::to_wstring(r->top) + L"," + std::to_wstring(r->right - r->left) + L"x" +
              std::to_wstring(r->bottom - r->top);
        return TRUE;
    }, reinterpret_cast<LPARAM>(&key));
    return key;
}

}  // namespace

namespace {

// One project tab (Leo 2026-11-30, "tabs like in figma for projects"): its
// own page in its own WebView2, so a project in a tab is exactly the window
// before tabs. Only the front tab shows; asleep tabs have no page.
struct Tab {
    std::string id, url, name, project, color;
    bool playing = false, changed = false;
    unsigned long long used = 0;  // the last time it came to the front (a count, newest highest)
    Ptr<ICoreWebView2Controller> controller;
    Ptr<ICoreWebView2> web;
    bool creating = false;  // its WebView2 is on the way
    bool loaded = false;    // its page loaded once
    std::string lastUrl;
    std::wstring recoveredScript;  // the one-load "the page stopped" flag (sessionStorage), its id
};
using TabPtr = std::shared_ptr<Tab>;
using TabRef = std::weak_ptr<Tab>;

constexpr size_t kWarmTabs = 2;    // tabs behind that keep their page and plug-ins (as the Mac's)
constexpr size_t kClosedKept = 20;  // Reopen Closed Tab goes back this far
constexpr UINT kMemoryCheckMs = 15000;

// A one-shot timer on the thread, with no window (so it still fires while the window goes).
void after(UINT ms, std::function<void()> f) {
    static std::map<UINT_PTR, std::function<void()>> jobs;
    const UINT_PTR id = SetTimer(nullptr, 0, ms, [](HWND, UINT, UINT_PTR tid, DWORD) {
        KillTimer(nullptr, tid);
        auto it = jobs.find(tid);
        if (it == jobs.end()) return;
        auto job = std::move(it->second);
        jobs.erase(it);
        if (job) job();
    });
    if (id) jobs[id] = std::move(f);
}

std::string regString(const wchar_t* name) {
    DWORD size = 0;
    if (RegGetValueW(HKEY_CURRENT_USER, kKey, name, RRF_RT_REG_SZ, nullptr, nullptr, &size) != ERROR_SUCCESS || size < sizeof(wchar_t)) return {};
    std::wstring v(size / sizeof(wchar_t), L'\0');
    if (RegGetValueW(HKEY_CURRENT_USER, kKey, name, RRF_RT_REG_SZ, nullptr, v.data(), &size) != ERROR_SUCCESS) return {};
    v.resize(wcsnlen(v.c_str(), v.size()));
    return toUtf8(v);
}

void regSetString(const wchar_t* name, const std::string& value) {
    const std::wstring v = w(value);
    RegSetKeyValueW(HKEY_CURRENT_USER, kKey, name, REG_SZ, v.c_str(), DWORD((v.size() + 1) * sizeof(wchar_t)));
}

}  // namespace

struct Studio::Impl {
    Studio& self;
    std::string url, origin, pairingId, token;
    fs::path userData;
    Host host;
    HWND hwnd = nullptr;
    Ptr<ICoreWebView2Environment> env;
    bool envStarting = false;
    std::vector<TabPtr> tabs;
    TabPtr front;
    std::vector<nlohmann::json> closedTabs;  // {url, name, project}, newest last
    unsigned long long useClock = 0;
    int nextTabId = 1;
    bool keepTabs = true;  // tests and screenshots start with one tab and leave the person's tabs alone
    HANDLE lowMemory = nullptr;
    bool fullScreen = false;
    WINDOWPLACEMENT beforeFull{sizeof(WINDOWPLACEMENT)};
    LONG_PTR beforeStyle = 0;
    // Waiting for the pages.
    int nextFlush = 1;
    std::map<int, std::function<void()>> flushes;
    long long signInId = 0;
    TabRef signInTab;
    bool closing = false;
    bool startMax = false;  // the kept place was maximized
    std::vector<std::string> commands;  // menu commands for the front page, until it has loaded
    std::pair<std::string, std::string> pendingOpen;  // Open in Togeda before the window was made: {address, project}

    Impl(Studio& s) : self(s) {}

    void build();
    void startEnvironment();
    void configure(const TabPtr& tab);
    void layout();
    void run(Tab* tab, const std::string& js, std::function<void(const std::string& result)> done = nullptr) {
        if (!tab || !tab->web) {
            if (done) done("");
            return;
        }
        tab->web->ExecuteScript(w(js).c_str(), TB_CALLBACK(ICoreWebView2ExecuteScriptCompletedHandler,
                                                           [done](HRESULT hr, LPCWSTR result) -> HRESULT {
                                                               if (done) done(SUCCEEDED(hr) && result ? toUtf8(result) : std::string());
                                                               return S_OK;
                                                           }).get());
    }
    void reply(Tab* tab, const nlohmann::json& r) { run(tab, "window.togedaApp&&window.togedaApp.reply(" + r.dump() + ")"); }
    void event(Tab* tab, const nlohmann::json& e) { run(tab, "window.togedaApp&&window.togedaApp.event(" + e.dump() + ")"); }
    void eventAll(const nlohmann::json& e) {
        for (const auto& t : tabs) event(t.get(), e);
    }
    void message(const TabPtr& from, const nlohmann::json& msg);
    void windowState() {
        eventAll({{"t", "window"}, {"maximized", hwnd && IsZoomed(hwnd) != 0}, {"fullScreen", fullScreen}});
    }
    void setFullScreen(bool on);
    void savePlacement();
    void restorePlacement();
    void flushDone(int n) {
        const auto it = flushes.find(n);
        if (it == flushes.end()) return;
        auto f = std::move(it->second);
        flushes.erase(it);
        if (f) f();
    }
    // One page's edits on disk, then done (at most 3 s: a page that hangs mustn't hold anything up).
    void flushOf(Tab* tab, std::function<void()> done);
    // What closing one page would stop ("An export", "Playback"); [] when nothing, or after 2 s.
    void busyOf(Tab* tab, std::function<void(std::vector<std::string>)> done);

    // Tabs.
    TabPtr tabOf(ICoreWebView2* web) const {
        for (const auto& t : tabs)
            if (t->web.get() == web) return t;
        return nullptr;
    }
    TabPtr tabWithId(const nlohmann::json& id) const {
        if (!id.is_string()) return nullptr;
        for (const auto& t : tabs)
            if (t->id == id.get<std::string>()) return t;
        return nullptr;
    }
    TabPtr newTab(const std::string& at) {
        auto t = std::make_shared<Tab>();
        t->id = "tab" + std::to_string(nextTabId++);
        t->url = at;
        return t;
    }
    bool ours(const std::string& u) const { return u == origin || u.rfind(origin + "/", 0) == 0; }
    void wake(const TabPtr& tab);
    void bringToFront(const TabPtr& tab);
    void sleepTabsKeeping(size_t keep);
    void drop(Tab* tab);
    void tabsChanged();
    void openTab(const std::string& at, const std::string& project);
    void closeTab(const TabPtr& tab);
    void removeTab(const TabPtr& tab);
    void reopenClosedTab();
    void tabMessage(const std::string& t, const nlohmann::json& msg, const TabPtr& me);
    void checkMemory();

    void download(ICoreWebView2DownloadStartingEventArgs* args);
    void shot();
    static LRESULT CALLBACK proc(HWND h, UINT msg, WPARAM wp, LPARAM lp);
    LRESULT handle(UINT msg, WPARAM wp, LPARAM lp);
};

Studio::Studio(std::string url, std::string pairingId, std::string token, fs::path userData, Host host) : impl_(std::make_unique<Impl>(*this)) {
    impl_->url = std::move(url);
    const size_t slash = impl_->url.find('/', impl_->url.find("://") + 3);
    impl_->origin = impl_->url.substr(0, slash);
    impl_->pairingId = std::move(pairingId);
    impl_->token = std::move(token);
    impl_->userData = std::move(userData);
    impl_->host = std::move(host);
    impl_->keepTabs = !std::getenv("DAW_BRIDGE_STUDIO_PATH") && !std::getenv("DAW_BRIDGE_STUDIO_SHOT");
}

Studio::~Studio() {
    for (const auto& t : impl_->tabs)
        if (t->controller) t->controller->Close();
    if (impl_->lowMemory) CloseHandle(impl_->lowMemory);
    if (hwnd_) DestroyWindow(hwnd_);
}

bool Studio::open() const { return hwnd_ && IsWindowVisible(hwnd_); }

void Studio::show() {
    if (!hwnd_) impl_->build();
    if (!hwnd_) return;
    if (!IsWindowVisible(hwnd_)) {
        ShowWindow(hwnd_, impl_->startMax ? SW_SHOWMAXIMIZED : SW_SHOW);
        impl_->startMax = false;
    } else if (IsIconic(hwnd_)) {
        ShowWindow(hwnd_, SW_RESTORE);
    }
    SetForegroundWindow(hwnd_);
    if (impl_->front && impl_->front->controller) impl_->front->controller->MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
}

void Studio::reloadPage() {
    for (const auto& t : impl_->tabs)
        if (t->web) t->web->Reload();
}

void Studio::openPage(const std::string& path) {
    // Its tab if it has one, else a new tab right of the front one; the other tabs keep their projects.
    const std::string to = impl_->origin + path, project = path.rfind("/p/", 0) == 0 ? path.substr(3) : std::string();
    if (!hwnd_) {  // not built yet: the window opens it once its tabs are back
        impl_->pendingOpen = {to, project};
        return;
    }
    impl_->openTab(to, project);
}

void Studio::updateReady(const std::string& version) { impl_->eventAll({{"t", "updateReady"}, {"version", version}}); }

void Studio::command(const std::string& id) {
    if (!impl_->front || !impl_->front->loaded) return impl_->commands.push_back(id);
    impl_->run(impl_->front.get(), "window.togedaApp&&window.togedaApp.command(" + nlohmann::json(id).dump() + ")");
}

void Studio::recentsChanged() {
    if (impl_->host.recents) impl_->eventAll({{"t", "recents"}, {"list", impl_->host.recents()}});
}

void Studio::Impl::flushOf(Tab* tab, std::function<void()> done) {
    if (!tab || !tab->web) return done();
    const int n = nextFlush++;
    flushes[n] = std::move(done);
    run(tab, "(async()=>{try{if(window.togedaApp)await window.togedaApp.flush()}catch(e){}"
             "window.chrome.webview.postMessage({t:'flushed',n:" +
                 std::to_string(n) + "})})()");
    after(3000, [this, n] { flushDone(n); });
}

void Studio::Impl::busyOf(Tab* tab, std::function<void(std::vector<std::string>)> done) {
    if (!tab || !tab->web) return done({});
    // Whichever comes first, the page's answer or 2 s, answers; the other is ignored.
    auto once = std::make_shared<std::function<void(std::vector<std::string>)>>(std::move(done));
    auto answer = [once](std::vector<std::string> list) {
        if (!*once) return;
        auto f = std::move(*once);
        *once = nullptr;
        f(std::move(list));
    };
    after(2000, [answer] { answer({}); });
    run(tab, "JSON.stringify(window.togedaApp&&window.togedaApp.busy?window.togedaApp.busy():[])", [answer](const std::string& r) {
        std::vector<std::string> list;
        // ExecuteScript answers JSON: here a JSON string holding the JSON list.
        const auto outer = nlohmann::json::parse(r, nullptr, false);
        const auto inner = outer.is_string() ? nlohmann::json::parse(outer.get<std::string>(), nullptr, false) : nlohmann::json();
        if (inner.is_array())
            for (const auto& x : inner)
                if (x.is_string()) list.push_back(x.get<std::string>());
        answer(std::move(list));
    });
}

void Studio::flushThen(std::function<void()> done) {
    std::vector<Tab*> pages;
    for (const auto& t : impl_->tabs)
        if (t->web) pages.push_back(t.get());
    if (pages.empty()) return done();
    auto left = std::make_shared<size_t>(pages.size());
    auto all = std::make_shared<std::function<void()>>(std::move(done));
    for (Tab* t : pages)
        impl_->flushOf(t, [left, all] {
            if (--*left == 0 && *all) (*all)();
        });
}

void Studio::busyThen(std::function<void(std::vector<std::string>)> done) {
    std::vector<Tab*> pages;
    for (const auto& t : impl_->tabs)
        if (t->web) pages.push_back(t.get());
    if (pages.empty()) return done({});
    struct Merge {
        size_t left;
        std::vector<std::string> list;
        std::function<void(std::vector<std::string>)> done;
    };
    auto m = std::make_shared<Merge>(Merge{pages.size(), {}, std::move(done)});
    for (Tab* t : pages)
        impl_->busyOf(t, [m](std::vector<std::string> list) {
            for (auto& x : list)
                if (std::find(m->list.begin(), m->list.end(), x) == m->list.end()) m->list.push_back(std::move(x));
            if (--m->left == 0) m->done(std::move(m->list));
        });
}

void Studio::signInReturned(const std::string& u) {
    if (!impl_->signInId) return;
    if (auto t = impl_->signInTab.lock()) impl_->reply(t.get(), {{"id", impl_->signInId}, {"url", u}});
    impl_->signInId = 0;
    KillTimer(hwnd_, kSignInTimer);
    show();
}

void Studio::closeNow() {
    if (!hwnd_) return;
    impl_->savePlacement();
    impl_->tabsChanged();  // the tabs as they are, for the next time the window opens
    impl_->closing = true;
    if (impl_->signInId)
        if (auto t = impl_->signInTab.lock()) impl_->reply(t.get(), {{"id", impl_->signInId}, {"error", "canceled"}});
    impl_->signInId = 0;
    // Nothing plays on with the window gone: the pages and their engines go with it.
    for (const auto& t : impl_->tabs) impl_->drop(t.get());
    impl_->tabs.clear();
    impl_->front.reset();
    impl_->commands.clear();
    DestroyWindow(hwnd_);
}

// ---------- Tabs ----------
//
// The page draws the tab row (web/src/tabBar.ts, in the menu row) from the
// list the app sends every page ("tabs", with `me`); what a tab shows comes
// from its page ("tabInfo"). The front tab and the kWarmTabs used last keep
// their page and plug-ins; older ones fall asleep (their WebView2 closes, so
// their plug-ins and memory go) and open again from their address when
// clicked. As the Mac window (mac/Studio.mm).

void Studio::Impl::wake(const TabPtr& tab) {
    if (!tab || tab->controller || tab->creating || !env || !hwnd) return;
    tab->creating = true;
    TabRef ref = tab;
    const HRESULT started = env->CreateCoreWebView2Controller(
        hwnd, TB_CALLBACK(ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
                          [this, ref](HRESULT r, ICoreWebView2Controller* c) -> HRESULT {
                              auto t = ref.lock();
                              // Closed, or put to sleep, while it was on the way.
                              if (!t || !t->creating || !hwnd) {
                                  if (c) c->Close();
                                  return S_OK;
                              }
                              t->creating = false;
                              if (FAILED(r) || !c) {
                                  if (t == front) self.failure_ = "WebView2 didn't open a page (" + std::to_string(unsigned(r)) + ").";
                                  return S_OK;
                              }
                              t->controller = Ptr<ICoreWebView2Controller>::keep(c);
                              t->controller->get_CoreWebView2(t->web.put());
                              configure(t);
                              return S_OK;
                          })
                  .get());
    if (FAILED(started)) {
        tab->creating = false;
        if (tab == front) self.failure_ = "WebView2 didn't open a page (" + std::to_string(unsigned(started)) + ").";
    }
}

// The tab comes to the front: its page in the window (woken if asleep), the one before behind it.
void Studio::Impl::bringToFront(const TabPtr& tab) {
    if (!tab) return;
    tab->used = ++useClock;
    tab->changed = false;
    tab->color.clear();
    const TabPtr was = front;
    front = tab;
    wake(tab);
    if (tab->controller) {
        tab->controller->put_IsVisible(TRUE);
        if (hwnd && GetForegroundWindow() == hwnd) tab->controller->MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    }
    if (was && was != tab && was->controller) was->controller->put_IsVisible(FALSE);
    if (hwnd) SetWindowTextW(hwnd, w(tab->name.empty() ? "Togeda" : tab->name + " - Togeda").c_str());
    tabsChanged();
    sleepTabsKeeping(kWarmTabs);
}

// Tabs behind beyond the `keep` used last fall asleep, oldest first; one that's exporting, recording or has an agent
// working (the page's busy list) stays awake.
void Studio::Impl::sleepTabsKeeping(size_t keep) {
    std::vector<TabPtr> behind;
    for (const auto& t : tabs)
        if (t != front && (t->controller || t->creating)) behind.push_back(t);
    std::sort(behind.begin(), behind.end(), [](const TabPtr& a, const TabPtr& b) { return a->used > b->used; });
    for (size_t i = keep; i < behind.size(); i++) {
        TabRef ref = behind[i];
        busyOf(behind[i].get(), [this, ref](std::vector<std::string> busy) {
            auto t = ref.lock();
            if (!t || !busy.empty()) return;
            flushOf(t.get(), [this, ref] {
                auto t2 = ref.lock();
                if (!t2 || t2 == front || !(t2->controller || t2->creating)) return;
                drop(t2.get());
                tabsChanged();
            });
        });
    }
}

// A page goes (its tab closed or asleep): its WebView2, its process.
void Studio::Impl::drop(Tab* tab) {
    if (!tab) return;
    if (tab->controller) tab->controller->Close();
    tab->controller.reset();
    tab->web.reset();
    tab->creating = false;
    tab->loaded = false;
    tab->recoveredScript.clear();
}

// The list, to every page, and kept for the next time the window opens.
void Studio::Impl::tabsChanged() {
    nlohmann::json list = nlohmann::json::array(), keep = nlohmann::json::array();
    int frontAt = 0;
    for (size_t i = 0; i < tabs.size(); i++) {
        const Tab& t = *tabs[i];
        list.push_back({{"id", t.id}, {"name", t.name}, {"project", t.project}, {"front", tabs[i] == front},
                        {"asleep", !t.controller && !t.creating}, {"playing", t.playing}, {"changed", t.changed}, {"color", t.color}});
        keep.push_back({{"url", t.url}, {"name", t.name}, {"project", t.project}});
        if (tabs[i] == front) frontAt = int(i);
    }
    for (const auto& t : tabs) event(t.get(), {{"t", "tabs"}, {"me", t->id}, {"tabs", list}});
    if (!keepTabs || tabs.empty()) return;
    regSetString(L"Tabs", keep.dump());
    const DWORD f = DWORD(frontAt);
    RegSetKeyValueW(HKEY_CURRENT_USER, kKey, L"Front Tab", REG_DWORD, &f, sizeof f);
}

// A project to open: its tab if it has one, else a new tab right of the front one.
void Studio::Impl::openTab(const std::string& at, const std::string& project) {
    if (!project.empty())
        for (const auto& t : tabs)
            if (t->project == project) return bringToFront(t);
    if (!ours(at)) return;
    auto t = newTab(at);
    t->project = project;
    auto it = front ? std::find(tabs.begin(), tabs.end(), front) : tabs.end();
    tabs.insert(it == tabs.end() ? tabs.end() : it + 1, t);
    bringToFront(t);
}

// Close Tab: edits on disk first; anything it would stop (an export, a take) is asked about.
void Studio::Impl::closeTab(const TabPtr& tab) {
    if (!tab) return;
    // The last tab is the window: its ✕ (the app asks, and decides whether Togeda keeps running; rec 3a).
    if (tabs.size() == 1) {
        if (hwnd) PostMessageW(hwnd, WM_CLOSE, 0, 0);
        return;
    }
    TabRef ref = tab;
    auto go = [this, ref] {
        auto t = ref.lock();
        if (!t) return;
        flushOf(t.get(), [this, ref] {
            if (auto t2 = ref.lock()) removeTab(t2);
        });
    };
    if (!tab->web) return go();
    busyOf(tab.get(), [this, ref, go](std::vector<std::string> busy) {
        auto t = ref.lock();
        if (!t) return;
        if (busy.empty() || !host.confirmCloseTab) return go();
        // Asked outside WebView2's callback, as the save dialog is.
        after(0, [this, ref, go, busy] {
            auto t2 = ref.lock();
            if (t2 && host.confirmCloseTab(busy, t2->name)) go();
        });
    });
}

void Studio::Impl::removeTab(const TabPtr& tab) {
    const auto it = std::find(tabs.begin(), tabs.end(), tab);
    if (it == tabs.end()) return;
    closedTabs.push_back({{"url", tab->url}, {"name", tab->name}, {"project", tab->project}});
    if (closedTabs.size() > kClosedKept) closedTabs.erase(closedTabs.begin());
    drop(tab.get());
    tabs.erase(it);
    if (tabs.empty()) {
        front.reset();
        if (hwnd) PostMessageW(hwnd, WM_CLOSE, 0, 0);
        return;
    }
    if (tab == front) {
        TabPtr next;
        for (const auto& x : tabs)
            if (!next || x->used > next->used) next = x;
        front.reset();
        bringToFront(next);
    } else {
        tabsChanged();
    }
}

void Studio::Impl::reopenClosedTab() {
    if (closedTabs.empty()) return;
    const nlohmann::json last = closedTabs.back();
    closedTabs.pop_back();
    const std::string at = last.value("url", std::string()), name = last.value("name", std::string());
    openTab(at, last.value("project", std::string()));
    for (const auto& t : tabs)
        if (t->url == at && t->name.empty()) t->name = name;
    tabsChanged();
}

// What a page asks about tabs (web/src/app.ts tabs).
void Studio::Impl::tabMessage(const std::string& t, const nlohmann::json& msg, const TabPtr& me) {
    const auto text = [&](const char* k) { return msg.contains(k) && msg[k].is_string() ? msg[k].get<std::string>() : std::string(); };
    if (t == "tabInfo") {
        bool dirty = false;
        const std::string at = text("url");
        if (!at.empty() && ours(at) && at != me->url) me->url = at, dirty = true;
        if (msg.contains("name") && msg["name"].is_string() && text("name") != me->name) me->name = text("name"), dirty = true;
        if (msg.contains("project") && msg["project"].is_string() && text("project") != me->project) me->project = text("project"), dirty = true;
        const bool playing = msg.contains("playing") && msg["playing"].is_boolean() && msg["playing"].get<bool>();
        if (playing != me->playing) me->playing = playing, dirty = true;
        // Someone else's edit (a collaborator, an agent) came in while the tab was behind: its dot, in their color.
        if (me != front && !text("changed").empty() && !me->changed) me->changed = true, me->color = text("changed"), dirty = true;
        if (me == front && hwnd) SetWindowTextW(hwnd, w(me->name.empty() ? "Togeda" : me->name + " - Togeda").c_str());
        if (dirty) tabsChanged();
        return;
    }
    if (t == "tabOpen") {
        if (!text("url").empty()) openTab(text("url"), text("project"));
        return;
    }
    if (t == "tabReopen") return reopenClosedTab();
    const TabPtr tab = tabWithId(msg.contains("tab") ? msg["tab"] : nlohmann::json());
    if (!tab) return;
    if (t == "tabSelect") {
        bringToFront(tab);
    } else if (t == "tabClose") {
        closeTab(tab);
    } else if (t == "tabCloseOthers" || t == "tabCloseRight") {
        const bool right = t == "tabCloseRight";
        const size_t at = size_t(std::find(tabs.begin(), tabs.end(), tab) - tabs.begin());
        std::vector<TabPtr> go;
        for (size_t i = 0; i < tabs.size(); i++)
            if (tabs[i] != tab && (!right || i > at)) go.push_back(tabs[i]);
        if (!right) bringToFront(tab);
        for (const auto& x : go) closeTab(x);
    } else if (t == "tabMove" && msg.contains("to") && msg["to"].is_number_integer()) {
        const long long to = std::clamp<long long>(msg["to"].get<long long>(), 0, (long long)tabs.size() - 1);
        tabs.erase(std::find(tabs.begin(), tabs.end(), tab));
        tabs.insert(tabs.begin() + to, tab);
        tabsChanged();
    }
}

// Windows short of memory: the tabs behind fall asleep, all but the one used last.
void Studio::Impl::checkMemory() {
    if (!lowMemory) lowMemory = CreateMemoryResourceNotification(LowMemoryResourceNotification);
    BOOL low = FALSE;
    if (lowMemory && QueryMemoryResourceNotification(lowMemory, &low) && low) sleepTabsKeeping(1);
}

// ---------- The window ----------

void Studio::Impl::build() {
    static const bool registered = [] {
        WNDCLASSEXW wc{sizeof wc};
        wc.lpfnWndProc = proc;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.hIcon = LoadIconW(wc.hInstance, MAKEINTRESOURCEW(1));
        wc.hbrBackground = CreateSolidBrush(kBg);
        wc.lpszClassName = kStudioClass;
        return RegisterClassExW(&wc) != 0;
    }();
    (void)registered;
    // Sharp at every screen's scale: this window is per-monitor aware, while
    // the rest of the app (plug-in editors) stays system aware.
    const DPI_AWARENESS_CONTEXT was = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    hwnd = CreateWindowExW(WS_EX_APPWINDOW, kStudioClass, L"Togeda", WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT,
                           1440, 900, nullptr, nullptr, GetModuleHandleW(nullptr), this);
    if (was) SetThreadDpiAwarenessContext(was);
    self.hwnd_ = hwnd;
    if (!hwnd) return;
    const BOOL dark = TRUE;
    DwmSetWindowAttribute(hwnd, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
    // The shadow and Windows 11's corners stay with the title bar gone.
    const MARGINS m{0, 0, 1, 0};
    DwmExtendFrameIntoClientArea(hwnd, &m);
    // Recalculates the frame without the title bar (WM_NCCALCSIZE).
    SetWindowPos(hwnd, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    restorePlacement();
    // The tabs open last time, the one in front awake and the rest asleep until clicked; tests start with one tab.
    tabs.clear();
    front.reset();
    const auto saved = keepTabs ? nlohmann::json::parse(regString(L"Tabs"), nullptr, false) : nlohmann::json();
    if (saved.is_array())
        for (const auto& x : saved) {
            if (!x.is_object() || !x.contains("url") || !x["url"].is_string() || !ours(x["url"].get<std::string>())) continue;
            auto t = newTab(x["url"].get<std::string>());
            t->name = x.value("name", std::string());
            t->project = x.value("project", std::string());
            tabs.push_back(t);
        }
    if (tabs.empty()) tabs.push_back(newTab(url));
    DWORD frontAt = 0, n = sizeof frontAt;
    if (!saved.is_array() || RegGetValueW(HKEY_CURRENT_USER, kKey, L"Front Tab", RRF_RT_REG_DWORD, nullptr, &frontAt, &n) != ERROR_SUCCESS ||
        frontAt >= tabs.size())
        frontAt = 0;
    front = tabs[frontAt];
    front->used = ++useClock;
    if (!pendingOpen.first.empty()) openTab(pendingOpen.first, pendingOpen.second);
    pendingOpen = {};
    startEnvironment();
    SetTimer(hwnd, kMemoryTimer, kMemoryCheckMs, nullptr);
}

void Studio::Impl::restorePlacement() {
    WINDOWPLACEMENT wp{};
    DWORD size = sizeof wp;
    if (RegGetValueW(HKEY_CURRENT_USER, kKey, placementName().c_str(), RRF_RT_REG_BINARY, nullptr, &wp, &size) == ERROR_SUCCESS &&
        size == sizeof wp && wp.length == sizeof wp) {
        // Placed while hidden; show() shows it, maximized if it was.
        wp.showCmd = SW_HIDE;
        SetWindowPlacement(hwnd, &wp);
        DWORD wasMax = 0, n = sizeof wasMax;
        startMax = RegGetValueW(HKEY_CURRENT_USER, kKey, (placementName() + L" Max").c_str(), RRF_RT_REG_DWORD, nullptr, &wasMax, &n) ==
                       ERROR_SUCCESS &&
                   wasMax;
        return;
    }
    // First time: centered, 1440×900 or what fits.
    MONITORINFO mi{sizeof mi};
    GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mi);
    const RECT& wa = mi.rcWork;
    const int dpi = dpiOf(hwnd);
    const int ww = std::min<int>(MulDiv(1440, dpi, 96), wa.right - wa.left), wh = std::min<int>(MulDiv(900, dpi, 96), wa.bottom - wa.top);
    SetWindowPos(hwnd, nullptr, wa.left + (wa.right - wa.left - ww) / 2, wa.top + (wa.bottom - wa.top - wh) / 2, ww, wh,
                 SWP_NOZORDER | SWP_NOACTIVATE);
}

void Studio::Impl::savePlacement() {
    if (!hwnd || fullScreen) return;
    WINDOWPLACEMENT wp{sizeof wp};
    if (!GetWindowPlacement(hwnd, &wp)) return;
    RegSetKeyValueW(HKEY_CURRENT_USER, kKey, placementName().c_str(), REG_BINARY, &wp, sizeof wp);
    const DWORD max = IsZoomed(hwnd) ? 1 : 0;
    RegSetKeyValueW(HKEY_CURRENT_USER, kKey, (placementName() + L" Max").c_str(), REG_DWORD, &max, sizeof max);
}

void Studio::Impl::setFullScreen(bool on) {
    if (on == fullScreen || !hwnd) return;
    if (on) {
        GetWindowPlacement(hwnd, &beforeFull);
        beforeStyle = GetWindowLongPtrW(hwnd, GWL_STYLE);
        MONITORINFO mi{sizeof mi};
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mi);
        fullScreen = true;
        SetWindowLongPtrW(hwnd, GWL_STYLE, (beforeStyle & ~WS_OVERLAPPEDWINDOW) | WS_POPUP);
        SetWindowPos(hwnd, HWND_TOP, mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right - mi.rcMonitor.left,
                     mi.rcMonitor.bottom - mi.rcMonitor.top, SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
    } else {
        fullScreen = false;
        SetWindowLongPtrW(hwnd, GWL_STYLE, beforeStyle);
        SetWindowPlacement(hwnd, &beforeFull);
        SetWindowPos(hwnd, nullptr, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER);
    }
    for (const auto& t : tabs) run(t.get(), std::string("document.documentElement.classList.toggle('full-screen',") + (on ? "true" : "false") + ")");
    windowState();
}

// Every page takes the window's size (the ones behind too, so switching tabs shows no resize).
void Studio::Impl::layout() {
    if (!hwnd) return;
    RECT r;
    GetClientRect(hwnd, &r);
    // The page would take the mouse at the top edge too: a thin band above it stays the window's (WM_NCHITTEST).
    if (!IsZoomed(hwnd) && !fullScreen) r.top += MulDiv(kResizeBand, dpiOf(hwnd), 96);
    for (const auto& t : tabs)
        if (t->controller) t->controller->put_Bounds(r);
}

LRESULT CALLBACK Studio::Impl::proc(HWND h, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_NCCREATE) {
        auto* cs = reinterpret_cast<CREATESTRUCTW*>(lp);
        SetWindowLongPtrW(h, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(cs->lpCreateParams));
        reinterpret_cast<Impl*>(cs->lpCreateParams)->hwnd = h;
    }
    auto* i = reinterpret_cast<Impl*>(GetWindowLongPtrW(h, GWLP_USERDATA));
    return i ? i->handle(msg, wp, lp) : DefWindowProcW(h, msg, wp, lp);
}

LRESULT Studio::Impl::handle(UINT msg, WPARAM wp, LPARAM lp) {
    switch (msg) {
    case WM_NCCALCSIZE:
        // No title bar: the page's menu row is it. The sides and bottom keep
        // Windows' own (invisible) resize borders; maximized, the frame that
        // would hang off the screen is taken off the top too.
        if (wp && !fullScreen) {
            auto* p = reinterpret_cast<NCCALCSIZE_PARAMS*>(lp);
            const LONG top = p->rgrc[0].top;
            const LRESULT r = DefWindowProcW(hwnd, msg, wp, lp);
            p->rgrc[0].top = top;
            if (IsZoomed(hwnd)) {
                const int dpi = dpiOf(hwnd);
                p->rgrc[0].top += GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            }
            return r;
        }
        break;
    case WM_NCHITTEST: {
        // The top edge resizes (the page covers the rest of the window).
        const LRESULT r = DefWindowProcW(hwnd, msg, wp, lp);
        if (r != HTCLIENT || IsZoomed(hwnd) || fullScreen) return r;
        POINT pt{GET_X_LPARAM(lp), GET_Y_LPARAM(lp)};
        ScreenToClient(hwnd, &pt);
        return pt.y < MulDiv(kResizeBand, dpiOf(hwnd), 96) ? HTTOP : HTCLIENT;
    }
    case WM_SIZE:
        layout();
        windowState();
        return 0;
    case WM_MOVE:
    case WM_MOVING:
        for (const auto& t : tabs)
            if (t->controller) t->controller->NotifyParentWindowPositionChanged();
        break;
    case WM_EXITSIZEMOVE:
        savePlacement();
        break;
    case WM_DPICHANGED: {
        const RECT* r = reinterpret_cast<const RECT*>(lp);
        SetWindowPos(hwnd, nullptr, r->left, r->top, r->right - r->left, r->bottom - r->top, SWP_NOZORDER | SWP_NOACTIVATE);
        return 0;
    }
    case WM_GETMINMAXINFO: {
        auto* mm = reinterpret_cast<MINMAXINFO*>(lp);
        const int dpi = dpiOf(hwnd);
        mm->ptMinTrackSize = {MulDiv(kMinW, dpi, 96), MulDiv(kMinH, dpi, 96)};
        return 0;
    }
    case WM_ACTIVATE:
        if (LOWORD(wp) != WA_INACTIVE && front && front->controller) front->controller->MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        break;
    case WM_TIMER:
        if (wp == kShotTimer) {
            KillTimer(hwnd, kShotTimer);
            shot();
        } else if (wp == kSignInTimer) {
            KillTimer(hwnd, kSignInTimer);
            if (signInId)
                if (auto t = signInTab.lock()) reply(t.get(), {{"id", signInId}, {"error", "canceled"}});
            signInId = 0;
        } else if (wp == kMemoryTimer) {
            checkMemory();
        }
        return 0;
    case WM_CLOSE:
        if (fullScreen) setFullScreen(false);
        if (host.closeAsked) host.closeAsked();
        return 0;
    case WM_DESTROY: {
        KillTimer(hwnd, kMemoryTimer);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        hwnd = nullptr;
        self.hwnd_ = nullptr;
        const bool wasClosing = closing;
        closing = false;
        if (wasClosing && host.closed) host.closed();
        return 0;
    }
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

// ---------- WebView2 ----------

// One WebView2 environment (one browser process) for the window; each tab is a controller of it.
void Studio::Impl::startEnvironment() {
    if (env || envStarting) return;
    envStarting = true;
    // Full speed hidden, covered or minimized (Chromium otherwise slows a page
    // it can't see, and the song would drop out while Togeda is behind another
    // app; Leo 2026-11-08, "priority cpu"), and sound starts without a click,
    // as the Mac window allows.
    SetEnvironmentVariableW(L"WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                            L"--disable-background-timer-throttling --disable-renderer-backgrounding "
                            L"--disable-backgrounding-occluded-windows --autoplay-policy=no-user-gesture-required");
    std::error_code ec;
    fs::create_directories(userData, ec);
    const HRESULT hr = CreateCoreWebView2EnvironmentWithOptions(
        nullptr, userData.wstring().c_str(), nullptr,
        TB_CALLBACK(ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler,
                    [this](HRESULT result, ICoreWebView2Environment* e) -> HRESULT {
                        envStarting = false;
                        if (FAILED(result) || !e || !hwnd) {
                            self.failure_ = "WebView2 didn't start (" + std::to_string(unsigned(result)) + ").";
                            return S_OK;
                        }
                        env = Ptr<ICoreWebView2Environment>::keep(e);
                        if (front) bringToFront(front);
                        return S_OK;
                    })
            .get());
    if (FAILED(hr)) {
        envStarting = false;
        self.failure_ = hr == HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
                            ? "Microsoft Edge WebView2 isn't installed. Togeda needs it to show its window."
                            : "WebView2 didn't start (" + std::to_string(unsigned(hr)) + ").";
    }
}

void Studio::Impl::configure(const TabPtr& tab) {
    Ptr<ICoreWebView2Controller> controller = tab->controller;
    Ptr<ICoreWebView2> web = tab->web;
    TabRef ref = tab;
    if (auto c2 = controller.as<ICoreWebView2Controller2>(IID_ICoreWebView2Controller2))
        c2->put_DefaultBackgroundColor(COREWEBVIEW2_COLOR{255, 22, 22, 23});
    layout();
    controller->put_IsVisible(tab == front ? TRUE : FALSE);
    if (tab == front && hwnd && GetForegroundWindow() == hwnd) controller->MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);

    Ptr<ICoreWebView2Settings> s;
    web->get_Settings(s.put());
    // DevTools only in local builds, or with the TogedaInspector registry value (as the Mac's TogedaInspector default).
    DWORD inspector = 0, n = sizeof inspector;
    RegGetValueW(HKEY_CURRENT_USER, kKey, L"TogedaInspector", RRF_RT_REG_DWORD, nullptr, &inspector, &n);
    s->put_AreDevToolsEnabled(DAW_BRIDGE_BUILD_NUMBER == 0 || inspector ? TRUE : FALSE);
    s->put_IsZoomControlEnabled(FALSE);
    s->put_IsStatusBarEnabled(FALSE);
    s->put_IsBuiltInErrorPageEnabled(TRUE);
    if (auto s3 = s.as<ICoreWebView2Settings3>(IID_ICoreWebView2Settings3)) s3->put_AreBrowserAcceleratorKeysEnabled(FALSE);  // no F5, Ctrl+P, Ctrl+F, Ctrl+R
    if (auto s4 = s.as<ICoreWebView2Settings4>(IID_ICoreWebView2Settings4)) {
        s4->put_IsGeneralAutofillEnabled(FALSE);
        s4->put_IsPasswordAutosaveEnabled(FALSE);
    }
    if (auto s5 = s.as<ICoreWebView2Settings5>(IID_ICoreWebView2Settings5)) s5->put_IsPinchZoomEnabled(FALSE);
    if (auto s6 = s.as<ICoreWebView2Settings6>(IID_ICoreWebView2Settings6)) s6->put_IsSwipeNavigationEnabled(FALSE);
    // The menu row's empty space is the title bar (CSS app-region: drag): move, snap, double-click to maximize.
    if (auto s9 = s.as<ICoreWebView2Settings9>(IID_ICoreWebView2Settings9)) s9->put_IsNonClientRegionSupportEnabled(TRUE);

    // Before any of the page's scripts: it's the Windows window, so the page
    // draws the menu row (web/src/winBar.ts) with the project tabs in it
    // (`in-tabs`, web/src/tabBar.ts). The script runs before the document
    // has its <html>, so the classes go on as soon as it's there.
    std::string start = std::string("window.__togedaWin=true;(function(){var d=document,m=function(){return d.documentElement&&"
                                    "(d.documentElement.classList.add('in-app','in-win','in-tabs'") +
                        (fullScreen ? ",'full-screen'" : "") +
                        "),true)};if(!m()){var o=new MutationObserver(function(){"
                        "if(m())o.disconnect()});o.observe(d,{childList:true})}})();";
    // The window's own pairing (Bridge::appPairing), where the page keeps a
    // browser's (web/src/arrange/bridge/client.ts STORE): no code to type.
    if (!pairingId.empty() && !token.empty()) {
        const std::string pairing = nlohmann::json{{"id", pairingId}, {"token", token}}.dump();
        start += "try{if(location.origin===" + nlohmann::json(origin).dump() + ")localStorage.setItem('daw.bridge'," +
                 nlohmann::json(pairing).dump() + ")}catch(e){}";
    }
    if (const char* port = std::getenv("DAW_BRIDGE_PORT"); port && std::atoi(port) && std::atoi(port) != 47800)
        start += "window.__togedaBridgePort=" + std::to_string(std::atoi(port)) + ";";

    EventRegistrationToken t;
    // The page's messages: only from our own page.
    web->add_WebMessageReceived(TB_CALLBACK(ICoreWebView2WebMessageReceivedEventHandler,
                                            [this, ref](ICoreWebView2*, ICoreWebView2WebMessageReceivedEventArgs* a) -> HRESULT {
                                                auto me = ref.lock();
                                                if (!me) return S_OK;
                                                LPWSTR src = nullptr, json = nullptr;
                                                a->get_Source(&src);
                                                if (!ours(take(src))) return S_OK;
                                                if (FAILED(a->get_WebMessageAsJson(&json))) return S_OK;
                                                const auto msg = nlohmann::json::parse(take(json), nullptr, false);
                                                if (msg.is_object()) message(me, msg);
                                                return S_OK;
                                            })
                                    .get(),
                                &t);
    // Our page stays; other sites open in the browser.
    web->add_NavigationStarting(TB_CALLBACK(ICoreWebView2NavigationStartingEventHandler,
                                            [this](ICoreWebView2*, ICoreWebView2NavigationStartingEventArgs* a) -> HRESULT {
                                                LPWSTR u = nullptr;
                                                a->get_Uri(&u);
                                                const std::string to = take(u);
                                                if (ours(to) || to.rfind("about:", 0) == 0 || to.rfind("data:", 0) == 0 || to.rfind("blob:", 0) == 0)
                                                    return S_OK;
                                                a->put_Cancel(TRUE);
                                                openOutside(to);
                                                return S_OK;
                                            })
                                    .get(),
                                &t);
    web->add_NavigationCompleted(TB_CALLBACK(ICoreWebView2NavigationCompletedEventHandler,
                                             [this, ref](ICoreWebView2* sender, ICoreWebView2NavigationCompletedEventArgs* done) -> HRESULT {
                                                 auto me = ref.lock();
                                                 if (!me) return S_OK;
                                                 LPWSTR u = nullptr;
                                                 sender->get_Source(&u);
                                                 me->lastUrl = take(u);
                                                 // The "page stopped" flag went in with this load; not the next one.
                                                 if (!me->recoveredScript.empty() && me->web) {
                                                     me->web->RemoveScriptToExecuteOnDocumentCreated(me->recoveredScript.c_str());
                                                     me->recoveredScript.clear();
                                                 }
                                                 if (std::getenv("DAW_BRIDGE_STUDIO_SHOT") && me == front) {
                                                     const char* wait = std::getenv("DAW_BRIDGE_STUDIO_SHOT_WAIT");
                                                     SetTimer(hwnd, kShotTimer, UINT((wait ? std::atof(wait) : 8) * 1000), nullptr);
                                                 }
                                                 event(me.get(), {{"t", "window"}, {"maximized", hwnd && IsZoomed(hwnd) != 0}, {"fullScreen", fullScreen}});
                                                 // A failed load shows an error document, not the page: no window.togedaApp
                                                 // there to take the commands, so they wait for a load that worked. (A failed
                                                 // one doesn't unset `loaded`: a download also ends a navigation as failed.)
                                                 BOOL succeeded = TRUE;
                                                 if (done) done->get_IsSuccess(&succeeded);
                                                 if (!succeeded) return S_OK;
                                                 me->loaded = true;
                                                 tabsChanged();  // the new page draws the tab row
                                                 if (me != front) return S_OK;
                                                 auto queued = std::move(commands);
                                                 commands.clear();
                                                 for (const auto& c : queued) self.command(c);
                                                 return S_OK;
                                             })
                                     .get(),
                                 &t);
    // window.open and target=_blank: our own page in this tab, the rest in the browser.
    web->add_NewWindowRequested(TB_CALLBACK(ICoreWebView2NewWindowRequestedEventHandler,
                                            [this, ref](ICoreWebView2*, ICoreWebView2NewWindowRequestedEventArgs* a) -> HRESULT {
                                                LPWSTR u = nullptr;
                                                a->get_Uri(&u);
                                                const std::string to = take(u);
                                                a->put_Handled(TRUE);
                                                auto me = ref.lock();
                                                if (to.rfind(origin + "/", 0) == 0) {
                                                    if (me && me->web) me->web->Navigate(w(to).c_str());
                                                } else {
                                                    openOutside(to);
                                                }
                                                return S_OK;
                                            })
                                    .get(),
                                &t);
    // The microphone for voice notes, the clipboard for pasting files, sound without a click: our page only.
    web->add_PermissionRequested(TB_CALLBACK(ICoreWebView2PermissionRequestedEventHandler,
                                             [this](ICoreWebView2*, ICoreWebView2PermissionRequestedEventArgs* a) -> HRESULT {
                                                 LPWSTR u = nullptr;
                                                 a->get_Uri(&u);
                                                 const std::string from = take(u);
                                                 COREWEBVIEW2_PERMISSION_KIND kind{};
                                                 a->get_PermissionKind(&kind);
                                                 const bool ok = ours(from) && (kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE ||
                                                                                kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ ||
                                                                                kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY);
                                                 a->put_State(ok ? COREWEBVIEW2_PERMISSION_STATE_ALLOW : COREWEBVIEW2_PERMISSION_STATE_DENY);
                                                 return S_OK;
                                             })
                                     .get(),
                                 &t);
    // The page's process ended (memory, a crash): the same project opens again
    // in its tab (its edits are on disk) and the page says so once (main.tsx reads the flag).
    web->add_ProcessFailed(TB_CALLBACK(ICoreWebView2ProcessFailedEventHandler,
                                       [this, ref](ICoreWebView2*, ICoreWebView2ProcessFailedEventArgs* a) -> HRESULT {
                                           auto me = ref.lock();
                                           if (!me) return S_OK;
                                           COREWEBVIEW2_PROCESS_FAILED_KIND kind{};
                                           a->get_ProcessFailedKind(&kind);
                                           if (kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED) {
                                               // WebView2 itself went, with every tab's page: a new one, the front tab on its
                                               // project, the others asleep until clicked. (Each tab hears this; the first does it.)
                                               if (!env) return S_OK;
                                               for (const auto& x : tabs) {
                                                   if (!x->lastUrl.empty()) x->url = x->lastUrl;
                                                   x->controller.reset();
                                                   x->web.reset();
                                                   x->creating = false;
                                                   x->loaded = false;
                                               }
                                               env.reset();
                                               startEnvironment();
                                               tabsChanged();
                                               return S_OK;
                                           }
                                           if (kind != COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED &&
                                               kind != COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE)
                                               return S_OK;
                                           if (!me->web) return S_OK;
                                           me->web->AddScriptToExecuteOnDocumentCreated(
                                               L"try{sessionStorage.setItem('togeda.recovered','1')}catch(e){}",
                                               TB_CALLBACK(ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler,
                                                           [this, ref](HRESULT hr, LPCWSTR id) -> HRESULT {
                                                               auto me2 = ref.lock();
                                                               if (!me2 || !me2->web) return S_OK;
                                                               if (SUCCEEDED(hr) && id) me2->recoveredScript = id;
                                                               me2->web->Navigate(w(me2->lastUrl.empty() ? me2->url : me2->lastUrl).c_str());
                                                               return S_OK;
                                                           })
                                                   .get());
                                           return S_OK;
                                       })
                               .get(),
                       &t);
    // The picture's Full Screen fills the screen (the front tab's; one behind can't ask).
    web->add_ContainsFullScreenElementChanged(TB_CALLBACK(ICoreWebView2ContainsFullScreenElementChangedEventHandler,
                                                          [this, ref](ICoreWebView2* sender, IUnknown*) -> HRESULT {
                                                              if (ref.lock() != front) return S_OK;
                                                              BOOL on = FALSE;
                                                              sender->get_ContainsFullScreenElement(&on);
                                                              setFullScreen(on != FALSE);
                                                              return S_OK;
                                                          })
                                                  .get(),
                                              &t);
    // Alt+F4 closes the window as from its ✕ (the app decides, rec 3a).
    controller->add_AcceleratorKeyPressed(TB_CALLBACK(ICoreWebView2AcceleratorKeyPressedEventHandler,
                                                      [this](ICoreWebView2Controller*, ICoreWebView2AcceleratorKeyPressedEventArgs* a) -> HRESULT {
                                                          COREWEBVIEW2_KEY_EVENT_KIND kind{};
                                                          UINT key = 0;
                                                          a->get_KeyEventKind(&kind);
                                                          a->get_VirtualKey(&key);
                                                          if (kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN && key == VK_F4) {
                                                              a->put_Handled(TRUE);
                                                              PostMessageW(hwnd, WM_CLOSE, 0, 0);
                                                          }
                                                          return S_OK;
                                                      })
                                              .get(),
                                      &t);
    // Exports and Save to Computer: a save dialog with the page's file name.
    if (auto w4 = web.as<ICoreWebView2_4>(IID_ICoreWebView2_4))
        w4->add_DownloadStarting(TB_CALLBACK(ICoreWebView2DownloadStartingEventHandler,
                                             [this](ICoreWebView2*, ICoreWebView2DownloadStartingEventArgs* a) -> HRESULT {
                                                 download(a);
                                                 return S_OK;
                                             })
                                     .get(),
                                 &t);
    // WebView2's own right-click menu shows only in text fields (the page draws
    // its own menus everywhere else), with text editing items only: never
    // Reload, Back, Save As, Print or Inspect.
    if (auto w11 = web.as<ICoreWebView2_11>(IID_ICoreWebView2_11))
        w11->add_ContextMenuRequested(
            TB_CALLBACK(ICoreWebView2ContextMenuRequestedEventHandler,
                        [](ICoreWebView2*, ICoreWebView2ContextMenuRequestedEventArgs* a) -> HRESULT {
                            Ptr<ICoreWebView2ContextMenuTarget> target;
                            a->get_ContextMenuTarget(target.put());
                            BOOL editable = FALSE;
                            if (target) target->get_IsEditable(&editable);
                            if (!editable) return a->put_Handled(TRUE);
                            Ptr<ICoreWebView2ContextMenuItemCollection> items;
                            a->get_MenuItems(items.put());
                            UINT32 count = 0;
                            if (items) items->get_Count(&count);
                            static const char* keep[] = {"undo", "redo", "cut", "copy", "paste", "pasteAndMatchStyle", "selectAll",
                                                         "spellCheck", "emoji"};
                            for (UINT32 i = count; i-- > 0;) {
                                Ptr<ICoreWebView2ContextMenuItem> item;
                                items->GetValueAtIndex(i, item.put());
                                LPWSTR name = nullptr;
                                if (item) item->get_Name(&name);
                                const std::string nm = take(name);
                                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND kind{};
                                if (item) item->get_Kind(&kind);
                                const bool sep = kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR;
                                if (!sep && std::none_of(std::begin(keep), std::end(keep), [&](const char* k) { return nm == k; }))
                                    items->RemoveValueAtIndex(i);
                            }
                            // No two separators in a row, none at either end.
                            items->get_Count(&count);
                            bool last = true;
                            for (UINT32 i = 0; i < count;) {
                                Ptr<ICoreWebView2ContextMenuItem> item;
                                items->GetValueAtIndex(i, item.put());
                                COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND kind{};
                                if (item) item->get_Kind(&kind);
                                const bool sep = kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR;
                                if (sep && (last || i + 1 == count)) {
                                    items->RemoveValueAtIndex(i);
                                    items->get_Count(&count);
                                    continue;
                                }
                                last = sep;
                                i++;
                            }
                            return S_OK;
                        })
                .get(),
            &t);

    // The page loads once the script is in: added without waiting, the first
    // load ran without it (no in-win class, no pairing: the page wasn't the app's).
    web->AddScriptToExecuteOnDocumentCreated(w(start).c_str(),
                                             TB_CALLBACK(ICoreWebView2AddScriptToExecuteOnDocumentCreatedCompletedHandler,
                                                         [ref](HRESULT, LPCWSTR) -> HRESULT {
                                                             auto me = ref.lock();
                                                             if (me && me->web) me->web->Navigate(w(me->url).c_str());
                                                             return S_OK;
                                                         })
                                                 .get());
}

void Studio::Impl::download(ICoreWebView2DownloadStartingEventArgs* a) {
    a->put_Handled(TRUE);  // no browser download bubble
    Ptr<ICoreWebView2Deferral> deferral;
    a->GetDeferral(deferral.put());
    LPWSTR suggested = nullptr;
    a->get_ResultFilePath(&suggested);
    const std::wstring path = suggested ? std::wstring(suggested) : std::wstring();
    CoTaskMemFree(suggested);
    auto args = Ptr<ICoreWebView2DownloadStartingEventArgs>::keep(a);
    const std::wstring name = fs::path(path).filename().wstring();
    // The song's Bounced Files when the window has its folder (core/SongFolders.h), else Downloads.
    const std::string song = host.songFolder ? host.songFolder() : std::string();
    // Shown after this handler returns (WebView2 waits on the deferral).
    struct Job {
        Impl* impl;
        Ptr<ICoreWebView2DownloadStartingEventArgs> args;
        Ptr<ICoreWebView2Deferral> deferral;
        std::wstring name;
        std::string song;
    };
    auto* job = new Job{this, args, deferral, name.empty() ? L"Togeda export" : name, song};
    // A one-shot timer runs it on the window's thread, outside WebView2's callback.
    static std::map<UINT_PTR, Job*> jobs;
    static UINT_PTR nextId = 100;
    const UINT_PTR id = nextId++;
    jobs[id] = job;
    SetTimer(hwnd, id, 0, [](HWND h, UINT, UINT_PTR tid, DWORD) {
        KillTimer(h, tid);
        Job* j = jobs[tid];
        jobs.erase(tid);
        if (!j) return;
        bool chosen = false;
        Ptr<IFileSaveDialog> dlg;
        if (SUCCEEDED(CoCreateInstance(CLSID_FileSaveDialog, nullptr, CLSCTX_INPROC_SERVER, IID_IFileSaveDialog,
                                       reinterpret_cast<void**>(dlg.put())))) {
            dlg->SetFileName(j->name.c_str());
            FILEOPENDIALOGOPTIONS opts = 0;
            dlg->GetOptions(&opts);
            dlg->SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_FORCEFILESYSTEM);
            fs::path start;
            std::error_code ec;
            if (!j->song.empty() && fs::is_directory(fs::u8path(j->song) / "Bounced Files", ec)) start = fs::u8path(j->song) / "Bounced Files";
            if (start.empty()) {
                PWSTR dl = nullptr;
                if (SUCCEEDED(SHGetKnownFolderPath(FOLDERID_Downloads, 0, nullptr, &dl))) start = dl;
                CoTaskMemFree(dl);
            }
            Ptr<IShellItem> folder;
            if (!start.empty() &&
                SUCCEEDED(SHCreateItemFromParsingName(start.wstring().c_str(), nullptr, IID_IShellItem, reinterpret_cast<void**>(folder.put()))))
                dlg->SetFolder(folder.get());
            if (SUCCEEDED(dlg->Show(h))) {
                Ptr<IShellItem> item;
                PWSTR out = nullptr;
                if (SUCCEEDED(dlg->GetResult(item.put())) && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &out)) && out) {
                    // Into a hidden file beside the chosen one; a Replace keeps the old file until this one is whole.
                    const fs::path wanted(out);
                    const fs::path temp = wanted.parent_path() / (L"." + wanted.filename().wstring() + L"." + std::to_wstring(GetTickCount64()) + L".part");
                    Ptr<ICoreWebView2DownloadOperation> op;
                    if (SUCCEEDED(j->args->put_ResultFilePath(temp.c_str())) && SUCCEEDED(j->args->get_DownloadOperation(op.put())) && op) {
                        EventRegistrationToken token;
                        op->add_StateChanged(TB_CALLBACK(ICoreWebView2StateChangedEventHandler,
                                                         [wanted, temp](ICoreWebView2DownloadOperation* sender, IUnknown*) -> HRESULT {
                                                             COREWEBVIEW2_DOWNLOAD_STATE state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                                                             sender->get_State(&state);
                                                             if (state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED) {
                                                                 if (!MoveFileExW(temp.c_str(), wanted.c_str(), MOVEFILE_REPLACE_EXISTING)) DeleteFileW(temp.c_str());
                                                             } else if (state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED) {
                                                                 DeleteFileW(temp.c_str());  // the earlier file stays
                                                             }
                                                             return S_OK;
                                                         })
                                                 .get(),
                                             &token);
                        chosen = true;
                    }
                }
                CoTaskMemFree(out);
            }
        }
        if (!chosen) j->args->put_Cancel(TRUE);
        j->deferral->Complete();
        delete j;
    });
}

// DAW_BRIDGE_STUDIO_SHOT=<file.png> (tests, guide shots): a picture of the
// front page and a <file.png>.json of what it reports, some seconds after it loads.
void Studio::Impl::shot() {
    const char* path = std::getenv("DAW_BRIDGE_STUDIO_SHOT");
    if (!path || !front || !front->web) return;
    const std::string file = path;
    Ptr<IStream> stream;
    if (SUCCEEDED(SHCreateStreamOnFileEx(w(file).c_str(), STGM_CREATE | STGM_WRITE, FILE_ATTRIBUTE_NORMAL, TRUE, nullptr, stream.put())))
        front->web->CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, stream.get(),
                                   TB_CALLBACK(ICoreWebView2CapturePreviewCompletedHandler, [stream](HRESULT) -> HRESULT {
                                       stream->Commit(STGC_DEFAULT);
                                       return S_OK;
                                   }).get());
    run(front.get(),
        "JSON.stringify({url: location.href, isolated: self.crossOriginIsolated, sab: typeof SharedArrayBuffer,"
        " app: !!window.togedaApp, bridge: localStorage.getItem('daw.bridge') ? 'paired' : 'none',"
        " text: document.body.innerText.slice(0, 600)})",
        [file](const std::string& r) {
            const auto j = nlohmann::json::parse(r, nullptr, false);
            writeFile(fs::u8path(file + ".json"), j.is_string() ? j.get<std::string>() : r);
        });
}

// ---------- The page's messages ----------

void Studio::Impl::message(const TabPtr& from, const nlohmann::json& msg) {
    const std::string t = msg.value("t", std::string());
    const auto id = msg.contains("id") && msg["id"].is_number_integer() ? msg["id"].get<long long>() : 0;
    const auto text = [&](const char* k) { return msg.contains(k) && msg[k].is_string() ? msg[k].get<std::string>() : std::string(); };
    if (t.rfind("tab", 0) == 0) return tabMessage(t, msg, from);
    if (t == "hello") {
        reply(from.get(), {{"id", id},
                           {"update", host.pendingUpdate ? host.pendingUpdate() : std::string()},
                           {"recents", host.recents ? host.recents() : std::vector<std::string>{}},
                           {"maximized", hwnd && IsZoomed(hwnd) != 0},
                           {"tabs", true}});
        tabsChanged();
    } else if (t == "signIn") {
        // Google refuses sign-in inside app web views: the person's browser
        // does it and comes back on togeda://auth (the app forwards it here).
        const std::string u = text("url");
        if (u.rfind("https://", 0) != 0) return reply(from.get(), {{"id", id}, {"error", "Couldn't start sign-in."}});
        if (signInId)
            if (auto was = signInTab.lock()) reply(was.get(), {{"id", signInId}, {"error", "canceled"}});
        signInId = id;
        signInTab = from;
        openOutside(u);
        SetTimer(hwnd, kSignInTimer, 15 * 60 * 1000, nullptr);  // given up on: the page's button comes back
    } else if (t == "open") {
        openOutside(text("url"));
    } else if (t == "checkUpdates") {
        if (host.checkUpdates) host.checkUpdates();
    } else if (t == "installUpdate") {
        if (host.installUpdate) host.installUpdate();
    } else if (t == "minimize") {
        ShowWindow(hwnd, SW_MINIMIZE);
    } else if (t == "maximize") {
        if (fullScreen) setFullScreen(false);
        else ShowWindow(hwnd, IsZoomed(hwnd) ? SW_RESTORE : SW_MAXIMIZE);
    } else if (t == "quit") {
        if (host.quitAsked) host.quitAsked();
    } else if (t == "closeWindow") {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    } else if (t == "fullScreen") {
        setFullScreen(!fullScreen);
    } else if (t == "openDialog") {
        if (host.openDialog) host.openDialog();
    } else if (t == "openRecent") {
        if (host.openPath && !text("path").empty()) host.openPath(text("path"));
    } else if (t == "recents") {
        reply(from.get(), {{"id", id}, {"list", host.recents ? host.recents() : std::vector<std::string>{}}});
    } else if (t == "flushed") {
        flushDone(msg.contains("n") && msg["n"].is_number_integer() ? msg["n"].get<int>() : 0);
    }
}

}  // namespace bridge
