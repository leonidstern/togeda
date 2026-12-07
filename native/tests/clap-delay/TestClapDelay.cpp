// "Test CLAP Delay": the bridge's CLAP test plug-in, like the VST3 SDK's
// ADelay. Output = input exactly `Delay` seconds later (0..1 s, default 1 s).
// It also has a bypass parameter, which the bridge must hide, and keeps the
// delay in its state.

#include <clap/clap.h>

#include "Probe.h"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <thread>
#include <vector>

namespace {

constexpr clap_id kDelay = 1, kBypass = 2;

struct Delay {
    clap_plugin_t plugin{};
    const clap_host_t* host = nullptr;
    double rate = 48000;
    double delay = 1.0;  // seconds
    bool bypass = false;
    std::vector<float> line[2];
    size_t pos = 0;
    FILE* probe = nullptr;  // TEST_CLAP_PROBE: one ProbeRecord a process call (Probe.h)

    void clear() {
        for (auto& l : line) std::fill(l.begin(), l.end(), 0.0f);
        pos = 0;
    }
    void apply(const clap_input_events_t* in) {
        for (uint32_t i = 0, n = in->size(in); i < n; ++i) {
            const clap_event_header_t* h = in->get(in, i);
            if (h->space_id != CLAP_CORE_EVENT_SPACE_ID || h->type != CLAP_EVENT_PARAM_VALUE) continue;
            const auto* e = reinterpret_cast<const clap_event_param_value_t*>(h);
            if (e->param_id == kDelay) delay = std::fmin(1.0, std::fmax(0.0, e->value));
            if (e->param_id == kBypass) bypass = e->value >= 0.5;
        }
    }
};

Delay* self(const clap_plugin_t* p) { return static_cast<Delay*>(p->plugin_data); }

const char* const kFeatures[] = {CLAP_PLUGIN_FEATURE_AUDIO_EFFECT, CLAP_PLUGIN_FEATURE_DELAY,
                                 CLAP_PLUGIN_FEATURE_STEREO, nullptr};
const clap_plugin_descriptor_t kDesc = {CLAP_VERSION_INIT, "com.dawbridge.test-delay", "Test CLAP Delay", "DAW Bridge",
                                        "", "", "", "1.0.0", "Delays audio by up to one second.", kFeatures};

// ---------- Extensions ----------

uint32_t portCount(const clap_plugin_t*, bool) { return 1; }
bool portGet(const clap_plugin_t*, uint32_t index, bool isInput, clap_audio_port_info_t* info) {
    if (index != 0) return false;
    info->id = isInput ? 0 : 1;
    std::snprintf(info->name, sizeof info->name, "%s", isInput ? "In" : "Out");
    info->flags = CLAP_AUDIO_PORT_IS_MAIN;
    info->channel_count = 2;
    info->port_type = CLAP_PORT_STEREO;
    info->in_place_pair = CLAP_INVALID_ID;
    return true;
}
const clap_plugin_audio_ports_t kPorts = {portCount, portGet};

uint32_t paramCount(const clap_plugin_t*) { return 2; }
bool paramInfo(const clap_plugin_t*, uint32_t index, clap_param_info_t* info) {
    std::memset(info, 0, sizeof *info);
    if (index == 0) {
        info->id = kDelay;
        info->flags = CLAP_PARAM_IS_AUTOMATABLE;
        std::snprintf(info->name, sizeof info->name, "Delay");
        info->min_value = 0;
        info->max_value = 1;
        info->default_value = 1;
        return true;
    }
    if (index == 1) {
        info->id = kBypass;
        info->flags = CLAP_PARAM_IS_BYPASS | CLAP_PARAM_IS_STEPPED | CLAP_PARAM_IS_AUTOMATABLE;
        std::snprintf(info->name, sizeof info->name, "Bypass");
        info->max_value = 1;
        return true;
    }
    return false;
}
bool paramValue(const clap_plugin_t* p, clap_id id, double* v) {
    if (id == kDelay) *v = self(p)->delay;
    else if (id == kBypass) *v = self(p)->bypass ? 1 : 0;
    else return false;
    return true;
}
bool paramText(const clap_plugin_t*, clap_id id, double v, char* out, uint32_t size) {
    if (id == kDelay) std::snprintf(out, size, "%.3f s", v);
    else if (id == kBypass) std::snprintf(out, size, "%s", v >= 0.5 ? "On" : "Off");
    else return false;
    return true;
}
bool paramFromText(const clap_plugin_t*, clap_id, const char* text, double* v) {
    *v = std::atof(text);
    return true;
}
void paramFlush(const clap_plugin_t* p, const clap_input_events_t* in, const clap_output_events_t*) { self(p)->apply(in); }
const clap_plugin_params_t kParams = {paramCount, paramInfo, paramValue, paramText, paramFromText, paramFlush};

bool stateSave(const clap_plugin_t* p, const clap_ostream_t* s) {
    const double d = self(p)->delay;
    return s->write(s, &d, sizeof d) == sizeof d;
}
bool stateLoad(const clap_plugin_t* p, const clap_istream_t* s) {
    double d = 0;
    if (s->read(s, &d, sizeof d) != sizeof d) return false;
    self(p)->delay = std::fmin(1.0, std::fmax(0.0, d));
    return true;
}
const clap_plugin_state_t kState = {stateSave, stateLoad};

// ---------- Plug-in ----------

bool init(const clap_plugin_t*) { return true; }
void destroy(const clap_plugin_t* p) {
    if (self(p)->probe) std::fclose(self(p)->probe);
    delete self(p);
}
bool activate(const clap_plugin_t* p, double rate, uint32_t, uint32_t) {
    Delay* d = self(p);
    d->rate = rate;
    for (auto& l : d->line) l.assign(size_t(rate) + 1, 0.0f);
    d->pos = 0;
    if (const char* f = std::getenv("TEST_CLAP_PROBE"); f && !d->probe) d->probe = std::fopen(f, "wb");
    return true;
}
void deactivate(const clap_plugin_t*) {}
bool startProcessing(const clap_plugin_t*) { return true; }
void stopProcessing(const clap_plugin_t*) {}
void reset(const clap_plugin_t* p) { self(p)->clear(); }

clap_process_status process(const clap_plugin_t* p, const clap_process_t* pr) {
    Delay* d = self(p);
    d->apply(pr->in_events);
    if (d->probe) {  // a test plug-in: the file write is fine here
        ProbeRecord r;
        r.frames = int32_t(pr->frames_count);
        if (const clap_event_transport_t* t = pr->transport) {
            r.hasTransport = 1;
            r.songBeats = double(t->song_pos_beats) / double(CLAP_BEATTIME_FACTOR);
            r.songSeconds = double(t->song_pos_seconds) / double(CLAP_SECTIME_FACTOR);
            r.tempo = t->tempo;
            r.barStart = double(t->bar_start) / double(CLAP_BEATTIME_FACTOR);
            r.barNumber = t->bar_number;
            r.flags = t->flags;
            r.sigNum = t->tsig_num;
            r.sigDen = t->tsig_denom;
        }
        std::fwrite(&r, sizeof r, 1, d->probe);
        std::fflush(d->probe);
    }
    if (pr->audio_inputs_count < 1 || pr->audio_outputs_count < 1) return CLAP_PROCESS_ERROR;
    float* const* in = pr->audio_inputs[0].data32;
    float* const* out = pr->audio_outputs[0].data32;
    const size_t size = d->line[0].size();
    const size_t lag = size_t(std::lround(d->delay * d->rate));
    for (uint32_t i = 0; i < pr->frames_count; ++i) {
        for (int c = 0; c < 2; ++c) {
            const float x = in[c][i];
            d->line[c][d->pos] = x;
            out[c][i] = d->bypass ? x : d->line[c][(d->pos + size - lag) % size];
        }
        d->pos = (d->pos + 1) % size;
    }
    return CLAP_PROCESS_CONTINUE;
}

// TEST_CLAP_EMPTY_EXTENSIONS: a tail and a latency with no functions in them, as Pro-Q 3's CLAP gives a tail
// (clap-host-test: the host must not call them).
const clap_plugin_tail_t kEmptyTail = {nullptr};
const clap_plugin_latency_t kEmptyLatency = {nullptr};

const void* extension(const clap_plugin_t*, const char* id) {
    if (std::getenv("TEST_CLAP_EMPTY_EXTENSIONS")) {
        if (!std::strcmp(id, CLAP_EXT_TAIL)) return &kEmptyTail;
        if (!std::strcmp(id, CLAP_EXT_LATENCY)) return &kEmptyLatency;
    }
    if (!std::strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &kPorts;
    if (!std::strcmp(id, CLAP_EXT_PARAMS)) return &kParams;
    if (!std::strcmp(id, CLAP_EXT_STATE)) return &kState;
    return nullptr;
}
void onMainThread(const clap_plugin_t*) {}

// ---------- "Test CLAP Synth": an instrument (Leo 2026-11-28), a square wave at 0.25 per held note ----------

struct Synth {
    clap_plugin_t plugin;
    double rate = 48000, inc[128] = {}, ph[128] = {};
};
Synth* synth(const clap_plugin_t* p) { return static_cast<Synth*>(p->plugin_data); }
const char* const kSynthFeatures[] = {CLAP_PLUGIN_FEATURE_INSTRUMENT, CLAP_PLUGIN_FEATURE_SYNTHESIZER, CLAP_PLUGIN_FEATURE_STEREO, nullptr};
const clap_plugin_descriptor_t kSynthDesc = {CLAP_VERSION_INIT, "com.dawbridge.test-synth", "Test CLAP Synth", "DAW Bridge",
                                             "", "", "", "1.0.0", "A square wave per note.", kSynthFeatures};
uint32_t synthPortCount(const clap_plugin_t*, bool isInput) { return isInput ? 0 : 1; }
bool synthPortGet(const clap_plugin_t*, uint32_t index, bool isInput, clap_audio_port_info_t* info) {
    if (isInput || index != 0) return false;
    info->id = 1;
    std::snprintf(info->name, sizeof info->name, "Out");
    info->flags = CLAP_AUDIO_PORT_IS_MAIN;
    info->channel_count = 2;
    info->port_type = CLAP_PORT_STEREO;
    info->in_place_pair = CLAP_INVALID_ID;
    return true;
}
const clap_plugin_audio_ports_t kSynthPorts = {synthPortCount, synthPortGet};
uint32_t notePortCount(const clap_plugin_t*, bool isInput) { return isInput ? 1 : 0; }
bool notePortGet(const clap_plugin_t*, uint32_t index, bool isInput, clap_note_port_info_t* info) {
    if (!isInput || index != 0) return false;
    info->id = 0;
    info->supported_dialects = CLAP_NOTE_DIALECT_CLAP;
    info->preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    std::snprintf(info->name, sizeof info->name, "Notes");
    return true;
}
const clap_plugin_note_ports_t kNotePorts = {notePortCount, notePortGet};
bool synthActivate(const clap_plugin_t* p, double rate, uint32_t, uint32_t) { synth(p)->rate = rate; return true; }
void synthReset(const clap_plugin_t* p) { std::fill(std::begin(synth(p)->inc), std::end(synth(p)->inc), 0.0); }
clap_process_status synthProcess(const clap_plugin_t* p, const clap_process_t* pr) {
    Synth* s = synth(p);
    if (pr->audio_outputs_count < 1) return CLAP_PROCESS_ERROR;
    float* const* out = pr->audio_outputs[0].data32;
    const uint32_t n = pr->in_events ? pr->in_events->size(pr->in_events) : 0;
    uint32_t e = 0;
    for (uint32_t i = 0; i < pr->frames_count; ++i) {
        for (; e < n; ++e) {
            const clap_event_header_t* h = pr->in_events->get(pr->in_events, e);
            if (h->time > i) break;
            if (h->space_id != CLAP_CORE_EVENT_SPACE_ID || (h->type != CLAP_EVENT_NOTE_ON && h->type != CLAP_EVENT_NOTE_OFF)) continue;
            const auto* ne = reinterpret_cast<const clap_event_note_t*>(h);
            if (ne->key < 0 || ne->key > 127) continue;
            s->inc[ne->key] = h->type == CLAP_EVENT_NOTE_ON ? std::pow(2.0, (ne->key - 69) / 12.0) * 440.0 / s->rate : 0.0;
            s->ph[ne->key] = 0;
        }
        float v = 0;
        for (int k = 0; k < 128; ++k)
            if (s->inc[k] > 0) { v += s->ph[k] < 0.5 ? 0.25f : -0.25f; s->ph[k] = std::fmod(s->ph[k] + s->inc[k], 1.0); }
        out[0][i] = out[1][i] = v;
    }
    return CLAP_PROCESS_CONTINUE;
}
const void* synthExtension(const clap_plugin_t*, const char* id) {
    if (!std::strcmp(id, CLAP_EXT_AUDIO_PORTS)) return &kSynthPorts;
    if (!std::strcmp(id, CLAP_EXT_NOTE_PORTS)) return &kNotePorts;
    return nullptr;
}
void synthDestroy(const clap_plugin_t* p) { delete synth(p); }

// ---------- Factory and entry ----------

uint32_t count(const clap_plugin_factory_t*) { return 2; }
const clap_plugin_descriptor_t* descriptor(const clap_plugin_factory_t*, uint32_t index) {
    return index == 0 ? &kDesc : index == 1 ? &kSynthDesc : nullptr;
}
const clap_plugin_t* create(const clap_plugin_factory_t*, const clap_host_t* host, const char* id) {
    if (std::strcmp(id, kSynthDesc.id) == 0) {
        auto* s = new Synth();
        s->plugin = {&kSynthDesc, s, init, synthDestroy, synthActivate, deactivate, startProcessing, stopProcessing, synthReset,
                     synthProcess, synthExtension, onMainThread};
        return &s->plugin;
    }
    if (std::strcmp(id, kDesc.id) != 0) return nullptr;
    auto* d = new Delay();
    d->host = host;
    d->plugin = {&kDesc, d, init, destroy, activate, deactivate, startProcessing, stopProcessing, reset, process,
                 extension, onMainThread};
    return &d->plugin;
}
const clap_plugin_factory_t kFactory = {count, descriptor, create};

// Scan tests (bridge-e2e): a copy named "...Hangs..." never finishes loading
// and one named "...Crashes..." crashes, as some real plug-ins do in a scan.
bool entryInit(const char* path) {
    const std::string p = path ? path : "";
    if (p.find("Hangs") != std::string::npos)
        for (;;) std::this_thread::sleep_for(std::chrono::seconds(1));
    if (p.find("Crashes") != std::string::npos) *static_cast<volatile int*>(nullptr) = 0;
    return true;
}
void entryDeinit() {}
const void* entryFactory(const char* id) { return std::strcmp(id, CLAP_PLUGIN_FACTORY_ID) == 0 ? &kFactory : nullptr; }

}  // namespace

extern "C" CLAP_EXPORT const clap_plugin_entry_t clap_entry = {CLAP_VERSION_INIT, entryInit, entryDeinit, entryFactory};
