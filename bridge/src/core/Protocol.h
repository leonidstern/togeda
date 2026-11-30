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
enum BlockFlags : int32_t { kPlaying = 1, kLooping = 2, kSoft = 4 };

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
    double reserved1;
};
#pragma pack(pop)
static_assert(sizeof(BlockHeader) == 64, "header is 64 bytes");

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

}  // namespace bridge
