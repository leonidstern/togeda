// Sound systems on Linux (Leo 2026-12-11, "do plugins and inserts and native things"): Togeda talks to PipeWire
// itself (io/PipeWireLib.h), to JACK through PipeWire's own JACK library (io/JackLib.h, never JACK2's, which is LGPL)
// and to ALSA (io/AlsaLib.h). The Audio menu's Sound System picks one; every device id says which it belongs to:
// "pw:<node name>", "jack:<client name>", anything else ALSA's own name ("default", "plughw:CARD=USB,DEV=0"). A bare
// "pw:" or "jack:" is that system's own default device; "" is the first system this computer runs (PipeWire, else
// ALSA). The output (NativeOut), the microphone and the Hardware Interface (Hardware.h) follow the same ids.
#pragma once

#include <memory>
#include <string>
#include <vector>

namespace bridge {

class NativeOut;

namespace linux_audio {

enum class System { Alsa, PipeWire, Jack };

inline System systemOf(const std::string& id) {
    if (id.rfind("pw:", 0) == 0) return System::PipeWire;
    if (id.rfind("jack:", 0) == 0) return System::Jack;
    return System::Alsa;
}
inline const char* prefix(System s) { return s == System::PipeWire ? "pw:" : s == System::Jack ? "jack:" : "alsa:"; }
inline const char* name(System s) { return s == System::PipeWire ? "PipeWire" : s == System::Jack ? "JACK" : "ALSA"; }
// The part of an id after its system's prefix ("" for the system's default). ALSA's "alsa:" is the system's default too.
inline std::string device(const std::string& id) {
    if (id == "alsa:") return "";
    const System s = systemOf(id);
    return s == System::Alsa ? id : id.substr(std::string(prefix(s)).size());
}

// The systems this computer runs now, in the Audio menu's order (PipeWire, JACK, ALSA).
std::vector<System> available();
// What "" means: PipeWire when it runs, else ALSA (TOGEDA_AUDIO_SYSTEM=pipewire|jack|alsa first).
System preferred();
// The system the output plays through now (preferred() until the output starts): the microphone and the Hardware
// Interface list its devices and open "" there.
System current();
void setCurrent(System s);

}  // namespace linux_audio

// Each system's output; nullptr with why when it can't play here (NativeOutAlsa.cpp, NativeOutPipeWire.cpp,
// NativeOutJack.cpp).
std::unique_ptr<NativeOut> makeAlsaOut(int rate, std::string& why);
std::unique_ptr<NativeOut> makePipeWireOut(int rate, std::string& why);
std::unique_ptr<NativeOut> makeJackOut(int rate, std::string& why);
// The output that moves between them as the Output Device's id asks (NativeOutLinux.cpp).
std::unique_ptr<NativeOut> makeLinuxOut(int rate, std::string& why);

}  // namespace bridge
