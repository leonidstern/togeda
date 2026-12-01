#include "SignIn.h"

#include <algorithm>
#include <cctype>
#include <ctime>
#include <memory>

#include <mbedtls/sha256.h>
#include <nlohmann/json.hpp>

namespace bridge {

using nlohmann::json;

std::string base64Url(const uint8_t* data, size_t n) {
    std::string s = base64Encode(data, n);
    for (char& c : s) c = c == '+' ? '-' : c == '/' ? '_' : c;
    while (!s.empty() && s.back() == '=') s.pop_back();
    return s;
}

std::string pkceChallenge(const std::string& verifier) {
    uint8_t digest[32];
    mbedtls_sha256(reinterpret_cast<const unsigned char*>(verifier.data()), verifier.size(), digest, 0);
    return base64Url(digest, sizeof digest);
}

std::string sessionKeyFor(const std::string& url) {
    const auto s = url.find("://");
    if (s == std::string::npos) return "";
    const std::string host = url.substr(s + 3, url.find_first_of("/:", s + 3) - (s + 3));
    const std::string ref = host.substr(0, host.find('.'));
    return ref.empty() ? "" : "sb-" + ref + "-auth-token";
}

namespace {

std::string encode(const std::string& s) {
    static const char* hexd = "0123456789ABCDEF";
    std::string out;
    for (const unsigned char c : s) {
        if (std::isalnum(c) || c == '-' || c == '_' || c == '.' || c == '~') out += char(c);
        else out += '%', out += hexd[c >> 4], out += hexd[c & 15];
    }
    return out;
}

std::string decode(const std::string& s) {
    std::string out;
    for (size_t i = 0; i < s.size(); i++) {
        if (s[i] == '+') out += ' ';
        else if (s[i] == '%' && i + 2 < s.size() && std::isxdigit((unsigned char)s[i + 1]) && std::isxdigit((unsigned char)s[i + 2]))
            out += char(std::stoi(s.substr(i + 1, 2), nullptr, 16)), i += 2;
        else out += s[i];
    }
    return out;
}

std::string param(const std::string& url, const std::string& name) {
    const auto q = url.find('?');
    if (q == std::string::npos) return "";
    size_t i = q + 1;
    while (i <= url.size()) {
        const size_t amp = std::min(url.find('&', i), url.size());
        const std::string part = url.substr(i, amp - i);
        const auto eq = part.find('=');
        if (decode(part.substr(0, eq)) == name) return eq == std::string::npos ? "" : decode(part.substr(eq + 1));
        i = amp + 1;
    }
    return "";
}

std::string whyNot(const json& j, int status, const std::string& netError) {
    for (const char* k : {"error_description", "msg", "message", "error"})
        if (j.is_object() && j.contains(k) && j[k].is_string()) return j[k].get<std::string>();
    if (!netError.empty()) return netError;
    return status ? "Sign-in didn't finish (" + std::to_string(status) + ")." : "Sign-in didn't finish.";
}

bool httpsOrLocal(const std::string& u) {
    return u.rfind("https://", 0) == 0 || u.rfind("http://localhost", 0) == 0 || u.rfind("http://127.0.0.1", 0) == 0;
}

}  // namespace

SignIn::SignIn(AppState& state, HttpFn http, std::function<bool(const std::string&)> open,
                 std::function<void(std::function<void()>)> work, std::function<void(std::function<void()>)> post,
                 std::function<std::string(size_t)> random)
    : app_(state), http_(std::move(http)), open_(std::move(open)), work_(std::move(work)), post_(std::move(post)),
      random_(std::move(random)) {}

SupabaseSite SignIn::site() const {
    SupabaseSite s;
    if (const std::string* v = app_.get("togeda.supabase")) {
        const auto j = json::parse(*v, nullptr, false);
        if (j.is_object()) {
            s.url = j.value("url", "");
            s.key = j.value("key", "");
            s.landing = j.value("landing", "");
        }
    }
    return s;
}

void SignIn::cancel() {
    Done d = std::move(waitingDone_);
    waitingDone_ = nullptr;
    verifier_.clear();
    state_.clear();
    if (d) d("canceled");
}

void SignIn::start(const SupabaseSite& given, Done done) {
    cancel();  // one at a time: an older wait ends
    SupabaseSite s = given.url.empty() ? site() : given;
    if (!httpsOrLocal(s.url) || s.key.empty() || !httpsOrLocal(s.landing) || sessionKeyFor(s.url).empty())
        return done("Couldn't start sign-in.");
    // Kept for refreshes and for a native client that signs in without knowing them.
    const std::string siteJson = json{{"url", s.url}, {"key", s.key}, {"landing", s.landing}}.dump();
    if (app_.set("togeda.supabase", siteJson) && changed) changed("togeda.supabase", &siteJson);
    verifier_ = random_(48);
    state_ = random_(24);
    if (verifier_.empty() || state_.empty()) return cancel(), done("Couldn't start sign-in.");
    const std::string redirect = s.landing + (s.landing.find('?') == std::string::npos ? "?" : "&") + "state=" + state_;
    const std::string authorize = s.url + "/auth/v1/authorize?provider=google&redirect_to=" + encode(redirect) +
                                  "&code_challenge=" + pkceChallenge(verifier_) + "&code_challenge_method=s256";
    waitingSite_ = s;
    waitingDone_ = std::move(done);
    if (!open_ || !open_(authorize)) {
        Done d = std::move(waitingDone_);
        waitingDone_ = nullptr;
        verifier_.clear(), state_.clear();
        d("Couldn't open the browser.");
    }
}

bool SignIn::back(const std::string& url) {
    if (state_.empty() || param(url, "state") != state_) return false;  // not this sign-in's
    const std::string code = param(url, "code"), verifier = verifier_;
    const SupabaseSite s = waitingSite_;
    Done done = std::move(waitingDone_);
    waitingDone_ = nullptr;
    verifier_.clear(), state_.clear();
    if (code.empty()) {
        const std::string why = param(url, "error_description");
        if (done) done(why.empty() ? "Sign-in didn't finish." : why);
        return true;
    }
    HttpRequest r{"POST", s.url + "/auth/v1/token?grant_type=pkce", {{"Content-Type", "application/json"}, {"apikey", s.key}},
                  json{{"auth_code", code}, {"code_verifier", verifier}}.dump()};
    work_([this, r, s, done] {
        const HttpResult res = http_(r);
        post_([this, res, s, done] { keep(res.body, res.status, res.error, s.url, done); });
    });
    return true;
}

void SignIn::refresh(Done done) {
    refreshing_.push_back(std::move(done));
    if (refreshing_.size() > 1) return;  // the one running answers this too
    const SupabaseSite s = site();
    const std::string key = sessionKeyFor(s.url);
    const std::string* kept = key.empty() ? nullptr : app_.get(key);
    const auto j = kept ? json::parse(*kept, nullptr, false) : json();
    const std::string token = j.is_object() ? j.value("refresh_token", "") : "";
    const auto finish = [this](const std::string& error) {
        auto all = std::move(refreshing_);
        refreshing_.clear();
        for (auto& d : all)
            if (d) d(error);
    };
    if (token.empty()) return finish("Not signed in.");
    HttpRequest r{"POST", s.url + "/auth/v1/token?grant_type=refresh_token", {{"Content-Type", "application/json"}, {"apikey", s.key}},
                  json{{"refresh_token", token}}.dump()};
    work_([this, r, s, finish] {
        const HttpResult res = http_(r);
        post_([this, res, s, finish] { keep(res.body, res.status, res.error, s.url, finish); });
    });
}

void SignIn::keep(const std::string& body, int status, const std::string& netError, const std::string& supabaseUrl, Done done) {
    auto j = json::parse(body, nullptr, false);
    if (status != 200 || !j.is_object() || !j.contains("access_token") || !j["access_token"].is_string() ||
        !j.contains("refresh_token") || !j["refresh_token"].is_string())
        return done(whyNot(j, status, netError));
    // As supabase-js keeps it (expires_at in seconds), so the page's client reads it as its own.
    if (!j.contains("expires_at") && j.contains("expires_in") && j["expires_in"].is_number())
        j["expires_at"] = int64_t(std::time(nullptr)) + j["expires_in"].get<int64_t>();
    const std::string key = sessionKeyFor(supabaseUrl), value = j.dump();
    if (key.empty() || !app_.set(key, value)) return done("Couldn't keep the session.");
    if (changed) changed(key, &value);
    done("");
}

}  // namespace bridge
