// The Windows app's web build: the pack inside Togeda.exe (core/WebPack.h)
// and the updater that downloads newer builds (core/WebUpdate.h), with a
// made-up site. Run by the Bridge workflow on Linux.
#include <cstdio>
#include <map>
#include <string>

#include <nlohmann/json.hpp>

#include "WebPack.h"
#include "WebUpdate.h"

using namespace bridge;

static int failed = 0;
static void ok(const char* name, bool cond) {
    if (!cond) ++failed;
    std::printf("%s %s\n", cond ? "ok  " : "FAIL", name);
}

static std::string pack(const std::map<std::string, std::string>& files) {
    std::string out("TGWP1\0", 6);
    const auto le = [&](uint64_t v, int bytes) {
        for (int i = 0; i < bytes; i++) out += char((v >> (8 * i)) & 0xff);
    };
    for (const auto& [p, data] : files) {
        le(p.size(), 4);
        out += p;
        le(data.size(), 8);
        out += data;
    }
    return out;
}

static std::string manifest(const std::string& build, const std::string& time, const std::map<std::string, std::string>& files) {
    nlohmann::json list = nlohmann::json::array();
    for (const auto& [p, data] : files) list.push_back({{"p", p}, {"n", data.size()}, {"h", sha256Hex(data)}});
    return nlohmann::json{{"build", build}, {"time", time}, {"files", list}}.dump();
}

int main() {
    const fs::path root = fs::temp_directory_path() / ("web-pack-test-" + std::to_string(::time(nullptr)));
    std::error_code ec;
    fs::remove_all(root, ec);
    const fs::path store = root / "Web";

    // The app's own build, packed.
    std::map<std::string, std::string> v1 = {{"index.html", "<p>one</p>"}, {"assets/a.js", "a1"}, {"engine/e.wasm", "wasm"}};
    v1["app-files.json"] = manifest("b1", "2026-11-10T10:00:00Z", v1);
    const std::string p1 = pack(v1);
    const fs::path own = ensureWebUnpacked(reinterpret_cast<const uint8_t*>(p1.data()), p1.size(), store);
    ok("the pack unpacks into app-<build>", own == store / "app-b1" && readFile(own / "assets/a.js") == "a1");
    ok("unpacked once (complete mark)", fs::exists(own / ".complete"));
    std::string bad = p1;
    bad[7] = char(0xff);  // a path length past the end
    ok("a broken pack is refused", ensureWebUnpacked(reinterpret_cast<const uint8_t*>(bad.data()), bad.size(), root / "Bad").empty());
    const std::string escape = pack({{"../x", "no"}, {"index.html", "x"}});
    ok("a path out of the folder is refused", !unpackWeb(reinterpret_cast<const uint8_t*>(escape.data()), escape.size(), root / "Esc"));

    // A newer build on the site: a.js changed, the rest the same.
    std::map<std::string, std::string> v2 = {{"index.html", "<p>one</p>"}, {"assets/a.js", "a2"}, {"engine/e.wasm", "wasm"}};
    const std::string m2 = manifest("b2", "2026-11-10T11:00:00Z", v2);
    std::map<std::string, std::string> site = {{"https://studio.example/app-files.json", m2},
                                               {"https://studio.example/assets/a.js", "a2"}};
    std::vector<std::string> asked;
    HttpGet get = [&](const std::string& url, std::string& body, size_t max) {
        asked.push_back(url);
        const auto it = site.find(url);
        if (it == site.end() || it->second.size() > max) return false;
        body = it->second;
        return true;
    };
    WebUpdater u(own, store, "https://studio.example", get, nullptr);
    const fs::path got = u.fetchOnce(own, own);
    ok("a newer build downloads", got == store / "b2" && readFile(got / "assets/a.js") == "a2");
    ok("files it had are copied, not downloaded", asked.size() == 2);
    ok("it becomes the best root", u.bestRoot() == got);
    asked.clear();
    ok("the same build again: nothing", u.fetchOnce(got, got).empty() && asked.size() == 1);

    // A file that doesn't match its hash: the build isn't used.
    std::map<std::string, std::string> v3 = {{"index.html", "<p>three</p>"}};
    site["https://studio.example/app-files.json"] = manifest("b3", "2026-11-10T12:00:00Z", v3);
    site["https://studio.example/index.html"] = "<p>tampered</p>";
    ok("a changed file stops the build", u.fetchOnce(got, got).empty() && !fs::exists(store / "b3"));
    ok("the last good build stays best", u.bestRoot() == got);

    // An older build than the app's own never wins.
    WebUpdater older(own, store, "https://studio.example", get, nullptr);
    writeFile(store / "current.json", nlohmann::json{{"build", "b0"}, {"time", "2026-11-09T00:00:00Z"}}.dump());
    ok("an older download loses to the app's own copy", older.bestRoot() == own);

    fs::remove_all(root, ec);
    std::printf(failed ? "%d failed\n" : "all passed\n", failed);
    return failed ? 1 : 0;
}
