#include "AlsaLib.h"

#include <dlfcn.h>

#include <cerrno>
#include <cstdlib>
#include <cstring>
#include <set>
#include <type_traits>

namespace bridge::alsa {

namespace {

void quiet(const char*, int, const char*, int, const char*, ...) {}
using ErrorHandler = void (*)(const char*, int, const char*, int, const char*, ...);

}  // namespace

const Lib* lib() {
    static const Lib* alsa = []() -> const Lib* {
        void* so = dlopen("libasound.so.2", RTLD_NOW | RTLD_LOCAL);
        if (!so) return nullptr;
        static Lib a;
        bool ok = true;
        const auto sym = [&](auto& f, const char* name) {
            f = reinterpret_cast<std::remove_reference_t<decltype(f)>>(dlsym(so, name));
            ok = ok && f != nullptr;
        };
        sym(a.pcmOpen, "snd_pcm_open");
        sym(a.pcmClose, "snd_pcm_close");
        sym(a.pcmSetParams, "snd_pcm_set_params");
        sym(a.pcmGetParams, "snd_pcm_get_params");
        sym(a.pcmWritei, "snd_pcm_writei");
        sym(a.pcmReadi, "snd_pcm_readi");
        sym(a.pcmRecover, "snd_pcm_recover");
        sym(a.pcmDelay, "snd_pcm_delay");
        sym(a.pcmDrop, "snd_pcm_drop");
        sym(a.pcmDrain, "snd_pcm_drain");
        sym(a.pcmStart, "snd_pcm_start");
        sym(a.pcmLink, "snd_pcm_link");
        sym(a.pcmUnlink, "snd_pcm_unlink");
        sym(a.hwParamsMalloc, "snd_pcm_hw_params_malloc");
        sym(a.hwParamsFree, "snd_pcm_hw_params_free");
        sym(a.hwParamsAny, "snd_pcm_hw_params_any");
        sym(a.hwParamsChannelsMax, "snd_pcm_hw_params_get_channels_max");
        sym(a.nameHint, "snd_device_name_hint");
        sym(a.nameGetHint, "snd_device_name_get_hint");
        sym(a.nameFreeHint, "snd_device_name_free_hint");
        sym(a.strerror, "snd_strerror");
        sym(a.seqOpen, "snd_seq_open");
        sym(a.seqClose, "snd_seq_close");
        sym(a.seqSetClientName, "snd_seq_set_client_name");
        sym(a.seqClientId, "snd_seq_client_id");
        sym(a.seqCreateSimplePort, "snd_seq_create_simple_port");
        sym(a.seqDeleteSimplePort, "snd_seq_delete_simple_port");
        sym(a.seqConnectFrom, "snd_seq_connect_from");
        sym(a.seqDisconnectFrom, "snd_seq_disconnect_from");
        sym(a.seqEventInput, "snd_seq_event_input");
        sym(a.seqEventOutputDirect, "snd_seq_event_output_direct");
        sym(a.seqPollCount, "snd_seq_poll_descriptors_count");
        sym(a.seqPollDescriptors, "snd_seq_poll_descriptors");
        sym(a.clientInfoMalloc, "snd_seq_client_info_malloc");
        sym(a.clientInfoFree, "snd_seq_client_info_free");
        sym(a.clientInfoSetClient, "snd_seq_client_info_set_client");
        sym(a.clientInfoGetClient, "snd_seq_client_info_get_client");
        sym(a.clientInfoGetName, "snd_seq_client_info_get_name");
        sym(a.queryNextClient, "snd_seq_query_next_client");
        sym(a.portInfoMalloc, "snd_seq_port_info_malloc");
        sym(a.portInfoFree, "snd_seq_port_info_free");
        sym(a.portInfoSetClient, "snd_seq_port_info_set_client");
        sym(a.portInfoSetPort, "snd_seq_port_info_set_port");
        sym(a.portInfoGetPort, "snd_seq_port_info_get_port");
        sym(a.portInfoGetCapability, "snd_seq_port_info_get_capability");
        sym(a.portInfoGetName, "snd_seq_port_info_get_name");
        sym(a.queryNextPort, "snd_seq_query_next_port");
        sym(a.midiNew, "snd_midi_event_new");
        sym(a.midiFree, "snd_midi_event_free");
        sym(a.midiResetEncode, "snd_midi_event_reset_encode");
        sym(a.midiResetDecode, "snd_midi_event_reset_decode");
        sym(a.midiNoStatus, "snd_midi_event_no_status");
        sym(a.midiEncode, "snd_midi_event_encode");
        sym(a.midiDecode, "snd_midi_event_decode");
        // ALSA's own lines on stderr ("cannot find card '0'", eight of them on a computer with no sound card).
        int (*setErrorHandler)(ErrorHandler) = nullptr;
        sym(setErrorHandler, "snd_lib_error_set_handler");
        if (ok) setErrorHandler(quiet);
        return ok ? &a : nullptr;
    }();
    return alsa;
}

namespace {

std::string hint(const Lib& a, const void* h, const char* key) {
    char* s = a.nameGetHint(h, key);
    if (!s) return {};
    std::string out = s;
    std::free(s);
    return out;
}

bool opens(const Lib& a, const std::string& id, bool capture) {
    Pcm* pcm = nullptr;
    const int e = a.pcmOpen(&pcm, id.c_str(), capture ? Lib::kCapture : Lib::kPlayback, Lib::kNonblock);
    if (e >= 0) {
        a.pcmClose(pcm);
        return true;
    }
    return e == -EBUSY;  // there, but another program has it (a sound server)
}

}  // namespace

std::vector<PcmDevice> pcmDevices(const Lib& a, bool capture) {
    std::vector<PcmDevice> out;
    void** hints = nullptr;
    if (a.nameHint(-1, "pcm", &hints) < 0 || !hints) return out;
    std::set<std::string> seen;
    for (void** h = hints; *h; ++h) {
        std::string id = hint(a, *h, "NAME");
        const std::string ioid = hint(a, *h, "IOID");
        if (id.empty() || (!ioid.empty() && ioid != (capture ? "Input" : "Output"))) continue;
        // A card's own device as plughw (any format, rate and channel count); plug-in devices only when they stand
        // for the whole system (default, pipewire, pulse) or someone named them in their own configuration.
        const bool card = id.rfind("hw:", 0) == 0;
        if (card) id = "plug" + id;
        const bool system = id == "default" || id == "pipewire" || id == "pulse" || id == "jack";
        const bool user = id.find(':') == std::string::npos && id != "null" && !system;
        const bool blue = id.find("bluealsa") != std::string::npos;
        if (!card && !system && !user && !blue) continue;
        if (!seen.insert(id).second) continue;
        if (!system && !opens(a, id, capture)) continue;
        std::string desc = hint(a, *h, "DESC");
        // "Scarlett 2i2 USB, USB Audio\nUSB Audio": the card's line, then what the device is.
        std::string name = desc.substr(0, desc.find('\n'));
        if (name.empty()) name = id;
        if (id == "default") name = capture ? "System Input" : "System Output";
        out.push_back({id, name, blue});
    }
    a.nameFreeHint(hints);
    return out;
}

int pcmChannels(const Lib& a, const std::string& id, bool capture) {
    Pcm* pcm = nullptr;
    if (a.pcmOpen(&pcm, id.c_str(), capture ? Lib::kCapture : Lib::kPlayback, Lib::kNonblock) < 0) return 2;
    HwParams* p = nullptr;
    unsigned max = 2;
    if (a.hwParamsMalloc(&p) >= 0) {
        if (a.hwParamsAny(pcm, p) < 0 || a.hwParamsChannelsMax(p, &max) < 0) max = 2;
        a.hwParamsFree(p);
    }
    a.pcmClose(pcm);
    return max == 0 || max > 32 ? 2 : int(max);
}

}  // namespace bridge::alsa
