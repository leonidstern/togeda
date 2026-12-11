// The sign-in session in the desktop's keyring on Linux (services/AppState.h SecretStore): the Secret Service
// (GNOME Keyring, KWallet) through libsecret, one password per key under the attribute service = `service`, as the
// Mac's Keychain items (services/Keychain.h). libsecret is opened when Togeda runs, not linked: without it, or without
// a keyring, `secretService` gives an empty store and the session stays in app-state's 0600 file.
#pragma once

#include <optional>
#include <string>

#include "AppState.h"

namespace bridge {
// Empty (read and write unset) when libsecret can't be loaded.
SecretStore secretService(const std::string& service = "Togeda");
}  // namespace bridge
