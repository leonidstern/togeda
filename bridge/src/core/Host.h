// Plug-in format layer. The core (chains, streams, protocol) only sees these
// interfaces, so VST3 (Steinberg SDK) and CLAP can be added next to AU later.
// Formats now: AU on macOS (mac/AuHost.mm), and a built-in test format for
// the end-to-end tests (TestHost.cpp).
#pragma once

#include <atomic>
#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include <vector>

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
};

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

class Plugin {
public:
    virtual ~Plugin() = default;
    // Latency and tail in frames at the prepared rate.
    virtual int latency() = 0;
    virtual double tailSeconds() = 0;
    // Chain thread only.
    virtual void reset() = 0;
    // Processes stereo audio in place. frames <= the prepared maximum.
    virtual void process(float* left, float* right, int frames, const BlockTime& t) = 0;
    // Main thread.
    virtual std::vector<ParamInfo> params() = 0;
    virtual void setParam(int index, float normalised) = 0;
    virtual bool paramValue(int index, float& normalised, std::string& text) = 0;
    virtual std::vector<uint8_t> state() = 0;
    virtual bool setState(const std::vector<uint8_t>& data) = 0;
    virtual bool hasEditor() = 0;
    virtual void openEditor(const std::string& title) = 0;
    virtual void closeEditor() = 0;

    // Set by the chain. May be called on any thread.
    std::function<void(int index)> onParamChanged;
    std::function<void()> onLatencyChanged;
    std::function<void()> onEditorClosed;
};

class Host {
public:
    virtual ~Host() = default;
    virtual std::string format() const = 0;
    // What is installed. Runs on the bridge's scan thread, never the main
    // thread: formats that must open plug-in files do so in helper processes
    // (Scan.h). Return early when `cancel` turns true (the bridge is quitting).
    virtual std::vector<PluginDesc> list(const std::atomic<bool>& cancel) = 0;
    // Main thread. `done` may run on any thread, with a plug-in or an error.
    virtual void create(const std::string& id, double rate, int maxFrames,
                        std::function<void(std::unique_ptr<Plugin>, std::string error)> done) = 0;
};

// Built-in test format: "Test Delay" (latency 1000, output = input delayed
// by exactly its latency times Gain) and "Test Gain" (no latency).
std::unique_ptr<Host> makeTestHost();

}  // namespace bridge
