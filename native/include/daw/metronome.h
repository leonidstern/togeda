// The metronome (Leo 2026-12-02, release-notes recs 1 and 2: Click and Countoff, Pro Tools' words). The click is
// made here, a short synthesized tick (no samples), and goes only to the output: exports, takes, meters of tracks
// and the loudness meter never hear it.
#pragma once

#include "daw/bridge.h"
#include "daw/rt.h"

#include <cstdint>

namespace daw {

struct ClickHit {
    int offset = 0;       // frame in the block
    bool accent = false;  // the bar's first beat
};

// The beats that fall in the timeline frames [from, from + frames): one every 1/den note, the accent on each bar's
// start. With a tempo map its tempo and signatures count; without one the steady bpm, num and den. Returns how many
// went into `out` (at most `max`), in order.
int clickHits(int64_t from, int frames, const TempoMap* map, double bpm, int num, int den, double rate, ClickHit* out,
              int max) DAW_NONBLOCKING;

// A beat's length in frames at timeline frame `at` (Countoff counts in these), and the beats in its bar.
double beatFrames(int64_t at, const TempoMap* map, double bpm, int num, int den, double rate, int& beatsPerBar) DAW_NONBLOCKING;

// The click's sound, one tick ringing at a time (a new tick restarts it). Adds into l and r.
class ClickVoice {
public:
    enum Sound { kBeep = 0, kWood = 1, kSounds = 2 };
    static constexpr double kSeconds = 0.06;  // longest a tick rings
    void add(float* l, float* r, int frames, const ClickHit* hits, int n, float gain, int sound, double rate) DAW_NONBLOCKING;
    bool ringing() const { return age_ >= 0; }

private:
    int64_t age_ = -1;  // frames since the tick started (-1: silent)
    bool accent_ = false;
    int sound_ = kBeep;
    float sample(double rate) DAW_NONBLOCKING;
};

}  // namespace daw
