// Arrangement playback: audio clips on tracks, summed to a stereo master.
// Pure and realtime safe. The native engine (native/services/NativeEngine.cpp) owns
// threads and publishing; native tests drive it directly.
//
// Units: frames at the playback rate. In the MVP the AudioContext runs at
// the project rate (48 kHz), so source frames and timeline frames match.
#pragma once

#include <array>
#include <atomic>
#include <cstdint>
#include <vector>

#include "daw/rt.h"

namespace daw {

class WarpStreams;

// Streaming from disk (web/src/arrange/streamer.ts (deleted with the web editor)): a long file's samples
// come in pages of kPageFrames frames, `channels` interleaved, in one page
// cache (slots of kPageFrames * kPageChannels floats). A worker fills a slot
// and then publishes it in the file's page table as slot + 1; 0 is "not here".
inline constexpr int kPageShift = 14;
inline constexpr int kPageFrames = 1 << kPageShift;
inline constexpr int kPageChannels = 2;

// A page that isn't in when it plays is silent, and counted. In playback
// (Snapshot::pageFades) the clip doesn't cut: one block ahead the audio
// thread sees the next page isn't in and fades the clip out over the last
// kPageFade frames before it, and fades it in again where the audio comes
// back (Ardour comparison 2026-10-29, option 11). Positions come from the
// file, so nothing drifts.
inline constexpr int kPageFade = 64;

// Planar float audio: channel c starts at data + c * frames. Or, for a file
// streamed from disk, no data: page p is pages[p] (see above) in pool, and
// fades points at the file's fade marks: [0] the frame a fade out ends at,
// [1] the frame a fade in starts at (INT64_MIN: none). Audio thread only.
struct Source {
    const float* data = nullptr;
    int64_t frames = 0;
    int channels = 0;
    const uint32_t* pages = nullptr;
    const float* pool = nullptr;
    int64_t* fades = nullptr;
    bool playable() const { return data || pages; }
};

enum class FadeShape : uint8_t { Linear = 0, EqualPower = 1 };

// A clip gain line with points (Pro Tools' clip gain): dB on top of the
// clip's own gain at timeline frames, straight in dB between points, flat
// before the first and after the last. Several ClipPlay pieces of one clip
// share it.
struct GainEnv {
    std::vector<int64_t> at;  // timeline frames, ascending
    std::vector<float> db;
    float dbAt(int64_t f) const;
};

// An automation lane (automation.md AUT-13): straight lines between points
// at timeline frames, flat before the first and after the last. A volume
// lane holds fader positions (faderGain), a pan lane -1..1.
struct AutoLane {
    std::vector<int64_t> at;  // timeline frames, ascending
    std::vector<float> v;
    float valueAt(int64_t f) const;
};

// The fader law (web/src/arrange/values.ts (deleted with the web editor)): 0 dB at 0.8, +6 dB at 1, -60 dB
// at 0 and silence below 0.001.
float faderGain(float pos);

struct ClipPlay {
    int track = 0;
    int64_t start = 0;      // timeline frame of the first sample
    int64_t length = 0;     // frames
    int source = -1;        // index into Snapshot::sources; -1 plays silence (ENG-116)
    int64_t offset = 0;     // source frame at `start`
    int channel = -1;       // source channel, -1 for all (CD-11 `ch`)
    float gain = 1.0f;      // linear clip gain
    int32_t fadeIn = 0;     // frames
    int32_t fadeOut = 0;
    FadeShape inShape = FadeShape::Linear;
    FadeShape outShape = FadeShape::Linear;
    // Bend of a Linear fade, -1..1 (0 straight, above 0 rises fast, below 0
    // slow): gain = x^(4^-curve), as Live's fade diamond (Leo 2026-10-27).
    float inCurve = 0.0f;
    float outCurve = 0.0f;
    int64_t order = 0;      // CD-28: higher plays on top where clips overlap
    // A crossfade edge: over its fade-in (or fade-out) the clip adds to the
    // clip it overlaps instead of hiding it, so the two blend (Pro Tools'
    // crossfades, Leo 2026-10-28).
    bool xfadeIn = false;
    bool xfadeOut = false;
    // A live warp stream (daw/stream.h) heard instead of `source` where it
    // has audio: render frame streamAt + k at clip frame k.
    int stream = -1;
    int64_t streamAt = 0;
    int env = -1;           // index into Snapshot::envs, -1 for a flat gain
};

// A MIDI note heard as the test tone (MIDI clips, stage 1, Leo 2026-11-28:
// "no need synths now maybe s1 for tests"): a plain sine with a soft second
// harmonic, 3 ms in and 10 ms out inside its length. It keeps no state, so
// any block of it (a locate, an export) is the same sound.
struct NotePlay {
    int track = 0;
    int64_t start = 0;   // timeline frame
    int64_t length = 0;  // frames
    double inc = 0.0;    // cycles per frame (its pitch at the project rate)
    float gain = 0.0f;   // linear, from its velocity
    // Instruments (Leo 2026-11-28): the MIDI note and velocity, and whether it goes to the track's instrument
    // (the chain's first plug-in) as note on/off instead of the test tone.
    uint8_t pitch = 0, velocity = 0;
    bool out = false;
};

// A control change, channel pressure or pitch bend for a track's instrument (Leo 2026-11-28, the roll's
// controller lanes): the page samples each lane into these where its 7- or 14-bit value changes.
struct CtrlPlay {
    int track = 0;
    int64_t frame = 0;  // timeline frame
    uint8_t status = 0xB0, data1 = 0, data2 = 0;
};

// A note on or off for an instrument, at a frame of the block it comes with (bridge Protocol.h MidiEvent).
struct NoteEvent {
    int32_t frame;
    uint8_t status, data1, data2, pad;
};
static_assert(sizeof(NoteEvent) == 8, "8 bytes, as the bridge's MidiEvent");


// Return tracks (ENG-24, PUX-228): up to four. A return has no clips; its
// input is the sum of every audio track's send to it, pre-fader (after the
// track's plug-ins) or post-fader (after volume and pan). Returns render
// after all tracks are summed and add to the master. Return-to-return sends
// are not supported.
//
// Solo (Live's rules): a soloed audio track silences the other tracks and
// their sends, but returns stay audible so its reverb is heard. A soloed
// return silences the other returns and every unsoloed track's own output;
// the sends into it keep running.
constexpr int kMaxReturns = 4;
constexpr int kMaxTracks = 256;  // tracks and returns in one snapshot

// Audio To (track routing): an audio track can play into another audio
// track or a return instead of the master. What it sends is its output after
// fader and pan; the receiving track adds it to its own clips before its
// plug-ins, then treats the sum as its own audio (fader, pan, sends, its own
// Audio To). Returns always play to the master. A route that would close a
// loop is dropped by Snapshot::prepare, in track order, so that track plays
// to the master (the shell resolves loops the same way and shows why).
//
// Solo with routing (as Live's groups): a soloed track keeps every track it
// plays into audible, and every track that plays into it. Mute on a track
// that others play into silences them too.

struct TrackPlay {
    float gain = 1.0f;  // linear
    float pan = 0.0f;   // -1 left .. +1 right (balance law, unity at centre)
    bool mute = false;
    bool solo = false;
    int link = -1;      // bridge link (daw/bridge.h) when the track runs through plug-ins
    int ret = -1;       // 0..kMaxReturns-1 when this is a return track
    float send[kMaxReturns] = {};     // linear send level to each return; 0 is off
    bool sendPre[kMaxReturns] = {};   // pre-fader (and pre-pan) send
    int out = -1;       // Audio To: the track index this one plays into, -1 the master
    int volLane = -1;   // Snapshot::lanes index: volume automation, used instead of gain
    int panLane = -1;   // pan automation, used instead of pan
    float vca = 1.0f;   // the VCA it follows: a linear gain on top of its fader (1: none)
    int vcaLane = -1;   // that VCA's volume automation, used instead of vca
    int side = -1;      // sidechain: the track whose audio before its plug-ins this one's chain hears (-1 none)
    bool cue = false;      // cue (pre-listen) on: its audio before the fader also goes to the cue bus
    bool cueOnly = false;  // heard only on the cue (a sound being surfed with Preview to Cue): no Main, no sends
};

// Cue (Live's Solo/Cue switch in Cue mode; PFL, not solo in place; EB-R11): every track or return with `cue` on adds
// its audio after its plug-ins and before its fader, pan, mute and solo to the cue bus, at the snapshot's cue volume.
// Main plays on unchanged. The bus is playback only: the shell hands the player cue buffers (Player::cueL/cueR) while
// Cue Out is a pair of the output device, and plays them there; exports, prints and takes never hear it. A `cueOnly`
// track plays to the cue alone while the player has cue buffers, else to Main as before.

using TrackSet = std::array<uint64_t, kMaxTracks / 64>;

struct Snapshot {
    std::vector<TrackPlay> tracks;
    std::vector<ClipPlay> clips;
    std::vector<NotePlay> notes;  // sorted by track, then start (prepare)
    std::vector<int64_t> noteEndMax;  // per note, the latest end among its track's notes up to it (prepare): renderNotes skips the ones over
    std::vector<CtrlPlay> ctrls;  // sorted by track, then frame (prepare)
    std::vector<Source> sources;
    std::vector<GainEnv> envs;  // clip gain lines (ClipPlay::env)
    std::vector<AutoLane> lanes;  // volume and pan automation (TrackPlay::volLane, panLane, masterLane)
    float master = 1.0f;  // linear master volume, applied to the sum
    int masterLane = -1;  // master volume automation, used instead of master
    int masterLink = -1;  // bridge link (daw/bridge.h) when the master runs through plug-ins
    uint64_t seq = 0;     // commit number (NativeEngine frees sources by it)
    const WarpStreams* streams = nullptr;  // live warp streams the clips' `stream` index (playback only)
    bool pageFades = false;  // a streamed page late: fade, don't cut (playback only; see kPageFade)
    float cueGain = 1.0f;    // the cue bus's volume (linear)

    // Call once after filling, before handing to the audio thread: sorts
    // clips by track then order (top first), and drops the edge fade where
    // a clip continues seamlessly into its neighbour (a split, PUX-66).
    // Also checks the routing (drops a bad or looping `out`) and fills the
    // fields below.
    void prepare();

    // Filled by prepare().
    // The clips by time, so a block looks only at the clips near it instead of every clip of the track (a track of
    // 400 slices cost 400 looks a block): track t's clips are clips[clipFirst[t] .. clipFirst[t + 1]); over the
    // same positions, clipByStart are those clips' indices by start, clipStart their starts and clipEndMax the
    // latest end among the track's clips up to each.
    std::vector<uint32_t> clipFirst, clipByStart;
    std::vector<int64_t> clipStart, clipEndMax;
    std::vector<int> order;          // render order: a track before every track it plays or sends into
    std::vector<uint8_t> receives;   // a track or send plays into this track
    std::vector<uint8_t> liveRecv;   // a return a send could reach once dragged up (live, or fading out)
    std::vector<uint8_t> soloPath;   // soloed, or on a soloed track's Audio To path (either way)
    std::vector<uint8_t> soloFeed;   // plays (Audio To) into a track that sends to a soloed return
    std::vector<TrackSet> upstream;  // every track whose audio reaches this one's input
    std::vector<TrackSet> liveUpstream;  // upstream, plus tracks reaching it through a send at zero (a live drag)
    int retTrack[kMaxReturns] = {-1, -1, -1, -1};  // the track index of each return
    bool soloTracks = false;         // an audio track is soloed
    bool soloReturns = false;        // a return is soloed
    bool anyCue = false;             // a track or return has its cue on (or plays to the cue only)

    bool feeds(int from, int to) const {
        return to >= 0 && std::size_t(to) < upstream.size() && from >= 0 && from < kMaxTracks &&
               (upstream[std::size_t(to)][std::size_t(from) / 64] >> (from % 64) & 1);
    }
    // feeds(), or through a send that is zero in this snapshot but can be dragged up live (or still fades out).
    bool feedsLive(int from, int to) const {
        return to >= 0 && std::size_t(to) < liveUpstream.size() && from >= 0 && from < kMaxTracks &&
               (liveUpstream[std::size_t(to)][std::size_t(from) / 64] >> (from % 64) & 1);
    }
};

// Scratch for a routing pass: each receiving track's input for one block.
// Owned by whoever renders, allocated up front (never on the audio thread).
struct RouteBuffers {
    std::vector<float> in = std::vector<float>(std::size_t(kMaxTracks) * 2 * 128);
    float* left(int t) { return in.data() + std::size_t(t) * 2 * 128; }
    float* right(int t) { return left(t) + 128; }
};

// Faders, pans and sends dragged live: the shell writes them here between
// snapshots, each track's tagged with the seq of the snapshot they apply
// over (a newer snapshot carries the value itself). NaN: the snapshot's
// value. Ardour keeps control values apart from the graph the same way, so a
// drag doesn't republish the whole project every frame.
struct LiveControls {
    static constexpr int kMaster = kMaxTracks;  // index of the master's gain
    std::atomic<uint64_t> seq[kMaxTracks + 1] = {};
    std::atomic<float> gain[kMaxTracks + 1] = {};
    std::atomic<float> pan[kMaxTracks] = {};
    std::atomic<float> send[kMaxTracks][kMaxReturns] = {};
    LiveControls();  // every value NaN: nothing dragged yet, even over a snapshot of seq 0
    // Main thread: sets one value, clearing the track's others when they
    // belong to an older snapshot. what: 0 gain, 1 pan, 2 + r send to return r.
    void set(int t, int what, float v, uint64_t snapshotSeq);
};

// Gains as heard, moving smoothly toward what the snapshot (or a live drag)
// asks for, so faders, pans, sends, mute and solo never step (Ardour's
// declicked gain). Kept by the player per track index.
struct TrackSmooth {
    float l = 1.0f, r = 1.0f;             // fader and pan, per side
    float send[kMaxReturns] = {};         // send levels
    float direct = 0.0f, sends = 0.0f;    // gates: own output, sends (0 muted .. 1)
    bool set = false;                     // false: jump to the target (play start)
};

struct Transport {
    bool playing = false;
    int64_t position = 0;
    bool loop = false;
    int64_t loopStart = 0;
    int64_t loopEnd = 0;
};

// Track t's instrument notes that start or end in [pos, pos + frames), in time order, into out (at most max):
// note on at a note's start, off at its end. Returns how many.
// Controller changes come with them, after a frame's note offs and before its note ons. With chase (playback
// jumped to pos), first each controller's value at pos: its last change before pos, else its first.
// and a note on for each note sounding at pos (started before, ends after): long notes play from the middle.
int noteEvents(const Snapshot& s, int t, int64_t pos, int frames, NoteEvent* out, int max, bool chase = false) DAW_NONBLOCKING;
// The pitches of track t's instrument notes that started before pos and end at pos or later (their note off
// not sent yet), a bit each in bits[2]: what an instrument should still hold there (BridgeStreams lets go of
// the rest after an edit).
void soundingPitches(const Snapshot& s, int t, int64_t pos, uint64_t bits[2]) DAW_NONBLOCKING;
// A note on at frame 0 for each of track t's instrument notes sounding across pos (started before it, ends after
// it) whose pitch isn't in skip[2], one per pitch, into out (at most max); bits[2] (optional) gets their pitches.
// What a chase plays for notes (#894). Returns how many.
int coveringNotes(const Snapshot& s, int t, int64_t pos, const uint64_t skip[2], NoteEvent* out, int max,
                  uint64_t* bits = nullptr) DAW_NONBLOCKING;

class Player {
public:
    static constexpr int kMaxBlock = 128;

    // Frames of streamed files heard silent because their page wasn't in
    // yet (the disk was too slow), since the last call.
    static uint32_t takeDiskMisses();

    // Renders `frames` (<= kMaxBlock) into outL/outR (overwritten) and
    // advances the transport. trackPeaks (size >= tracks) and masterPeak
    // receive the block's absolute peaks, post fader (before the master
    // volume for tracks and returns), or zero when stopped.
    // ext (optional, size >= tracks): a track's audio for this block, already
    // processed (left at ext[t], right at ext[t] + kMaxBlock), used instead of
    // its clips (for a return: instead of the sum of its sends); null entries
    // render the clips.
    // tap (Audio From recording): when >= 0, tapOut (2 * kMaxBlock, planar)
    // receives that track's output after fader and pan, silent when the
    // track is muted, whatever is soloed.
    // masterExt (optional, planar 2 * kMaxBlock): the master's plug-ins'
    // output for this block, before the master volume, played instead of
    // the mix. With masterPeaks too (size >= tracks: the tracks' peaks for
    // this block, kept when the mix was rendered ahead for the master's
    // plug-ins) and no tap, the mix isn't made again just for the meters.
    void process(const Snapshot& s, Transport& t, float* outL, float* outR, int frames,
                 float* trackPeaks, float& masterPeak, const float* const* ext = nullptr,
                 int tap = -1, float* tapOut = nullptr, const float* masterExt = nullptr,
                 const float* masterPeaks = nullptr) DAW_NONBLOCKING;

    // One track's clips, before fader and pan, for `frames` (<= kMaxBlock)
    // from `pos` with no loop.
    static void renderDry(const Snapshot& s, int track, int64_t pos, float* outL, float* outR,
                          int frames) DAW_NONBLOCKING;

    // What a track's plug-ins get (ENG-110), for `frames` (<= kMaxBlock)
    // from `pos` with no loop: an audio track's clips plus every track that
    // plays into it; a return's sends plus every track that plays into it.
    // ext as in process (a bridged track's processed audio, offset 0); null
    // entries render dry.
    static void renderInput(const Snapshot& s, int track, int64_t pos, float* outL, float* outR, int frames,
                            RouteBuffers& rb, const float* const* ext = nullptr, TrackSmooth* sm = nullptr,
                            const LiveControls* lv = nullptr) DAW_NONBLOCKING;

    // What the master's plug-ins get: the mix before the master volume, as
    // process would play it, for `frames` (<= kMaxBlock) from `pos` with no
    // loop. ext as in renderInput. trackPeaks (optional, size >= tracks)
    // receive the tracks' peaks, as process gives them.
    static void renderMix(const Snapshot& s, int64_t pos, float* outL, float* outR, int frames, RouteBuffers& rb,
                          const float* const* ext = nullptr, float* trackPeaks = nullptr, TrackSmooth* sm = nullptr,
                          const LiveControls* lv = nullptr) DAW_NONBLOCKING;
    // sm (kMaxTracks, playback only): ramps fader, pan, sends and mutes from
    // what this stream played, as process does; lv: live drags (Leo
    // 2026-11-29, a fader into a plug-in on Main or a return moves smoothly).

    // Playback only (the shell's; export leaves these off so a bounce is the
    // song exactly): live drags, and short fades wherever the audio would
    // jump (play, stop, a locate while playing, a loop wrap), as Ardour
    // declicks its transport.
    const LiveControls* live = nullptr;
    bool declick = false;
    // Cue (playback only, the shell's; exports leave it off): process also makes the cue bus into cueL/cueR
    // (kMaxBlock each, overwritten; silent when no cue is on), and cuePeak its block's peak after the cue volume.
    float* cueL = nullptr;
    float* cueR = nullptr;
    float cuePeak = 0.0f;
    // The transport held in silence while plug-in streams cue up after play
    // or a locate (BridgeStreams::prepare returned false): fades out what was
    // playing instead of cutting it. outL/outR are overwritten.
    void hold(const Snapshot& s, float* outL, float* outR, int frames) DAW_NONBLOCKING;

    static constexpr int kDeclick = 128;  // frames of a transport fade (2.7 ms at 48 kHz)

    // What the mix gives track t at frame pos, unsmoothed (#921: Stop's tails and the live instrument while stopped
    // are mixed at the level playback had there): fader and pan per side (volume, pan and VCA automation, else the
    // fader, live drags included), its own output's gate (mute and solo, 0 or 1; a return's to Main), its sends' gate
    // and each send's level.
    struct MixGains {
        float l = 1.0f, r = 1.0f;
        float direct = 0.0f, sends = 0.0f;
        float send[kMaxReturns] = {};
    };
    static MixGains gainsAt(const Snapshot& s, int t, int64_t pos, const LiveControls* lv) DAW_NONBLOCKING;
    // Main's volume at pos: its automation, else its fader (a live drag included).
    static float mainAt(const Snapshot& s, int64_t pos, const LiveControls* lv) DAW_NONBLOCKING;

private:
    // One routing pass. target -1: the mix into outL/outR (added), with
    // peaks and the tap. target >= 0: only the tracks that reach it, and its
    // input into outL/outR (overwritten). sm (the mix in playback only):
    // smoothed gains per track, and lv the live controls over s.
    static void route(const Snapshot& s, int64_t pos, int frames, const float* const* ext, int extOffset,
                      int target, RouteBuffers& rb, float* outL, float* outR, float* trackPeaks, int tap,
                      float* tapL, float* tapR, TrackSmooth* sm = nullptr, const LiveControls* lv = nullptr,
                      float* cueL = nullptr, float* cueR = nullptr) DAW_NONBLOCKING;
    // cueL/cueR (the mix only): the cued tracks' audio before their faders, added.
    // The mix at pos with no plug-ins, after the master volume, for a fade
    // out of where playback was (into oldL/oldR, overwritten).
    void renderOld(const Snapshot& s, int64_t pos, int frames, float* oldL, float* oldR);
    // A Stop's block only (#899): the plug-in tracks' processed audio (ext) and Main's processed mix that renderOld
    // fades out instead of the dry clips. Null otherwise.
    const float* const* oldExt_ = nullptr;
    const float* oldMaster_ = nullptr;
public:
    // A new song arrives (an edit): when what plays under the playhead changed (a clip moved, trimmed, cut,
    // deleted, its gain or fades), the next process() crossfades from `old` to it over kDeclick (Leo 2026-11-29,
    // live edits 7), so an edit doesn't click. `old` must live until swapped(nullptr) after that process().
    void swapped(const Snapshot& old, const Snapshot& now) DAW_NONBLOCKING;
    void swapped(std::nullptr_t) DAW_NONBLOCKING { xfSnap_ = nullptr; }
private:
    const Snapshot* xfSnap_ = nullptr;
    int xfLeft_ = 0;
    TrackSmooth xfSmooth_[kMaxTracks];  // the fader ramps the song before an edit fades out with
    // Crossfades `frames` of out (from playback) with where playback was, as
    // far as a running transport fade goes.
    void fade(const Snapshot& s, float* outL, float* outR, int frames) DAW_NONBLOCKING;
    float masterGain(const Snapshot& s, int64_t pos, int frames, float& dm);

    RouteBuffers rb_;
    TrackSmooth smooth_[kMaxTracks];
    float master_ = 1.0f;     // smoothed static master volume
    bool masterSet_ = false;
    bool was_ = false;        // played the last block
    int64_t next_ = 0;        // where playback would go on after the last block
    int fadeLeft_ = 0;        // frames of the running transport fade still to go
    bool fadeOld_ = false;    // it fades out the audio at oldPos_ (else only fades in)
    // A loop wrap where nothing sounds across the loop's start: the start plays at once at full level (its downbeat
    // isn't softened) and only what follows the loop's end fades out under it.
    bool fadeNewFull_ = false;
    int64_t oldPos_ = 0;
};

}  // namespace daw
