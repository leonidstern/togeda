// Browser entry for the arrangement view: daw::Player on a Wasm Audio
// Worklet thread. The TypeScript bridge (web/src/arrange/engine.ts) builds a
// Snapshot from the Loro doc on the main thread and publishes it here; the
// audio thread picks it up at the next block (ENG-110, ENG-111). Transport,
// loop and solo arrive as local commands, never through the model (ENG-117).
//
// MVP simplifications, to revisit with the render-ahead workers of the spike
// (ENG-17): clips render on the audio thread itself, and sources live whole
// in the Wasm heap as planar float at 48 kHz. The first render-ahead workers
// are the live warp streams (daw/stream.h): Complex stretching while a
// warped clip's new render is made.
#include <emscripten/em_macros.h>
#include <emscripten/wasm_worker.h>
#include <emscripten/webaudio.h>

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <vector>

#include "daw/bridge.h"
#include "daw/export.h"
#include "daw/player.h"
#include "daw/stream.h"
#include "input_ring.h"

namespace {

constexpr int kQuantum = 128;
constexpr int kMaxTracks = daw::kMaxTracks;
constexpr int kMaxSources = 4096;
constexpr int kRetired = 16;

// Two worklet stacks: a restart (daw_start with a new context) starts the new
// worklet thread on the other one, never on a stack the old thread used last.
alignas(16) uint8_t gWorkletStacks[2][64 * 1024];
int gStack = 0;
EMSCRIPTEN_WEBAUDIO_T gContext = 0;
EMSCRIPTEN_AUDIO_WORKLET_NODE_T gNode = 0;

daw::Source gSources[kMaxSources];  // written on the main thread only
int gSourceCount = 0;
std::vector<int> gFreeSlots;  // ids whose source was freed, reused first

// A freed source's samples stay allocated until the audio thread plays a
// snapshot committed after the free (its seq is larger), so a block that is
// still reading them never touches freed memory.
struct PendingFree {
    float* data;  // samples, or a streamed file's page table
    uint64_t seq;
};
std::vector<PendingFree> gPendingFrees;
uint64_t gCommitSeq = 0;
std::atomic<uint64_t> gPlayingSeq{0};  // seq of the audio thread's snapshot

// Snapshot hand-over. Main thread fills gBuilding, then stores it in gPending.
// The audio thread swaps it in at a block start and parks the old one in the
// retired ring, which the main thread frees. No allocation on the audio thread.
daw::Snapshot* gBuilding = nullptr;
std::atomic<daw::Snapshot*> gPending{nullptr};
daw::Snapshot* gCurrent = nullptr;  // audio thread only
std::atomic<daw::Snapshot*> gRetired[kRetired];
std::atomic<uint32_t> gRetireW{0};  // audio thread writes
uint32_t gRetireR = 0;              // main thread reads

// Local commands (ENG-117) and state for the shell.
std::atomic<int> gPlayCmd{0};          // 1 play, 2 stop
std::atomic<int64_t> gPlayFrom{0};
std::atomic<int> gLoopOn{0};
std::atomic<int64_t> gLoopStart{0}, gLoopEnd{0};
std::atomic<int> gPlaying{0};
std::atomic<int64_t> gPosition{0};
std::atomic<float> gPeaks[kMaxTracks + 1];  // tracks, then master
std::atomic<uint32_t> gQuanta{0};

daw::Player gPlayer;
daw::Transport gTransport;
daw::LiveControls gLive;  // faders, pans and sends dragged between snapshots (daw_live_set)
// Playback declicks its transport and hears live drags; export keeps neither.
const bool gPlayerSetUp = (gPlayer.declick = true, gPlayer.live = &gLive, true);

// Plug-in tracks (daw/bridge.h): shared with the bridge worker.
daw::BridgeLink gLinks[daw::kBridgeLinks];
daw::BridgeStreams gStreams(gLinks);
// Main's live loudness (daw::LiveLoudness), measured on the mix while
// playing, before Mono folds it: momentary, short-term, integrated, true peak.
daw::LiveLoudness gLoudness(48000);
std::atomic<double> gLoud[4] = {-INFINITY, -INFINITY, -INFINITY, -INFINITY};
std::atomic<int> gLoudReset{0};
std::atomic<int> gMono{0};  // local: Main folded to mono (both sides L+R / 2)
std::atomic<double> gBpm{120};
std::atomic<int> gSigNum{4}, gSigDen{4};

// Export (main thread only): its own snapshot and renderer, so playback and
// editing are untouched (ENG-86). Sources are shared read-only.
daw::Snapshot* gExportSrc = nullptr;
std::unique_ptr<daw::Exporter> gExporter;
daw::Prints gPrints;                         // daw_export_print
std::unique_ptr<daw::Snapshot> gPrintView;   // the mix's view, for daw_export_input
std::unique_ptr<daw::LoudnessMeter> gMeter;
std::vector<float> gExportL, gExportR;
std::unique_ptr<daw::Resampler> gResampler;  // a pass at another rate (44.1 kHz)
std::vector<float> gResL, gResR;
bool gFlushed = false;
daw::EncodeStats gExportStats;

bool exportUses(const float* data) {
    if (!gExportSrc) return false;
    for (const auto& src : gExportSrc->sources)
        if (src.data == data || reinterpret_cast<const float*>(src.pages) == data) return true;
    return false;
}

// Live warp streams (daw/stream.h): plans set on the main thread, rendered by
// kStreamWorkers Wasm Workers ahead of the playhead, read by the audio thread.
daw::WarpStreams gWarp;
constexpr int kStreamWorkers = 2;
bool gStreamWorkers = false;

void streamWorker(int index) {
    for (;;) {
        const uint32_t wake = gWarp.wake.load(std::memory_order_acquire);
        const int did = gWarp.work(index, kStreamWorkers);
        if (did == 2) continue;
        // Enough audio for now: look again in 2 ms (the playhead moves on).
        // No streams: sleep until a plan arrives.
        emscripten_atomic_wait_u32((void*)&gWarp.wake, wake, did == 1 ? 2000000 : -1);
    }
}

void freeRetired() {
    gWarp.collect();
    const uint32_t w = gRetireW.load(std::memory_order_acquire);
    while (gRetireR != w) {
        delete gRetired[gRetireR % kRetired].exchange(nullptr);
        ++gRetireR;
    }
    const uint64_t playing = gPlayingSeq.load(std::memory_order_acquire);
    std::erase_if(gPendingFrees, [&](const PendingFree& f) {
        if (f.seq >= playing || exportUses(f.data) || gWarp.uses(f.data)) return false;
        std::free(f.data);
        return true;
    });
}

// Latency switches (daw_start with a new context) hand the player from the
// old worklet to the new one without a gap. Each worklet node carries its
// generation as userData; only the active one renders. The newest node asks
// (gWanted) from its first block, so only once its context really runs, and
// the old one hands over at the start of its next block, before it touches
// any state, so the two never render the same block. If the old context is
// no longer running, the shell forces it (daw_force_handoff).
int gGeneration = 0;              // main thread
std::atomic<int> gNewest{0};      // generation of the newest node
std::atomic<int> gActive{0};      // generation that renders
std::atomic<int> gWanted{0};      // generation that should render

bool process(int numInputs, const AudioSampleFrame* inputs, int numOutputs,
             AudioSampleFrame* outputs, int, const AudioParamFrame*, void* userData) {
    if (numOutputs < 1 || outputs[0].numberOfChannels < 2) return true;

    const int me = int(reinterpret_cast<intptr_t>(userData));
    const int active = gActive.load(std::memory_order_acquire);
    if (active == me) {
        const int wanted = gWanted.load(std::memory_order_acquire);
        if (wanted != me) gActive.store(wanted, std::memory_order_release);  // hand over
    }
    if (gActive.load(std::memory_order_acquire) != me) {
        if (gNewest.load(std::memory_order_acquire) == me) gWanted.store(me, std::memory_order_release);
        for (int i = 0; i < numOutputs; ++i)
            std::memset(outputs[i].data, 0, sizeof(float) * kQuantum * outputs[i].numberOfChannels);
        return true;
    }

    if (daw::Snapshot* next = gPending.exchange(nullptr, std::memory_order_acq_rel)) {
        const uint32_t w = gRetireW.load(std::memory_order_relaxed);
        if (gCurrent && w - gRetireR < kRetired) {  // ring full: leak it rather than free here
            gRetired[w % kRetired].store(gCurrent, std::memory_order_relaxed);
            gRetireW.store(w + 1, std::memory_order_release);
        }
        gCurrent = next;
        gPlayingSeq.store(next->seq, std::memory_order_release);
    }
    bool restart = false;
    switch (gPlayCmd.exchange(0, std::memory_order_acq_rel)) {
        case 1:
            restart = true;
            gTransport.playing = true;
            gTransport.position = gPlayFrom.load(std::memory_order_relaxed);
            break;
        case 2:
            gTransport.playing = false;
            break;
        default:
            break;
    }
    gTransport.loop = gLoopOn.load(std::memory_order_relaxed) != 0;
    gTransport.loopStart = gLoopStart.load(std::memory_order_relaxed);
    gTransport.loopEnd = gLoopEnd.load(std::memory_order_relaxed);
    gWarp.transport(gTransport.position, gTransport.playing);

    float* out = outputs[0].data;  // planar: channel c at out + c * kQuantum
    float peaks[kMaxTracks];
    float master = 0.0f;
    static const daw::Snapshot kEmpty;
    const daw::Snapshot& s = gCurrent ? *gCurrent : kEmpty;
    // Scratch recording (ENG-74): the ring's frame clock is the timeline, so
    // a take's start frame is where it sits in the song.
    if (numInputs > 0)
        daw::gInput.capture(inputs[0].data, int(inputs[0].numberOfChannels), kQuantum,
                            uint64_t(gTransport.position));
    // Plug-in tracks: processed audio from the bridge, or dry when it is late.
    // While the streams cue up at play the transport waits, in silence.
    const float* ext[kMaxTracks];
    const daw::BridgeTempo tempo{gBpm.load(std::memory_order_relaxed), gSigNum.load(std::memory_order_relaxed),
                                 gSigDen.load(std::memory_order_relaxed)};
    if (gStreams.prepare(s, gTransport, restart, kQuantum, tempo, ext, kMaxTracks)) {
        // Audio From a track: its output after the fader, at this quantum's timeline frame.
        const int tap = daw::gInput.track();
        const int64_t at = gTransport.position;
        float tapped[2 * kQuantum];
        gPlayer.process(s, gTransport, out, out + kQuantum, kQuantum, peaks, master, ext, tap,
                        tap >= 0 ? tapped : nullptr, gStreams.master(), gStreams.masterPeaks());
        if (tap >= 0 && gTransport.playing) daw::gInput.captureTrack(tapped, tapped + kQuantum, kQuantum, uint64_t(at));
        gStreams.advance(kQuantum);
    } else {
        gPlayer.hold(s, out, out + kQuantum, kQuantum);  // fades out what played before the locate
        std::fill(peaks, peaks + (s.tracks.size() < kMaxTracks ? s.tracks.size() : kMaxTracks), 0.0f);
    }
    if (restart) gLoudness.clear();
    if (gLoudReset.exchange(0, std::memory_order_relaxed)) gLoudness.reset();
    if (gTransport.playing) {
        gLoudness.add(out, out + kQuantum, kQuantum);
        gLoud[0].store(gLoudness.momentary(), std::memory_order_relaxed);
        gLoud[1].store(gLoudness.shortTerm(), std::memory_order_relaxed);
        gLoud[2].store(gLoudness.integrated(), std::memory_order_relaxed);
        gLoud[3].store(gLoudness.truePeakDb(), std::memory_order_relaxed);
    }
    if (gMono.load(std::memory_order_relaxed))
        for (int i = 0; i < kQuantum; ++i) out[i] = out[kQuantum + i] = 0.5f * (out[i] + out[kQuantum + i]);
    float* outs[2] = {out, out + kQuantum};
    daw::gTestSignal.render(outs, 2, kQuantum, gQuanta.load(std::memory_order_relaxed) * uint64_t(kQuantum));

    const int n = int(s.tracks.size()) < kMaxTracks ? int(s.tracks.size()) : kMaxTracks;
    for (int t = 0; t < n; ++t) {
        // Meters hold the highest peak until the shell reads and clears it.
        float prev = gPeaks[t].load(std::memory_order_relaxed);
        if (peaks[t] > prev) gPeaks[t].store(peaks[t], std::memory_order_relaxed);
    }
    if (master > gPeaks[kMaxTracks].load(std::memory_order_relaxed))
        gPeaks[kMaxTracks].store(master, std::memory_order_relaxed);
    gPlaying.store(gTransport.playing ? 1 : 0, std::memory_order_relaxed);
    gPosition.store(gTransport.position, std::memory_order_relaxed);
    gQuanta.fetch_add(1, std::memory_order_relaxed);
    return true;
}

void onProcessorCreated(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void* userData) {
    if (!ok) return;
    int outChannels[1] = {2};
    // One input: web/src/media/recorder.ts connects the microphone to it.
    EmscriptenAudioWorkletNodeCreateOptions opts = {
        .numberOfInputs = 1, .numberOfOutputs = 1, .outputChannelCounts = outChannels};
    if (ctx != gContext) return;  // replaced by a restart meanwhile
    gNode = emscripten_create_wasm_audio_worklet_node(ctx, "daw-arrange", &opts, &process, userData);
    emscripten_audio_node_connect(gNode, ctx, 0, 0);
    // The first node renders at once; a later one asks from its first block.
    const int gen = int(reinterpret_cast<intptr_t>(userData));
    gNewest.store(gen, std::memory_order_release);
    if (gActive.load(std::memory_order_acquire) == 0) {
        gWanted.store(gen, std::memory_order_release);
        gActive.store(gen, std::memory_order_release);
    }
}

void onWorkletThreadReady(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void* userData) {
    if (!ok || ctx != gContext) return;
    WebAudioWorkletProcessorCreateOptions opts = {.name = "daw-arrange"};
    emscripten_create_wasm_audio_worklet_processor_async(ctx, &opts, &onProcessorCreated,
                                                         userData);
}

}  // namespace

extern "C" {

// Call from a user gesture (click or key), since browsers start audio only then.
// ctx: an AudioContext the shell created and registered with
// emscriptenRegisterAudioObject, so the shell picks the latency hint
// (web/src/arrange/latency.ts); 0 creates one with the "interactive" hint.
// A different handle replaces the running context: the old worklet keeps
// playing until the new one is up and takes over (see gActive), then the
// shell closes the old context. Player, transport and sources live in the
// heap and carry over.
EMSCRIPTEN_KEEPALIVE void daw_start(EMSCRIPTEN_WEBAUDIO_T ctx) {
    if (gContext && (!ctx || ctx == gContext)) {
        emscripten_resume_audio_context_sync(gContext);
        return;
    }
    if (!ctx) {
        EmscriptenWebAudioCreateAttributes attrs = {.latencyHint = "interactive",
                                                     .sampleRate = 48000};
        ctx = emscripten_create_audio_context(&attrs);
    }
    if (gContext) gStack ^= 1;
    gContext = ctx;
    gNode = 0;
    void* gen = reinterpret_cast<void*>(intptr_t(++gGeneration));
    emscripten_start_wasm_audio_worklet_thread_async(gContext, gWorkletStacks[gStack],
                                                     sizeof(gWorkletStacks[gStack]),
                                                     &onWorkletThreadReady, gen);
    emscripten_resume_audio_context_sync(gContext);
}
// 1 once the newest context's worklet renders (after daw_start with a new context).
EMSCRIPTEN_KEEPALIVE int daw_switched() {
    return gActive.load(std::memory_order_acquire) == gGeneration ? 1 : 0;
}
// The old context stopped before handing over: its worklet will not run
// again, so the new one may take over. Call only after closing the old one.
EMSCRIPTEN_KEEPALIVE void daw_force_handoff() {
    const int newest = gNewest.load(std::memory_order_acquire);
    if (!newest) return;
    gWanted.store(newest, std::memory_order_release);
    gActive.store(newest, std::memory_order_release);
}

// Sources: the shell allocates one per decoded file and writes planar float
// samples at daw_source_data(id). Returns -1 when out of slots or memory.
EMSCRIPTEN_KEEPALIVE int daw_source_new(double frames, int channels) {
    if ((gFreeSlots.empty() && gSourceCount >= kMaxSources) || frames <= 0 || channels < 1) return -1;
    freeRetired();  // memory of sources freed earlier, if the audio thread is done with it
    auto* data = static_cast<float*>(std::malloc(std::size_t(frames) * std::size_t(channels) * sizeof(float)));
    if (!data) return -1;
    int id;
    if (!gFreeSlots.empty()) {
        id = gFreeSlots.back();
        gFreeSlots.pop_back();
    } else {
        id = gSourceCount++;
    }
    gSources[id] = {data, int64_t(frames), channels};
    return id;
}
// Drops a source (one replaced by better audio). Snapshots committed from now
// on leave it out; its memory goes once the audio thread has moved past it.
EMSCRIPTEN_KEEPALIVE void daw_source_free(int id) {
    if (id < 0 || id >= gSourceCount || !gSources[id].playable()) return;
    float* mem = gSources[id].data ? const_cast<float*>(gSources[id].data)
                                   : reinterpret_cast<float*>(const_cast<uint32_t*>(gSources[id].pages));
    gPendingFrees.push_back({mem, gCommitSeq});
    gSources[id] = {};
    gFreeSlots.push_back(id);
}

// Streaming from disk (web/src/arrange/streamer.ts). One page cache of
// `slots` pages for every streamed file, made once; the streaming worker
// fills it. Null when there is no memory for it.
float* gPagePool = nullptr;
EMSCRIPTEN_KEEPALIVE float* daw_pages_new(int slots) {
    if (!gPagePool && slots > 0)
        gPagePool = static_cast<float*>(std::malloc(std::size_t(slots) * daw::kPageFrames * daw::kPageChannels * sizeof(float)));
    return gPagePool;
}
// A file streamed from disk: a source with an empty page table (daw_source_table) the worker fills. -1 when out of slots or memory.
EMSCRIPTEN_KEEPALIVE int daw_source_paged(double frames, int channels) {
    if (!gPagePool || (gFreeSlots.empty() && gSourceCount >= kMaxSources) || frames <= 0 || channels < 1) return -1;
    freeRetired();
    const std::size_t pages = (std::size_t(frames) + daw::kPageFrames - 1) / daw::kPageFrames;
    auto* table = static_cast<uint32_t*>(std::calloc(pages, sizeof(uint32_t)));
    if (!table) return -1;
    int id;
    if (!gFreeSlots.empty()) {
        id = gFreeSlots.back();
        gFreeSlots.pop_back();
    } else {
        id = gSourceCount++;
    }
    gSources[id] = {nullptr, int64_t(frames), std::min(channels, 2), table, gPagePool};
    return id;
}
EMSCRIPTEN_KEEPALIVE uint32_t* daw_source_table(int id) {
    return id >= 0 && id < gSourceCount ? const_cast<uint32_t*>(gSources[id].pages) : nullptr;
}
// Frames heard silent since the last call because a streamed page wasn't in.
EMSCRIPTEN_KEEPALIVE int daw_disk_misses() { return int(daw::Player::takeDiskMisses()); }
EMSCRIPTEN_KEEPALIVE float* daw_source_data(int id) {
    return id >= 0 && id < gSourceCount ? const_cast<float*>(gSources[id].data) : nullptr;
}

// Snapshot building (main thread): begin, set every track and clip, commit.
EMSCRIPTEN_KEEPALIVE void daw_project_begin(int tracks, int clips) {
    freeRetired();
    delete gBuilding;
    gBuilding = new daw::Snapshot();
    gBuilding->tracks.resize(std::size_t(tracks > kMaxTracks ? kMaxTracks : tracks));
    gBuilding->clips.reserve(std::size_t(clips));
}
EMSCRIPTEN_KEEPALIVE void daw_project_track(int i, float gain, float pan, int mute, int solo, int link) {
    if (!gBuilding || i < 0 || i >= int(gBuilding->tracks.size())) return;
    gBuilding->tracks[std::size_t(i)] = {gain, pan, mute != 0, solo != 0, link};
}
// Return tracks (ENG-24): after daw_project_track, mark track i as return
// `ret` (0-3), and set a track's send level (linear) to a return.
EMSCRIPTEN_KEEPALIVE void daw_project_return(int i, int ret) {
    if (!gBuilding || i < 0 || i >= int(gBuilding->tracks.size()) || ret < 0 || ret >= daw::kMaxReturns) return;
    gBuilding->tracks[std::size_t(i)].ret = ret;
}
EMSCRIPTEN_KEEPALIVE void daw_project_send(int i, int ret, float gain, int pre) {
    if (!gBuilding || i < 0 || i >= int(gBuilding->tracks.size()) || ret < 0 || ret >= daw::kMaxReturns) return;
    gBuilding->tracks[std::size_t(i)].send[ret] = gain;
    gBuilding->tracks[std::size_t(i)].sendPre[ret] = pre != 0;
}
// Master volume (linear), applied to the sum. Playback only: export passes it to daw_export_begin.
// Audio To: track i plays into track `to` (an index from this snapshot), -1 the master.
EMSCRIPTEN_KEEPALIVE void daw_project_out(int i, int to) {
    if (!gBuilding || i < 0 || i >= int(gBuilding->tracks.size())) return;
    gBuilding->tracks[std::size_t(i)].out = to;
}
// A fader (what 0), pan (1) or send to return r (2 + r) being dragged on
// track i (-1: the master's fader), heard from the next quantum without a
// new snapshot. The next commit carries the value itself.
EMSCRIPTEN_KEEPALIVE void daw_live_set(int i, int what, float v) {
    gLive.set(i < 0 ? daw::LiveControls::kMaster : i, what, v, gCommitSeq);
}

EMSCRIPTEN_KEEPALIVE void daw_project_master(float gain) {
    if (gBuilding) gBuilding->master = gain;
}
// Automation (automation.md AUT-30): a lane of n points at timeline frames
// `at`; a volume lane's values are fader positions, a pan lane's -1..1.
// kind 0 is track i's volume, 1 its pan; track -1 is the master's volume.
EMSCRIPTEN_KEEPALIVE void daw_project_auto(int i, int kind, const double* at, const float* v, int n) {
    if (!gBuilding || n <= 0 || i >= int(gBuilding->tracks.size())) return;
    daw::AutoLane lane;
    lane.at.reserve(std::size_t(n));
    lane.v.reserve(std::size_t(n));
    for (int k = 0; k < n; ++k) {
        lane.at.push_back(int64_t(at[k]));
        lane.v.push_back(v[k]);
    }
    const int idx = int(gBuilding->lanes.size());
    gBuilding->lanes.push_back(std::move(lane));
    if (i < 0) gBuilding->masterLane = idx;
    else if (kind == 0) gBuilding->tracks[std::size_t(i)].volLane = idx;
    else if (kind == 2) gBuilding->tracks[std::size_t(i)].vcaLane = idx;
    else gBuilding->tracks[std::size_t(i)].panLane = idx;
}
// VCA: track i follows a VCA whose fader is `gain` (linear), on top of its own.
// Its automation comes as daw_project_auto kind 2.
EMSCRIPTEN_KEEPALIVE void daw_project_vca(int i, float gain) {
    if (!gBuilding || i < 0 || i >= int(gBuilding->tracks.size())) return;
    gBuilding->tracks[std::size_t(i)].vca = gain;
}
// The master's plug-ins: bridge link k (daw/bridge.h), -1 for none.
EMSCRIPTEN_KEEPALIVE void daw_project_master_link(int k) {
    if (gBuilding) gBuilding->masterLink = k;
}
EMSCRIPTEN_KEEPALIVE void daw_project_clip(int track, double start, double length, int source,
                                           double offset, int channel, float gain, int fadeIn,
                                           int fadeOut, float inShape, float outShape, double order) {
    if (!gBuilding) return;
    daw::ClipPlay c;
    c.track = track;
    c.start = int64_t(start);
    c.length = int64_t(length);
    c.source = source;
    c.offset = int64_t(offset);
    c.channel = channel;
    c.gain = gain;
    c.fadeIn = fadeIn;
    c.fadeOut = fadeOut;
    // A shape: 2 for equal power, otherwise a linear fade's bend (-1..1).
    auto shape = [](float v, daw::FadeShape& s, float& curve) {
        s = v > 1.5f ? daw::FadeShape::EqualPower : daw::FadeShape::Linear;
        curve = v > 1.5f ? 0.0f : std::clamp(v, -1.0f, 1.0f);
    };
    shape(inShape, c.inShape, c.inCurve);
    shape(outShape, c.outShape, c.outCurve);
    c.order = int64_t(order);
    gBuilding->clips.push_back(c);
}
// After daw_project_clip: that clip hears live warp stream `stream` where it
// has audio, render frame streamAt at the clip's start.
EMSCRIPTEN_KEEPALIVE void daw_project_clip_stream(int stream, double streamAt) {
    if (!gBuilding || gBuilding->clips.empty()) return;
    gBuilding->clips.back().stream = stream;
    gBuilding->clips.back().streamAt = int64_t(streamAt);
}

// After daw_project_clip: its fade-in (bit 1) or fade-out (bit 2) is a
// crossfade with the clip it overlaps (daw/player.h ClipPlay::xfadeIn).
EMSCRIPTEN_KEEPALIVE void daw_project_clip_xfade(int edges) {
    if (!gBuilding || gBuilding->clips.empty()) return;
    gBuilding->clips.back().xfadeIn = edges & 1;
    gBuilding->clips.back().xfadeOut = edges & 2;
}

// A clip gain line (daw/player.h GainEnv): n points, timeline frames and dB.
// Returns its index for daw_project_clip_env.
EMSCRIPTEN_KEEPALIVE int daw_project_env(const double* at, const float* db, int n) {
    if (!gBuilding || n <= 0) return -1;
    daw::GainEnv e;
    e.at.reserve(std::size_t(n));
    e.db.reserve(std::size_t(n));
    for (int i = 0; i < n; ++i) {
        const int64_t f = int64_t(at[i]);
        if (!e.at.empty() && f <= e.at.back()) continue;  // ascending only
        e.at.push_back(f);
        e.db.push_back(std::clamp(db[i], -144.0f, 48.0f));
    }
    gBuilding->envs.push_back(std::move(e));
    return int(gBuilding->envs.size()) - 1;
}
// After daw_project_clip: that clip follows gain line `env`.
EMSCRIPTEN_KEEPALIVE void daw_project_clip_env(int env) {
    if (!gBuilding || gBuilding->clips.empty()) return;
    gBuilding->clips.back().env = env;
}

// Live warp streams (daw/stream.h). map: `points` [render frame, source
// frame] pairs from render frame 0; spans: `count` [start, length, renderAt]
// triples in timeline frames. A plan with the same core continues the audio
// the stream has; ready: its render is ready, so it hands back at the next jump.
EMSCRIPTEN_KEEPALIVE void daw_stream_set(int slot, int source, int channel, const double* map, int points,
                                         float transpose, int formants, double core, const double* spans,
                                         int count, int ready) {
    if (source < 0 || source >= gSourceCount || !gSources[source].data || points < 2) {
        gWarp.set(slot, nullptr);
        return;
    }
    auto plan = std::make_unique<daw::StreamPlan>();
    plan->src = gSources[source];
    plan->channel = channel;
    plan->map.assign(map, map + 2 * points);
    plan->transpose = transpose;
    plan->formants = formants != 0;
    plan->core = uint64_t(core);
    for (int i = 0; i < count; ++i)
        plan->spans.push_back({int64_t(spans[3 * i]), int64_t(spans[3 * i + 1]), int64_t(spans[3 * i + 2])});
    plan->ready = ready != 0;
    gWarp.set(slot, std::move(plan));
    if (!gStreamWorkers) {
        gStreamWorkers = true;
        for (int i = 0; i < kStreamWorkers; ++i)
            emscripten_wasm_worker_post_function_vi(emscripten_malloc_wasm_worker(256 * 1024), &streamWorker, i);
    }
    emscripten_atomic_notify((void*)&gWarp.wake, EMSCRIPTEN_NOTIFY_ALL_WAITERS);
}
EMSCRIPTEN_KEEPALIVE void daw_stream_clear(int slot) { gWarp.set(slot, nullptr); }
// 1 once a stream has handed back to its render (the shell then clears it).
EMSCRIPTEN_KEEPALIVE int daw_stream_done(int slot) { return gWarp.done(slot) ? 1 : 0; }

EMSCRIPTEN_KEEPALIVE void daw_project_commit() {
    if (!gBuilding) return;
    gBuilding->sources.assign(gSources, gSources + gSourceCount);
    gBuilding->seq = ++gCommitSeq;
    gBuilding->streams = &gWarp;
    gBuilding->prepare();
    // A snapshot the audio thread never picked up can be freed right away.
    delete gPending.exchange(gBuilding, std::memory_order_acq_rel);
    gBuilding = nullptr;
}

// Export snapshot: built with begin/track/clip like playback, no local solo
// and no master (daw_export_begin takes it), then kept here instead of played.
EMSCRIPTEN_KEEPALIVE void daw_project_commit_export() {
    if (!gBuilding) return;
    gBuilding->sources.assign(gSources, gSources + gSourceCount);
    delete gExportSrc;
    gExportSrc = gBuilding;
    gPrintView.reset();
    gBuilding = nullptr;
}
// The frames the next passes render: [start, end), or the whole song from 0
// when end <= start (the default). daw_export_length() gives end - start.
static int64_t gExportStart = 0, gExportEnd = 0;
EMSCRIPTEN_KEEPALIVE void daw_export_range(double start, double end) {
    gExportStart = int64_t(std::max(0.0, start));
    gExportEnd = int64_t(std::max(0.0, end));
}
static bool exportRanged() { return gExportEnd > gExportStart; }
EMSCRIPTEN_KEEPALIVE double daw_export_length() {
    if (!gExportSrc) return 0.0;
    return exportRanged() ? double(gExportEnd - gExportStart) : double(daw::exportLength(*gExportSrc));
}
EMSCRIPTEN_KEEPALIVE int daw_export_channels(int track) {
    return gExportSrc ? daw::trackChannels(*gExportSrc, track) : 1;
}
// One pass: track -1 is the mix. channels 1 or 2. measure adds loudness and
// true peak (stereo only). rate is the engine's; outRate below it resamples
// the files (daw::Resampler). Returns the channel count, 0 without a snapshot.
EMSCRIPTEN_KEEPALIVE int daw_export_begin(int track, int mode, float masterGain, int channels,
                                          int measure, int rate, int outRate) {
    if (!gExportSrc) return 0;
    const auto m = mode ? daw::StemMode::AsHeard : daw::StemMode::ForMixing;
    gExporter = exportRanged()
        ? std::make_unique<daw::Exporter>(daw::exportView(*gExportSrc, track, m, masterGain), channels, gExportEnd, gExportStart, track < 0)
        : std::make_unique<daw::Exporter>(daw::exportView(*gExportSrc, track, m, masterGain), channels, daw::exportLength(*gExportSrc), 0, track < 0);
    gResampler = outRate > 0 && outRate < rate ? std::make_unique<daw::Resampler>(rate, outRate, gExporter->channels()) : nullptr;
    gFlushed = false;
    gMeter = measure && gExporter->channels() == 2 ? std::make_unique<daw::LoudnessMeter>(gResampler ? outRate : rate) : nullptr;
    gExportStats = {};
    return gExporter->channels();
}
// Frames in a file of `frames` engine frames at outRate.
EMSCRIPTEN_KEEPALIVE double daw_export_out_frames(double frames, int rate, int outRate) {
    return outRate > 0 && outRate < rate ? double(daw::Resampler::outFrames(int64_t(frames), rate, outRate)) : frames;
}
// The pass's position in engine frames: how far the timeline has rendered.
EMSCRIPTEN_KEEPALIVE double daw_export_position() { return gExporter ? double(gExporter->position()) : 0.0; }
// Renders up to `frames` engine frames and writes the file's frames they
// complete as WAV sample data at `out` (frames x channels x 2, 3 or 4 bytes;
// format 0 Int24, 1 Float32, 2 Int16). Returns the file frames written, 0 at
// the end. Resampled, a call's last input brings out the rest of the file.
EMSCRIPTEN_KEEPALIVE int daw_export_render(int frames, int format, float gain, uint8_t* out) {
    if (!gExporter || frames <= 0) return 0;
    gExportL.resize(std::size_t(frames));
    gExportR.resize(std::size_t(frames));
    int n = gExporter->render(gExportL.data(), gExportR.data(), frames, gPrints.frames ? &gPrints : nullptr);
    const int ch = gExporter->channels();
    float* l = gExportL.data();
    float* r = gExportR.data();
    if (gResampler) {
        const int room = gResampler->maxOut(frames) * 2;
        gResL.resize(std::size_t(room));
        gResR.resize(std::size_t(room));
        int got = n ? gResampler->process(l, r, n, gResL.data(), gResR.data(), room) : 0;
        if (!gFlushed && gExporter->position() >= gExporter->length()) {
            got += gResampler->flush(gResL.data() + got, gResR.data() + got, room - got);
            gFlushed = true;
        }
        n = got, l = gResL.data(), r = gResR.data();
    }
    if (gain != 1.0f)
        for (int i = 0; i < n; ++i) l[i] *= gain, r[i] *= gain;
    if (gMeter) gMeter->add(l, r, n);
    const auto fmt = format == 1 ? daw::SampleFormat::Float32 : format == 2 ? daw::SampleFormat::Int16 : daw::SampleFormat::Int24;
    daw::encode(l, r, ch, n, fmt, 1.0f, out, gExportStats);
    return n;
}
EMSCRIPTEN_KEEPALIVE float daw_export_peak() { return gExportStats.peak; }
EMSCRIPTEN_KEEPALIVE double daw_export_overs() { return double(gExportStats.overs); }
// out[0..3]: integrated LUFS, true peak dBTP, loudness range LU, sample peak dBFS.
EMSCRIPTEN_KEEPALIVE void daw_export_loudness(double* out) {
    if (!gMeter) return;
    out[0] = gMeter->integrated();
    out[1] = gMeter->truePeakDb();
    out[2] = gMeter->range();
    out[3] = gMeter->samplePeakDb();
}
// Printed plug-ins (daw::Prints, web/src/arrange/prints.ts). The shell owns
// the buffers: each planar (left, then right), refilled before every render
// or input call with the window that call covers. track -1 is Main.
EMSCRIPTEN_KEEPALIVE void daw_export_print(int track, const float* data) {
    if (track < 0) { gPrints.master = data; return; }
    if (track >= daw::kMaxTracks) return;
    if (gPrints.tracks.size() <= std::size_t(track)) gPrints.tracks.resize(std::size_t(track) + 1, nullptr);
    gPrints.tracks[std::size_t(track)] = data;
}
EMSCRIPTEN_KEEPALIVE void daw_export_print_window(double at, int frames) {
    gPrints.at = int64_t(at);
    gPrints.frames = frames;
}
// The order prints are made in: every track before the tracks it plays or
// sends into. Writes track indices to out (kMaxTracks ints), returns the count.
EMSCRIPTEN_KEEPALIVE int daw_export_order(int* out) {
    if (!gExportSrc) return 0;
    if (!gPrintView) gPrintView = std::make_unique<daw::Snapshot>(daw::exportView(*gExportSrc, -1, daw::StemMode::AsHeard, 1.0f));
    std::copy(gPrintView->order.begin(), gPrintView->order.end(), out);
    return int(gPrintView->order.size());
}
// What a chain gets, for `frames` (<= the print window) from `pos`, planar
// into out (left, then right, `frames` each): track -1 is Main's input.
EMSCRIPTEN_KEEPALIVE void daw_export_input(int track, double pos, int frames, float* out) {
    if (!gExportSrc || frames <= 0) return;
    if (!gPrintView) gPrintView = std::make_unique<daw::Snapshot>(daw::exportView(*gExportSrc, -1, daw::StemMode::AsHeard, 1.0f));
    static daw::RouteBuffers rb;
    daw::printInput(*gPrintView, track, int64_t(pos), out, out + frames, frames, gPrints.frames ? &gPrints : nullptr, rb);
}
EMSCRIPTEN_KEEPALIVE void daw_export_end() {
    gPrints = {};
    gPrintView.reset();
    gExportStart = gExportEnd = 0;
    gExporter.reset();
    gResampler.reset();
    gResL = {};
    gResR = {};
    gMeter.reset();
    gExportL = {};
    gExportR = {};
}
EMSCRIPTEN_KEEPALIVE int daw_wav_header(int channels, int rate, int format, double frames, uint8_t* out) {
    return daw::wavHeader(out, channels, rate,
                          format == 1 ? daw::SampleFormat::Float32 : format == 2 ? daw::SampleFormat::Int16 : daw::SampleFormat::Int24,
                          int64_t(frames));
}

// Plug-in tracks (daw/bridge.h). The bridge worker reads and writes the
// links directly in the shared heap; the main thread turns links on and off.
EMSCRIPTEN_KEEPALIVE daw::BridgeLink* daw_bridge_links() { return gLinks; }
EMSCRIPTEN_KEEPALIVE int daw_bridge_link_size() { return int(sizeof(daw::BridgeLink)); }
EMSCRIPTEN_KEEPALIVE void daw_bridge_set(int k, int on, int horizon) {
    if (k < 0 || k >= daw::kBridgeLinks) return;
    gLinks[k].horizon.store(horizon, std::memory_order_relaxed);
    gLinks[k].on.store(on, std::memory_order_release);
}
EMSCRIPTEN_KEEPALIVE void daw_set_tempo(double bpm, int num, int den) {
    gBpm.store(bpm, std::memory_order_relaxed);
    gSigNum.store(num, std::memory_order_relaxed);
    gSigDen.store(den, std::memory_order_relaxed);
}

// Transport (local, ENG-117).
EMSCRIPTEN_KEEPALIVE void daw_play(double fromFrame) {
    gPlayFrom.store(int64_t(fromFrame), std::memory_order_relaxed);
    gPlayCmd.store(1, std::memory_order_release);
}
EMSCRIPTEN_KEEPALIVE void daw_stop() { gPlayCmd.store(2, std::memory_order_release); }
EMSCRIPTEN_KEEPALIVE void daw_set_loop(int on, double start, double end) {
    gLoopStart.store(int64_t(start), std::memory_order_relaxed);
    gLoopEnd.store(int64_t(end), std::memory_order_relaxed);
    gLoopOn.store(on, std::memory_order_relaxed);
}
EMSCRIPTEN_KEEPALIVE int daw_playing() { return gPlaying.load(std::memory_order_relaxed); }
EMSCRIPTEN_KEEPALIVE double daw_position() {
    return double(gPosition.load(std::memory_order_relaxed));
}
// Peak since the last read, then cleared. Track -1 is the master.
// Main's live loudness into out[0..3]: momentary, short-term and integrated
// LUFS and true peak dBTP (-inf before there is any). reset: integrated and
// true peak start again at the next block.
EMSCRIPTEN_KEEPALIVE void daw_loudness(double* out, int reset) {
    for (int i = 0; i < 4; ++i) out[i] = gLoud[i].load(std::memory_order_relaxed);
    if (reset) {
        gLoudReset.store(1, std::memory_order_relaxed);
        gLoud[2].store(-INFINITY, std::memory_order_relaxed);
        gLoud[3].store(-INFINITY, std::memory_order_relaxed);
    }
}
// Main folded to mono, for me only (a mono check).
EMSCRIPTEN_KEEPALIVE void daw_set_mono(int on) { gMono.store(on ? 1 : 0, std::memory_order_relaxed); }
EMSCRIPTEN_KEEPALIVE float daw_take_peak(int track) {
    const int i = track < 0 ? kMaxTracks : track;
    if (i > kMaxTracks) return 0.0f;
    return gPeaks[i].exchange(0.0f, std::memory_order_relaxed);
}
// Web Audio handles for the recorder (Module.emscriptenGetAudioObject). 0 until started.
EMSCRIPTEN_KEEPALIVE EMSCRIPTEN_WEBAUDIO_T daw_context() { return gContext; }
EMSCRIPTEN_KEEPALIVE EMSCRIPTEN_AUDIO_WORKLET_NODE_T daw_node() { return gNode; }

EMSCRIPTEN_KEEPALIVE uint32_t daw_quanta() { return gQuanta.load(std::memory_order_relaxed); }

}  // extern "C"
