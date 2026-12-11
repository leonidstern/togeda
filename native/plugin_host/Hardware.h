// Outboard gear (Leo 2026-11-09, "do 1-3" on the external hardware page):
//
//  - Hardware Insert: Pro Tools' H/W Insert (Live's External Audio Effect,
//    Bitwig's HW FX). A track's audio goes out of a pair of the audio
//    interface's outputs to a compressor, an EQ or a reverb, and comes back
//    in a pair of its inputs.
//  - Hardware Instrument: Bitwig's HW Instrument without notes (Togeda has
//    no MIDI tracks): it sends MIDI Clock and Start/Stop to a synth or drum
//    machine, so its sequencer plays in the song's tempo, and brings its
//    audio back into the track.
//
// Both are plug-ins of the built-in format "Hardware" (HardwareHost), so they
// sit in a chain like any plug-in: their cards, presets, Commit Track, Render
// with Plug-in and exports work through them as they do for plug-ins.
//
// Timing. A chain gets its blocks well ahead of playback (native/include/daw/
// bridge.h) and plug-ins run as fast as they can. Gear can only run in real
// time. R is the round trip from a frame going out to it coming back in, in
// the interface's frame count (the io frame): Delay, measured by Ping or
// typed, else the hub's estimate (Calibrate's measurement for this interface
// and buffer size, else two cycles and a little for the converters).
//
// In the native engine (Leo 2026-11-11, "why its 100plus ms?", pick 1) a live
// chain with gear runs inside the interface's own I/O cycle (Chain cycles,
// Host.h Cycler): each cycle a block of the cycle's size goes out at once
// and the same cycle reads what came back R frames earlier, as Pro Tools'
// H/W Insert does, so the plug-in's latency is just R (about 12.7 ms at 256
// samples, 7.3 ms at 128). Each stream position remembers the io frame it
// went out at, so a cycle that couldn't run (a busy lock) only delays later
// positions, never misaligns them.
//
// Elsewhere (the page's own stream in Browser, renders for an export or
// Commit) a hardware plug-in waits in pace() until the interface has played
// a block's audio out and recorded what came back. Each epoch maps stream
// positions to io frames: position p goes out at A + p and comes back at
// A + p + R. The plug-in reports a latency of R + a pipe (a block and two
// interface cycles, about 0.1 s), so the chain lines its output up as for
// any plug-in; the pipe keeps the next blocks going out while earlier ones
// are still away.
//
// At play the engine waits for the plug-in's lead (BridgeLink::cue) so the
// first sound is back in time; a live stream's pre-roll isn't sent to the
// gear (it would take a quarter of a second of real time).
//
// The gear is on one Mac. A hardware plug-in remembers the Mac it was set up
// on: on any other computer (a collaborator's) it passes the track's audio
// through untouched and says where the gear is, until someone there picks
// Use on This Mac. Collaborators hear the gear through Commit Track.
#pragma once

#include <atomic>
#include <condition_variable>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Host.h"
#include "daw/rt.h"
#include "Midi.h"
#include "Util.h"

namespace bridge {

// What the gear's computer is called in sentences: a Mac, else (Linux) a computer.
#ifdef __APPLE__
inline constexpr const char* kMachine = "Mac";
#else
inline constexpr const char* kMachine = "computer";
#endif

// The audio interface, open for input and output together at the engine's rate (setRate before start).
class AudioDuplex {
public:
    struct Device {
        std::string id, name;  // id: Core Audio's device UID
        int ins = 0, outs = 0;
    };
    // One I/O cycle: `ins` channels of what the interface recorded, `outs`
    // channels to fill with what it plays next, `frames` each (planar), and
    // the host clock (hostRate per second) at this cycle's output.
    using Cycle = std::function<void(const float* const* in, int ins, float* const* out, int outs, int frames,
                                     uint64_t hostTime)>;
    virtual ~AudioDuplex() = default;
    // Interfaces with both inputs and outputs. Any thread but the I/O one.
    virtual std::vector<Device> devices() = 0;
    // Opens `id` ("" for the first interface with inputs and outputs) and starts
    // calling `cycle` on its I/O thread. False with a sentence for the person.
    virtual bool start(const std::string& id, Cycle cycle, std::string& error) = 0;
    virtual void stop() = 0;
    struct Info {
        std::string id, name;
        int ins = 0, outs = 0, buffer = 0;
    };
    virtual Info info() const = 0;
    virtual double hostRate() const = 0;
    // The round trip in io frames the device's own queues give (a cycle, what waits to be read, what waits to play),
    // for the estimate before a Ping or Calibrate; 0 when it can't say (the hub estimates two cycles and a little).
    virtual int roundTripHint() const { return 0; }
    // The sample rate the next start() asks the device for (44.1, 48, 88.2 or 96 kHz).
    void setRate(int rate) { rate_.store(rate, std::memory_order_relaxed); }
    int rate() const { return rate_.load(std::memory_order_relaxed); }

protected:
    std::atomic<int> rate_{48000};
};

// Core Audio on a Mac (HardwareMac.cpp), ALSA on Linux (HardwareAlsa.cpp); null elsewhere.
std::unique_ptr<AudioDuplex> makeSystemDuplex();
// The Mac's microphone (rec 18): its default input device, inputs only, for the microphone in Native (a hub of its
// own, Bridge::setMic). The cycle's host time is when its first frame was recorded. ALSA's input on Linux; null elsewhere.
std::unique_ptr<AudioDuplex> makeSystemMic();
#ifdef __linux__
// On Linux both follow the Audio menu's Sound System (io/LinuxAudio.h; HardwareLinux.cpp) over these.
std::unique_ptr<AudioDuplex> makeAlsaDuplex();
std::unique_ptr<AudioDuplex> makeAlsaMic();
std::unique_ptr<AudioDuplex> makePipeWireDuplex();
std::unique_ptr<AudioDuplex> makePipeWireMic();
std::unique_ptr<AudioDuplex> makeJackDuplex();
std::unique_ptr<AudioDuplex> makeJackMic();
#endif

// MIDI to the gear, timed: `when` is the AudioDuplex's host clock (0: now).
class HardwareMidi {
public:
    virtual ~HardwareMidi() = default;
    virtual std::vector<std::string> outputs() = 0;
    virtual void send(const std::string& port, const uint8_t* data, size_t n, uint64_t when) = 0;
};
// Over the platform's ports (MidiPorts::sendAt), opening each output on first use.
std::unique_ptr<HardwareMidi> makeHardwareMidi(std::unique_ptr<MidiPorts> ports);

// Tests and Linux CI (DAW_BRIDGE_HW=loop:<frames>): an interface of 8 inputs
// and 8 outputs whose outputs come back into the same inputs `delay` frames
// later at half the level (gear that takes 6 dB off), driven by a real-time
// clock, with a MIDI port "Togeda Test Synth" that clicks (0.5) into inputs
// 7-8 `delay` + 300 frames after each note-on, and on each beat while it
// follows MIDI Clock (Song Position, Continue, then a click every 24 clocks).
struct LoopGear {
    std::unique_ptr<AudioDuplex> duplex;
    std::unique_ptr<HardwareMidi> midi;
};
LoopGear makeLoopGear(int delay);

// Shared by every hardware plug-in in the app: the interface, what goes out
// and comes back on each channel, by io frame, and the MIDI to the gear.
class HardwareHub final : public Cycler {
public:
    static constexpr int kDefaultRate = 48000;
    static constexpr int kRing = 1 << 17;    // frames kept per channel each way (1.37 s at 96 kHz)
    static constexpr int kChannels = 32;     // channels used each way: pairs 1-2 to 31-32
    static constexpr int kPairs = kChannels / 2;

    // dataDir keeps the interface picked and this Mac's id (hardware.json);
    // machineName names this Mac to collaborators ("Leo's MacBook Pro").
    HardwareHub(std::unique_ptr<AudioDuplex> duplex, std::unique_ptr<HardwareMidi> midi, fs::path dataDir,
                std::string machineName);
    ~HardwareHub();

    // ---- The Audio menu's Hardware Interface (main thread) ----
    struct Status {
        std::vector<AudioDuplex::Device> devices;
        std::string picked;     // "" automatic
        bool open = false;      // the interface runs now (while a hardware plug-in exists)
        AudioDuplex::Info info;
        std::string error;      // why it couldn't open
        std::vector<std::string> midi;  // MIDI outputs for instruments
    };
    Status status();
    void pick(const std::string& id);
    // Called (on the hub's thread) when the status changes by itself.
    void onChanged(std::function<void()> fn);

    // ---- Hardware plug-ins (any thread unless said) ----
    // The rate the interface runs at: the engine's (Engine Rate, Leo 2026-12-02). Another rate reopens it.
    void setRate(int rate);
    int rate() const DAW_NONBLOCKING { return rate_.load(std::memory_order_relaxed); }

    void retain();   // the interface stays open while any plug-in holds it
    void release();
    bool running() const DAW_NONBLOCKING override { return running_.load(std::memory_order_acquire); }
    // A chain run inside the interface's I/O cycle (Host.h Cycler): called
    // after the cycle's input is in and before its output is taken.
    bool attach(CycleClient* client) override;
    void detach(CycleClient* client) override;
    // Frames the interface has played and recorded since it opened.
    int64_t now() const { return io_.load(std::memory_order_acquire); }
    // Bumped each time the interface opens: anchors from before mean nothing.
    int generation() const { return generation_.load(std::memory_order_acquire); }
    int buffer() const { return buffer_.load(std::memory_order_relaxed); }
    // Waits until now() >= frame; false when the interface stops or ms pass.
    // `gen`: the interface generation the caller started with (-1: the current one); another one ends the wait.
    bool waitUntil(int64_t frame, int ms, int gen = -1) const;
    // Audio for output pair `pair` (0: outputs 1-2) at io frames [at, at + n).
    // Frames too close to play are skipped. A render (an export, Commit)
    // takes a pair over from live playback while it runs.
    void write(int pair, int64_t at, const float* l, const float* r, int n, const void* who, bool render);
    // Inside a cycle (CycleClient::cycle): audio for output pair `pair` from
    // io frame `at`, which may be this cycle's own first frame.
    void writeCycle(int pair, int64_t at, const float* l, const float* r, int n, const void* who);
    // What input pair `pair` recorded at io frame `at`; inside a cycle that
    // includes the cycle's own input. False (silence) where it hasn't yet.
    bool sample(int pair, int64_t at, float& l, float& r) const;
    // A plug-in going away lets go of the pairs it played through.
    void unclaim(const void* who);
    // What input pair `pair` recorded at io frames [at, at + n) (silence where it hasn't yet).
    void read(int pair, int64_t at, float* l, float* r, int n) const DAW_NONBLOCKING;
    // The host clock at io frame `frame`, for MIDI.
    uint64_t hostAt(int64_t frame) const;
    // The io frame playing out at host time `host` (hostAt backwards).
    int64_t frameAt(uint64_t host) const;
    // Recording from the interface in Native (NativeEngine::recordStart): the
    // round trip from a frame going out to its sound being read back in, as
    // Calibrate measured it on this interface at this buffer size, else an
    // estimate (measured: false).
    int roundTrip(bool* measured = nullptr);
    // Kept for this interface, buffer and `measuredAt` rate; false (nothing kept) when the rate changed meanwhile.
    bool setRoundTrip(int frames, int measuredAt);
    // roundTrip() for the interface open now, kept for the I/O thread.
    int trip() const { return trip_.load(std::memory_order_relaxed); }
    // Called (on the hub's or the caller's thread) when trip() changes:
    // another interface or buffer size, or a Calibrate. Returns an id for unlisten.
    int listen(std::function<void()> fn);
    void unlisten(int id);
    void midi(const std::string& port, const uint8_t* data, size_t n, uint64_t when);
    std::vector<std::string> midiOutputs();
    // A Hardware Instrument's clock ran to io frame `upTo` on `port`: once
    // playback passes it (play stopped), the hub sends Stop. upTo < 0: stopped now.
    void clockRan(const std::string& port, int64_t upTo);
    // Measures the round trip, in frames, from output pair `outPair` (or, with
    // a port, a note on MIDI channel `channel`) to input pair `inPair`. Blocks
    // up to a second: call off the main thread. False with a sentence.
    bool ping(int outPair, const std::string& port, int channel, int inPair, int& frames, std::string& error);

    const std::string& machineId() const { return machineId_; }
    const std::string& machineName() const { return machineName_; }

private:
    void cycle(const float* const* in, int ins, float* const* out, int outs, int frames, uint64_t hostTime);
    void keeper();
    void midiWorker();
    void anchor(int64_t& frame, uint64_t& host, double& perFrame) const;
    void save();

    std::unique_ptr<AudioDuplex> duplex_;
    std::unique_ptr<HardwareMidi> midi_;
    fs::path dataDir_;
    std::string machineId_, machineName_;

    std::mutex mutex_;  // device state, claims, clocks
    std::condition_variable wake_;
    bool quit_ = false;
    std::thread keeper_;
    std::string picked_;
    std::string error_;
    int holders_ = 0;
    int64_t idleSince_ = 0;     // nowMs when the last plug-in let go
    bool reopen_ = false;
    std::function<void()> changed_;

    std::atomic<bool> running_{false};
    std::atomic<int> rate_{kDefaultRate};
    std::atomic<int64_t> io_{0};
    std::atomic<int> generation_{0};
    std::atomic<int> buffer_{256};
    // The host clock at the last cycle, as a seqlock so hostAt reads a pair.
    // The fields are atomic (relaxed) so reading them beside the I/O thread's write is no data race; the
    // sequence number makes a read see one cycle's three values together.
    std::atomic<uint32_t> anchorSeq_{0};
    std::atomic<int64_t> anchorFrame_{0};
    std::atomic<uint64_t> anchorHost_{0};
    std::atomic<double> anchorPerFrame_{1e9 / kDefaultRate};  // hostPerFrame_ as of that cycle
    std::atomic<double> hostPerFrame_{1e9 / kDefaultRate};    // the keeper sets it for the interface it opens

    std::unique_ptr<std::atomic<float>[]> out_, in_;  // kChannels * kRing each

    struct Claim {
        std::atomic<const void*> who{nullptr};  // changed under mutex_, read in cycles without it
        bool render = false;
        std::atomic<int64_t> last{0};  // io frame of its last write
    };
    Claim claims_[kPairs];
    struct Clock {
        int64_t upTo = -1;  // io frame the clock last ran to, -1 stopped
    };
    std::map<std::string, Clock> clocks_;
    std::map<std::string, int> roundTrips_;  // by "<interface id>|<buffer>", saved
    std::atomic<int> trip_{2 * 256 + 96};
    void tripChanged();  // trip_ again from roundTrips_ (mutex_ held), listeners told after
    std::string tripKey(const std::string& id, int buffer) const;  // roundTrips_'s key
    void tellListeners();
    int tripBuffer_ = 0;  // mutex_: the buffer size trip_ is for
    int tripHint_ = 0;    // mutex_: the device's roundTripHint trip_ is for
    int estimate(int buffer) const;  // the round trip before a Ping or Calibrate
    std::map<int, std::function<void()>> listeners_;  // under listenMutex_
    std::mutex listenMutex_;
    int nextListener_ = 1;
    bool tellTrip_ = false;  // mutex_: listeners to tell once it's let go

    // MIDI sent from inside a cycle: queued here (one producer, the I/O thread), sent by midiThread_, so
    // a held lock or a port opening never delays the cycle. Port names longer than a slot are dropped.
    struct MidiOut {
        char port[192];
        uint8_t data[3];
        uint8_t n;
        uint64_t when;
    };
    static constexpr uint32_t kMidiRing = 512;
    std::unique_ptr<MidiOut[]> midiRing_ = std::make_unique<MidiOut[]>(kMidiRing);
    std::atomic<uint32_t> midiW_{0}, midiR_{0};
    std::thread midiThread_;
    std::mutex midiMutex_;
    std::condition_variable midiWake_;
    std::atomic<bool> midiQuit_{false};

    static constexpr int kClients = 64;
    std::atomic<CycleClient*> clients_[kClients] = {};
    std::atomic<int> inCycle_{0};       // the I/O thread is calling clients
    std::atomic<int> cycleFrames_{0};   // frames of the cycle running clients
};

// Hardware Insert and Hardware Instrument, for the Bridge's plug-in list.
std::unique_ptr<Host> makeHardwareHost(std::shared_ptr<HardwareHub> hub);

// What Bridge does with a hardware plug-in beyond what a plug-in does: the
// MIDI port of an instrument, using it on this Mac, and Ping.
class HardwareControl {
public:
    virtual ~HardwareControl() = default;
    // Here: set up on this Mac (it uses the gear); else where it is.
    virtual bool here() const = 0;
    virtual void useHere() = 0;
    virtual bool instrument() const = 0;
    virtual void setPort(const std::string& port) = 0;
    // Pings in the background; `done` (any thread) gets the frames or a sentence.
    virtual void ping(std::function<void(bool ok, int frames, std::string error)> done) = 0;
};

}  // namespace bridge
