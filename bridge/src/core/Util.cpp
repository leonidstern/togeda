#include "Util.h"

#include <mbedtls/base64.h>

#include <chrono>
#include <cstring>
#include <csignal>
#include <fstream>
#include <spawn.h>
#include <sstream>
#include <sys/stat.h>
#include <sys/wait.h>
#include <thread>
#include <unistd.h>

#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif

extern char** environ;

namespace bridge {

std::string readFile(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    if (!f) return {};
    std::ostringstream s;
    s << f.rdbuf();
    return s.str();
}

bool writeFile(const fs::path& p, const std::string& data, bool privateFile) {
    std::error_code ec;
    fs::create_directories(p.parent_path(), ec);
    const fs::path tmp = p.string() + ".tmp";
    {
        std::ofstream f(tmp, std::ios::binary | std::ios::trunc);
        if (!f) return false;
        if (privateFile) ::chmod(tmp.c_str(), 0600);
        f.write(data.data(), std::streamsize(data.size()));
        if (!f) return false;
    }
    fs::rename(tmp, p, ec);
    return !ec;
}

int runProcess(const std::vector<std::string>& argv, int timeoutMs, const std::atomic<bool>* cancel) {
    std::vector<char*> args;
    for (const auto& a : argv) args.push_back(const_cast<char*>(a.c_str()));
    args.push_back(nullptr);
    pid_t pid = 0;
    if (posix_spawn(&pid, args[0], nullptr, nullptr, args.data(), environ) != 0) return -1;
    const auto deadline = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeoutMs);
    for (;;) {
        int status = 0;
        const pid_t r = waitpid(pid, &status, WNOHANG);
        if (r == pid) return WIFEXITED(status) ? WEXITSTATUS(status) : WIFSIGNALED(status) ? -2 : -1;
        if (r < 0) return -1;
        if (std::chrono::steady_clock::now() > deadline || (cancel && *cancel)) {
            kill(pid, SIGKILL);
            waitpid(pid, &status, 0);
            return -1;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(20));
    }
}

std::string selfPath() {
#ifdef __APPLE__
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

double nowMs() {
    using namespace std::chrono;
    return duration<double, std::milli>(steady_clock::now().time_since_epoch()).count();
}

}  // namespace bridge
