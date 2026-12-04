// The engine's send block as a chain's block header (NativeEngine::pump), shared with transport-probe-test so the
// test hands a chain exactly what the app does.
#pragma once
#include <algorithm>
#include <cstdint>

#include "Protocol.h"
#include "daw/bridge.h"

namespace bridge {

inline BlockHeader sendHeader(const daw::BridgeSendSlot& slot, int stream, int32_t epochBase) {
    BlockHeader h{};
    h.type = kAudioIn;
    h.channels = 2;
    h.stream = uint16_t(stream);
    h.epoch = slot.epoch + epochBase;
    h.pos = slot.pos;
    h.frames = std::clamp(slot.frames, 0, daw::kBridgeBlock);
    h.flags = slot.flags;
    h.sigNum = slot.sigNum;
    h.sigDen = slot.sigDen;
    h.timeline = slot.timeline;
    h.bpm = slot.bpm;
    h.beat = 0;
    if (slot.flags & daw::kBridgeHasBeat) setBeat(h, slot.beat, slot.bar);  // the tempo map's beat and bar
    static_assert(daw::kBridgeHasBeat == kBeat, "the send slot's beat flag is the block's");
    return h;
}

}  // namespace bridge
