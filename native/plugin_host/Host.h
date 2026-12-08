// Plug-in format layer. The core (chains, streams, protocol) only sees these
// interfaces, so VST3 (Steinberg SDK) and CLAP can be added next to AU later.
// Formats now: AU on macOS (plugin_host/AuHost.mm), and a built-in test format for
// the end-to-end tests (TestHost.cpp).
#pragma once

#include <atomic>
#include <cctype>
#include <climits>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <functional>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "Protocol.h"

namespace bridge {

struct PluginDesc {
    std::string id;       // stable across machines, e.g. "AU:aufx:dely:appl"; never a path
    std::string format;   // "AU", "Test"
    std::string name;
    std::string vendor;
    std::string version;
    std::string category; // "Effect", "Music Effect"
    // What the plug-in says it is, "|" between: VST3 sub-categories ("Fx|EQ"),
    // CLAP features ("audio-effect|equalizer"), AU tags ("Equalizer"). The
    // page draws a picture for EQs, dynamics, delays and reverbs from these.
    std::string tags;
};

// Timeline state for one block, from the browser's render position (never
// wall clock): host critique 4.
struct BlockTime {
    double sample = 0;   // timeline position of the block's first frame
    double bpm = 120;
    int sigNum = 4, sigDen = 4;
    bool playing = false;
    bool looping = false;
    double rate = 48000;
    // The tempo map's place (block header kBeat): quarter notes from the song's start at timeline frame `beatAt`,
    // and the quarter the bar there starts on. NaN: none (beats counted from frame 0 at `bpm`).
    double beat = NAN, beatAt = 0, bar = NAN;
    // Played on the output's own thread (Chain::playLive): a plug-in in another process waits for its answer only
    // until this steady_clock time (ns since its epoch), then plays silence for the block. 0: no deadline.
    int64_t deadlineNs = 0;
};

// Quarter notes from the song's start at the block's first frame (VST3 projectTimeMusic, CLAP song_pos_beats,
// AU's beat: quarter notes whatever the signature) and the quarter its bar starts on.
inline double quartersOf(const BlockTime& t) {
    if (std::isfinite(t.beat)) return t.beat + (t.sample - t.beatAt) / t.rate * t.bpm / 60.0;
    return t.sample / t.rate * t.bpm / 60.0;
}
inline double barOf(const BlockTime& t, double quarters) {
    const double len = t.sigNum * 4.0 / (t.sigDen > 0 ? t.sigDen : 4);
    const double from = std::isfinite(t.bar) ? t.bar : 0.0;
    return from + std::floor((quarters - from) / len + 1e-9) * len;
}

struct ParamInfo {
    int index = 0;
    std::string id;       // stable id within the plug-in (AU parameter address)
    std::string name;
    std::string unit;
    float value = 0;      // normalised 0..1
    std::string text;     // the value as the plug-in shows it
    int steps = 0;        // 0 continuous, else the number of steps
    float def = -1;       // default, normalised; below 0 when the plug-in doesn't say
};

// A preset a plug-in offers: one of its own (factory programs), or a
// preset file for it in the format's standard folders, by the sub-folder
// it lies in ("" for the plug-in's own and files at the top).
struct PresetInfo {
    std::string name;
    std::string folder;
    bool file = false;
};

// The audio interface outboard gear plays through (Hardware.h), as seen by a
// chain processed inside its I/O cycle.
class CycleClient {
public:
    virtual ~CycleClient() = default;
    // On the interface's I/O thread, once per cycle while attached: `frames`
    // frames from io frame `io` go out now, and what came in up to io + frames
    // can be read. Must not block.
    virtual void cycle(int64_t io, int frames) = 0;
};
class Cycler {
public:
    virtual ~Cycler() = default;
    virtual bool running() const = 0;
    // Any thread but the I/O one. detach() returns once no cycle runs the client.
    virtual bool attach(CycleClient* client) = 0;
    virtual void detach(CycleClient* client) = 0;
};
// While a chain processes a block inside the interface's cycle: the io frame
// the block's first frame goes out at; INT64_MIN otherwise (Plugin::process
// reads it).
inline thread_local int64_t tCycleIo = INT64_MIN;

class Plugin {
public:
    virtual ~Plugin() = default;
    // Latency and tail in frames at the prepared rate.
    virtual int latency() = 0;
    virtual double tailSeconds() = 0;
    // Chain thread only.
    virtual void reset() = 0;
    // Processes stereo audio in place. frames <= the prepared maximum. False
    // when the plug-in failed this block (an error from its process call, or
    // Apple's out-of-process AU service gone): its output isn't used, and
    // after a few in a row the chain stops it (Slot::stopped). Then
    // failure() says why, in words for the page ("error -66745 from its
    // render"). Chain thread; no allocation.
    virtual bool process(float* left, float* right, int frames, const BlockTime& t) = 0;
    const char* failure() const { return failure_; }
    // Main thread.
    virtual std::vector<ParamInfo> params() = 0;
    virtual void setParam(int index, float normalised) = 0;
    // Automation (Leo 2026-11-28, plug-in lanes as in Pro Tools): the chain
    // sets a parameter from its lane right before process(), on the chain's
    // thread, for the audio that follows. No allocation, no callbacks to the
    // page (the lane, not the plug-in, owns the value). By default setParam.
    virtual void automate(int index, float normalised) { setParam(index, normalised); }
    virtual bool paramValue(int index, float& normalised, std::string& text) = 0;
    virtual std::vector<uint8_t> state() = 0;
    virtual bool setState(const std::vector<uint8_t>& data) = 0;
    // A gain-reduction meter the plug-in reports itself (a read-only
    // parameter such as "Gain Reduction"), for the compressor picture's
    // meter. Chain thread, right after process(): its raw value, or false
    // when the plug-in has none. meterDb (main thread) turns that value into
    // dB, NaN when it can't tell.
    virtual bool meter(float& raw) { (void)raw; return false; }
    virtual float meterDb(float raw) { return raw; }
    // Audio thread, while metered: what a device's card shows besides knobs (DEV-19), two floats a display (its
    // lowest and highest this block); the floats written.
    virtual int shown(float* out, int max) { (void)out, (void)max; return 0; }
    // A device's Inside window (DeviceHost.cpp Runtime::Inside): main thread sets it, the audio thread reads `taps`
    // while metered (block peaks and the picked block's inputs and output); the floats written.
    virtual void setInside(int listen, int bypass, int through, int pick, bool tap) { (void)listen, (void)bypass, (void)through, (void)pick, (void)tap; }
    virtual int taps(float* out, int max) { (void)out, (void)max; return 0; }
    // Main thread: the presets the plug-in offers (its own, then files), and
    // loading one of them by its place in that list. False when it can't.
    virtual std::vector<PresetInfo> presets() { return {}; }
    virtual bool loadPreset(int index) {
        (void)index;
        return false;
    }
    virtual bool hasEditor() = 0;
    virtual void openEditor(const std::string& title) = 0;
    virtual void closeEditor() = 0;
    // A plug-in in its own process (RemoteHost) can be set up from any thread: its saved
    // settings and parameters go to the helper and back. A new one is then set up off the
    // main thread, so a slow setState (an instrument loading its samples) never holds the
    // window (Leo 2026-11-28, the demo score's 11 Omnisphere). In-process ones stay on main.
    virtual bool setUpAnyThread() const { return false; }

    // Outboard gear (Hardware.h) runs in real time. The chain calls pace()
    // before each block, outside its locks, with the block's epoch, stream
    // position and length, and whether it plays live (a render, for an
    // export or Commit, starts at its first block); it may wait there for
    // the audio interface. Such a plug-in never sleeps when silent, and asks
    // the engine to wait `lead()` frames past the play position before
    // playing. Plug-ins keep the defaults.
    virtual void pace(int epoch, int32_t pos, int frames, bool live) {
        (void)epoch, (void)pos, (void)frames, (void)live;
    }
    virtual bool paces() const { return false; }  // true: pace() does something (the chain calls it only then)
    virtual bool maySleep() const { return true; }
    // Outboard gear in a render (an export, Commit): blocks that came after their moment to go out through the
    // interface (a CPU hiccup), so the print has a gap. Counted since the plug-in was made; any thread.
    virtual int lateBlocks() const { return 0; }
    // Instruments (Leo 2026-11-28): the block's MIDI messages, frames within the block that follows, right
    // before process() on the chain thread. The pointer lives until that process() returns.
    virtual bool instrument() const { return false; }
    virtual void midi(const MidiEvent* events, int count) { (void)events, (void)count; }
    // MIDI devices (user devices, DEV-12): a plug-in that turns the notes it gets into other notes for the plug-in
    // after it. midiOut hands over what it made since the last call (frames within the frames processed since then),
    // at most `max`; chain thread, after process().
    virtual bool midiEffect() const { return false; }
    // Hears the track's notes wherever it sits, passing them on (a device modulator, DEV-18).
    virtual bool hearsNotes() const { return false; }
    // Sidechain (user devices): another track's audio for the next process call, the same frames, before its
    // plug-ins (null: none). The pointers stay good only through that call.
    virtual void sidechain(const float* left, const float* right) { (void)left, (void)right; }
    virtual int midiOut(MidiEvent* out, int max) { (void)out, (void)max; return 0; }
    // Modulation (user devices, DEV-13): a plug-in with outputs that move other plug-ins' knobs on its track. mods()
    // says how many; modOut hands over each output's values (-1..1), one per kModStep frames processed since the last
    // call, out[m * maxSteps + k], and returns how many steps (chain thread, after process()); modIndex finds an
    // output by name (main thread).
    virtual int mods() const { return 0; }
    virtual int modOut(float* out, int nMods, int maxSteps) { (void)out, (void)nMods, (void)maxSteps; return 0; }
    virtual int modIndex(const std::string& name) { (void)name; return -1; }
    virtual int lead() { return 0; }
    // In the native engine (a live chain with a tap), a chain with gear in it
    // is processed inside the audio interface's own I/O cycle, so the gear's
    // audio goes out and comes back in the same cycles as in Pro Tools' H/W
    // Insert and its latency is just the round trip (Leo 2026-11-11, pick 1).
    // Such a plug-in gives the interface (cycler) and is told when its chain
    // does that (setCycled); the chain calls pace() before each block there
    // too, which then never waits.
    virtual std::shared_ptr<Cycler> cycler() { return nullptr; }
    virtual void setCycled(bool on) { (void)on; }

    // Set by the chain. May be called on any thread.
    std::function<void(int index)> onParamChanged;
    std::function<void()> onLatencyChanged;
    std::function<void()> onEditorClosed;

protected:
    // Hosts write why a block failed here (snprintf: no allocation on the chain thread).
    char failure_[120] = {};
};

// A read-only parameter that meters gain reduction, by its name.
inline bool isReductionMeter(std::string name) {
    for (auto& c : name) c = char(std::tolower(static_cast<unsigned char>(c)));
    return name.find("reduction") != std::string::npos || name.find("compression amount") != std::string::npos ||
           name == "gr" || name.rfind("gr ", 0) == 0;
}
// dB from a plug-in's text for a meter ("-4.2 dB"); NaN when it isn't dB.
inline float dbFromText(const std::string& text) {
    std::string t;
    for (char c : text) t += char(std::tolower(static_cast<unsigned char>(c)));
    if (t.find("db") == std::string::npos) return NAN;
    const char* p = t.c_str();
    while (*p && !(std::isdigit(static_cast<unsigned char>(*p)) || *p == '-' || *p == '+' || *p == '.')) ++p;
    char* end = nullptr;
    const float v = std::strtof(p, &end);
    return end == p ? NAN : v;
}

class Host {
public:
    virtual ~Host() = default;
    virtual std::string format() const = 0;
    // What is installed. Runs on the bridge's scan thread, never the main
    // thread: formats that must open plug-in files do so in helper processes
    // (Scan.h). Return early when `cancel` turns true (the bridge is quitting).
    virtual std::vector<PluginDesc> list(const std::atomic<bool>& cancel) = 0;
    // Files the last list() skipped, by name: their helper crashed, or (hung)
    // they didn't finish loading (Scan.h). Scan thread, after list().
    virtual std::vector<std::string> skipped() const { return {}; }
    virtual std::vector<std::string> hung() const { return {}; }
    // The next list() tries the skipped files again (Rescan). Main thread.
    virtual void retrySkipped() {}
    // Main thread. `done` may run on any thread, with a plug-in or an error.
    virtual void create(const std::string& id, double rate, int maxFrames,
                        std::function<void(std::unique_ptr<Plugin>, std::string error)> done) = 0;
    // A new plug-in with its saved settings (`state`, may be empty) and the project's values by
    // parameter id on top. A host that can set it up where it's made does (RemoteHost: in the helper,
    // right after making it, so 11 Omnisphere come ready one by one instead of all at the end; Leo
    // 2026-11-28 "do recs" 4) and gives `done` what came of it; others give null and the caller sets
    // it up (Bridge.cpp setUpPlugin). Settings before an AU is initialised were tried (pick 5): 2.7 s
    // faster on the demo score, but Omnisphere dropped two layers' waveforms, so they go in after.
    struct Start {
        std::vector<uint8_t> state;
        std::vector<std::pair<std::string, float>> values;
        // Plug-ins of one group share a helper process apart from the others' (RemoteHost): "print" for an
        // export's or render's own copies, so their teardown can't take the playing ones with it.
        std::string group;
    };
    struct Started {
        bool stateOk = true;
        std::vector<ParamInfo> params;
    };
    using StartedDone = std::function<void(std::unique_ptr<Plugin>, std::string error, std::shared_ptr<const Started>)>;
    virtual void createStarted(const std::string& id, double rate, int maxFrames, Start start, StartedDone done) {
        (void)start;
        create(id, rate, maxFrames, [done = std::move(done)](std::unique_ptr<Plugin> p, std::string e) { done(std::move(p), std::move(e), nullptr); });
    }
    // Plug-ins in their own process (RemoteHost.h): what a helper needs to
    // make `id` without scanning (VST3: bundle, vendor and name; CLAP: the
    // file), as one line of text; and the helper's side, which takes it
    // before create(). Formats that make a plug-in from its id alone (AU,
    // Test) keep the defaults.
    virtual std::string recipe(const std::string& id) {
        (void)id;
        return {};
    }
    virtual void learn(const std::string& id, const std::string& recipe) {
        (void)id;
        (void)recipe;
    }
};

// Built-in test format: "Test Delay" (latency 1000, output = input delayed
// by exactly its latency times Gain) and "Test Gain" (no latency).
std::unique_ptr<Host> makeTestHost();

// Sets a new plug-in up from `s` where it is (any thread its host allows): saved settings, then the
// values by id on top. Its parameter list comes back for the slot.
inline std::shared_ptr<Host::Started> startPlugin(Plugin& p, const Host::Start& s) {
    auto out = std::make_shared<Host::Started>();
    if (!s.state.empty() && !p.setState(s.state)) out->stateOk = false;  // default settings; the page is told
    out->params = p.params();
    // Some plug-ins (AUPitch) move a value when another one is set after it, so a value that didn't land
    // is set again once all are in, up to two more rounds.
    std::vector<std::pair<int, float>> wanted;
    for (const auto& [id, v] : s.values) {
        if (id.empty()) continue;
        for (const auto& pi : out->params)
            if (pi.id == id) { wanted.push_back({pi.index, v < 0 ? 0.0f : v > 1 ? 1.0f : v}); break; }
    }
    for (const auto& [index, v] : wanted) p.setParam(index, v);
    for (int round = 0; round < 2; ++round) {
        bool again = false;
        for (const auto& [index, v] : wanted) {
            float now = 0;
            std::string text;
            if (p.paramValue(index, now, text) && std::fabs(now - v) > 1e-4f) { p.setParam(index, v); again = true; }
        }
        if (!again) break;
    }
    return out;
}

}  // namespace bridge
