// The app's state (services/AppState.h): values survive a restart, removing works,
// bad keys and too much are refused with nothing changed, the file is only this
// user's, and an unreadable file starts empty instead of failing.
#include <cstdio>
#include <string>

#include <nlohmann/json.hpp>

#include "AppState.h"

using namespace bridge;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}
}  // namespace

int main() {
    const fs::path dir = fs::temp_directory_path() / ("app-state-test-" + std::to_string(std::rand()));
    fs::create_directories(dir);
    const fs::path file = dir / "app-state.json";
    {
        AppState s(file);
        check(s.all().empty(), "starts empty without a file");
        check(s.set("togeda.localProjects", R"([{"id":"p1","name":"Song"}])"), "sets a value");
        check(s.set("sb-ref-auth-token", "{\"access_token\":\"x\"}"), "sets the session");
        check(!s.set("", "x"), "refuses an empty key");
        check(!s.set(std::string(kAppStateKeyMax + 1, 'k'), "x"), "refuses a long key");
        check(!s.set("bad\nkey", "x"), "refuses control characters in a key");
        check(!s.set("big", std::string(kAppStateMax, 'x')), "refuses more than the limit");
        check(s.all().size() == 2, "nothing refused was kept");
        check(s.merge({{"togeda.roll", "{}"}, {"daw.strip", "1"}, {"", "dropped"}}), "merges several");
        check(s.remove("daw.strip") && !s.get("daw.strip"), "removes a key");
        check(s.remove("never.there"), "removing a missing key is fine");
    }
    {
        AppState s(file);
        check(s.all().size() == 3, "three values after a restart");
        check(s.get("togeda.localProjects") && *s.get("togeda.localProjects") == R"([{"id":"p1","name":"Song"}])",
              "the projects list came back as written");
        const auto j = nlohmann::json::parse(s.json(), nullptr, false);
        check(j.is_object() && j.size() == 3 && j["togeda.roll"] == "{}", "json() is the whole object");
    }
#ifndef _WIN32
    check((fs::status(file).permissions() & (fs::perms::group_all | fs::perms::others_all)) == fs::perms::none,
          "only this user can read the file");
#endif
    check(!fs::exists(dir / "app-state.json.tmp"), "no temporary file left");
    {
        std::FILE* f = std::fopen(file.string().c_str(), "wb");
        std::fputs("{not json", f);
        std::fclose(f);
        AppState s(file);
        check(s.all().empty(), "an unreadable file starts empty");
        check(s.set("a", "b"), "and the next write replaces it");
    }
    fs::remove_all(dir);
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
