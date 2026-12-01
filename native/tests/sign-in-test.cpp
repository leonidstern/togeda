// Sign-in on the web (services/SignIn.h) against a fake Supabase: the browser gets Google's authorize with the S256
// challenge of a verifier only the app has, a link with another state is ignored, the code is traded for the session
// (kept under supabase-js's own key, expires_at added), a refresh turns the token over and calls asked meanwhile
// share it, errors come back as Supabase words them, and the session goes to the secret store, not the file.
#include <algorithm>
#include <cstdio>
#include <deque>
#include <functional>
#include <map>
#include <string>

#include <nlohmann/json.hpp>

#include "AppState.h"
#include "SignIn.h"

using namespace bridge;
using nlohmann::json;

namespace {
int failures = 0;
void check(bool ok, const char* what) {
    std::printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) failures++;
}

std::string param(const std::string& url, const std::string& name) {
    const auto at = url.find(name + "=");
    if (at == std::string::npos) return "";
    const auto start = at + name.size() + 1;
    return url.substr(start, url.find('&', start) - start);
}
}  // namespace

int main() {
        check(pkceChallenge("togeda-verifier") == "xyHQRc1nAPztQOPJ4arON_yj1s7R5VpB3eAH6YjlglU", "the S256 challenge is base64url(SHA-256), no padding");
    check(pkceChallenge("dBjFhcHrnNqBqA7xAb9z4z-OzF3Z3YKcbBGbWGqG8DM").find_first_of("+/=") == std::string::npos, "no + / = in a challenge");
    check(sessionKeyFor("https://abcd.supabase.co") == "sb-abcd-auth-token", "the session's key is supabase-js's");
    check(sessionKeyFor("nonsense").empty(), "no key for an address that isn't one");

    const fs::path dir = fs::temp_directory_path() / ("sign-in-test-" + std::to_string(std::rand()));
    fs::create_directories(dir);
    std::map<std::string, std::string> keychain;
    SecretStore secrets{[&](const std::string& k) -> std::optional<std::string> {
                            const auto it = keychain.find(k);
                            return it == keychain.end() ? std::nullopt : std::optional<std::string>(it->second);
                        },
                        [&](const std::string& k, const std::string* v) {
                            if (v) keychain[k] = *v;
                            else keychain.erase(k);
                            return true;
                        }};
    AppState state(dir / "app-state.json", secrets);

    std::vector<HttpRequest> sent;
    std::deque<HttpResult> answers;
    std::string opened;
    std::deque<std::function<void()>> jobs;  // work and post, run by hand
    int counter = 0;
    std::vector<std::string> told;
    SignIn s(
        state,
        [&](const HttpRequest& r) {
            sent.push_back(r);
            HttpResult a = answers.front();
            answers.pop_front();
            return a;
        },
        [&](const std::string& url) { return opened = url, true; }, [&](std::function<void()> f) { jobs.push_back(f); },
        [&](std::function<void()> f) { jobs.push_back(f); }, [&](size_t) { return "rnd" + std::to_string(++counter); });
    s.changed = [&](const std::string& k, const std::string*) { told.push_back(k); };
    const auto run = [&] {
        while (!jobs.empty()) {
            auto f = jobs.front();
            jobs.pop_front();
            f();
        }
    };

    std::string result = "unset";
    s.start({"https://abcd.supabase.co", "anon", "https://studio.togeda.app/signed-in"}, [&](const std::string& e) { result = e; });
    check(opened.rfind("https://abcd.supabase.co/auth/v1/authorize?provider=google&redirect_to=", 0) == 0, "opens Supabase's authorize");
    check(param(opened, "code_challenge") == pkceChallenge("rnd1") && param(opened, "code_challenge_method") == "s256",
          "with the challenge of the app's verifier");
    check(opened.find("signed-in%3Fstate%3Drnd2") != std::string::npos, "and lands on the signed-in page with its state");
    check(s.waiting() && result == "unset", "waits for the browser");

    check(!s.back("togeda-bridge://auth?code=c1&state=someone-else"), "a link with another state isn't ours");
    check(s.waiting(), "still waiting after it");

    answers.push_back({200, R"({"access_token":"a1","refresh_token":"r1","expires_in":3600,"user":{"id":"u"}})", ""});
    check(s.back("togeda-bridge://auth?code=c%201&state=rnd2"), "the right link is taken");
    run();
    check(result.empty(), "signed in");
    check(sent.size() == 1 && sent[0].url == "https://abcd.supabase.co/auth/v1/token?grant_type=pkce", "traded at the PKCE token address");
    const auto body = json::parse(sent[0].body);
    check(body["auth_code"] == "c 1" && body["code_verifier"] == "rnd1", "with the code and the verifier");
    const std::string* kept = state.get("sb-abcd-auth-token");
    check(kept && json::parse(*kept)["refresh_token"] == "r1" && json::parse(*kept)["expires_at"].is_number(),
          "the session is kept as supabase-js keeps it");
    check(keychain.count("sb-abcd-auth-token") == 1, "in the secret store");
    check(readFile(dir / "app-state.json").find("r1") == std::string::npos, "not in the file");
    check(std::find(told.begin(), told.end(), "sb-abcd-auth-token") != told.end(), "everyone hears the new session");

    // Two refreshes asked together: one call, both answered.
    answers.push_back({200, R"({"access_token":"a2","refresh_token":"r2","expires_at":99})", ""});
    std::string r1 = "unset", r2 = "unset";
    s.refresh([&](const std::string& e) { r1 = e; });
    s.refresh([&](const std::string& e) { r2 = e; });
    run();
    check(r1.empty() && r2.empty() && sent.size() == 2, "a refresh shared by the calls asked meanwhile");
    check(json::parse(sent[1].body)["refresh_token"] == "r1", "with the kept refresh token");
    check(json::parse(*state.get("sb-abcd-auth-token"))["refresh_token"] == "r2", "the new one is kept");

    answers.push_back({400, R"({"error":"invalid_grant","error_description":"Invalid Refresh Token: Already Used"})", ""});
    std::string r3;
    s.refresh([&](const std::string& e) { r3 = e; });
    run();
    check(r3 == "Invalid Refresh Token: Already Used", "Supabase's words when it refuses");

    // A newer sign-in cancels the one waiting; a code-less link says why.
    std::string first = "unset", second = "unset";
    s.start({}, [&](const std::string& e) { first = e; });  // the kept site
    check(opened.find("https://abcd.supabase.co/") == 0, "a later sign-in uses the kept site");
    s.start({}, [&](const std::string& e) { second = e; });
    check(first == "canceled", "a newer sign-in cancels the older");
    const std::string state2 = "rnd" + std::to_string(counter);
    check(s.back("togeda-bridge://auth?state=" + state2 + "&error_description=Access%20denied"), "a refusal is ours too");
    check(second == "Access denied", "and says why");

    AppState again(dir / "app-state.json", secrets);
    check(again.get("sb-abcd-auth-token") && json::parse(*again.get("sb-abcd-auth-token"))["access_token"] == "a2",
          "after a restart the session comes from the secret store");

    fs::remove_all(dir);
    std::printf(failures ? "%d failed\n" : "all passed\n", failures);
    return failures ? 1 : 0;
}
