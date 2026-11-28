#include "Updater.h"

#include <windows.h>
#include <winhttp.h>

#include <chrono>
#include <fstream>
#include <string>
#include <vector>

#include "Update.h"
#include "Util.h"

namespace bridge {

namespace {

constexpr DWORD kFirstCheckMs = 30 * 1000, kEveryMs = 60 * 60 * 1000;
constexpr size_t kMaxFeed = 64 * 1024, kMaxExe = 200 * 1024 * 1024;
// WinHTTP's own defaults wait for ever on a name lookup; a download as a whole gets 20 minutes.
constexpr int kResolveMs = 15 * 1000, kConnectMs = 15 * 1000, kSendMs = 30 * 1000, kReceiveMs = 30 * 1000;
constexpr auto kWholeRequest = std::chrono::minutes(20);

void log(const std::string& s) { OutputDebugStringW(toWide("Togeda update: " + s + "\n").c_str()); }

}  // namespace

void HttpAbort::abort() {
    std::lock_guard<std::mutex> lock(mu);
    aborted = true;
    if (request) WinHttpCloseHandle(static_cast<HINTERNET>(request));  // the waiting call returns with an error
    request = nullptr;
}

// HTTPS GET through WinHTTP (the system's TLS and proxy settings).
bool httpGet(const std::string& url, std::vector<uint8_t>& out, size_t max, HttpAbort* abort) {
    const std::wstring w = toWide(url);
    URL_COMPONENTS u{};
    u.dwStructSize = sizeof u;
    wchar_t host[256], path[2048];
    u.lpszHostName = host;
    u.dwHostNameLength = 256;
    u.lpszUrlPath = path;
    u.dwUrlPathLength = 2048;
    if (!WinHttpCrackUrl(w.c_str(), 0, 0, &u) || u.nScheme != INTERNET_SCHEME_HTTPS) return false;
    bool ok = false;
    const std::wstring agent = toWide("TogedaBridge/" DAW_BRIDGE_VERSION);
    HINTERNET s = WinHttpOpen(agent.c_str(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                              WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (s) WinHttpSetTimeouts(s, kResolveMs, kConnectMs, kSendMs, kReceiveMs);
    const auto until = std::chrono::steady_clock::now() + kWholeRequest;
    HINTERNET c = s ? WinHttpConnect(s, host, u.nPort, 0) : nullptr;
    HINTERNET r = c ? WinHttpOpenRequest(c, L"GET", path, nullptr, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES,
                                         WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH)
                    : nullptr;
    if (r && abort) {
        std::lock_guard<std::mutex> lock(abort->mu);
        if (abort->aborted) {  // shutting down: not started
            WinHttpCloseHandle(r);
            r = nullptr;
        } else {
            abort->request = r;
        }
    }
    if (r && WinHttpSendRequest(r, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) &&
        WinHttpReceiveResponse(r, nullptr)) {
        DWORD status = 0, size = sizeof status;
        WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX,
                            &status, &size, WINHTTP_NO_HEADER_INDEX);
        if (status == 200) {
            out.clear();
            ok = true;
            for (;;) {
                DWORD avail = 0;
                if (!WinHttpQueryDataAvailable(r, &avail)) { ok = false; break; }
                if (avail == 0) break;
                if (out.size() + avail > max || std::chrono::steady_clock::now() > until) { ok = false; break; }
                const size_t at = out.size();
                out.resize(at + avail);
                DWORD read = 0;
                if (!WinHttpReadData(r, out.data() + at, avail, &read)) { ok = false; break; }
                out.resize(at + read);
            }
        }
    }
    if (r) {
        bool mine = true;  // abort() closes the request itself when it got there first
        if (abort) {
            std::lock_guard<std::mutex> lock(abort->mu);
            mine = abort->request == r;
            abort->request = nullptr;
        }
        if (mine) WinHttpCloseHandle(r);
    }
    if (c) WinHttpCloseHandle(c);
    if (s) WinHttpCloseHandle(s);
    return ok;
}

namespace {

fs::path ownPath() {
    std::wstring buf(MAX_PATH, L'\0');
    for (;;) {
        const DWORD n = GetModuleFileNameW(nullptr, buf.data(), DWORD(buf.size()));
        if (n < buf.size()) return fs::path(buf.substr(0, n));
        buf.resize(buf.size() * 2);
    }
}

}  // namespace

bool Updater::enabled() { return DAW_BRIDGE_BUILD_NUMBER > 0 && std::string(DAW_BRIDGE_ED_KEY).size() > 0; }

Updater::Updater() {
    exe_ = ownPath();
    next_ = exe_.parent_path() / (exe_.stem().wstring() + L".new.exe");
    old_ = exe_.parent_path() / (exe_.stem().wstring() + L".old.exe");
    wake_ = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    thread_ = std::thread([this] { run(); });
}

Updater::~Updater() {
    quit_ = true;
    if (wake_) SetEvent(wake_);
    http_.abort();  // a download stuck on the network doesn't hold the exit
    if (thread_.joinable()) thread_.join();
    if (wake_) CloseHandle(wake_);
}

void Updater::run() {
    // What the last update left: the old version (it may still be quitting) and a half download.
    for (int i = 0; i < 20 && fs::exists(old_); ++i) {
        std::error_code ec;
        if (fs::remove(old_, ec)) break;
        if (WaitForSingleObject(wake_, 500) == WAIT_OBJECT_0) return;
    }
    std::error_code ec;
    fs::remove(next_, ec);
    DWORD wait = kFirstCheckMs;
    while (WaitForSingleObject(wake_, wait) == WAIT_TIMEOUT && !quit_) {
        if (check()) return;  // ready: install() takes it from here
        wait = kEveryMs;
    }
}

bool Updater::check() {
    std::vector<uint8_t> body;
    if (!httpGet(DAW_BRIDGE_WINDOWS_FEED, body, kMaxFeed, &http_)) {
        log("feed not reachable");
        return false;
    }
    UpdateInfo u;
    if (!parseUpdateFeed(std::string(body.begin(), body.end()), u)) {
        log("feed not understood");
        return false;
    }
    if (u.build <= DAW_BRIDGE_BUILD_NUMBER) return false;
    if (u.size > int64_t(kMaxExe) || !httpGet(u.url, body, kMaxExe, &http_) || int64_t(body.size()) != u.size) {
        log("download failed: " + u.url);
        return false;
    }
    if (!verifyUpdate(body, u.sig, DAW_BRIDGE_ED_KEY)) {
        log("bad signature on " + u.version + ": not installed");
        return false;
    }
    {
        std::ofstream f(next_, std::ios::binary | std::ios::trunc);
        f.write(reinterpret_cast<const char*>(body.data()), std::streamsize(body.size()));
        f.close();  // the last buffered bytes are written here: the state counts after it
        if (!f) {
            log("can't write next to the app (" + toUtf8(next_.wstring()) + ")");
            std::error_code rm;
            fs::remove(next_, rm);  // never a half file marked ready
            return false;
        }
    }
    log("version " + u.version + " ready");
    version_ = u.version;  // before ready_, which publishes it
    ready_ = true;
    return true;
}

// The old program back under the .exe's name. A rename if it can; else a copy (the running file
// can be read), which leaves the .old.exe where it is.
bool Updater::restoreOld() {
    if (MoveFileExW(old_.c_str(), exe_.c_str(), MOVEFILE_REPLACE_EXISTING)) return true;
    return CopyFileW(old_.c_str(), exe_.c_str(), FALSE) != 0;
}

void Updater::resumeChecking() {
    if (thread_.joinable()) thread_.join();  // it ended when the update became ready
    if (quit_) return;
    thread_ = std::thread([this] { run(); });
}

// The staged file and the ready flag stay while the files are intact, so a lock that clears
// lets the next install go through. Every move back is checked: a failed one is logged, and
// the old program stays as .old.exe until it is in place.
bool Updater::install() {
    if (!ready_) return false;
    std::error_code ec;
    if (!fs::exists(exe_, ec) && !restoreOld()) {  // an earlier install left it missing
        log("needs recovery: " + toUtf8(exe_.wstring()) + " is missing and " + toUtf8(old_.wstring()) + " didn't go back");
        return false;
    }
    fs::remove(old_, ec);
    if (!MoveFileExW(exe_.c_str(), old_.c_str(), MOVEFILE_REPLACE_EXISTING)) return false;  // nothing moved: try again later
    if (!MoveFileExW(next_.c_str(), exe_.c_str(), MOVEFILE_REPLACE_EXISTING)) {
        if (!restoreOld()) log("needs recovery: the old program didn't go back to " + toUtf8(exe_.wstring()));
        return false;  // the staged file is still next_
    }
    std::wstring cmd = L"\"" + exe_.wstring() + L"\" --updated";
    STARTUPINFOW si{};
    si.cb = sizeof si;
    PROCESS_INFORMATION pi{};
    if (!CreateProcessW(exe_.c_str(), cmd.data(), nullptr, nullptr, FALSE, 0, nullptr,
                        exe_.parent_path().c_str(), &si, &pi)) {
        const bool staged = MoveFileExW(exe_.c_str(), next_.c_str(), MOVEFILE_REPLACE_EXISTING);
        if (!restoreOld()) log("needs recovery: the old program didn't go back to " + toUtf8(exe_.wstring()));
        if (!staged) {  // the new file couldn't be kept as it was: check again from the start
            fs::remove(next_, ec);
            ready_ = false;
            resumeChecking();
        }
        return false;
    }
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    return true;
}

}  // namespace bridge
