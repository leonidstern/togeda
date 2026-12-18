// One track's plug-in chain and its audio stream. Blocks arrive from the
// connection's I/O thread (or the native engine's link thread, an export)
// through a ring the chain's own thread reads without a lock, and are
// processed in order there; the slot list is swapped in from the main thread
// under a lock.
#pragma once

#include <algorithm>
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
#include "daw/rt.h"
#include "Protocol.h"
#include "Spectrum.h"

namespace bridge {

struct Slot {
    std::string key;       // the browser's slot id (stable across reorders)
    uint64_t serial = 0;   // which plug-in made for the key (a replaced one's late messages are not the new one's)
    std::string pluginId;
    std::string name;
    std::shared_ptr<Plugin> plugin;
    std::vector<std::string> paramIds;  // index -> stable id (main thread)
    // Bridge.cpp: the page's asks of a plug-in in its own process (parameters, settings), answered in order off
    // the main thread (an AskQueue).
    std::shared_ptr<void> asks;
    std::atomic<bool> bypass{false};
    // Low Latency Monitoring (Leo 2026-12-02, rec 4): off while a take records on its track, with no delay of its
    // own (unlike bypass), so what you play comes back at once. Chain::setLowLatency sets it.
    std::atomic<bool> lowLatency{false};
    // Chain thread state. A bypassed slot still delays by its latency, so
    // the chain's latency (and the alignment) doesn't change on bypass.
    int latency = 0;
    std::vector<float> delay[2];
    size_t delayPos = 0;
    // The block's sidechain delayed by the latency of the slots before this one (`scBefore` frames), so it
    // lines up with the track's audio reaching this slot. Sized by Chain::refreshLatency (main thread).
    int scBefore = 0;
    std::vector<float> scDelay[2];
    size_t scPos = 0;
    // 1 = processing, 0 = bypassed; ramps between them so on/off doesn't click.
    // Negative until the slot's first block.
    float mix = -1;
    // Switched back on (bypass, Low Latency, newly added) from fully off: the plug-in wasn't run meanwhile, so it is
    // reset (notes it held whose offs it never got, audio left in its buffers) and run for its latency (`warm`
    // frames) with the dry signal still heard before it fades in. Chain thread.
    bool waking = false;
    int warm = 0;
    // Taken out of the chain while playing: it stays a moment, fading to its dry signal (Chain::setSlots), so a
    // removed plug-in or its tail doesn't cut off. Never listed by slots().
    bool leaving = false;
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
        uint8_t nShown = 0;      // a device's displays (DEV-19): lowest and highest of each
        float shown[16];
        uint8_t nTaps = 0;       // a device's Inside window: Plugin::taps
        float taps[240];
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
    // What it hands back is made safe (daw/sanitize.h, Leo 2026-12-02 recs 22): NaN and infinity become 0, samples
    // it never wrote are silence. Blocks with NaN or infinity in a row stop it as failed blocks do, after
    // kNanBlocksToStop (a filter whose state went NaN never comes back by itself). Counted since it was made.
    static constexpr int kNanBlocksToStop = 8;
    int nanRun = 0;  // chain thread
    std::atomic<uint32_t> nanBlocks{0}, unwrittenBlocks{0};
    // The longest one block took in it since Chain::slowest last asked (ms, wall time: a helper's own time counts), for naming a dropout.
    std::atomic<double> worstMs{0};
    std::atomic<bool> stopped{false};
    char why[160] = {};
    // Automation lanes for this slot's parameters (Leo 2026-11-28): timeline
    // frame -> normalised value, straight between points, flat outside them.
    // Written under the chain's slot lock (Chain::setAutomation), read by the
    // chain thread, which sets each value before every kAutoStep frames.
    struct AutoLane {
        int index = -1;
        std::vector<std::pair<double, float>> pts;
        float last = NAN;  // the value last set; NaN: set it again
    };
    std::vector<AutoLane> automation;
    // Modulation (user devices, DEV-13). A device's outputs as its last processing left them (chain thread), and the
    // block that was (Chain's count), so a knob it moves goes back to its own value once it stops running.
    float modVals[kMaxMods][kModSteps] = {};
    int modSteps = 0;
    uint32_t ranAt = 0;
    // This slot's knobs other slots move: its own value (`base`, 0..1; a lane on it wins) plus depth × the output,
    // set each kAutoStep frames. A link taken away keeps one entry with no source that puts the knob back. Written
    // under the chain's slot lock (Chain::setMods, setSlots), read by the chain thread.
    struct ModIn {
        const Slot* from = nullptr;
        int mod = 0, index = -1;
        float depth = 0, base = NAN, last = NAN;
    };
    std::vector<ModIn> modsIn;
    ~Slot();
};

class Chain final : public CycleClient {
public:
    using Sender = std::function<void(std::vector<uint8_t>)>;
    // A tap gets each processed block in the chain's own buffer, which the chain uses again for the next one: read
    // it, or swap it out to keep it.
    using Tap = std::function<void(std::vector<uint8_t>& block)>;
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
    /** Lets go of slots that have faded out after being taken out (main thread). */
    void sweep();
    // Main thread: a slot's automation lanes (this chain's, or one about to
    // join it), swapped in under the slot lock.
    void setAutomation(Slot& slot, std::vector<Slot::AutoLane> lanes);
    // Main thread: which device outputs move which knobs on this chain (DEV-13), by slot key, output name and
    // parameter id; `base` is the knob's own value (NaN: as the plug-in has it when first linked).
    struct ModLink { std::string from, output, to, param; float depth = 0, base = NAN; };
    void setMods(std::vector<ModLink> links);
    // Frames processed between automation values.
    static constexpr int kAutoStep = 128;
    // Re-reads each plug-in's latency. Returns the chain's new latency. The
    // running epoch lines its output up with it from the next block: when it
    // grew, the last frames sent go out again crossfaded into the new
    // alignment; when it shrank, the gap left is a fade out, silence, and a
    // fade in. The browser doesn't restart the stream for it (Ardour
    // comparison 2026-10-29, pick 15: a restart played every track dry).
    int refreshLatency();
    // Low Latency Monitoring (rec 4): on, every slot whose latency is over maxFrames (instruments excepted) is
    // switched off with no delay of its own and the chain's latency drops by it; off, they all come back. Returns
    // the names of the slots it switched off. Main thread.
    std::vector<std::string> setLowLatency(bool on, int maxFrames);
    int latency() const { return latency_.load(); }
    // Frames past the play position the engine waits for before playing:
    // the most any slot that's on asks (Plugin::lead, outboard gear), 0
    // for plug-ins. Any thread.
    int lead() const;
    mutable std::atomic<int> leadSeen_{0};  // lead()'s last answer, for when the slots are busy

    // The native engine (NativeEngine.h) feeds this chain from the app's own
    // process: its processed blocks go to `tap` instead of the page's
    // connection while one is set (null: the connection again). Any thread.
    // A live chain with outboard gear in it then runs inside the audio
    // interface's own I/O cycle (Host.h Cycler, Hardware.h Timing): the chain's
    // thread processes a new epoch's pre-roll itself and hands the rest to the
    // interface's cycles, a cycle's worth each, in order.
    void setTap(std::shared_ptr<const Tap> tap);
    // CycleClient: on the interface's I/O thread.
    void cycle(int64_t io, int frames) override;
    // A render that missed its moment somewhere (gear blocks late, cycles missed): its print has a gap.
    int lateForRender() const;
    int reportedLate = 0;  // main thread: what Bridge already told the page (Bridge::checkLate)
    bool live() const { return live_; }

    // I/O thread (or the native engine's link thread, an export): one block, a BlockHeader then its samples.
    // pushBlock writes it straight into the ring (nothing allocated once the ring's buffers have grown).
    // Producers take a lock among themselves only; when the chain is kQueue blocks behind a live chain drops the
    // block (counted as late) and a print's producer waits for room.
    void push(std::vector<uint8_t> block);
    void pushBlock(const BlockHeader& h, const float* left, const float* right, const MidiEvent* events,
                   const float* sideL = nullptr, const float* sideR = nullptr);  // side: a sidechain's audio (channels 4)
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
    // The slot that took longest over one block since the last call (its name and that time in ms), and lets
    // every slot's count start again: what Bridge names for a dropout (Leo 2026-12-02, recs 19). Empty: none ran.
    std::pair<std::string, double> slowest();
    // The slot whose plug-in is inside its process call now ("" when none): who a stalled print waits on (recs 14).
    // Any thread; never waits on the chain's thread.
    std::string busyName();
    // That slot marked stopped working with `why` (its card offers Reload), and its name; "" when none is busy.
    std::string stopBusy(const char* why);
    // Main thread: true once after a slot stopped working (Slot::stopped).
    bool takeStops() { return stops_.exchange(0) > 0; }
    // Main thread: each metered slot's levels since the last call, oldest first.
    std::vector<std::pair<std::shared_ptr<Slot>, std::vector<Slot::Level>>> takeLevels();

    // A controller played live on this track (pick 1): played by the first plug-in with the next block, at its
    // start. Any thread; the audio side never waits for it.
    void liveMidi(const uint8_t* d, size_t n);
    // Native's live track was just switched to this chain (a piano roll preview while stopped): what comes in now
    // is kept for its next playLive, not dropped as if nothing ran it.
    void wakeLive();
    // Panic (Leo 2026-12-02, recs 28; Pro Tools' All MIDI Notes Off): with the next block the first plug-in gets All
    // Sound Off (CC 120), All Notes Off (CC 123) and Sustain off on all 16 channels, the notes it holds and those
    // queued are let go of, and every plug-in is reset (tails cut). Any thread; the chain is woken if stopped.
    void panic();
    // No longer the track the controllers play (NativeEngine::setThru): the next block lets go of the notes it
    // holds, which were played live and whose note offs now go to another track. True when anything was played
    // live here since the last let-go was sent (a let-go to send; false: nothing to let go of).
    bool letGoLive();
    // Tests: panics the chain's thread has carried out.
    int panics() const { return panics_.load(std::memory_order_relaxed); }
    // Resets that sent the instrument note offs for the notes it held (tests).
    int letGos() const { return letGos_.load(std::memory_order_relaxed); }
    /** Stopped in Native (Leo 2026-11-29, live edits 5): one block of the chain played now, from silence, with
     *  what the controllers played, into left/right, from the audio thread. False (and nothing written) when the
     *  chain is busy, empty or runs in the interface's cycle, or idle: no controller event for kLiveIdleMs, no
     *  note held and its output silent. Never sent on: the caller mixes it in.
     *  deadlineNs (steady_clock): plug-ins in a helper process that haven't answered by then play silence.
     *  inL/inR (optional, `frames` each): the block's input instead of silence, what plays into the track (#921: a
     *  Stop's tails and the live instrument go through the groups, returns and Main they play into); input that
     *  isn't silent keeps the chain running, and a chain with no plug-ins passes it through. */
    bool playLive(float* left, float* right, int frames, int64_t deadlineNs = 0, const float* inL = nullptr,
                  const float* inR = nullptr) DAW_NONBLOCKING;
    /** Whether a let-go is asked for or still being sent (the audio thread, which runs playLive, only). A chain no
     *  longer played live gets live blocks until it isn't (NativeEngine's going_). */
    bool lettingGo() const { return letGoPending_ || letGoLive_.load(std::memory_order_acquire); }
    static constexpr double kLiveIdleMs = 3000;
    /** Stop (#850, Leo 2026-12-11 "do recs" 1 and 5): what playback left in the plug-ins rings on. The blocks still
     *  queued from playing are dropped, and the next live block (playLive) carries on from the plug-ins' state
     *  instead of resetting them: a reverb's or delay's tail is heard, the notes held are let go (their release
     *  sounds). Live blocks then run until the output is quiet, at most kTailMs. Any thread. */
    void stopTail() DAW_NONBLOCKING;
    /** Audio thread: the last playLive found nothing to do (idle), not merely busy. */
    bool liveIdle() const { return liveIdle_; }
    /** Runs inside the audio interface's own cycle (outboard gear): playLive never runs it. */
    bool inCycle() const { return cycled_.load(std::memory_order_relaxed); }
    static constexpr double kTailMs = 10000;

private:
    void run();
    void process(std::vector<uint8_t>& block);
    // The block's plug-ins and its output; `locked`: slotsMutex_ is held (a cycle).
    // `events`: the block's MIDI messages, for the first plug-in (an instrument).
    // `monitor`: playLive's block (nothing is sent; only it lets go of what was played live). A parameter, not a member
    // the chain's thread could read while playLive sets it (CodeRabbit on #730).
    void processBlock(const BlockHeader& h, float* left, float* right, bool locked, const MidiEvent* events = nullptr, int nEvents = 0,
                      const float* const* side = nullptr, bool monitor = false);
    // On the chain's thread: pace the slots, then processBlock, for frames
    // [from, from + n) of a block.
    void processHere(const BlockHeader& h, float* left, float* right, int from, int n);

    // ---- Inside the interface's cycle ----
    void updateCycled();  // after the slots or the tap change
    void updateCycledLocked();  // the same, slotsMutex_ held
    int refreshLatencyLocked();  // refreshLatency, slotsMutex_ held
    void handleCycled(std::vector<uint8_t>& block);  // chain thread
    bool startCycling();
    void stopCycling(bool keep);  // keep: process what's still queued here, else drop it
    void drainOut();              // the cycles' output to the tap
    bool enqueue(const BlockHeader& h, const float* left, const float* right, int from, int n);
    void piece(int n, int64_t io);  // I/O thread: n frames of the front record
    static constexpr int kRecFrames = 1024, kInRecs = 64, kOutRecs = 128;
    struct Rec {
        BlockHeader h;
        int used = 0;  // frames already processed (in records)
        float left[kRecFrames], right[kRecFrames];
    };
    std::atomic<bool> cycled_{false};
    std::shared_ptr<Cycler> cycler_;  // slotsMutex_
    // Chain thread.
    std::shared_ptr<Cycler> attachedTo_;
    bool attached_ = false;
    int threadEpoch_ = INT_MIN;
    int32_t threadNext_ = 0, airFrom_ = 0;
    // In: chain thread to cycles; out: cycles to chain thread (single producer, single consumer).
    std::unique_ptr<Rec[]> in_, out_;
    std::atomic<uint32_t> inW_{0}, inR_{0}, outW_{0}, outR_{0};
    // I/O thread (the chain's thread while detached): io frame minus stream
    // position for this epoch's on-air frames, INT64_MIN before the first.
    int64_t airBase_ = INT64_MIN;
    float scratch_[2][kRecFrames] = {};
    std::atomic<int> missed_{0};

    const int stream_;
    const double rate_;
    Sender send_;
    const bool live_;

    mutable std::mutex slotsMutex_;
    SlotList slots_;
    std::atomic<int> latency_{0};


    // Blocks in (Leo 2026-12-01, C++ upgrades pick 2; was a mutex, a deque and a condition variable): a ring of
    // kQueue blocks, each keeping its buffer. Producers fill queue_[queueW_] under pushMutex_ and publish queueW_;
    // the chain's thread reads queue_[queueR_] with no lock and publishes queueR_ when done with it. bell_ counts
    // pushes; the chain's thread sleeps on it (sleeping_ says so, so a push wakes it only then).
    static constexpr uint32_t kQueue = 128;  // 2.7 s of the 1024-frame blocks live chains get (kBridgeBlock)
    
    struct Queued {
        double at = 0;  // nowMs() on arrival
        std::vector<uint8_t> block;
    };
    template <class Fill>
    void pushWith(Fill&& fill);
    std::unique_ptr<Queued[]> queue_{new Queued[kQueue]};
    std::atomic<uint32_t> queueW_{0}, queueR_{0};
    std::mutex pushMutex_;
    std::atomic<uint32_t> bell_{0};
    std::atomic<bool> sleeping_{false};
    std::atomic<bool> quit_{false};
    std::thread thread_;

    // Chain thread.
    int epoch_ = -1;
    int32_t nextIn_ = 0;
    int32_t base_ = 0;
    // The notes the first plug-in holds (velocity, 0 when off) and which slot got them: a new instrument there
    // gets note ons for them with its first block.
    uint8_t held_[16][128] = {};  // velocity of each note held now, by channel and pitch
    const Slot* noteSlot_ = nullptr;
    // The notes the instrument at the end of the note path got (after MIDI devices), and which devices were on in
    // that path (pathKey_): when that changes mid-note, the instrument is let go of what it holds and the notes
    // held now are played through the new path, so a transposed note isn't left on.
    uint8_t got_[16][128] = {};
    const Slot* gotSlot_ = nullptr;  // the slot got_ is about (compared, never followed)
    bool letGo_ = false;             // got_ owes the instrument its note offs (a path change, woken from off)
    uint64_t pathKey_ = 0;
    bool pathKnown_ = false;
    MidiEvent instEv_[kMaxEvents] = {};  // the instrument's events with those note offs first (slotsMutex_)
    float scBuf_[2][kMaxFrames] = {};    // a slot's delayed sidechain (slotsMutex_)
    std::atomic<int> epochLatency_{0};  // written under slotsMutex_, read by the chain's thread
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
    std::shared_ptr<const Tap> tap_;
    std::vector<uint8_t> outBuf_;  // chain thread: the block sendOut hands a tap, used again each time
    // A slot that waits in pace() (outboard gear): only then does each block look at the slots before it locks
    // them (set with the slots).
    std::atomic<bool> pacers_{false};

    std::atomic<double> busyMs_{0};
    std::atomic<double> audioMs_{0};
    std::atomic<int> resets_{0};
    std::atomic<int> late_{0};
    bool gapOut_ = false;  // chain thread: the next output block carries kGap
    std::atomic<int> stops_{0};
    std::atomic<bool> panic_{false};
    std::atomic<bool> letGoLive_{false};
    std::atomic<int> panics_{0};
    std::atomic<int> letGos_{0};
    std::atomic<const Slot*> busy_{nullptr};  // the slot in its process call (busyName); compared, never followed
    std::shared_ptr<Slot> busySlot();
    std::mutex namesMutex_;  // named_: the slots as setSlots and sweep left them, read without slotsMutex_
    SlotList named_;
    std::atomic<double> lastBlock_{0};
    std::mutex liveMutex_;
    MidiEvent liveQ_[64] = {};
    // Channels played live since the last let-go, a bit each: set as the queue goes into a block, taken at the let-go
    // (CodeRabbit on #730: atomic, not a plain array two threads write).
    std::atomic<uint16_t> liveTouched_{0};
    // A let-go that didn't fit its block (any block takes it, under the slot lock): the notes held when it was asked
    // for, a bit each by channel and pitch, and the channels still owed Sustain off and All Notes Off.
    std::atomic<bool> letGoPending_{false};  // written under the slot lock, read by lettingGo() from the audio thread
    void dropLetGo();  // under the slot lock: a let-go with nothing to send it to is done
    // Channels whose sustain pedal the live player holds down now (the last live CC64 there), a bit each: set in the
    // queue merge (either block path), read by playLive's let-go, so atomic (CodeRabbit on #730).
    std::atomic<uint16_t> livePedal_{0};
    uint8_t letGoNotes_[16][16] = {};
    uint8_t liveNotes_[16][16] = {};  // the notes the live player holds now, a bit each (slot lock)
    uint16_t letGoChans_ = 0;
    // MIDI devices' notes for the plug-in after them (DEV-12): two, so one is read while the next is written.
    MidiEvent devNotes_[2][kMaxEvents] = {};
    std::vector<ModLink> modLinks_;  // main thread
    uint32_t blockNo_ = 0;           // chain thread: blocks processed, for Slot::ranAt
    void wireMods();                 // main thread: modLinks_ onto the slots, then under the slot lock
    int nLive_ = 0;
    // playLive's own stream: an epoch no stream uses, so going between it and playback resets the plug-ins.
    static constexpr int32_t kLiveEpoch = INT32_MIN + 1;
    int32_t livePos_ = 0;
    int64_t liveDeadline_ = 0;    // playLive's deadline for its block (slotsMutex_)
    // playLive's idle check (audio thread): a note still held after its last block, and how long it's been silent.
    static constexpr int kLiveQuietFrames = 24000;  // 0.5 s at 48 kHz
    bool liveHeld_ = false;
    std::atomic<bool> tailStart_{false};    // stopTail: the next live block goes on from playback's state
    std::atomic<double> dropBefore_{-1e12}; // stopTail: queued blocks that arrived before this (nowMs) are dropped
    bool liveGap_ = false;                  // under the slot lock: the next live block's epoch change keeps the plug-ins
    double tailUntil_ = 0;                  // audio thread: a Stop's tail runs until then at most
    int tailFade_ = 0;                      // audio thread: frames of a Stop's tail still fading in (#899)
    static constexpr int kTailFade = 128;   // as the player's fade out at Stop (Player::kDeclick)
    bool liveIdle_ = false;                 // audio thread: playLive's last answer was idle
    int liveQuiet_ = kLiveQuietFrames;
    std::atomic<double> liveMidiAt_{-1e12};  // nowMs() of the last controller event (liveMidi)
    std::atomic<double> liveTick_{0};        // nowMs() of the last playLive call, run or idle
    // Whether the chain still runs (played or polled live): what came in longer ago than that is stale.
    double liveFresh() const {
        return std::max(lastBlock_.load(std::memory_order_relaxed), liveTick_.load(std::memory_order_relaxed));
    }
    // A block's output (nextOut_, kept_, xf*, fadeFrom_, last_) is written after the slot lock is let go:
    // playLive skips its block meanwhile rather than reset that state under it.
    std::atomic<bool> outTail_{false};
};

}  // namespace bridge
