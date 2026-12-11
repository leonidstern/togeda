// JACK, opened at run time from PipeWire's own JACK library only (pipewire-jack, MIT): the JACK library that comes
// with JACK2 is LGPL, so Togeda never loads it, not even to look (CLAUDE.md, permissive licences only). PipeWire's is
// found beside libpipewire (<libdir>/pipewire-0.3/jack/libjack.so.0, Debian and Ubuntu) or as the system's
// libjack.so.0 when that file is PipeWire's (it names libpipewire-0.3.so.0; Fedora and Arch install it there). The
// calls are JACK's public API, declared here by their documented signatures. The output (NativeOutJack.cpp) and the
// microphone and interface (plugin_host/HardwareJack.cpp) use it; MIDI from JACK programs reaches Togeda through
// PipeWire (MidiPipeWire.cpp), the same ports. Linux only.
#pragma once

#include <cstdint>
#include <string>
#include <vector>

namespace bridge::jack {

using Client = void;
using Port = void;

struct LatencyRange {
    uint32_t min, max;
};

struct Lib {
    Client* (*clientOpen)(const char* name, int options, int* status, ...) = nullptr;
    int (*clientClose)(Client*) = nullptr;
    int (*setProcessCallback)(Client*, int (*)(uint32_t frames, void*), void*) = nullptr;
    void (*onShutdown)(Client*, void (*)(void*), void*) = nullptr;
    int (*setPortRegistrationCallback)(Client*, void (*)(uint32_t, int, void*), void*) = nullptr;
    Port* (*portRegister)(Client*, const char* name, const char* type, unsigned long flags, unsigned long size) = nullptr;
    void* (*portGetBuffer)(Port*, uint32_t frames) = nullptr;
    const char* (*portName)(const Port*) = nullptr;
    void (*portGetLatencyRange)(Port*, int mode, LatencyRange*) = nullptr;
    int (*activate)(Client*) = nullptr;
    int (*deactivate)(Client*) = nullptr;
    int (*connect)(Client*, const char* source, const char* destination) = nullptr;
    const char** (*getPorts)(Client*, const char* namePattern, const char* typePattern, unsigned long flags) = nullptr;
    Port* (*portByName)(Client*, const char*) = nullptr;
    int (*portFlags)(const Port*) = nullptr;
    void (*free)(void*) = nullptr;
    uint32_t (*getSampleRate)(Client*) = nullptr;
    uint32_t (*getBufferSize)(Client*) = nullptr;
    int (*setBufferSize)(Client*, uint32_t) = nullptr;
    int (*getCycleTimes)(const Client*, uint32_t* frames, uint64_t* usecs, uint64_t* next, float* period) = nullptr;

    // jack/types.h
    static constexpr int kNoStartServer = 0x01;
    static constexpr unsigned long kIsInput = 0x1, kIsOutput = 0x2, kIsPhysical = 0x4;
    static constexpr int kCaptureLatency = 0, kPlaybackLatency = 1;
    static constexpr const char* kAudio = "32 bit float mono audio";
};

// PipeWire's libjack, or nullptr when it isn't installed (or the system's libjack is JACK2's).
const Lib* lib();
// JACK can play: PipeWire's library is here and PipeWire runs (it is the JACK server).
bool running();

// A JACK "device": a client with physical ports (a sound card as PipeWire shows it to JACK programs), named as JACK
// names it, with its playback (ins) and capture (outs) ports in order.
struct Device {
    std::string name;
    std::vector<std::string> playback, capture;
};
std::vector<Device> devices(const Lib& a, Client* c);
// The ports of the device named `name` ("" for the default: PipeWire's default output's, else the first device's).
const Device* find(const std::vector<Device>& ds, const std::string& name, bool capture);

}  // namespace bridge::jack
