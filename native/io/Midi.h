// MIDI controllers (Leo 2026-10-28: "i would use bridge"). Bridge is only a
// pipe: it opens the ports the person leaves on, passes each complete
// message to the page that owns the controllers, and sends the page's
// feedback (LEDs, motor faders) back out. What a knob does is the page's
// business (web/src/arrange/midi/).
//
// Ports are named, not numbered, so the page's mappings survive replugging:
// two ports with the same name become "Name" and "Name 2".
#pragma once

#include <cstdint>
#include <functional>
#include <memory>
#include <string>
#include <vector>

namespace bridge {

class MidiPorts {
public:
    struct Callbacks {
        // The list of ports changed (any thread). Bridge looks every second where `notifies()` is false.
        std::function<void()> changed;
        // One complete message from an open input (any thread).
        std::function<void(const std::string& input, const uint8_t* data, size_t n)> message;
        // A message sent to an output: the test ports only, so tests can see feedback.
        std::function<void(const std::string& output, const uint8_t* data, size_t n)> sent;
    };
    virtual ~MidiPorts() = default;
    virtual void start(Callbacks cb) = 0;
    // True when `changed` fires by itself on every plug and unplug (CoreMIDI), so Bridge needn't look every second.
    virtual bool notifies() const { return false; }
    virtual std::vector<std::string> inputs() = 0;
    virtual std::vector<std::string> outputs() = 0;
    // false with error set: "In use by another app" when Windows won't share it.
    virtual bool open(bool input, const std::string& name, std::string& error) = 0;
    virtual void close(bool input, const std::string& name) = 0;
    // One complete message (MidiParser splits what the page sends).
    virtual void send(const std::string& output, const uint8_t* data, size_t n) = 0;
    // The same at a time on the host clock (mach ticks on a Mac, 0: now), for
    // hardware instruments' MIDI Clock. Ports without timing send now.
    virtual void sendAt(const std::string& output, const uint8_t* data, size_t n, uint64_t) { send(output, data, n); }
    // The test ports take messages as if a controller sent them.
    virtual bool inject(const std::string&, const std::vector<uint8_t>&) { return false; }
};

// Platform ports: CoreMIDI (io/MidiMac.mm), the Windows MIDI API
// (win/MidiWin.cpp), the ALSA sequencer and PipeWire on Linux (io/MidiLinux.cpp); null where there are none.
std::unique_ptr<MidiPorts> makeSystemMidi();
#ifdef __linux__
// Linux: the ALSA sequencer's ports (hardware, ALSA programs) and other programs' PipeWire and JACK ports
// (MidiPipeWire.cpp), together in makeSystemMidi (MidiLinux.cpp).
std::unique_ptr<MidiPorts> makeAlsaMidi();
std::unique_ptr<MidiPorts> makePipeWireMidi();
#endif
// Test ports for the headless build and e2e tests: one input and one output,
// both called "Togeda Test Controller" (DAW_BRIDGE_MIDI=test).
std::unique_ptr<MidiPorts> makeTestMidi();

// Splits a byte stream into complete messages: running status, SysEx (up to
// kMaxSysex bytes, longer ones dropped), real-time bytes in between. Clock
// and Active Sensing are dropped: controllers send them all the time.
class MidiParser {
public:
    static constexpr size_t kMaxSysex = 1024;
    void feed(const uint8_t* data, size_t n, const std::function<void(const uint8_t*, size_t)>& out);

private:
    std::vector<uint8_t> msg_;
    uint8_t running_ = 0;
    bool sysex_ = false, overflow_ = false;
};

// Data bytes after a status byte (-1 for SysEx, 0 for single-byte messages).
int midiDataBytes(uint8_t status);

// "X-Touch", "X-Touch" -> "X-Touch", "X-Touch 2".
std::vector<std::string> uniqueNames(const std::vector<std::string>& names);

}  // namespace bridge
