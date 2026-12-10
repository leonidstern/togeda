// One format's host, for the app's engine and the headless tool (capi/Engine.cpp, tools/daw-bridge-headless.cpp).
// Each build says which formats it has (DAW_BRIDGE_AU, DAW_BRIDGE_VST3, DAW_BRIDGE_CLAP); a format it lacks gives none.
#pragma once

#include <functional>
#include <memory>
#include <string>

#include "DeviceHost.h"
#include "Host.h"
#include "Util.h"
#ifdef DAW_BRIDGE_VST3
#include "Vst3Host.h"
#endif
#ifdef DAW_BRIDGE_CLAP
#include "ClapHost.h"
#endif

namespace bridge {

#ifdef DAW_BRIDGE_AU
std::unique_ptr<Host> makeAuHost();
#endif

// `post` runs a call on the main thread (CLAP's host callbacks).
inline std::unique_ptr<Host> makeHostFor(const std::string& format, const fs::path& dataDir,
                                         const std::function<void(std::function<void()>)>& post) {
    (void)dataDir;
    (void)post;
#ifdef DAW_BRIDGE_AU
    if (format == "AU") return makeAuHost();
#endif
#ifdef DAW_BRIDGE_VST3
    if (format == "VST3") return makeVst3Host(dataDir, pathListFrom("DAW_BRIDGE_VST3_PATH"));
#endif
#ifdef DAW_BRIDGE_CLAP
    if (format == "CLAP") return makeClapHost(dataDir, pathListFrom("DAW_BRIDGE_CLAP_PATH"), post);
#endif
    if (format == "Test") return makeTestHost();
    if (format == "Togeda") return makeDeviceHost();  // user devices (issue #631)
    return nullptr;
}

}  // namespace bridge
