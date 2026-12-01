// The mix's M4A copy for an export made in the app (services/NativeExport.h): AAC at 256 kbps with Apple's
// encoder (AudioToolbox), which writes the priming as the file's own edit list, as Music and Logic read it.
#pragma once
#include <string>

namespace bridge {
// Writes `m4a` from the WAV `wav` (16, 24-bit or float, any chunks), on the calling thread: "" when written,
// else why not (nothing is left at `m4a` then).
std::string macM4a(const std::string& wav, const std::string& m4a);
}  // namespace bridge
