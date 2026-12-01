// The sign-in session in the Mac's Keychain (services/AppState.h SecretStore): one generic password per key, service
// "Togeda", only this app's. app-state.json then only says the key exists.
#pragma once

#include "AppState.h"

bridge::SecretStore macKeychain();
