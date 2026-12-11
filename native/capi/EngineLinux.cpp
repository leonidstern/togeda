// Linux's own parts of the engine inside the GPUI app (togeda_engine.h), as EngineMac.mm is the Mac's: the network,
// web addresses in the person's browser, Show in Folder, and picture and video through ffmpeg. The keyring is the app's own (togeda_engine.h
// secret_read). The rest of the Platform stays unset (the
// editor or the engine says what isn't offered).

#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>

#include <cctype>
#include <cerrno>
#include <string>
#include <thread>
#include <vector>

#include "Bridge.h"
#include "FfmpegLinux.h"
#ifdef TOGEDA_CURL
#include "HttpCurl.h"
#endif

extern char** environ;

using namespace bridge;

namespace togeda_embed {

namespace {

// Runs a program by name (PATH) without a shell and, on a thread of its own, waits for it: true when it ran and
// said 0.
bool run(const std::vector<std::string>& args) {
    std::vector<char*> argv;
    for (const auto& a : args) argv.push_back(const_cast<char*>(a.c_str()));
    argv.push_back(nullptr);
    pid_t pid = 0;
    if (posix_spawnp(&pid, argv[0], nullptr, nullptr, argv.data(), environ) != 0) return false;
    int status = 0;
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {
    }
    return WIFEXITED(status) && WEXITSTATUS(status) == 0;
}

std::string fileUrl(const std::string& path) {
    static const char* hex = "0123456789ABCDEF";
    std::string out = "file://";
    for (unsigned char c : path) {
        if (isalnum(c) || c == '/' || c == '-' || c == '.' || c == '_' || c == '~') out += char(c);
        else out += {'%', hex[c >> 4], hex[c & 15]};
    }
    return out;
}

}  // namespace

void fillLinuxPlatform(Platform& p) {
    // Sign-in on the web (services/SignIn.h) opens in the person's browser; it comes back as a togeda-bridge:// link
    // (the .desktop file hands it to the running app, macshell single.rs).
    p.openUrl = [](const std::string& url) {
        if (url.rfind("https://", 0) != 0 && url.rfind("http://", 0) != 0) return false;
        std::thread([url] { run({"xdg-open", url}); }).detach();
        return true;
    };
    // The file manager with the item picked (the FileManager1 interface Nautilus, Dolphin and Nemo answer), else
    // its folder opened.
    p.reveal = [](const std::string& path) {
        std::thread([path] {
            const std::string items = "['" + fileUrl(path) + "']";
            if (run({"gdbus", "call", "--session", "--dest", "org.freedesktop.FileManager1", "--object-path",
                     "/org/freedesktop/FileManager1", "--method", "org.freedesktop.FileManager1.ShowItems", items, "''"}))
                return;
            const auto slash = path.find_last_of('/');
            run({"xdg-open", slash == std::string::npos || slash == 0 ? std::string("/") : path.substr(0, slash)});
        }).detach();
    };
    // The network through curl.
#ifdef TOGEDA_CURL
    p.http = curlHttp;
    p.download = curlDownload;
#endif
    // Picture and video through the person's own ffmpeg program (services/FfmpegLinux.h): cut marks and Conform's
    // fingerprints, Export Video / To Share / Share Copy, and an export's M4A copy. Cut lists stay the Mac's.
    p.pictureCells = ffPictureCells;
    p.shareVideo = ffShareVideo;
    p.m4a = ffM4a;
}

}  // namespace togeda_embed
