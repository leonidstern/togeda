// Browser entry for the arrangement view: daw::Player on a Wasm Audio
// Worklet thread. The TypeScript bridge (web/src/arrange/engine.ts) builds a
// Snapshot from the Loro doc on the main thread and publishes it here; the
// audio thread picks it up at the next block (ENG-110, ENG-111). Transport,
// loop and solo arrive as local commands, never through the model (ENG-117).
//
// MVP simplifications, to revisit with the render-ahead workers of the spike
// (ENG-17): clips render on the audio thread itself, and sources live whole
// in the Wasm heap as planar float at 48 kHz.
#include <emscripten/em_macros.h>
#include <emscripten/webaudio.h>

#include <atomic>
#include <cstdlib>
#include <cstring>

#include "daw/player.h"
#include "input_ring.h"

namespace {

constexpr int kQuantum = 128;
constexpr int kMaxTracks = 256;
constexpr int kMaxSources = 4096;
constexpr int kRetired = 16;

alignas(16) uint8_t gWorkletStack[64 * 1024];
EMSCRIPTEN_WEBAUDIO_T gContext = 0;
EMSCRIPTEN_AUDIO_WORKLET_NODE_T gNode = 0;

daw::Source gSources[kMaxSources];  // written on the main thread only
int gSourceCount = 0;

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

void freeRetired() {
    const uint32_t w = gRetireW.load(std::memory_order_acquire);
    while (gRetireR != w) {
        delete gRetired[gRetireR % kRetired].exchange(nullptr);
        ++gRetireR;
    }
}

bool process(int numInputs, const AudioSampleFrame* inputs, int numOutputs,
             AudioSampleFrame* outputs, int, const AudioParamFrame*, void*) {
    if (numOutputs < 1 || outputs[0].numberOfChannels < 2) return true;

    if (daw::Snapshot* next = gPending.exchange(nullptr, std::memory_order_acq_rel)) {
        const uint32_t w = gRetireW.load(std::memory_order_relaxed);
        if (gCurrent && w - gRetireR < kRetired) {  // ring full: leak it rather than free here
            gRetired[w % kRetired].store(gCurrent, std::memory_order_relaxed);
            gRetireW.store(w + 1, std::memory_order_release);
        }
        gCurrent = next;
    }
    switch (gPlayCmd.exchange(0, std::memory_order_acq_rel)) {
        case 1:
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
    gPlayer.process(s, gTransport, out, out + kQuantum, kQuantum, peaks, master);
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

void onProcessorCreated(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void*) {
    if (!ok) return;
    int outChannels[1] = {2};
    // One input: web/src/media/recorder.ts connects the microphone to it.
    EmscriptenAudioWorkletNodeCreateOptions opts = {
        .numberOfInputs = 1, .numberOfOutputs = 1, .outputChannelCounts = outChannels};
    gNode = emscripten_create_wasm_audio_worklet_node(ctx, "daw-arrange", &opts, &process, nullptr);
    emscripten_audio_node_connect(gNode, ctx, 0, 0);
}

void onWorkletThreadReady(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void*) {
    if (!ok) return;
    WebAudioWorkletProcessorCreateOptions opts = {.name = "daw-arrange"};
    emscripten_create_wasm_audio_worklet_processor_async(ctx, &opts, &onProcessorCreated,
                                                         nullptr);
}

}  // namespace

extern "C" {

// Call from a user gesture (click or key), since browsers start audio only then.
EMSCRIPTEN_KEEPALIVE void daw_start() {
    if (gContext) {
        emscripten_resume_audio_context_sync(gContext);
        return;
    }
    EmscriptenWebAudioCreateAttributes attrs = {.latencyHint = "interactive",
                                                 .sampleRate = 48000};
    gContext = emscripten_create_audio_context(&attrs);
    emscripten_start_wasm_audio_worklet_thread_async(gContext, gWorkletStack,
                                                     sizeof(gWorkletStack),
                                                     &onWorkletThreadReady, nullptr);
    emscripten_resume_audio_context_sync(gContext);
}

// Sources: the shell allocates one per decoded file and writes planar float
// samples at daw_source_data(id). Returns -1 when out of slots or memory.
EMSCRIPTEN_KEEPALIVE int daw_source_new(double frames, int channels) {
    if (gSourceCount >= kMaxSources || frames <= 0 || channels < 1) return -1;
    auto* data = static_cast<float*>(std::malloc(std::size_t(frames) * std::size_t(channels) * sizeof(float)));
    if (!data) return -1;
    gSources[gSourceCount] = {data, int64_t(frames), channels};
    return gSourceCount++;
}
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
EMSCRIPTEN_KEEPALIVE void daw_project_track(int i, float gain, float pan, int mute, int solo) {
    if (!gBuilding || i < 0 || i >= int(gBuilding->tracks.size())) return;
    gBuilding->tracks[std::size_t(i)] = {gain, pan, mute != 0, solo != 0};
}
EMSCRIPTEN_KEEPALIVE void daw_project_clip(int track, double start, double length, int source,
                                           double offset, int channel, float gain, int fadeIn,
                                           int fadeOut, int inShape, int outShape, double order) {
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
    c.inShape = inShape ? daw::FadeShape::EqualPower : daw::FadeShape::Linear;
    c.outShape = outShape ? daw::FadeShape::EqualPower : daw::FadeShape::Linear;
    c.order = int64_t(order);
    gBuilding->clips.push_back(c);
}
EMSCRIPTEN_KEEPALIVE void daw_project_commit() {
    if (!gBuilding) return;
    gBuilding->sources.assign(gSources, gSources + gSourceCount);
    gBuilding->prepare();
    // A snapshot the audio thread never picked up can be freed right away.
    delete gPending.exchange(gBuilding, std::memory_order_acq_rel);
    gBuilding = nullptr;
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
