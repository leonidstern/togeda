#include "Util.h"

#include <mbedtls/base64.h>
#include <mbedtls/sha256.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <ctime>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <thread>

#ifdef _WIN32
#include <windows.h>
#include <intrin.h>
#else
#include <csignal>
#include <spawn.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
extern char** environ;
#endif
#ifdef __APPLE__
#include <mach-o/dyld.h>
#include <sys/qos.h>
#if __has_include(<pthread/spawn.h>)
#include <pthread/spawn.h>  // posix_spawnattr_set_qos_class_np
#else
extern "C" int posix_spawnattr_set_qos_class_np(posix_spawnattr_t* __restrict, qos_class_t);
#endif
#endif

namespace bridge {

std::string readFile(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    if (!f) return {};
    std::ostringstream s;
    s << f.rdbuf();
    return s.str();
}

std::FILE* openFile(const fs::path& p, const char* mode) {
#ifdef _WIN32
    std::wstring m;
    for (const char* c = mode; *c; ++c) m += wchar_t(*c);
    return _wfopen(p.c_str(), m.c_str());
#else
    return std::fopen(p.c_str(), mode);
#endif
}

bool seekFile(std::FILE* f, int64_t offset, int origin) {
#ifdef _WIN32
    return _fseeki64(f, offset, origin) == 0;
#else
    return fseeko(f, off_t(offset), origin) == 0;
#endif
}

int64_t tellFile(std::FILE* f) {
#ifdef _WIN32
    return _ftelli64(f);
#else
    return int64_t(ftello(f));
#endif
}

bool writeFile(const fs::path& p, const std::string& data, bool privateFile) {
    std::error_code ec;
    fs::create_directories(p.parent_path(), ec);
    fs::path tmp = p;
    tmp += ".tmp";  // not p.string(): Windows' narrow names lose what the code page can't write
    {
        std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
        if (!f) return false;
#ifndef _WIN32
        if (privateFile) ::chmod(tmp.c_str(), 0600);  // Windows: the user's profile folder is private already
#else
        (void)privateFile;
#endif
        f.write(data.data(), std::streamsize(data.size()));
        if (!f) return false;
        f.close();  // a small write is still buffered: a failing flush shows here, not in the destructor
        if (!f) {
            fs::remove(tmp, ec);
            return false;
        }
    }
    fs::rename(tmp, p, ec);
    return !ec;
}

#ifdef _WIN32
std::wstring toWide(const std::string& s) {
    if (s.empty()) return {};
    std::wstring w(size_t(MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), nullptr, 0)), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), int(s.size()), w.data(), int(w.size()));
    return w;
}

std::string toUtf8(const std::wstring& w) {
    if (w.empty()) return {};
    std::string s(size_t(WideCharToMultiByte(CP_UTF8, 0, w.data(), int(w.size()), nullptr, 0, nullptr, nullptr)), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), int(w.size()), s.data(), int(s.size()), nullptr, nullptr);
    return s;
}

namespace {
// One argument for CreateProcess's command line (the rules CommandLineToArgvW reads back).
std::wstring quoteArg(const std::wstring& a) {
    if (!a.empty() && a.find_first_of(L" \t\"") == std::wstring::npos) return a;
    std::wstring q = L"\"";
    for (size_t i = 0;; ++i) {
        size_t slashes = 0;
        while (i < a.size() && a[i] == L'\\') ++i, ++slashes;
        if (i == a.size()) {
            q.append(slashes * 2, L'\\');
            break;
        }
        q.append(a[i] == L'"' ? slashes * 2 + 1 : slashes, L'\\');
        q.push_back(a[i]);
    }
    return q + L"\"";
}
}  // namespace

int runProcess(const std::vector<std::string>& argv, int timeoutMs, const ProcessOptions& options) {
    std::wstring cmd;
    for (const auto& a : argv) cmd += (cmd.empty() ? L"" : L" ") + quoteArg(toWide(a));
    STARTUPINFOW si{};
    si.cb = sizeof si;
    PROCESS_INFORMATION pi{};
    const DWORD flags = CREATE_NO_WINDOW | (options.background ? BELOW_NORMAL_PRIORITY_CLASS : 0);
    if (!CreateProcessW(toWide(argv[0]).c_str(), cmd.data(), nullptr, nullptr, FALSE, flags, nullptr, nullptr, &si, &pi))
        return -1;
    CloseHandle(pi.hThread);
    auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
    int rc = -1;
    for (;;) {
        if (WaitForSingleObject(pi.hProcess, 20) == WAIT_OBJECT_0) {
            DWORD code = 0;
            GetExitCodeProcess(pi.hProcess, &code);
            rc = (code & 0xC0000000u) == 0xC0000000u ? -2 : int(code);  // an NTSTATUS error: it crashed
            break;
        }
        if (options.progressed && options.progressed())
            deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
        const bool late = std::chrono::steady_clock::now() > deadline;
        if (late || (options.cancel && *options.cancel)) {
            TerminateProcess(pi.hProcess, 1);
            WaitForSingleObject(pi.hProcess, 5000);
            rc = late ? kProcessTimedOut : -1;
            break;
        }
    }
    CloseHandle(pi.hProcess);
    return rc;
}
#else
int runProcess(const std::vector<std::string>& argv, int timeoutMs, const ProcessOptions& options) {
    std::vector<char*> args;
    for (const auto& a : argv) args.push_back(const_cast<char*>(a.c_str()));
    args.push_back(nullptr);
    posix_spawnattr_t attr;
    posix_spawnattr_init(&attr);
#ifdef __APPLE__
    if (options.background) posix_spawnattr_set_qos_class_np(&attr, QOS_CLASS_UTILITY);
#endif
    pid_t pid = 0;
    const int spawned = posix_spawn(&pid, args[0], nullptr, &attr, args.data(), environ);
    posix_spawnattr_destroy(&attr);
    if (spawned != 0) return -1;
#ifndef __APPLE__
    if (options.background) setpriority(PRIO_PROCESS, id_t(pid), 10);
#endif
    auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
    for (;;) {
        int status = 0;
        const pid_t r = waitpid(pid, &status, WNOHANG);
        if (r == pid) return WIFEXITED(status) ? WEXITSTATUS(status) : WIFSIGNALED(status) ? -2 : -1;
        if (r < 0) return -1;
        if (options.progressed && options.progressed())
            deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
        const bool late = std::chrono::steady_clock::now() > deadline;
        if (late || (options.cancel && *options.cancel)) {
            kill(pid, SIGKILL);
            waitpid(pid, &status, 0);
            return late ? kProcessTimedOut : -1;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
}
#endif

std::string selfPath() {
#ifdef _WIN32
    std::wstring w(32768, L'\0');
    w.resize(GetModuleFileNameW(nullptr, w.data(), DWORD(w.size())));
    return toUtf8(w);
#elif defined(__APPLE__)
    uint32_t size = 0;
    _NSGetExecutablePath(nullptr, &size);
    std::string p(size, '\0');
    if (_NSGetExecutablePath(p.data(), &size) != 0) return {};
    p.resize(std::strlen(p.c_str()));
#else
    std::error_code ec;
    std::string p = fs::read_symlink("/proc/self/exe", ec).string();
#endif
#ifndef _WIN32
    std::error_code ec2;
    const auto canon = fs::canonical(p, ec2);
    return ec2 ? p : canon.string();
#endif
}

std::string base64Encode(const uint8_t* data, size_t n) {
    std::string out(4 * ((n + 2) / 3) + 1, '\0');
    size_t len = 0;
    mbedtls_base64_encode(reinterpret_cast<unsigned char*>(out.data()), out.size(), &len, data, n);
    out.resize(len);
    return out;
}

bool base64Decode(const std::string& s, std::vector<uint8_t>& out) {
    out.assign(s.size() * 3 / 4 + 3, 0);
    size_t len = 0;
    if (mbedtls_base64_decode(out.data(), out.size(), &len,
                              reinterpret_cast<const unsigned char*>(s.data()), s.size()) != 0)
        return false;
    out.resize(len);
    return true;
}

std::string hex(const uint8_t* data, size_t n) {
    static const char* d = "0123456789abcdef";
    std::string s;
    s.reserve(n * 2);
    for (size_t i = 0; i < n; ++i) {
        s.push_back(d[data[i] >> 4]);
        s.push_back(d[data[i] & 15]);
    }
    return s;
}

double nowMs() DAW_NONBLOCKING {
    using namespace std::chrono;
    DAW_RT_TRUSTED_BEGIN  // reads the clock (clock_gettime / mach_absolute_time): no lock, no allocation
    return duration<double, std::milli>(steady_clock::now().time_since_epoch()).count();
    DAW_RT_TRUSTED_END
}

#ifdef _WIN32
// GetThreadTimes only charges the thread running at each ~16 ms clock tick,
// so audio threads that wake right after a tick and finish before the next
// read as almost idle. Thread cycle counts are exact; they tick with the
// TSC, timed here against the performance counter once at start.
static const double kCyclesPerMs = [] {
    LARGE_INTEGER f, a, b;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&a);
    const uint64_t c0 = __rdtsc();
    do QueryPerformanceCounter(&b); while (b.QuadPart - a.QuadPart < f.QuadPart / 50);
    const double ms = double(b.QuadPart - a.QuadPart) * 1000.0 / double(f.QuadPart);
    return double(__rdtsc() - c0) / ms;
}();
#endif

double threadCpuMs() {
#ifdef _WIN32
    ULONG64 cycles = 0;
    if (!QueryThreadCycleTime(GetCurrentThread(), &cycles)) return 0;
    return double(cycles) / kCyclesPerMs;
#else
    timespec ts{};
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &ts);
    return ts.tv_sec * 1000.0 + ts.tv_nsec / 1e6;
#endif
}

double processCpuMs() {
#ifdef _WIN32
    ULONG64 cycles = 0;
    if (!QueryProcessCycleTime(GetCurrentProcess(), &cycles)) return 0;
    return double(cycles) / kCyclesPerMs;
#else
    rusage u{};
    getrusage(RUSAGE_SELF, &u);
    return (u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1000.0 + (u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1000.0;
#endif
}

// Paths to and from UTF-8, the bridge's strings (Windows paths are UTF-16).
static fs::path fromUtf8(const std::string& s) { return fs::path(std::u8string(s.begin(), s.end())); }
static std::string utf8(const fs::path& p) {
    const auto s = p.u8string();
    return std::string(s.begin(), s.end());
}

// An environment variable as a path, or empty.
static fs::path envPath(const char* name) {
#ifdef _WIN32
    const std::wstring w(name, name + std::strlen(name));
    const wchar_t* v = _wgetenv(w.c_str());
    return v && *v ? fs::path(v) : fs::path();
#else
    const char* v = std::getenv(name);
    return v && *v ? fs::path(v) : fs::path();
#endif
}

std::vector<fs::path> vst3PresetRoots() {
    std::vector<fs::path> roots;
#if defined(__APPLE__)
    if (auto home = envPath("HOME"); !home.empty()) roots.push_back(home / "Library/Audio/Presets");
    roots.push_back("/Library/Audio/Presets");
#elif defined(_WIN32)
    if (auto home = envPath("USERPROFILE"); !home.empty()) roots.push_back(home / "Documents" / "VST3 Presets");
    if (auto app = envPath("APPDATA"); !app.empty()) roots.push_back(app / "VST3 Presets");
    if (auto all = envPath("PROGRAMDATA"); !all.empty()) roots.push_back(all / "VST3 Presets");
#else
    if (auto home = envPath("HOME"); !home.empty()) roots.push_back(home / ".vst3/presets");
    roots.push_back("/usr/share/vst3/presets");
    roots.push_back("/usr/local/share/vst3/presets");
#endif
    return roots;
}

std::vector<PresetFile> presetFiles(const std::vector<fs::path>& roots, const std::string& vendor,
                                    const std::string& name, const std::string& ext, size_t limit) {
    std::vector<PresetFile> out;
    if (vendor.empty() || name.empty()) return out;
    for (const auto& root : roots) {
        const fs::path dir = root / fromUtf8(vendor) / fromUtf8(name);
        std::error_code ec;
        if (!fs::is_directory(dir, ec)) continue;
        for (fs::recursive_directory_iterator it(dir, fs::directory_options::skip_permission_denied, ec), end;
             !ec && it != end && out.size() < limit; it.increment(ec)) {
            if (it.depth() > 3) {
                it.disable_recursion_pending();
                continue;
            }
            const fs::path& p = it->path();
            std::error_code fe;
            if (!it->is_regular_file(fe) || p.extension() != ext) continue;
            const fs::path rel = p.parent_path().lexically_relative(dir);
            const auto folder = rel.empty() || rel == "." ? std::u8string() : rel.generic_u8string();
            out.push_back({p, utf8(p.stem()), std::string(folder.begin(), folder.end())});
        }
    }
    std::sort(out.begin(), out.end(), [](const PresetFile& a, const PresetFile& b) {
        return a.folder != b.folder ? a.folder < b.folder : a.name < b.name;
    });
    return out;
}

static std::atomic<int64_t> gNetCpuUs{0};
void addNetCpuMs(double ms) { gNetCpuUs.fetch_add(int64_t(ms * 1000.0), std::memory_order_relaxed); }
double netCpuMs() { return gNetCpuUs.load(std::memory_order_relaxed) / 1000.0; }

std::string sha256Hex(const std::string& data) {
    unsigned char h[32];
    mbedtls_sha256(reinterpret_cast<const unsigned char*>(data.data()), data.size(), h, 0);
    static const char* hex = "0123456789abcdef";
    std::string s;
    for (const unsigned char c : h) {
        s += hex[c >> 4];
        s += hex[c & 15];
    }
    return s;
}

}  // namespace bridge
