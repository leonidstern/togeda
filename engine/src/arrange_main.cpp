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
#include <limits>
#include <memory>
#include <vector>

#include "daw/bridge.h"
#include "daw/export.h"
#include "daw/player.h"
#include "daw/snapshot_io.h"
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
uint64_t gSourceGen = 0;  // bumped when a source is made or freed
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

// Snapshot hand-over. Main thread reads one (daw_project_load), then stores it in gPending.
// The audio thread swaps it in at a block start and parks the old one in the
// retired ring, which the main thread frees. No allocation on the audio thread.
std::atomic<daw::Snapshot*> gPending{nullptr};
daw::Snapshot* gCurrent = nullptr;  // audio thread only
std::atomic<daw::Snapshot*> gRetired[kRetired];
std::atomic<uint32_t> gRetireW{0};  // audio thread writes
std::atomic<uint32_t> gRetireR{0};  // main thread writes (release), audio thread reads (acquire)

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
bool gLiveSince = false;  // a live drag since the last snapshot played
// Playback declicks its transport and hears live drags; export keeps neither.
const bool gPlayerSetUp = (gPlayer.declick = true, gPlayer.live = &gLive, true);

// Plug-in tracks (daw/bridge.h): shared with the bridge worker.
daw::BridgeLink gLinks[daw::kBridgeLinks];
daw::BridgeStreams gStreams(gLinks);
const bool gStreamsSetUp = (gStreams.smooth = true, gStreams.live = &gLive, true);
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
    uint32_t r = gRetireR.load(std::memory_order_relaxed);  // only this thread writes it
    while (r != w) {
        delete gRetired[r % kRetired].exchange(nullptr);
        ++r;
        // The slot is empty now: hand it back to the audio thread.
        gRetireR.store(r, std::memory_order_release);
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

    // The song it replaces stays until this quantum is made: an edit under the playhead crossfades from it.
    // Its seq is published only after that (freeRetired frees sources older than the playing seq).
    daw::Snapshot* replaced = nullptr;
    uint64_t adopted = 0;
    if (daw::Snapshot* next = gPending.exchange(nullptr, std::memory_order_acq_rel)) {
        replaced = gCurrent;
        if (replaced) gPlayer.swapped(*replaced, *next);
        gCurrent = next;
        adopted = next->seq;
        if (!replaced) gPlayingSeq.store(adopted, std::memory_order_release);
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
                            uint64_t(gTransport.position), gQuanta.load(std::memory_order_relaxed) * uint64_t(kQuantum));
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
    if (replaced) {
        gPlayer.swapped(nullptr);
        const uint32_t w = gRetireW.load(std::memory_order_relaxed);
        if (w - gRetireR.load(std::memory_order_acquire) < kRetired) {  // ring full: leak it rather than free here
            gRetired[w % kRetired].store(replaced, std::memory_order_relaxed);
            gRetireW.store(w + 1, std::memory_order_release);
        }
        gPlayingSeq.store(adopted, std::memory_order_release);  // the old song's last read was this quantum's
    }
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
    if ((gFreeSlots.empty() && gSourceCount >= kMaxSources) || channels < 1) return -1;
    // A whole, positive frame count whose byte size fits size_t (32 bits on
    // Wasm32): otherwise the product wraps and malloc returns a small block.
    if (!(frames >= 1) || frames != std::floor(frames)) return -1;
    const double bytes = frames * double(channels) * double(sizeof(float));
    if (!(bytes <= double(std::numeric_limits<std::size_t>::max()))) return -1;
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
    ++gSourceGen;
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
    ++gSourceGen;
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
    // The page table, then the file's two fade marks (daw::Source::fades), 8-byte aligned.
    const std::size_t words = (pages + 1) / 2 * 2;
    auto* table = static_cast<uint32_t*>(std::calloc(words + 4, sizeof(uint32_t)));
    if (!table) return -1;
    auto* fades = reinterpret_cast<int64_t*>(table + words);
    fades[0] = fades[1] = INT64_MIN;
    int id;
    if (!gFreeSlots.empty()) {
        id = gFreeSlots.back();
        gFreeSlots.pop_back();
    } else {
        id = gSourceCount++;
    }
    gSources[id] = {nullptr, int64_t(frames), std::min(channels, 2), table, gPagePool, fades};
    ++gSourceGen;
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

// The song as the player hears it (ENG-123): the bytes of one snapshot
// (daw/snapshot_io.h) the shell wrote at `data`, played (mode 0) or kept for
// the export passes (mode 1). Playback skips bytes equal to the last ones
// played, unless sources or a live drag changed since. 1 when published,
// 0 when skipped, -1 when the bytes aren't a snapshot.
static std::vector<uint8_t> gLastPlayed;
static uint64_t gLastSourceGen = 0;
EMSCRIPTEN_KEEPALIVE int daw_project_load(const uint8_t* data, int size, int mode) {
    if (!data || size <= 0) return -1;
    freeRetired();
    if (mode == 0 && !gLiveSince && gLastSourceGen == gSourceGen && gLastPlayed.size() == std::size_t(size) &&
        std::memcmp(gLastPlayed.data(), data, std::size_t(size)) == 0)
        return 0;
    auto* s = new daw::Snapshot();
    if (!daw::readSnapshot(data, std::size_t(size), *s)) {
        delete s;
        return -1;
    }
    s->sources.assign(gSources, gSources + gSourceCount);
    if (mode == 1) {
        delete gExportSrc;
        gExportSrc = s;
        gPrintView.reset();
        return 1;
    }
    s->seq = ++gCommitSeq;
    s->streams = &gWarp;
    s->pageFades = true;
    s->prepare();
    // A snapshot the audio thread never picked up can be freed right away.
    delete gPending.exchange(s, std::memory_order_acq_rel);
    gLastPlayed.assign(data, data + size);
    gLastSourceGen = gSourceGen;
    gLiveSince = false;
    return 1;
}

// A fader (what 0), pan (1) or send to return r (2 + r) being dragged on
// track i (-1: the master's fader), heard from the next quantum without a
// new snapshot. The next commit carries the value itself.
EMSCRIPTEN_KEEPALIVE void daw_live_set(int i, int what, float v) {
    gLive.set(i < 0 ? daw::LiveControls::kMaster : i, what, v, gCommitSeq);
    gLiveSince = true;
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
// the end (never while the resampler is only buffering input). Resampled, a
// call's last input brings out the rest of the file.
EMSCRIPTEN_KEEPALIVE int daw_export_render(int frames, int format, float gain, uint8_t* out) {
    if (!gExporter || frames <= 0) return 0;
    gExportL.resize(std::size_t(frames));
    gExportR.resize(std::size_t(frames));
    const int ch = gExporter->channels();
    float* l = gExportL.data();
    float* r = gExportR.data();
    int n = 0;
    for (;;) {
        n = gExporter->render(gExportL.data(), gExportR.data(), frames, gPrints.frames ? &gPrints : nullptr);
        if (!gResampler) break;
        const int room = gResampler->maxOut(frames) * 2;
        gResL.resize(std::size_t(room));
        gResR.resize(std::size_t(room));
        int got = n ? gResampler->process(gExportL.data(), gExportR.data(), n, gResL.data(), gResR.data(), room) : 0;
        if (!gFlushed && gExporter->position() >= gExporter->length()) {
            got += gResampler->flush(gResL.data() + got, gResR.data() + got, room - got);
            gFlushed = true;
        }
        n = got, l = gResL.data(), r = gResR.data();
        // The resampler can hold a small request back while it waits for
        // later input: render on, so 0 only ever means the end of the export.
        // Not with prints: they cover this call's window only, past it a
        // block would play unprinted.
        if (n > 0 || gFlushed || gPrints.frames) break;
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
// Each track's routing level, into out (kMaxTracks ints; returns the track count): 0 when no other
// track feeds it, else 1 + its deepest feeder's. A level's chains don't hear each other, so they print
// side by side (as togeda-render --order for headless bounces).
EMSCRIPTEN_KEEPALIVE int daw_export_levels(int* out) {
    if (!gExportSrc) return 0;
    if (!gPrintView) gPrintView = std::make_unique<daw::Snapshot>(daw::exportView(*gExportSrc, -1, daw::StemMode::AsHeard, 1.0f));
    const int n = int(std::min<std::size_t>(gPrintView->tracks.size(), daw::kMaxTracks));
    std::fill(out, out + n, 0);
    for (int i : gPrintView->order)
        for (int u = 0; u < n; ++u)
            if (i < n && gPrintView->feeds(u, i)) out[i] = std::max(out[i], out[u] + 1);
    return n;
}
// What a chain gets, for `frames` (<= the print window) from `pos`, planar
// into out (left, then right, `frames` each): track -1 is Main's input.
EMSCRIPTEN_KEEPALIVE void daw_export_input(int track, double pos, int frames, float* out) {
    if (!gExportSrc || frames <= 0) return;
    if (!gPrintView) gPrintView = std::make_unique<daw::Snapshot>(daw::exportView(*gExportSrc, -1, daw::StemMode::AsHeard, 1.0f));
    static daw::RouteBuffers rb;
    daw::printInput(*gPrintView, track, int64_t(pos), out, out + frames, frames, gPrints.frames ? &gPrints : nullptr, rb);
}
// An instrument's notes for that chain (Leo 2026-11-28): note on/off in [pos, pos + frames), 8 bytes each
// (frame within the window, status, data1, data2, pad) into out, at most max. Returns how many.
EMSCRIPTEN_KEEPALIVE int daw_export_events(int track, double pos, int frames, daw::NoteEvent* out, int max) {
    if (!gExportSrc || frames <= 0 || track < 0) return 0;
    if (!gPrintView) gPrintView = std::make_unique<daw::Snapshot>(daw::exportView(*gExportSrc, -1, daw::StemMode::AsHeard, 1.0f));
    // Its controllers are chased where a print starts or jumps.
    static std::vector<int64_t> next;
    if (next.size() < std::size_t(track) + 1) next.resize(std::size_t(track) + 1, -1);
    const bool chase = next[std::size_t(track)] != int64_t(pos);
    next[std::size_t(track)] = int64_t(pos) + frames;
    return daw::noteEvents(*gPrintView, track, int64_t(pos), frames, out, max, chase);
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
