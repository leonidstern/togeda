// The sign-in session, owned by the app (Leo 2026-12-01, "move sign in to the web only", pick 1). The app is
// the only holder: Supabase turns each refresh token over once, so two holders refreshing apart would sign each
// other out. Its clients (the web window's page, the native editor) read the session from the app's state
// (AppState.h, Supabase's own key "sb-<ref>-auth-token"; in the Keychain on a Mac) and ask the app to sign in or
// refresh.
//
// Sign-in is on the web: the app makes a PKCE verifier, opens Supabase's authorize in the person's browser with
// redirect_to = studio.togeda.app/signed-in, and that page hands the code back as togeda-bridge://auth?code&state
// (web/src/signedIn.ts). Only the app has the verifier, so a code caught on the way is worth nothing. The app trades
// it for the session at /auth/v1/token?grant_type=pkce.
//
// No threads of its own: start/back/refresh are called on the main thread; the HTTP work runs through `work`
// (Bridge's worker) and its result comes back through `post` (the main thread).
#pragma once

#include <functional>
#include <string>
#include <vector>

#include "AppState.h"
#include "Uploads.h"  // HttpFn

namespace bridge {

// The app's Supabase project and where its sign-in lands; kept in the app's state ("togeda.supabase") once a client
// says them, so a later refresh needs nobody.
struct SupabaseSite {
    std::string url, key, landing;
};

// PKCE (RFC 7636): base64url without padding, and the S256 challenge of a verifier.
std::string base64Url(const uint8_t* data, size_t n);
std::string pkceChallenge(const std::string& verifier);
// "sb-<first label of the host>-auth-token", as supabase-js names it; "" for an address that isn't one.
std::string sessionKeyFor(const std::string& supabaseUrl);

class SignIn {
public:
    using Done = std::function<void(const std::string& error)>;  // "" signed in or refreshed, "canceled", or why not
    SignIn(AppState& state, HttpFn http, std::function<bool(const std::string& url)> open,
            std::function<void(std::function<void()>)> work, std::function<void(std::function<void()>)> post,
            std::function<std::string(size_t bytes)> random);

    // A key changed in the app's state (the session): everyone hears it (Bridge).
    std::function<void(const std::string& key, const std::string* value)> changed;

    // Opens sign-in in the browser; done once (a newer start cancels this one).
    void start(const SupabaseSite& site, Done done);
    // togeda-bridge://auth?…: false when it isn't this sign-in's (no wait, another state).
    bool back(const std::string& url);
    // A new access token from the kept refresh token. Calls asked while one runs share its answer.
    void refresh(Done done);
    void cancel();

    bool waiting() const { return !state_.empty(); }

private:
    void keep(const std::string& body, int status, const std::string& netError, const std::string& supabaseUrl, Done done);
    SupabaseSite site() const;

    AppState& app_;
    HttpFn http_;
    std::function<bool(const std::string&)> open_;
    std::function<void(std::function<void()>)> work_, post_;
    std::function<std::string(size_t)> random_;
    std::string verifier_, state_;  // the sign-in waiting for the browser
    SupabaseSite waitingSite_;
    Done waitingDone_;
    std::vector<Done> refreshing_;
};

}  // namespace bridge
