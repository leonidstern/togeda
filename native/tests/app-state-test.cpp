// The app's state (services/AppState.h): values survive a restart, removing works,
// bad keys and too much are refused with nothing changed, the file is only this
// user's, and an unreadable file starts empty instead of failing.
#include <cstdio>
#include <map>
#include <optional>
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
    {
        // A session left in the file by an app without a secret store moves into the store on load, so the next
        // save's marker has something behind it; a store that refuses leaves it in the file.
        auto fileHas = [&](const char* text) { return readFile(file).find(text) != std::string::npos; };
        { AppState s(file); s.set("sb-ref-auth-token", "tok-1"); }
        check(fileHas("tok-1"), "without a store the session is in the file");
        std::map<std::string, std::string> vault;
        bool refuse = true;
        SecretStore store;
        store.read = [&](const std::string& k) -> std::optional<std::string> {
            auto it = vault.find(k);
            return it == vault.end() ? std::nullopt : std::optional<std::string>(it->second);
        };
        store.write = [&](const std::string& k, const std::string* v) {
            if (refuse) return false;
            if (v) vault[k] = *v; else vault.erase(k);
            return true;
        };
        {
            AppState s(file, store);
            check(s.get("sb-ref-auth-token") && *s.get("sb-ref-auth-token") == "tok-1", "a refusing store still reads the file's session");
            s.set("other", "1");
            check(fileHas("tok-1"), "and a save keeps it in the file");
        }
        {
            AppState s(file, store);
            check(s.remove("sb-ref-auth-token") && !fileHas("tok-1"), "signing out clears the file even when the store refuses");
            s.set("other", "0");
        }
        { AppState s(file); s.set("sb-ref-auth-token", "tok-1"); }
        refuse = false;
        {
            AppState s(file, store);
            check(vault["sb-ref-auth-token"] == "tok-1", "the session moved into the store on load");
            s.set("other", "2");
            check(!fileHas("tok-1") && fileHas("keychain"), "and the file keeps only a marker");
        }
        {
            AppState s(file, store);
            check(s.get("sb-ref-auth-token") && *s.get("sb-ref-auth-token") == "tok-1", "the session comes back from the store");
        }
        {
            // A stale string in the file never replaces what the store holds.
            vault["sb-ref-auth-token"] = "tok-2";
            { AppState plain(file); plain.set("sb-ref-auth-token", "tok-old"); }
            AppState s(file, store);
            check(*s.get("sb-ref-auth-token") == "tok-2" && vault["sb-ref-auth-token"] == "tok-2", "the store's session wins over a stale file");
        }
        {
            // A store that can't answer for one launch (a locked Keychain) doesn't sign the person out.
            { AppState s(file, store); s.set("resaved", "1"); }
            SecretStore locked = store;
            locked.read = [](const std::string&) -> std::optional<std::string> { return std::nullopt; };
            {
                AppState s(file, locked);
                check(!s.get("sb-ref-auth-token"), "a store that can't answer gives no session");
                s.set("other", "3");
                check(fileHas("sb-ref-auth-token") && fileHas("keychain"), "and a save keeps the marker");
            }
            {
                AppState s(file, store);
                check(s.get("sb-ref-auth-token") && *s.get("sb-ref-auth-token") == "tok-2", "the session is back at the next launch");
            }
            {
                AppState s(file, locked);
                check(s.remove("sb-ref-auth-token") && !fileHas("sb-ref-auth-token") && !vault.count("sb-ref-auth-token"),
                      "signing out while it can't answer clears the marker and the store");
            }
        }
    }
    fs::remove_all(dir);
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
