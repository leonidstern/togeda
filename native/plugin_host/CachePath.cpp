// sharedCachePath (Scan.h) on its own, so RemoteHost can keep load failures beside the scans without linking the
// scanner and the format hosts (and their windows) into everything that uses it.
#include "Scan.h"

#include <cstdlib>

#include <pwd.h>
#include <unistd.h>

namespace bridge {

// The person's own home, from the user database, not $HOME (Leo 2026-12-03, SSL's "Fatal Error" pop-ups): tests and
// agents' runs give their commands a made-up HOME, and with it a cache of their own, so every one of them opened every
// plug-in again (each SSL plug-in's activation failing with a dialog). Plug-ins are installed for the computer, so
// what they did is kept for the computer.
static fs::path realHome() {
    if (const passwd* pw = getpwuid(getuid()); pw && pw->pw_dir && *pw->pw_dir) return fs::u8path(pw->pw_dir);
    if (const char* h = std::getenv("HOME"); h && *h) return fs::u8path(h);
    return {};
}

fs::path sharedCachePath(const std::string& name) {
    if (const char* v = std::getenv("DAW_BRIDGE_SCAN_SHARED"); v && *v)
        return std::string(v) == "off" ? fs::path() : fs::u8path(v).parent_path() / name;
    const fs::path home = realHome();
    if (home.empty()) return {};
#if defined(__APPLE__)
    return home / "Library" / "Caches" / "Togeda" / name;
#else
    if (const char* x = std::getenv("XDG_CACHE_HOME"); x && *x) return fs::u8path(x) / "togeda" / name;
    return home / ".cache" / "togeda" / name;
#endif
}

}  // namespace bridge
