#include "Util.h"

#include <mbedtls/base64.h>

#include "daw/media.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <ctime>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <thread>

#include <csignal>
#include <spawn.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
extern char** environ;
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

bool readFileChunk(const fs::path& file, uint64_t offset, size_t max, uint64_t limit, std::vector<uint8_t>& out,
                   uint64_t& size) {
    std::error_code ec;
    if (!fs::is_regular_file(file, ec)) return false;
    size = fs::file_size(file, ec);
    if (ec || size > limit || offset > size) return false;
    std::ifstream f(file, std::ios::binary);
    if (!f) return false;
    f.seekg(std::streamoff(offset));
    out.resize(size_t(std::min<uint64_t>(max, size - offset)));
    f.read(reinterpret_cast<char*>(out.data()), std::streamsize(out.size()));
    return f.gcount() == std::streamsize(out.size());
}

std::string readFile(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    if (!f) return {};
    std::ostringstream s;
    s << f.rdbuf();
    return s.str();
}

std::FILE* openFile(const fs::path& p, const char* mode) {
    return std::fopen(p.c_str(), mode);
}

bool seekFile(std::FILE* f, int64_t offset, int origin) {
    return fseeko(f, off_t(offset), origin) == 0;
}

int64_t tellFile(std::FILE* f) {
    return int64_t(ftello(f));
}

bool writeFile(const fs::path& p, const std::string& data, bool privateFile) {
    std::error_code ec;
    fs::create_directories(p.parent_path(), ec);
    fs::path tmp = p;
    tmp += ".tmp";  // not p.string(): Windows' narrow names lose what the code page can't write
    {
        std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
        if (!f) return false;
        if (privateFile) ::chmod(tmp.c_str(), 0600);  // Windows: the user's profile folder is private already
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

std::string selfPath() {
#if defined(__APPLE__)
    uint32_t size = 0;
    _NSGetExecutablePath(nullptr, &size);
    std::string p(size, '\0');
    if (_NSGetExecutablePath(p.data(), &size) != 0) return {};
    p.resize(std::strlen(p.c_str()));
#else
    std::error_code ec;
    std::string p = fs::read_symlink("/proc/self/exe", ec).string();
#endif
    std::error_code ec2;
    const auto canon = fs::canonical(p, ec2);
    return ec2 ? p : canon.string();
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
    const double ms = duration<double, std::milli>(steady_clock::now().time_since_epoch()).count();
    DAW_RT_TRUSTED_END
    return ms;
}


double threadCpuMs() {
    timespec ts{};
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &ts);
    return ts.tv_sec * 1000.0 + ts.tv_nsec / 1e6;
}

double processCpuMs() {
    rusage u{};
    getrusage(RUSAGE_SELF, &u);
    return (u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1000.0 + (u.ru_utime.tv_usec + u.ru_stime.tv_usec) / 1000.0;
}

// Paths to and from UTF-8, the bridge's strings (Windows paths are UTF-16).
static fs::path fromUtf8(const std::string& s) { return fs::path(std::u8string(s.begin(), s.end())); }
static std::string utf8(const fs::path& p) {
    const auto s = p.u8string();
    return std::string(s.begin(), s.end());
}

// An environment variable as a path, or empty.
static fs::path envPath(const char* name) {
    const char* v = std::getenv(name);
    return v && *v ? fs::path(v) : fs::path();
}

std::vector<fs::path> vst3PresetRoots() {
    std::vector<fs::path> roots;
#if defined(__APPLE__)
    if (auto home = envPath("HOME"); !home.empty()) roots.push_back(home / "Library/Audio/Presets");
    roots.push_back("/Library/Audio/Presets");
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
    daw::media::Sha256 sha;
    sha.update(data.data(), data.size());
    return daw::media::Sha256::hex(sha.finish());
}

}  // namespace bridge
