// Live warp streams (warping step 3, ENG-17 for warped clips): a warped
// clip's Complex stretch rendered on worker threads a little ahead of the
// playhead, so a tempo change or a marker edit is heard at once instead of
// after its render (media::renderClip) is made. The audio thread only reads
// rings; workers run Signalsmith Stretch. Where a ring doesn't cover a frame
// (the stream is starting, or the playhead jumped) the clip plays its
// fallback source (the last render it had), and a starting stream fades in
// from it over kFade frames. Once the new render is ready the stream keeps
// playing until the playhead jumps (a seek, a loop, a stop), then hands back
// to the render, so the switch is never heard mid-phrase.
//
// Render frames are the render's own (frame 0 is source frame 0 at the
// project tempo): a clip span hears render frame renderAt + (t - start) at
// timeline frame t.
#pragma once

#include <atomic>
#include <cstdint>
#include <memory>
#include <vector>

#include "daw/player.h"

namespace daw {

struct StreamPlan {
    Source src;                // planar, as the engine holds it
    int channel = -1;          // one source channel (ClipPlay::channel), -1 for all
    std::vector<double> map;   // [render frame, source frame] pairs, both increasing, from render frame 0
    float transpose = 0;       // semitones
    bool formants = false;     // keep formants when transposed
    uint64_t core = 0;         // a new plan with the same core continues the same audio
    struct Span {
        int64_t start, length, renderAt;
    };
    std::vector<Span> spans;   // where the clip plays on the timeline
    bool ready = false;        // the render is ready: hand back at the next jump
};

class WarpStreams {
public:
    static constexpr int kSlots = 32;
    static constexpr int kRing = 16384;  // frames held per stream
    static constexpr int kAhead = 8192;  // rendered this far past the playhead
    static constexpr int kLead = 2048;   // a stream that starts while playing starts this far ahead
    static constexpr int kFade = 256;    // fallback to stream, at a stream's first frame
    static constexpr int kBlock = 256;   // frames per worker step

    // rate: the engine's (the stretcher's block and interval follow it, as renderClip's).
    explicit WarpStreams(int rate = 48000);
    ~WarpStreams();
    WarpStreams(const WarpStreams&) = delete;
    WarpStreams& operator=(const WarpStreams&) = delete;

    // Main thread. A plan stays readable by the workers until they let go of
    // it; collect() frees the ones they have.
    void set(int slot, std::unique_ptr<StreamPlan> plan);  // null clears the slot
    bool done(int slot) const;                              // handed back to its render
    bool uses(const float* data) const;                     // a worker may read this source's samples
    void collect();

    // Audio thread, every block: where the transport is.
    void transport(int64_t position, bool playing) {
        position_.store(position, std::memory_order_relaxed);
        playing_.store(playing ? 1 : 0, std::memory_order_relaxed);
    }

    // Audio thread: the frames of [from, from + n) the stream holds, written
    // at l/r + first; returns how many (0 for none). fadeFrom: the stream's
    // first frame (fade in from the fallback after it).
    int fetch(int slot, int64_t from, int n, float* l, float* r, int& first, int64_t& fadeFrom) const DAW_NONBLOCKING;

    // Worker `index` of `workers`: a block for each of its slots (slot %
    // workers == index) that needs one. Returns 2 when it rendered, 1 when
    // its streams have enough for now, 0 when it has none running.
    int work(int index, int workers);

    // Bumped on every set(), so sleeping workers wake (a futex word).
    std::atomic<uint32_t> wake{0};

private:
    struct Slot;
    std::unique_ptr<Slot[]> slots_;
    std::vector<StreamPlan*> retired_;  // main thread
    std::atomic<int64_t> position_{0};
    std::atomic<int> playing_{0};
    const float rate_;

    int step(Slot& s);
};

}  // namespace daw
