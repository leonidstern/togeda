// PipeWire's libjack by dlopen (JackLib.h).
#include "JackLib.h"

#include <dlfcn.h>

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <map>

#include "PipeWireLib.h"

namespace bridge::jack {

namespace {

template <typename F>
bool sym(void* h, F& f, const char* name) {
    f = reinterpret_cast<F>(dlsym(h, name));
    return f != nullptr;
}

// A file that names libpipewire-0.3.so.0 among what it needs is PipeWire's libjack; JACK2's never does. Only read,
// never loaded, so JACK2's library stays untouched.
bool pipewiresOwn(const std::string& path) {
    std::ifstream f(path, std::ios::binary);
    if (!f) return false;
    const std::string bytes((std::istreambuf_iterator<char>(f)), std::istreambuf_iterator<char>());
    return bytes.find("libpipewire-0.3.so.0") != std::string::npos;
}

std::string pipewiresJack() {
    if (const char* e = std::getenv("TOGEDA_JACK_LIB"); e && *e) return pipewiresOwn(e) ? e : "";
    if (!pw::lib()) return "";
    Dl_info info{};
    void* h = dlopen("libpipewire-0.3.so.0", RTLD_NOW | RTLD_NOLOAD);
    void* s = h ? dlsym(h, "pw_init") : nullptr;
    if (!s || !dladdr(s, &info) || !info.dli_fname) return "";
    std::string dir = info.dli_fname;
    dir = dir.substr(0, dir.rfind('/'));
    for (const std::string& p : {dir + "/pipewire-0.3/jack/libjack.so.0", dir + "/libjack.so.0"})
        if (pipewiresOwn(p)) return p;
    return "";
}

Lib* load() {
    if (const char* off = std::getenv("TOGEDA_JACK"); off && std::strcmp(off, "0") == 0) return nullptr;
    const std::string path = pipewiresJack();
    if (path.empty()) return nullptr;
    void* h = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
    if (!h) return nullptr;
    auto* a = new Lib();
    const bool ok = sym(h, a->clientOpen, "jack_client_open") && sym(h, a->clientClose, "jack_client_close") &&
                    sym(h, a->setProcessCallback, "jack_set_process_callback") &&
                    sym(h, a->onShutdown, "jack_on_shutdown") &&
                    sym(h, a->setPortRegistrationCallback, "jack_set_port_registration_callback") &&
                    sym(h, a->portRegister, "jack_port_register") && sym(h, a->portGetBuffer, "jack_port_get_buffer") &&
                    sym(h, a->portName, "jack_port_name") &&
                    sym(h, a->portGetLatencyRange, "jack_port_get_latency_range") && sym(h, a->activate, "jack_activate") &&
                    sym(h, a->deactivate, "jack_deactivate") && sym(h, a->connect, "jack_connect") &&
                    sym(h, a->getPorts, "jack_get_ports") && sym(h, a->portByName, "jack_port_by_name") &&
                    sym(h, a->free, "jack_free") && sym(h, a->portFlags, "jack_port_flags") && sym(h, a->getSampleRate, "jack_get_sample_rate") &&
                    sym(h, a->getBufferSize, "jack_get_buffer_size") && sym(h, a->setBufferSize, "jack_set_buffer_size") &&
                    sym(h, a->getCycleTimes, "jack_get_cycle_times");
    if (!ok) {
        delete a;
        dlclose(h);
        return nullptr;
    }
    return a;
}

}  // namespace

const Lib* lib() {
    static Lib* a = load();
    return a;
}

bool running() { return lib() && pw::Graph::get(); }

std::vector<Device> devices(const Lib& a, Client* c) {
    // Devices are clients with physical ports, and PipeWire's own devices (virtual ones and loops aren't physical):
    // JACK programs see a PipeWire device as a client named by its description.
    std::vector<std::string> pwDevices;
    if (pw::Graph* g = pw::Graph::get())
        for (const auto& n : g->nodes())
            if (n.mediaClass.rfind("Audio/", 0) == 0) pwDevices.push_back(n.description);
    std::vector<Device> out;
    std::map<std::string, size_t> at;
    for (const bool capture : {false, true}) {
        // Playback ports take sound in (JACK's IsInput); capture ports give it out.
        const char** names = a.getPorts(c, nullptr, Lib::kAudio, capture ? Lib::kIsOutput : Lib::kIsInput);
        if (!names) continue;
        for (const char** n = names; *n; ++n) {
            const std::string full = *n;
            const size_t colon = full.find(':');
            if (colon == std::string::npos) continue;
            const std::string client = full.substr(0, colon);
            Port* port = a.portByName(c, *n);
            const bool physical = port && (a.portFlags(port) & Lib::kIsPhysical);
            if (!physical && std::find(pwDevices.begin(), pwDevices.end(), client) == pwDevices.end()) continue;
            auto it = at.find(client);
            if (it == at.end()) {
                it = at.emplace(client, out.size()).first;
                out.push_back({client, {}, {}});
            }
            (capture ? out[it->second].capture : out[it->second].playback).push_back(full);
        }
        a.free(names);
    }
    return out;
}

const Device* find(const std::vector<Device>& ds, const std::string& name, bool capture) {
    const auto has = [&](const Device& d) { return capture ? !d.capture.empty() : !d.playback.empty(); };
    for (const auto& d : ds)
        if (d.name == name && has(d)) return &d;
    if (!name.empty()) return nullptr;
    // PipeWire's default output or input: JACK programs see it by its description.
    if (pw::Graph* g = pw::Graph::get()) {
        const std::string def = capture ? g->defaultSource() : g->defaultSink();
        for (const auto& n : g->nodes())
            if (n.name == def)
                for (const auto& d : ds)
                    if ((d.name == n.description || d.name == n.name) && has(d)) return &d;
    }
    for (const auto& d : ds)
        if (has(d)) return &d;
    return nullptr;
}

}  // namespace bridge::jack
