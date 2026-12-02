// Plug-in helpers join the output device's audio workgroup (Leo 2026-12-02, recs 18). A workgroup is a Mach object:
// the app hands helpers a send right to it through a rendezvous service of its own (as Chromium's
// MachPortRendezvousServer does), and a helper makes its own os_workgroup_t from that port and publishes it with
// audio_priority::setDevice, so its instance threads join it in RealtimeThread::begin as the app's chain threads do.
//
// - The app (RemoteHost.cpp): serve() checks in "com.togeda.workgroup.<pid>" once; a thread answers each ask with the
//   workgroup NativeOut published at that moment (audio_priority::takeDeviceWorkgroup) and its period.
// - A live helper is told {"t":"workgroup","service":…} when it starts and each time the device changes; it calls
//   fetch(service). Print helpers (exports, Commit, Render) are never told and run at DAW_BRIDGE_RT=background.
//
// Mac only (macOS 11+); elsewhere serve() is "" and fetch() does nothing.
#pragma once

#include <string>

namespace bridge::workgroup {

// The app: the rendezvous service's name, started on the first call; "" where there is none.
std::string serve();

// A helper: asks `service` for the device's workgroup now and publishes it here (or clears it when the app has no
// device). False when the service didn't answer within a second.
bool fetch(const std::string& service);

}  // namespace bridge::workgroup
