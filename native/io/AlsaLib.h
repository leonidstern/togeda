// libasound, opened at run time (dlopen) so the build needs no ALSA headers and a computer without it (CI,
// containers) still runs: the sound output (NativeOutAlsa.cpp), the microphone and audio interface
// (plugin_host/HardwareAlsa.cpp) and MIDI (MidiAlsa.cpp) share this one loader. Only the calls Togeda makes, with
// ALSA's own values for the enums (alsa/pcm.h, alsa/seq.h, alsa/seq_event.h). Linux only.
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace bridge::alsa {

using Pcm = void;
using Seq = void;
using MidiCodec = void;
using HwParams = void;
using ClientInfo = void;
using PortInfo = void;

// snd_seq_event_t: the kernel's struct snd_seq_event, 28 bytes. Togeda fills only the header; the MIDI codec
// fills the rest.
struct SeqEvent {
    uint8_t type = 0, flags = 0, tag = 0, queue = 0;
    uint32_t sec = 0, nsec = 0;  // or a tick in `sec`
    uint8_t srcClient = 0, srcPort = 0, dstClient = 0, dstPort = 0;
    uint8_t data[12] = {};
};
static_assert(sizeof(SeqEvent) == 28, "snd_seq_event_t is 28 bytes");

struct Lib {
    // PCM
    int (*pcmOpen)(Pcm**, const char*, int, int) = nullptr;
    int (*pcmClose)(Pcm*) = nullptr;
    int (*pcmSetParams)(Pcm*, int, int, unsigned, unsigned, int, unsigned) = nullptr;
    int (*pcmGetParams)(Pcm*, unsigned long*, unsigned long*) = nullptr;
    long (*pcmWritei)(Pcm*, const void*, unsigned long) = nullptr;
    long (*pcmReadi)(Pcm*, void*, unsigned long) = nullptr;
    int (*pcmRecover)(Pcm*, int, int) = nullptr;
    int (*pcmDelay)(Pcm*, long*) = nullptr;
    int (*pcmDrop)(Pcm*) = nullptr;
    int (*pcmDrain)(Pcm*) = nullptr;
    int (*pcmStart)(Pcm*) = nullptr;
    int (*pcmLink)(Pcm*, Pcm*) = nullptr;
    int (*pcmUnlink)(Pcm*) = nullptr;
    int (*hwParamsMalloc)(HwParams**) = nullptr;
    void (*hwParamsFree)(HwParams*) = nullptr;
    int (*hwParamsAny)(Pcm*, HwParams*) = nullptr;
    int (*hwParamsChannelsMax)(const HwParams*, unsigned*) = nullptr;
    int (*nameHint)(int, const char*, void***) = nullptr;
    char* (*nameGetHint)(const void*, const char*) = nullptr;
    int (*nameFreeHint)(void**) = nullptr;
    const char* (*strerror)(int) = nullptr;
    // Sequencer
    int (*seqOpen)(Seq**, const char*, int, int) = nullptr;
    int (*seqClose)(Seq*) = nullptr;
    int (*seqSetClientName)(Seq*, const char*) = nullptr;
    int (*seqClientId)(Seq*) = nullptr;
    int (*seqCreateSimplePort)(Seq*, const char*, unsigned, unsigned) = nullptr;
    int (*seqDeleteSimplePort)(Seq*, int) = nullptr;
    int (*seqConnectFrom)(Seq*, int, int, int) = nullptr;
    int (*seqDisconnectFrom)(Seq*, int, int, int) = nullptr;
    int (*seqEventInput)(Seq*, SeqEvent**) = nullptr;
    int (*seqEventOutputDirect)(Seq*, SeqEvent*) = nullptr;
    int (*seqPollCount)(Seq*, short) = nullptr;
    int (*seqPollDescriptors)(Seq*, void*, unsigned, short) = nullptr;
    int (*clientInfoMalloc)(ClientInfo**) = nullptr;
    void (*clientInfoFree)(ClientInfo*) = nullptr;
    void (*clientInfoSetClient)(ClientInfo*, int) = nullptr;
    int (*clientInfoGetClient)(const ClientInfo*) = nullptr;
    const char* (*clientInfoGetName)(ClientInfo*) = nullptr;
    int (*queryNextClient)(Seq*, ClientInfo*) = nullptr;
    int (*portInfoMalloc)(PortInfo**) = nullptr;
    void (*portInfoFree)(PortInfo*) = nullptr;
    void (*portInfoSetClient)(PortInfo*, int) = nullptr;
    void (*portInfoSetPort)(PortInfo*, int) = nullptr;
    int (*portInfoGetPort)(const PortInfo*) = nullptr;
    unsigned (*portInfoGetCapability)(const PortInfo*) = nullptr;
    const char* (*portInfoGetName)(const PortInfo*) = nullptr;
    int (*queryNextPort)(Seq*, PortInfo*) = nullptr;
    int (*midiNew)(size_t, MidiCodec**) = nullptr;
    void (*midiFree)(MidiCodec*) = nullptr;
    void (*midiResetEncode)(MidiCodec*) = nullptr;
    void (*midiResetDecode)(MidiCodec*) = nullptr;
    void (*midiNoStatus)(MidiCodec*, int) = nullptr;
    long (*midiEncode)(MidiCodec*, const unsigned char*, long, SeqEvent*) = nullptr;
    long (*midiDecode)(MidiCodec*, unsigned char*, long, const SeqEvent*) = nullptr;

    // alsa/pcm.h
    static constexpr int kPlayback = 0, kCapture = 1, kNonblock = 1, kFloatLE = 14, kInterleaved = 3;
    // alsa/seq.h, alsa/seq_event.h
    static constexpr int kSeqOutput = 1, kSeqInput = 2, kSeqDuplex = 3, kSeqNonblock = 1;
    static constexpr unsigned kCapRead = 1u << 0, kCapWrite = 1u << 1, kCapSubsRead = 1u << 5, kCapSubsWrite = 1u << 6,
                              kCapNoExport = 1u << 7;
    static constexpr unsigned kTypeMidiGeneric = 1u << 1, kTypeApplication = 1u << 20;
    static constexpr uint8_t kQueueDirect = 253, kEvNone = 0, kEvClientStart = 60, kEvClientExit = 61,
                             kEvClientChange = 62, kEvPortStart = 63, kEvPortExit = 64, kEvPortChange = 65;
    static constexpr int kClientSystem = 0, kPortAnnounce = 1;
};

// libasound, or nullptr when it isn't on this computer. ALSA's own lines on stderr are silenced: callers say what
// went wrong in their own words.
const Lib* lib();

// A PCM ALSA lists (snd_device_name_hint): its name to open ("default", "plughw:CARD=USB,DEV=0", "pipewire") and a
// name for people ("Scarlett 2i2 USB"). Hardware devices are listed as plughw (converting format and rate), checked
// to open in that direction; plug-in devices without a card (dmix, surround71, ...) are left out.
struct PcmDevice {
    std::string id, name;
    bool bluetooth = false;  // BlueALSA (device_pick skips its microphone)
};
std::vector<PcmDevice> pcmDevices(const Lib& a, bool capture);

// The most channels a device takes in a direction, 2 for plug-in devices that take any number (and on errors).
int pcmChannels(const Lib& a, const std::string& id, bool capture);

}  // namespace bridge::alsa
