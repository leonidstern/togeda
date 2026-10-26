// Browser entry: runs the mixer on a Wasm Audio Worklet thread.
// Staging smoke test only: two sine tracks through the MVP mixer, so we can
// hear that cross-origin isolation, SharedArrayBuffer and the worklet work.
// The engine prototype replaces this with the real transport and graph.
#include <emscripten/em_macros.h>
#include <emscripten/webaudio.h>

#include <atomic>
#include <cmath>

#include "daw/mixer.h"
#include "input_ring.h"

namespace {

constexpr int kQuantum = 128;  // Web Audio render quantum
constexpr int kTracks = 2;

alignas(16) uint8_t gWorkletStack[16 * 1024];
EMSCRIPTEN_WEBAUDIO_T gContext = 0;
EMSCRIPTEN_AUDIO_WORKLET_NODE_T gNode = 0;
// Fixed for the smoke test. The real engine runs at the device rate (ENG-87).
constexpr float kSampleRate = 48000.0f;

daw::Mixer gMixer(kTracks);
std::atomic<float> gGain[kTracks] = {0.2f, 0.2f};
float gPhase[kTracks] = {0.0f, 0.0f};
const float kFreq[kTracks] = {220.0f, 330.0f};
std::atomic<uint32_t> gQuanta{0};  // blocks rendered, for the smoke test

bool process(int numInputs, const AudioSampleFrame* inputs, int numOutputs,
             AudioSampleFrame* outputs, int, const AudioParamFrame*, void*) {
    if (numOutputs < 1 || outputs[0].numberOfChannels < 2) return true;
    const uint64_t frame = uint64_t(gQuanta.load(std::memory_order_relaxed)) * kQuantum;
    if (numInputs > 0)  // recording input, ENG-74
        daw::gInput.capture(inputs[0].data, inputs[0].numberOfChannels, kQuantum, frame);

    float tone[kTracks][kQuantum];
    const float* trackIn[kTracks];
    for (int t = 0; t < kTracks; ++t) {
        gMixer.track(t).gain = gGain[t].load(std::memory_order_relaxed);
        gMixer.track(t).pan = t == 0 ? -0.5f : 0.5f;
        const float step = 6.28318531f * kFreq[t] / kSampleRate;
        for (int i = 0; i < kQuantum; ++i) {
            tone[t][i] = std::sin(gPhase[t]);
            gPhase[t] += step;
            if (gPhase[t] > 6.28318531f) gPhase[t] -= 6.28318531f;
        }
        trackIn[t] = tone[t];
    }
    float* out = outputs[0].data;  // planar: channel c at out + c * kQuantum
    float* outs[2] = {out, out + kQuantum};
    // Calibration sweeps replace the mix while they play (ENG-77).
    if (!daw::gTestSignal.render(outs, 2, kQuantum, frame))
        gMixer.process(trackIn, out, out + kQuantum, kQuantum);
    gQuanta.fetch_add(1, std::memory_order_relaxed);
    return true;
}

void onProcessorCreated(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void*) {
    if (!ok) return;
    int outChannels[1] = {2};
    // One input: the shell connects the microphone to it for recording.
    EmscriptenAudioWorkletNodeCreateOptions opts = {
        .numberOfInputs = 1, .numberOfOutputs = 1, .outputChannelCounts = outChannels};
    gNode =
        emscripten_create_wasm_audio_worklet_node(ctx, "daw-engine", &opts, &process, nullptr);
    emscripten_audio_node_connect(gNode, ctx, 0, 0);
}

void onWorkletThreadReady(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void*) {
    if (!ok) return;
    WebAudioWorkletProcessorCreateOptions opts = {.name = "daw-engine"};
    emscripten_create_wasm_audio_worklet_processor_async(ctx, &opts, &onProcessorCreated,
                                                         nullptr);
}

}  // namespace

extern "C" {

// Call from a user gesture (click), since browsers start audio only then.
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

EMSCRIPTEN_KEEPALIVE void daw_set_gain(int track, float gain) {
    if (track >= 0 && track < kTracks) gGain[track].store(gain, std::memory_order_relaxed);
}

// Web Audio handles for the shell (Module.emscriptenGetAudioObject), so it
// can connect the microphone to the engine node. 0 until started.
EMSCRIPTEN_KEEPALIVE EMSCRIPTEN_WEBAUDIO_T daw_context() { return gContext; }
EMSCRIPTEN_KEEPALIVE EMSCRIPTEN_AUDIO_WORKLET_NODE_T daw_node() { return gNode; }

// Render quanta since start; grows by about 375 per second at 48 kHz.
EMSCRIPTEN_KEEPALIVE uint32_t daw_quanta() { return gQuanta.load(std::memory_order_relaxed); }

}  // extern "C"
