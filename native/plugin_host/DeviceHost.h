// User devices (issue #631): plug-ins a person describes and an agent builds. A device is a small graph of
// Togeda's own DSP blocks plus one-sample math, written as a .togeda-device file and compiled by the Rust side
// (crates/device) into a program text. That program is the plug-in's saved settings, so a device lives inside
// the project like any plug-in state and plays anywhere without installing anything.
//
// The program is checked again here (a project can come from anywhere): known blocks, input counts, names in
// range, a stack depth the VM can hold. Nothing in it can lock, allocate, read files or loop: process() runs the
// prepared blocks and a fixed stack VM per sample. A new program (a new version, or Claude's edit) is prepared
// off the audio thread and crossfaded in over 20 ms.
#pragma once

#include <memory>
#include <string>

#include "Host.h"

namespace bridge {

// The "Togeda" format: one plug-in id, "Togeda:Device"; what it does is in its settings.
std::unique_ptr<Host> makeDeviceHost();

// Testing and togeda-render: a device straight from its program text, ready at `rate`. Null and `error` set when
// the program doesn't check out.
std::unique_ptr<Plugin> makeDevice(const std::string& program, double rate, int maxFrames, std::string& error);

// An instrument device's voices: how many sound now and how many it has (0 and 1 for any other plug-in).
void deviceVoices(Plugin& p, int& sounding, int& voices);

}  // namespace bridge
