// One track's plug-in chain and its audio stream. Blocks arrive from the
// connection's I/O thread and are processed in order on the chain's own
// thread; the slot list is swapped in from the main thread under a lock.
#pragma once

#include <cmath>
#include <array>
#include <climits>
#include <atomic>
#include <condition_variable>
#include <deque>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

#include "Host.h"
#include "Protocol.h"
#include "Spectrum.h"

namespace bridge {

struct Slot {
    std::string key;       // the browser's slot id (stable across reorders)
    std::string pluginId;
    std::string name;
    std::shared_ptr<Plugin> plugin;
    std::vector<std::string> paramIds;  // index -> stable id (main thread)
    std::atomic<bool> bypass{false};
    // Chain thread state. A bypassed slot still delays by its latency, so
    // the chain's latency (and the alignment) doesn't change on bypass.
    int latency = 0;
    std::vector<float> delay[2];
    size_t delayPos = 0;
    // 1 = processing, 0 = bypassed; ramps between them so on/off doesn't click.
    // Negative until the slot's first block.
    float mix = -1;
    // Sleeping when silent (Pro Tools' Dynamic Plug-in Processing): frames in
    // a row with silence in and out. Past a second (plus the plug-in's
    // latency) a silent block skips the plug-in; any sound wakes it.
    int quiet = 0;
    std::atomic<bool> asleep{false};
    std::vector<float> dry[2];
    // CPU time in this plug-in since the last stats (Chain::takeStats).
    std::atomic<double> busyMs{0};
    // Levels for the page's meters, while its device is on screen (the
    // "meter" command): per block, the peak going in and coming out (linear)
    // and the gain reduction the plug-in reports (NaN when it doesn't), at
    // the stream position the page plays them. A fixed single-producer,
    // single-consumer ring without a lock: the chain thread writes (and drops
    // a level when the ring is full), the main thread reads.
    struct Level {
        int32_t epoch = 0, pos = 0, frames = 0;
        float in = 0, out = 0, gr = 0;
        bool spectrum = false;  // with the bands below
        float corr = NAN;       // with stereo on: the output's L/R correlation, NaN when silent
        int8_t bandsIn[Spectrum::kBands], bandsOut[Spectrum::kBands];
    };
    std::atomic<bool> metered{false};
    // With the spectrum too (EQ pictures). The analyser is made on the main
    // thread the first time and kept while the slot lives.
    std::atomic<bool> spectrumOn{false};
    std::unique_ptr<Spectrum> spectrum;
    std::atomic<Spectrum*> analyser{nullptr};
    // With the output's correlation too (stereo width pictures).
    std::atomic<bool> stereoOn{false};
    std::array<Level, 64> levels{};
    std::atomic<uint32_t> levelsW{0}, levelsR{0};
    // Stopped working (Ardour comparison 2026-10-29, option 14): after
    // kFailsToStop failed blocks in a row the slot is never called again and
    // passes its latency-delayed dry signal, as bypass does, so the track
    // stays in time; the page is told why ("stopped" status) and can Reload
    // it, which makes a new one. `why` is written before `stopped` (release).
    static constexpr int kFailsToStop = 3;
    int fails = 0;  // chain thread: failed blocks in a row
    std::atomic<bool> stopped{false};
    char why[160] = {};
    ~Slot();
};

class Chain {
public:
    using Sender = std::function<void(std::vector<uint8_t>)>;
    using SlotList = std::vector<std::shared_ptr<Slot>>;

    // A live chain drops blocks that waited too long to be of use (see
    // kStaleMs); a render chain (bridge.render) processes every block.
    Chain(int stream, double rate, Sender send, bool live = true);
    ~Chain();

    int stream() const { return stream_; }
    double rate() const { return rate_; }

    // Main thread.
    void setSlots(SlotList slots);
    SlotList slots() const;
    // Re-reads each plug-in's latency. Returns the chain's new latency. The
    // running epoch lines its output up with it from the next block: when it
    // grew, the last frames sent go out again crossfaded into the new
    // alignment; when it shrank, the gap left is a fade out, silence, and a
    // fade in. The browser doesn't restart the stream for it (Ardour
    // comparison 2026-10-29, pick 15: a restart played every track dry).
    int refreshLatency();
    int latency() const { return latency_.load(); }
    // Frames past the play position the engine waits for before playing:
    // the most any slot that's on asks (Plugin::lead, outboard gear), 0
    // for plug-ins. Any thread.
    int lead() const;

    // The native engine (NativeEngine.h) feeds this chain from the app's own
    // process: its processed blocks go to `tap` instead of the page's
    // connection while one is set (null: the connection again). Any thread.
    void setTap(std::shared_ptr<const Sender> tap);

    // I/O thread (or the native engine's link thread).
    void push(std::vector<uint8_t> block);
    size_t backlog() const;
    // nowMs() of the last audio block, or 0.
    double lastBlockMs() const { return lastBlock_.load(std::memory_order_relaxed); }

    // Since the last call: the share of real time spent processing (0.1 =
    // 10 %), each slot's share, and how many times the plug-ins were reset (a
    // new epoch: play, seek, edit), which is costly for big reverbs; and how
    // many blocks were dropped as too late.
    struct SlotStats {
        std::string key;
        double load = 0;
        bool asleep = false;
    };
    struct Stats {
        double load = 0;
        std::vector<SlotStats> slots;
        int resets = 0;
        int late = 0;
    };
    Stats takeStats();
    // Silent plug-ins sleep (on by default). Any thread; read by every chain.
    static std::atomic<bool> sleepSilent;
    // Main thread: true once after a slot stopped working (Slot::stopped).
    bool takeStops() { return stops_.exchange(0) > 0; }
    // Main thread: each metered slot's levels since the last call, oldest first.
    std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> takeLevels();

private:
    void run();
    void process(std::vector<uint8_t>& block);

    const int stream_;
    const double rate_;
    Sender send_;
    const bool live_;

    mutable std::mutex slotsMutex_;
    SlotList slots_;
    std::atomic<int> latency_{0};


    mutable std::mutex queueMutex_;
    std::condition_variable cv_;
    struct Queued {
        double at;  // nowMs() on arrival
        std::vector<uint8_t> block;
    };
    std::deque<Queued> queue_;
    bool quit_ = false;
    std::thread thread_;

    // Chain thread.
    int epoch_ = -1;
    int32_t nextIn_ = 0;
    int32_t base_ = 0;
    int epochLatency_ = 0;
    // Output of this epoch: where the next frame goes, and the last kept_
    // frames sent before it (at the end of last_) to fade from when the
    // latency changes.
    static constexpr int kFade = 256;
    int32_t nextOut_ = 0;
    int kept_ = 0;
    float last_[2][kFade] = {};
    // After the latency grew: the frames from xfFrom_ to xfTo_ go out again,
    // crossfaded from what went out there before (xf_) to the new alignment.
    int32_t xfFrom_ = 0, xfTo_ = 0;
    float xf_[2][kFade] = {};
    // After it shrank: the new alignment fades in from here.
    int32_t fadeFrom_ = INT32_MIN;
    void sendOut(const BlockHeader& h, int32_t pos, int frames, const float* left, const float* right);

    mutable std::mutex tapMutex_;
    std::shared_ptr<const Sender> tap_;

    std::atomic<double> busyMs_{0};
    std::atomic<double> audioMs_{0};
    std::atomic<int> resets_{0};
    std::atomic<int> late_{0};
    std::atomic<int> stops_{0};
    std::atomic<double> lastBlock_{0};
};

}  // namespace bridge
