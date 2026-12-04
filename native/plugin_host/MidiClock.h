// MIDI Clock's schedule for a Hardware Instrument (Hardware.cpp): 24 ticks a quarter note of the song, on the song's
// tempo map (quartersOf: the block's beat, so a tempo step or ramp moves the ticks with the song's beats), for blocks
// handed in order. Tick k is quarter k / 24 from the song's start; Song Position counts sixteenths, k / 6.
//
// A block that doesn't follow the last one (a locate, a loop going round) starts the clock again from the first tick
// on or after it. Between blocks that follow, every tick is sent once: none twice and none skipped, even where the
// map's beat at a block's start differs a little from where the last block's tempo led (a ramp, a step inside a
// block): a tick that is already due goes out at the block's first frame.
//
// A block plays at its first frame's tempo, so ticks after a tempo step inside a block come early or late by up to
// the block's length times the tempo ratio (128 frames a block in the engine: 512 frames for 120 to 30 BPM); the next
// block puts them back on the map.
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdint>

#include "Host.h"

namespace bridge {

class MidiClockSchedule {
public:
    // Forget the last block: the next one starts the clock again.
    void reset() { next_ = -1, end_ = NAN; }
    bool running() const { return next_ >= 0; }
    // The block at `t` carries on from the last one: no locate or loop between them, and the song's beat there within
    // a quarter note of where the clock is (a tempo map changed while playing moves the beat under the same frame;
    // the clock starts again there instead of sending the ticks between at once).
    bool follows(const BlockTime& t, double rate) const {
        if (next_ < 0 || !std::isfinite(end_) || std::fabs(t.sample - end_) > 1.0) return false;
        BlockTime at = t;
        at.rate = rate;
        return std::fabs(double(next_) - quartersOf(at) * 24.0) <= 24.0;
    }

    // The ticks due in the block [t.sample, t.sample + frames) at `rate`: each(k, offset), offset in frames from the
    // block's first frame (0 .. frames - 1), in order. Returns true when the clock started again here.
    template <class F>
    bool run(const BlockTime& t, int frames, double rate, F&& each) {
        if (frames <= 0 || !(t.bpm > 0) || !(rate > 0)) return false;
        BlockTime at = t;
        at.rate = rate;
        const double q0 = quartersOf(at);
        const double perQuarter = rate * 60.0 / t.bpm;  // frames a quarter note at the block's tempo
        const bool restart = !follows(t, rate);
        if (restart) next_ = std::max<int64_t>(0, int64_t(std::ceil(q0 * 24.0 - 1e-6)));
        end_ = t.sample + frames;
        // Ticks counted from the block's start (q0 * 24 is millions of ticks into a long session); a millionth of a
        // frame of slack keeps a tick that falls on a frame from rounding to the one before it.
        const double t0 = q0 * 24.0, perTick = perQuarter / 24.0;
        for (;; ++next_) {
            const double off = (double(next_) - t0) * perTick;
            if (off >= double(frames) - 1e-6) break;
            each(next_, off <= 0 ? 0 : int(std::floor(off + 1e-6)));
        }
        return restart;
    }

    // Song Position Pointer for tick k: sixteenths from the song's start (14 bits).
    static int songPosition(int64_t k) { return int(std::min<int64_t>(k / 6, 0x3fff)); }

private:
    int64_t next_ = -1;
    double end_ = NAN;
};

}  // namespace bridge
