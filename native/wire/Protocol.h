// Wire format between the browser (web/src/arrange/bridge/) and the bridge.
// Text frames carry JSON commands (see Bridge.cpp). Binary frames carry audio:
// a 64-byte header, then planar float32 samples, channel after channel.
//
// One stream per track chain (host critique 1): the browser sends the
// track's dry audio ahead of playback in strictly increasing stream
// positions; a new epoch means "reset the chain and start again at this
// position". The bridge returns each processed sample at the same stream
// position it came in at: it holds back the chain's latency itself and
// drops the first `latency` output frames of an epoch, so the browser can
// line returned audio up without knowing the latency. It still reports the
// latency, because the browser must send at least that far ahead.
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>

namespace bridge {

constexpr int kDefaultPort = 47800;
constexpr int kMaxFrames = 4096;       // per binary block
constexpr int kMaxSlots = 64;          // plug-ins per track (was 16, which dropped a 17th and later silently: torture test 2026-11-28)
constexpr int kMaxInstances = 256;     // per browser connection (security critique 10): 64 tracks × 4
constexpr size_t kMaxState = 4u << 20; // plug-in state blob, bytes
constexpr size_t kMaxSavedParams = 512; // parameter names sent with a state blob

enum BlockType : uint8_t { kAudioIn = 1, kAudioOut = 2 };
// kSoft: a stream started again while playing (a jump, a loop change): plug-ins keep their state, so tails ring on.
// kBeat: `beat` holds the quarter note of the first frame from the song's tempo map, and the bits from kBarShift
// up how far (in kBarTicks a quarter) the bar it is in started before it. Without it plug-ins count beats from
// frame 0 at `bpm` (the page's renders, prints).
// kGap (output blocks only): the chain skipped blocks of this epoch (late, or its queue full) and let go of the notes
// it held: the stream chases its notes again from where playback is (#842, #854).
enum BlockFlags : int32_t { kPlaying = 1, kLooping = 2, kSoft = 4, kBeat = 8, kGap = 16 };
constexpr int kBarShift = 8;
constexpr double kBarTicks = 960.0;

#pragma pack(push, 1)
struct BlockHeader {
    uint8_t type;      // BlockType
    uint8_t channels;  // 2
    uint16_t stream;   // from the "chain" reply
    int32_t epoch;
    int32_t pos;       // stream position of the first frame
    int32_t frames;
    int32_t flags;     // BlockFlags
    int32_t sigNum;
    int32_t sigDen;
    int32_t events;    // MIDI events after the audio (MidiEvent, 8 bytes each): an instrument's notes
    double timeline;   // timeline frame of the first frame (render position)
    double bpm;
    double sendTime;   // browser clock (ms) when sent; echoed back for round trips
    double beat;       // with kBeat: quarter notes from the song's start at the first frame (was reserved, 0)
};
#pragma pack(pop)
static_assert(sizeof(BlockHeader) == 64, "header is 64 bytes");

// With kBeat: the quarter note the first frame's bar starts on. The offset is kept in whole ticks, up to half a tick
// off, which put a block just before a bar line into the next bar (transport-probe-test, 2026-12-04: plug-ins were
// told bar 3 for the last frames of bar 2). Bar lines lie on a grid of 4/den quarters (whole bars of signatures up
// to x/64, or the block's own if finer), far coarser than a tick, so the start snaps back to its exact line.
inline double barOf(const BlockHeader& h) {
    const double raw = h.beat - double(uint32_t(h.flags) >> kBarShift) / kBarTicks;
    const double grid = 4.0 / std::max(64, int(h.sigDen));
    return std::round(raw / grid) * grid;
}
// Sets the beat and its bar (kBeat), keeping the other flags.
inline void setBeat(BlockHeader& h, double beat, double bar) {
    const double ticks = (beat - bar) * kBarTicks;
    const uint32_t off = ticks > 0 ? uint32_t(std::min(ticks + 0.5, double((1u << (32 - kBarShift)) - 1))) : 0u;
    h.flags = int32_t((uint32_t(h.flags) & ((1u << kBarShift) - 1)) | uint32_t(kBeat) | (off << kBarShift));
    h.beat = beat;
}
// A block's header for the part of it `frames` later (a chain cuts a block in pieces): its timeline place, and
// with kBeat its beat at `bpm` (a block is short: a ramp's change inside it is left out) on the same bar.
inline void shiftBlock(BlockHeader& h, int frames, double rate) {
    h.timeline += frames;
    if ((h.flags & kBeat) && rate > 0 && frames) {
        const double bar = barOf(h);
        setBeat(h, h.beat + double(frames) / rate * h.bpm / 60.0, bar);
    }
}

// Instruments on MIDI tracks (Leo 2026-11-28, "it should be just instrument on track"): a block in may carry
// MIDI messages for the chain's first plug-in, after its audio, by frame within the block.
#pragma pack(push, 1)
struct MidiEvent {
    int32_t frame;     // 0..frames-1 of the block it comes with
    uint8_t status;    // 0x90 note on, 0x80 note off, 0xB0 control change…; channel in the low bits
    uint8_t data1, data2;
    uint8_t pad;
};
#pragma pack(pop)
static_assert(sizeof(MidiEvent) == 8, "an event is 8 bytes");
constexpr int kMaxEvents = 1024;  // per block
// Pedals (CC 64-69) and channel mode messages (CC 120+) change what notes do: a full queue never drops one.
inline bool shapesNotes(const MidiEvent& m) {
    return (m.status & 0xF0) == 0xB0 && ((m.data1 >= 64 && m.data1 <= 69) || m.data1 >= 120);
}
// Modulation (user devices, DEV-13): outputs a plug-in may have, and a value every kModStep frames of a block.
constexpr int kMaxMods = 8, kModStep = 128, kModSteps = kMaxFrames / kModStep;

}  // namespace bridge
