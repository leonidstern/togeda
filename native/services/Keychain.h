// The sign-in session in the Mac's Keychain (services/AppState.h SecretStore): one generic password per key under
// `service` ("Togeda" for the released app, as the web-view app before it, so an updated copy stays signed in).
// app-state.json then only says the key exists.
#pragma once

#include <string>

#include "AppState.h"

bridge::SecretStore macKeychain(const std::string& service = "Togeda");
