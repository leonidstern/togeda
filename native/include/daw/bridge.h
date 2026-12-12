// Plug-in tracks through Togeda Bridge (the app's services in native/): the engine
// side of one continuous stream per track chain (host critique 1, ENG-110).
//
// The audio thread renders each bridged track's dry audio a horizon ahead of
// playback (250-500 ms: plug-ins have latency, and nobody monitors through
// them) into a send ring. The bridge worker (web/src/arrange/bridge/worker.ts (deleted with the web editor))
// ships those blocks over the WebSocket and writes what comes back into a
// return ring, indexed by stream position: the bridge returns every sample
// at the position it went in, so no latency maths here. Playback reads the
// return ring; when a block isn't back in time it plays the dry clips for
// that quantum and counts a dropout (host critique 3: never silence).
//
// Return tracks with plug-ins (ENG-24) stream the same way. Their input is
// the sum of the sends into them, which for a bridged track is that track's
// processed audio: a return's send block waits until those tracks' audio is
// back from the bridge, so a return is two round trips ahead of playback.
// Tracks that others play into (Audio To) work the same way: their input is
// their clips plus those tracks' output, so each level of plug-ins along a
// route adds one more round trip.
// The master's plug-ins (Snapshot::masterLink) stream the mix the same way,
// with every bridged track's and return's processed audio in it, so the
// master is one more round trip ahead. A late master block plays the mix
// without the master's plug-ins.
// Lanes advance together, so the same moment sits at a fixed offset between
// any two lanes' stream positions. A late return plays silence, not its dry
// input: a reverb return playing dry would double the tracks.
//
// A new epoch restarts the stream: play, locate, a loop change that the
// audio already sent can't follow (the new loop's end falls inside it, or it
// had already wrapped at the old end), or a latency change the worker asks
// for (only with a Bridge older than the one that realigns a running stream
// itself, native/plugin_host/Chain.h). Any other loop change (a toggle, bounds
// while the loop is off, an end beyond what was sent) keeps the stream, so
// Togeda Bridge doesn't reset its plug-ins. Each epoch starts `preroll`
// before the play position so reverbs and delays already ring at the first
// sample.
//
// Rendering ahead is bounded per quantum (Ardour comparison 2026-10-29,
// option 10): each lane renders its steady share (two quanta's worth) and
// anything more (the cue at play or a locate, catching up when short of
// time) comes out of one budget of track-frames shared by every lane, so a
// Play with a plug-in on Main renders the 0.3 s it cues over a dozen quanta
// instead of in one. Lanes short of time are served first, upstream first.
//
// BridgeLink is shared memory: the worker reads and writes it through
// typed-array views at the offsets below. Keep them in step with worker.ts.
#pragma once

#include <atomic>
#include <cstdint>
#include <vector>

#include "daw/rt.h"

#include "daw/player.h"

namespace daw {

constexpr int kBridgeLinks = 64;          // tracks, returns and the Master with plug-ins (0.8 MB each)
constexpr int kBridgeBlock = 1024;        // frames per send block
constexpr int kBridgeSlots = 32;          // send ring blocks (0.68 s at 48 kHz)
constexpr int kBridgeRet = 1 << 16;       // return ring frames (1.37 s at 48 kHz)

// An instrument's notes and controllers per send block. When a block has more (dense controller lanes at a
// tempo where a block is long), note offs go first, then note ons, then controllers thinned to each one's latest
// value; what is left out is counted in BridgeLink::eventDrops.
constexpr int kBridgeEvents = 512;
constexpr int kBridgeEvScratch = 2048;  // one piece's events before they are fitted into a block
// flags: 1 playing, 2 looping, 4 soft (a restart while playing), 8 `beat` and `bar` hold (the tempo map's).
constexpr int kBridgeHasBeat = 8;
struct BridgeSendSlot {                   // 64-byte header, then audio, then an instrument's notes, then a sidechain
    // side: 1 when sideLeft/sideRight hold the track's sidechain (TrackPlay::side, before that track's plug-ins).
    int32_t epoch, pos, frames, flags, sigNum, sigDen, events, side;
    // bpm: the tempo at the block's first frame. beat: quarter notes from the song's start there, bar: quarter
    // notes from the song's start to the bar it is in (both with flag 8; the tempo map's steps, ramps and
    // signature changes counted).
    double timeline, bpm, beat, bar;
    float left[kBridgeBlock];
    float right[kBridgeBlock];
    NoteEvent event[kBridgeEvents];       // `events` of them, frames within the block (Leo 2026-11-28)
    float sideLeft[kBridgeBlock];         // with `side` (user devices' sidechain)
    float sideRight[kBridgeBlock];
};

struct BridgeLink {
    // Byte offsets for the worker in brackets.
    std::atomic<int32_t> on;              // [0]  main: 1 = the track plays through the bridge
    std::atomic<int32_t> epoch;           // [4]  audio: current epoch
    std::atomic<int32_t> sendW;           // [8]  audio: blocks written
    std::atomic<int32_t> sendR;           // [12] worker: blocks sent
    std::atomic<int32_t> latency;         // [16] worker: chain latency, frames
    std::atomic<int32_t> horizon;         // [20] main/worker: frames to stay ahead of playback
    std::atomic<int32_t> dropouts;        // [24] audio: gaps (runs of dry quanta) after the epoch got going, since play started
    std::atomic<int32_t> warmup;          // [28] audio: starts that played dry before the first audio came back, since play started
    std::atomic<int32_t> playPos;         // [32] audio: stream position of the next quantum
    std::atomic<int32_t> sendPos;         // [36] audio: stream position of the next send block
    std::atomic<int32_t> minAhead;        // [40] audio: least returned-but-unplayed frames; worker resets
    std::atomic<int32_t> resetReq;        // [44] worker: 1 = start a new epoch at the play position, 2 = softly (chase)
    std::atomic<int64_t> ret;             // [48] worker: epoch << 32 | frames returned
    // Outboard gear (native/plugin_host/Hardware.h) runs in real time, not as
    // fast as it can: such a chain is only a little ahead of what it has
    // processed, so play waits until this many frames past the play position
    // are back (0: one block, as for plug-ins), and the lanes that take its
    // audio (a return, Main) get it in time.
    std::atomic<int32_t> cue;             // [56] worker: frames back before playing, 0 for plug-ins
    std::atomic<int32_t> eventDrops;      // [60] audio: an instrument's events left out of full send blocks, ever
    BridgeSendSlot send[kBridgeSlots];    // [64]
    float retLeft[kBridgeRet];
    float retRight[kBridgeRet];
};

// The song's tempo map at the engine's rate (crates/project tempo.rs, sent as `nativeTempo`): steps and linear
// ramps (the tempo moves along with the beats, as the editor's map), and signature changes on whole bars. Built
// on the main thread; the audio thread only reads it.
struct TempoMap {
    struct Seg {
        double frame;   // where it starts
        double q0, q1;  // quarter notes from the song's start, q1 infinite for the last
        double b0, b1;  // the tempo at q0 and at q1 (equal: a step)
    };
    struct Sig {
        double q;  // where a signature starts, on a bar line
        int num, den;
    };
    std::vector<Seg> segs;  // in order, the first at frame 0
    std::vector<Sig> sigs;  // in order, the first at 0
    double rate = 48000;
    bool empty() const { return segs.empty(); }
    // The quarter note heard on `frame`, and the tempo there.
    double quarterAt(double frame) const DAW_NONBLOCKING;
    double bpmAt(double quarter) const DAW_NONBLOCKING;
    // The signature at `quarter` and the quarter its bar starts on.
    void barAt(double quarter, int& num, int& den, double& barStart) const DAW_NONBLOCKING;
};

struct BridgeTempo {
    double bpm = 120;
    int sigNum = 4, sigDen = 4;
    // The song's tempo map (null: the steady bpm and signature above, as before).
    const TempoMap* map = nullptr;
};

// Events in time order into a block with `room` left: all when they fit. Else note offs first (a note never
// hangs), then note ons, then each controller's latest value in the piece, then its other values; the order in
// time stays. Only note offs may take the last `reserve` of the room. `dropped` counts what was left out. At most
// kBridgeEvScratch are looked at.
int fitEvents(const NoteEvent* in, int n, NoteEvent* out, int room, int& dropped, int reserve = 0) DAW_NONBLOCKING;

// Audio-thread side of all links.
class BridgeStreams {
public:
    explicit BridgeStreams(BridgeLink* links) : links_(links) {}

    // Once per quantum, before Player::process. `restart` is a play or locate
    // command. Fills `ext` (size >= tracks; see Player::process). Returns
    // false while cueing at play: the caller holds the transport and plays
    // silence until each stream's first audio is back (or kCueMax passes).
    bool prepare(const Snapshot& s, const Transport& t, bool restart, int frames, const BridgeTempo& tempo,
                 const float** ext, int extSize) DAW_NONBLOCKING;
    // After prepare: the master's processed audio for this quantum (planar,
    // for Player::process masterExt), or null to play the mix as it is.
    const float* master() const { return master_; }
    // With master(): the tracks' peaks for this quantum, kept when the mix
    // was rendered for the master's plug-ins, or null (Player::process
    // masterPeaks).
    const float* masterPeaks() const { return master_ && peaksOk_ ? masterPeaks_ : nullptr; }
    // After Player::process (only when prepare returned true).
    void advance(int frames) DAW_NONBLOCKING;

    static constexpr int kPreroll = 12000;   // frames: 250 ms at 48 kHz
    static constexpr int kCueMax = 300 * 48; // frames: give up waiting after 300 ms (more with a link's cue)
    // Track-frames all lanes may render in one quantum past their steady
    // share (Main's mix costs one per track per frame): about 0.4 ms of a
    // 2.67 ms quantum at the measured 9 ns per track-frame.
    static constexpr int kCatchUp = 48 * 1024;
    // Lanes (re)started since the last play, for tests: a loop change that
    // keeps the stream doesn't count.
    int starts() const { return starts_; }
    // Playback only (exports leave them off): the input mixes of Main's and
    // returns' plug-ins ramp fader, pan, send and mute changes, and take live
    // drags, as the output does (Leo 2026-11-29, "do recs" 2).
    bool smooth = false;
    const LiveControls* live = nullptr;

private:
    struct Lane {
        bool active = false;
        bool was = false;  // active before a locate cleared it: a soft start still undoes the old epoch's blocks
        int epoch = 0;
        Transport render;   // where the next send block starts on the timeline
        bool loop = false;
        int64_t loopStart = 0, loopEnd = 0;
        bool returned = false;  // this epoch has played returned audio
        int play = -1;          // the play its link's counts belong to
        // Frames of the open send block rendered so far: a block is rendered
        // a quantum's worth at a time and sent when full, so 64 lanes don't
        // all render 1,024 frames in the same quantum (Ardour comparison
        // 2026-10-29: that quantum took 9x the others with a Master plug-in).
        int part = 0;
        int64_t evNext = -1;  // where the instrument's events left off: anywhere else, its controllers and notes are chased
        // Where playback starts (a play or a jump; none after a loop change, INT64_MIN): the notes sounding there
        // aren't played in the pre-roll but struck there, so an instrument's attack starts where it's heard (#894).
        int64_t chaseAt = INT64_MIN;
        // The pitches the instrument holds (note ons sent, offs not yet): one the song no longer sounds there (an
        // edit took the note away, or the loop went back) gets its note off, so nothing hangs (Leo 2026-11-29).
        uint64_t held[2] = {0, 0};
        // For a lane that takes other lanes' processed audio: where the open
        // block reads each of them, -1 for dry (see gather).
        int32_t srcAt[kBridgeLinks];
        float buf[2 * Player::kMaxBlock];
        float lastL = 0.0f, lastR = 0.0f;  // the last sample this lane played processed
        // What this lane's input mix last played per track (fader, pan, sends, mutes): moves ramp from it.
        TrackSmooth smooth[kMaxTracks];
        bool dry = false;       // the last quantum played dry: a gap already counted
        // Started while playing (a jump, or a loop change the stream can't follow): its blocks say so (flag 4,
        // kSoft), and the chain keeps its plug-ins' state, so reverbs and delays ring on (Leo 2026-11-29, live
        // edits 6 and 9). follow: the notes the instrument holds that still sound here are kept, not played again.
        bool soft = false, follow = false;
        int32_t base = 0;       // the stream position playback starts at (after the pre-roll)
    };
    // mode 0: a play (plug-ins start fresh); 1: a jump while playing; 2: a loop change while playing (see Lane::soft).
    void start(int k, const Transport& t, int mode = 0);
    // Starts lane k when it isn't running or must start again; else takes a
    // loop change in place when the audio already sent stays right.
    void keep(int k, const Transport& t, bool restart, bool jump);
    bool loopRestarts(int k, const Transport& t) const;
    // urgent: only up to latency + 2 blocks ahead, all from the shared
    // budget; else up to the horizon, the steady share plus what is left.
    void fill(int k, const Snapshot& s, int track, const BridgeTempo& tempo, bool urgent) DAW_NONBLOCKING;  // track -1: the master
    // Track-frames lane k renders per frame of its stream.
    static int cost(const Snapshot& s, int track, bool input);
    bool ready(int k, int frames) const;
    // Frames past the play position lane k must have back before playing: a
    // real-time lane's cue plus what the lanes that take its audio need ahead.
    int cueOf(int k) const;
    int64_t returned(int k) const;  // frames back from the bridge in the lane's epoch, -1 if none
    // For a lane whose track others play or send into: notes in the lane's
    // srcAt where each bridged upstream track's processed audio for the
    // block at stream position `sendPos` is, or -1 to render that track dry.
    // False to wait for audio still out. target -1: the master (every track).
    bool gather(int k, const Snapshot& s, int target, int32_t sendPos, bool mayWait);
    // Copies `n` frames from `done` into the open block of each source in
    // lane k's srcAt into tmp_, and points extTmp_ at them.
    void bind(int k, const Snapshot& s, int target, int done, int n);

    BridgeLink* links_;
    Lane lanes_[kBridgeLinks];
    const float* master_ = nullptr;
    bool cueing_ = false;
    int spare_ = 0;         // shared budget left this quantum (kCatchUp)
    int starts_ = 0;
    bool playing_ = false;  // the transport played last quantum
    int plays_ = 0;         // plays so far: a link's counts start again in each
    int cued_ = 0;
    // An instrument's events for one piece before they are fitted into its block (fill).
    NoteEvent evTmp_[kBridgeEvScratch];
    // Return lanes' scratch: source track audio copied out of the return rings.
    float tmp_[kBridgeLinks][2 * Player::kMaxBlock];
    const float* extTmp_[kMaxTracks] = {};
    float zero_[2 * Player::kMaxBlock] = {};
    RouteBuffers rb_;
    // The tracks' peaks as the master lane rendered its mix, per kMaxBlock
    // frames of its stream from where playback starts (so a chunk is one
    // quantum of playback), tagged epoch << 32 | chunk (epochs start at 1);
    // this quantum's in masterPeaks_ when peaksOk_.
    static constexpr int kPeakChunks = kBridgeRet / Player::kMaxBlock;
    float chunkPeaks_[kPeakChunks][kMaxTracks] = {};
    int64_t chunkTag_[kPeakChunks] = {};
    float masterPeaks_[kMaxTracks] = {};
    bool peaksOk_ = false;
    void keepPeaks(const Lane& L, int32_t at, int n, const float* peaks, int tracks);
    bool takePeaks(const Lane& L, int32_t at, int n, int tracks);
};

}  // namespace daw
