// Browser audio engine spike: Wasm Audio Worklet mixer fed by render-ahead Wasm Workers.
// Audio thread: reads per-track rings, volume/pan/mute/solo with ramps, meters, master clip.
// Workers: render each track's looping clip into its ring up to the lookahead.
// No effects. "load" adds N biquads per track in the workers only, to measure headroom.

#include <emscripten.h>
#include <emscripten/em_js.h>
#include <emscripten/webaudio.h>
#include <emscripten/wasm_worker.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>

namespace {

constexpr int kQ = 128;
constexpr int kMaxTracks = 256;
constexpr int kRingFrames = 8192;
constexpr uint32_t kRingMask = kRingFrames - 1;
constexpr int kMaxWorkers = 8;
constexpr int kNumSources = 16;
constexpr int kMaxBiquads = 128;
constexpr int kPrimeFrames = 512;
constexpr int kHistBins = 1000;  // 10 us bins, 0..10 ms

enum : int { kStopped = 0, kPriming = 1, kPlaying = 2 };

struct Biquad {
  float z1[2], z2[2];
};

struct alignas(64) Track {
  // control, written by main thread
  std::atomic<float> volDb{-20.f};
  std::atomic<float> pan{0.f};
  std::atomic<int> mute{0};
  std::atomic<int> solo{0};
  // ring: worker writes w, audio thread writes r
  alignas(64) std::atomic<uint32_t> w{0};
  alignas(64) std::atomic<uint32_t> r{0};
  std::atomic<uint32_t> seenGen{0};  // gen this ring was reset for (worker)
  // worker state
  int64_t renderHead = 0;
  int source = 0;
  int64_t offset = 0;
  Biquad bq[kMaxBiquads];
  float sink = 0;
  // audio thread state
  float gL = 0, gR = 0;
  // meters / stats
  std::atomic<float> peak{0};
  std::atomic<uint32_t> late{0};
  float ring[kRingFrames * 2];
};

struct Source {
  float* data = nullptr;  // interleaved stereo
  int64_t frames = 0;
};

Track g_tracks[kMaxTracks];
Source g_sources[kNumSources];
struct { float b0, b1, b2, a1, a2; } g_bq;

void makeBiquad(int sr) {  // RBJ low-pass, 16 kHz, Q 0.707
  double w = 2 * M_PI * 16000.0 / sr, c = std::cos(w), al = std::sin(w) / (2 * 0.7071), a0 = 1 + al;
  g_bq = {(float)((1 - c) / 2 / a0), (float)((1 - c) / a0), (float)((1 - c) / 2 / a0), (float)(-2 * c / a0), (float)((1 - al) / a0)};
}

// global control
std::atomic<int> g_reqState{kStopped};    // main -> audio
std::atomic<uint32_t> g_reqGen{0};        // main -> audio
std::atomic<int64_t> g_reqStart{0};       // transport start frame
std::atomic<int> g_reqTracks{32};
std::atomic<int> g_state{kStopped};       // audio -> all
std::atomic<uint32_t> g_activeGen{0};     // audio -> workers
std::atomic<int> g_activeTracks{32};
std::atomic<int64_t> g_activeStart{0};
std::atomic<uint32_t> g_wake{0};          // futex word for workers
std::atomic<int> g_lookahead{2048};
std::atomic<int> g_biquads{0};
std::atomic<int> g_fixedLookahead{0};     // 0 = adaptive

// stats
std::atomic<uint32_t> g_lateBlocks{0};
std::atomic<uint32_t> g_quanta{0};
std::atomic<int64_t> g_transportFrame{0};
std::atomic<double> g_startCtxTime{0};    // context time of first played quantum
std::atomic<uint32_t> g_startCount{0};
std::atomic<int> g_minMargin{1 << 30};    // min ring fill seen by audio thread (frames)
std::atomic<float> g_masterPeak{0};
std::atomic<uint32_t> g_hist[kHistBins + 1];
std::atomic<int> g_clockOk{-1};           // -1 unknown, 0 no clock in worklet, 1 yes
std::atomic<uint32_t> g_clipped{0};
std::atomic<double> g_dateSumMs{0};
std::atomic<uint32_t> g_dateCount{0};
std::atomic<uint32_t> g_dateSpikes{0};  // quanta that took at least 1 ms (Date.now delta >= 2)

int g_numWorkers = 1;
std::atomic<double> g_workerBusyMs[kMaxWorkers];
std::atomic<uint32_t> g_workerLoops[kMaxWorkers];
int g_sampleRate = 48000;
EMSCRIPTEN_WEBAUDIO_T g_ctx = 0;
uint32_t g_lastLateQuantum = 0;

uint8_t g_audioStack[64 * 1024] __attribute__((aligned(16)));

inline float dbToLin(float db) { return db <= -96.f ? 0.f : std::pow(10.f, db * 0.05f); }

// ---------- test material ----------

uint32_t hash32(uint32_t x) {
  x ^= x >> 16; x *= 0x7feb352d; x ^= x >> 15; x *= 0x846ca68b; x ^= x >> 16;
  return x;
}

void makeSources(int sr) {
  // 4 bars of 4/4 at 120 BPM = 8 s; A minor pentatonic plucks, plus kick and hat sources.
  const int64_t frames = (int64_t)sr * 8;
  const double beat = sr * 0.5;
  const double scale[] = {0, 3, 5, 7, 10};
  for (int s = 0; s < kNumSources; ++s) {
    Source& src = g_sources[s];
    src.frames = frames;
    src.data = new float[frames * 2]();
    float* d = src.data;
    if (s == 0) {  // kick on every beat
      for (int b = 0; b < 16; ++b) {
        int64_t st = (int64_t)(b * beat);
        double ph = 0;
        for (int64_t i = 0; i < sr / 4 && st + i < frames; ++i) {
          double t = (double)i / sr;
          double f = 45 + 120 * std::exp(-t * 30);
          ph += 2 * M_PI * f / sr;
          float v = (float)(0.9 * std::sin(ph) * std::exp(-t * 9));
          d[(st + i) * 2] += v; d[(st + i) * 2 + 1] += v;
        }
      }
      continue;
    }
    if (s == 1) {  // hats on 8ths
      uint32_t n = 1;
      for (int b = 0; b < 32; ++b) {
        int64_t st = (int64_t)(b * beat / 2);
        float amp = (b & 1) ? 0.15f : 0.3f;
        float prev = 0;
        for (int64_t i = 0; i < sr / 20 && st + i < frames; ++i) {
          n = hash32(n + (uint32_t)i);
          float w = (float)(n & 0xffff) / 32768.f - 1.f;
          float hp = w - prev; prev = w;
          float v = amp * hp * std::exp(-(float)i / sr * 60.f);
          d[(st + i) * 2] += v * 0.8f; d[(st + i) * 2 + 1] += v;
        }
      }
      continue;
    }
    int octave = 2 + (s % 3);
    for (int step = 0; step < 32; ++step) {  // 8th notes
      uint32_t h = hash32(s * 977 + step * 131);
      if ((h & 3) == 0) continue;  // rests
      double semi = scale[(h >> 4) % 5] + 12 * ((h >> 8) % 2);
      double f = 55.0 * std::pow(2.0, octave - 1 + semi / 12.0);
      int64_t st = (int64_t)(step * beat / 2);
      int64_t len = (int64_t)(beat * 0.9);
      double det = 1.0 + 0.002 * ((s % 5) - 2);
      for (int64_t i = 0; i < len && st + i < frames; ++i) {
        double t = (double)i / sr;
        double env = std::exp(-t * (3.0 + s % 4)) * std::min(1.0, t * 400);
        double l = std::sin(2 * M_PI * f * t) + 0.3 * std::sin(4 * M_PI * f * t);
        double r = std::sin(2 * M_PI * f * det * t) + 0.3 * std::sin(4 * M_PI * f * det * t);
        d[(st + i) * 2] += (float)(0.35 * env * l);
        d[(st + i) * 2 + 1] += (float)(0.35 * env * r);
      }
    }
  }
}

// ---------- worker side ----------

void renderBlock(Track& t, float* out, int nb) {
  const Source& src = g_sources[t.source];
  int64_t pos = (t.renderHead + t.offset) % src.frames;
  for (int i = 0; i < kQ; ++i) {
    out[i * 2] = src.data[pos * 2];
    out[i * 2 + 1] = src.data[pos * 2 + 1];
    if (++pos == src.frames) pos = 0;
  }
  // headroom load: n cascaded low-pass biquads on a scratch copy (stands in for future effects;
  // the audio itself stays dry). The tiny offset keeps the filter state out of denormals.
  if (nb > 0) {
    float tmp[kQ * 2];
    for (int i = 0; i < kQ * 2; ++i) tmp[i] = out[i] + 1e-15f;
    for (int k = 0; k < nb; ++k) {
      Biquad& q = t.bq[k];
      for (int c = 0; c < 2; ++c) {
        float z1 = q.z1[c], z2 = q.z2[c];
        for (int i = 0; i < kQ; ++i) {
          float x = tmp[i * 2 + c];
          float y = g_bq.b0 * x + z1;
          z1 = g_bq.b1 * x - g_bq.a1 * y + z2;
          z2 = g_bq.b2 * x - g_bq.a2 * y;
          tmp[i * 2 + c] = y;
        }
        q.z1[c] = z1; q.z2[c] = z2;
      }
    }
    t.sink = tmp[kQ * 2 - 1];
  }
  t.renderHead += kQ;
}

// Returns true if anything was rendered.
bool topUp(Track& t, int target, int nb) {
  bool did = false;
  uint32_t w = t.w.load(std::memory_order_relaxed);
  for (;;) {
    uint32_t r = t.r.load(std::memory_order_acquire);
    int fill = (int)(w - r);
    if (fill >= target || fill + kQ > kRingFrames) break;
    float* dst = &t.ring[(w & kRingMask) * 2];  // kRingFrames is a multiple of kQ: no wrap inside a block
    renderBlock(t, dst, nb);
    w += kQ;
    t.w.store(w, std::memory_order_release);
    did = true;
  }
  return did;
}

void workerLoop(int idx) {
  uint32_t seen = 0;
  double windowStart = emscripten_performance_now();
  double busy = 0;
  for (;;) {
    int st = g_state.load(std::memory_order_acquire);
    uint32_t wake = g_wake.load(std::memory_order_acquire);
    if (st == kStopped) {
      // main notifies after play; the timeout only covers a play that raced the wait
      emscripten_atomic_wait_u32((void*)&g_wake, wake, 50000000);
      continue;
    }
    double t0 = emscripten_performance_now();
    uint32_t gen = g_activeGen.load(std::memory_order_acquire);
    int n = g_activeTracks.load(std::memory_order_relaxed);
    int la = g_lookahead.load(std::memory_order_relaxed);
    int nb = g_biquads.load(std::memory_order_relaxed);
    if (gen != seen) {
      // audio thread stopped reading old-gen rings before publishing gen; safe to reset
      int64_t start = g_activeStart.load();
      for (int i = idx; i < n; i += g_numWorkers) {
        Track& t = g_tracks[i];
        t.w.store(t.r.load(std::memory_order_acquire), std::memory_order_relaxed);
        t.renderHead = start;
        for (auto& q : t.bq) q = Biquad{};
        t.seenGen.store(gen, std::memory_order_release);
      }
      seen = gen;
    }
    // first pass: every track to the prime size, then to the lookahead
    for (int i = idx; i < n; i += g_numWorkers) topUp(g_tracks[i], kPrimeFrames < la ? kPrimeFrames : la, nb);
    for (int i = idx; i < n; i += g_numWorkers) topUp(g_tracks[i], la, nb);
    double t1 = emscripten_performance_now();
    busy += t1 - t0;
    if (t1 - windowStart >= 1000) {
      g_workerBusyMs[idx].store(busy / (t1 - windowStart) * 1000.0);
      busy = 0;
      windowStart = t1;
    }
    g_workerLoops[idx].fetch_add(1, std::memory_order_relaxed);
    emscripten_atomic_wait_u32((void*)&g_wake, wake, 1000000);  // 1 ms poll while playing
  }
}

void workerEntry(int idx) { workerLoop(idx); }

// ---------- audio thread ----------

EM_JS(double, wl_now, (), {
  return (typeof performance !== 'undefined' && performance.now) ? performance.now() : -1;
});

// Fallback where the worklet has no performance.now (Chrome): Date.now() has 1 ms steps, but the
// mean of (end - start) over many quanta is still an unbiased estimate of the mean process time.
EM_JS(double, wl_date, (), { return Date.now(); });

EM_JS(double, wl_ctx_time, (), { return currentTime; });

// Mixes n tracks' next quantum from their rings into L/R. Shared by the worklet and the bench.
void mixQuantum(Track* tracks, int n, uint32_t gen, float* L, float* R, bool live) {
  bool anySolo = false;
  for (int i = 0; i < n; ++i) anySolo |= tracks[i].solo.load(std::memory_order_relaxed) != 0;
  for (int i = 0; i < kQ; ++i) L[i] = R[i] = 0;
  int minMargin = 1 << 30;
  for (int ti = 0; ti < n; ++ti) {
    Track& t = tracks[ti];
    uint32_t r = t.r.load(std::memory_order_relaxed);
    uint32_t w = t.w.load(std::memory_order_acquire);
    bool ready = t.seenGen.load(std::memory_order_acquire) == gen && (int)(w - r) >= kQ;
    if (!ready) {
      if (live) {
        t.late.fetch_add(1, std::memory_order_relaxed);
        g_lateBlocks.fetch_add(1, std::memory_order_relaxed);
      }
      t.gL = t.gR = 0;  // fade back in from silence next time
      continue;
    }
    int margin = (int)(w - r) - kQ;
    if (margin < minMargin) minMargin = margin;
    bool solo = t.solo.load(std::memory_order_relaxed);
    bool mute = t.mute.load(std::memory_order_relaxed);
    bool audible = anySolo ? solo : !mute;
    float g = audible ? dbToLin(t.volDb.load(std::memory_order_relaxed)) : 0.f;
    float p = t.pan.load(std::memory_order_relaxed);
    float th = (p + 1.f) * (float)M_PI * 0.25f;  // -3 dB constant power
    float tL = g * std::cos(th) * (float)M_SQRT2, tR = g * std::sin(th) * (float)M_SQRT2;
    float dL = (tL - t.gL) / kQ, dR = (tR - t.gR) / kQ;
    float gl = t.gL, gr = t.gR, pk = 0;
    const float* src = &t.ring[(r & kRingMask) * 2];
    for (int i = 0; i < kQ; ++i) {
      gl += dL; gr += dR;
      float a = src[i * 2] * gl, b = src[i * 2 + 1] * gr;
      L[i] += a; R[i] += b;
      float m = std::fabs(a) > std::fabs(b) ? std::fabs(a) : std::fabs(b);
      pk = m > pk ? m : pk;
    }
    t.gL = tL; t.gR = tR;
    if (live) {
      float old = t.peak.load(std::memory_order_relaxed);
      if (pk > old) t.peak.store(pk, std::memory_order_relaxed);
    }
    t.r.store(r + kQ, std::memory_order_release);
  }
  if (live && minMargin < g_minMargin.load(std::memory_order_relaxed)) g_minMargin.store(minMargin, std::memory_order_relaxed);
}

bool process(int, const AudioSampleFrame*, int numOutputs, AudioSampleFrame* outputs, int, const AudioParamFrame*, void*) {
  double t0 = wl_now();
  double d0 = t0 < 0 ? wl_date() : 0;
  uint32_t q = g_quanta.fetch_add(1, std::memory_order_relaxed);
  float* L = outputs[0].data;
  float* R = outputs[0].data + outputs[0].samplesPerChannel;

  // transport requests
  uint32_t reqGen = g_reqGen.load(std::memory_order_acquire);
  int req = g_reqState.load(std::memory_order_acquire);
  int st = g_state.load(std::memory_order_relaxed);
  if (req == kStopped && st != kStopped) {
    g_state.store(kStopped, std::memory_order_release);
    st = kStopped;
  } else if (req != kStopped && reqGen != g_activeGen.load(std::memory_order_relaxed)) {
    g_activeTracks.store(g_reqTracks.load());
    g_activeStart.store(g_reqStart.load());
    g_activeGen.store(reqGen, std::memory_order_release);  // from here on old rings are not read
    g_state.store(kPriming, std::memory_order_release);
    g_wake.fetch_add(1, std::memory_order_release);
    st = kPriming;
  }
  uint32_t gen = g_activeGen.load(std::memory_order_relaxed);
  int n = g_activeTracks.load(std::memory_order_relaxed);

  if (st == kPriming) {
    bool all = true;
    for (int i = 0; i < n && all; ++i) {
      Track& t = g_tracks[i];
      all = t.seenGen.load(std::memory_order_acquire) == gen &&
            (int)(t.w.load(std::memory_order_acquire) - t.r.load(std::memory_order_relaxed)) >= kPrimeFrames;
    }
    if (all) {
      g_state.store(kPlaying, std::memory_order_release);
      g_startCtxTime.store(wl_ctx_time());
      g_startCount.fetch_add(1);
      g_transportFrame.store(g_activeStart.load());
      g_lastLateQuantum = q;
      st = kPlaying;
    }
  }

  if (st == kPlaying) {
    uint32_t before = g_lateBlocks.load(std::memory_order_relaxed);
    mixQuantum(g_tracks, n, gen, L, R, true);
    float pk = 0;
    for (int i = 0; i < kQ; ++i) {  // output safety: NaN to 0, hard clip
      float a = L[i], b = R[i];
      if (!(a == a)) a = 0;
      if (!(b == b)) b = 0;
      float m = std::fabs(a) > std::fabs(b) ? std::fabs(a) : std::fabs(b);
      if (m > 1.f) g_clipped.fetch_add(1, std::memory_order_relaxed);
      L[i] = a > 1.f ? 1.f : (a < -1.f ? -1.f : a);
      R[i] = b > 1.f ? 1.f : (b < -1.f ? -1.f : b);
      pk = m > pk ? m : pk;
    }
    if (pk > g_masterPeak.load(std::memory_order_relaxed)) g_masterPeak.store(pk, std::memory_order_relaxed);
    g_transportFrame.fetch_add(kQ, std::memory_order_relaxed);
    // adaptive lookahead (ENG-18): up a step after a late block, down after 60 s clean
    if (!g_fixedLookahead.load(std::memory_order_relaxed)) {
      int la = g_lookahead.load(std::memory_order_relaxed);
      if (g_lateBlocks.load(std::memory_order_relaxed) != before) {
        if (la < 4096) g_lookahead.store(la * 2, std::memory_order_relaxed);
        g_lastLateQuantum = q;
      } else if ((q - g_lastLateQuantum) * (uint64_t)kQ > (uint64_t)g_sampleRate * 60 && la > 512) {
        g_lookahead.store(la / 2, std::memory_order_relaxed);
        g_lastLateQuantum = q;
      }
    }
  } else {
    std::memset(L, 0, kQ * sizeof(float));
    std::memset(R, 0, kQ * sizeof(float));
  }
  for (int o = 1; o < numOutputs; ++o) std::memset(outputs[o].data, 0, outputs[o].numberOfChannels * kQ * sizeof(float));

  if (t0 >= 0) {
    double us = (wl_now() - t0) * 1000.0;
    int bin = (int)(us / 10.0);
    if (bin > kHistBins) bin = kHistBins;
    if (bin < 0) bin = 0;
    g_hist[bin].fetch_add(1, std::memory_order_relaxed);
    g_clockOk.store(1, std::memory_order_relaxed);
  } else {
    double dms = wl_date() - d0;
    g_dateSumMs.store(g_dateSumMs.load(std::memory_order_relaxed) + dms, std::memory_order_relaxed);
    g_dateCount.fetch_add(1, std::memory_order_relaxed);
    if (dms >= 2) g_dateSpikes.fetch_add(1, std::memory_order_relaxed);
    g_clockOk.store(0, std::memory_order_relaxed);
  }
  return true;
}

EM_JS(void, js_publish_ctx, (EMSCRIPTEN_WEBAUDIO_T ctx), { Module.audioCtx = emscriptenGetAudioObject(ctx); });

EM_JS(int, js_ctx_rate, (), { return Module.audioCtx.sampleRate; });

EM_JS(void, js_engine_ready, (EMSCRIPTEN_WEBAUDIO_T ctx, int ok), {
  if (Module.onEngineReady) Module.onEngineReady(ok);
});

EM_JS(void, js_connect_node, (EMSCRIPTEN_WEBAUDIO_T node, EMSCRIPTEN_WEBAUDIO_T ctx), {
  var n = emscriptenGetAudioObject(node);
  var c = emscriptenGetAudioObject(ctx);
  n.connect(c.destination);
  Module.workletNode = n;
});

void processorCreated(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void*) {
  if (!ok) { js_engine_ready(ctx, 0); return; }
  int outCh[1] = {2};
  EmscriptenAudioWorkletNodeCreateOptions opts = {.numberOfInputs = 0, .numberOfOutputs = 1, .outputChannelCounts = outCh};
  EMSCRIPTEN_WEBAUDIO_T node = emscripten_create_wasm_audio_worklet_node(ctx, "mixer", &opts, &process, nullptr);
  js_connect_node(node, ctx);
  js_engine_ready(ctx, 1);
}

void workletStarted(EMSCRIPTEN_WEBAUDIO_T ctx, bool ok, void*) {
  if (!ok) { js_engine_ready(ctx, 0); return; }
  WebAudioWorkletProcessorCreateOptions opts = {.name = "mixer"};
  emscripten_create_wasm_audio_worklet_processor_async(ctx, &opts, &processorCreated, nullptr);
}

// bench state for the worker-run mix benchmark
Track g_benchTracks[32];

}  // namespace

extern "C" {

EMSCRIPTEN_KEEPALIVE int engine_init(int workers, int sampleRate) {
  EmscriptenWebAudioCreateAttributes attrs = {.latencyHint = "interactive", .sampleRate = (uint32_t)sampleRate};
  g_ctx = emscripten_create_audio_context(&attrs);
  js_publish_ctx(g_ctx);
  g_sampleRate = js_ctx_rate();
  makeSources(g_sampleRate);
  makeBiquad(g_sampleRate);
  for (int i = 0; i < kMaxTracks; ++i) {
    Track& t = g_tracks[i];
    t.source = i % kNumSources;
    t.offset = (int64_t)(i / kNumSources) * (g_sampleRate / 4);  // later copies an 8th note late
    t.pan.store(i % kNumSources < 2 ? 0.f : -0.8f + 1.6f * ((i * 7) % 16) / 15.f);
    t.volDb.store(i % kNumSources < 2 ? -14.f : -20.f);
  }
  g_numWorkers = workers < 1 ? 1 : (workers > kMaxWorkers ? kMaxWorkers : workers);
  for (int i = 0; i < g_numWorkers; ++i) {
    emscripten_wasm_worker_t w = emscripten_malloc_wasm_worker(256 * 1024);
    emscripten_wasm_worker_post_function_vi(w, &workerEntry, i);
  }
  emscripten_start_wasm_audio_worklet_thread_async(g_ctx, g_audioStack, sizeof(g_audioStack), &workletStarted, nullptr);
  return g_sampleRate;
}

EMSCRIPTEN_KEEPALIVE void engine_play(int tracks, double startFrame) {
  if (tracks > kMaxTracks) tracks = kMaxTracks;
  g_reqTracks.store(tracks);
  g_reqStart.store((int64_t)startFrame);
  g_reqState.store(kPlaying, std::memory_order_release);
  g_reqGen.fetch_add(1, std::memory_order_release);
}

EMSCRIPTEN_KEEPALIVE void engine_stop() {
  g_reqState.store(kStopped, std::memory_order_release);
  g_wake.fetch_add(1);
  emscripten_atomic_notify((void*)&g_wake, EMSCRIPTEN_NOTIFY_ALL_WAITERS);
}

// Workers block while stopped; the audio thread never notifies (ENG-13), so main nudges after play.
EMSCRIPTEN_KEEPALIVE void engine_nudge() {
  g_wake.fetch_add(1);
  emscripten_atomic_notify((void*)&g_wake, EMSCRIPTEN_NOTIFY_ALL_WAITERS);
}

EMSCRIPTEN_KEEPALIVE void engine_set_vol(int t, float db) { g_tracks[t].volDb.store(db); }
EMSCRIPTEN_KEEPALIVE void engine_set_pan(int t, float p) { g_tracks[t].pan.store(p); }
EMSCRIPTEN_KEEPALIVE void engine_set_mute(int t, int m) { g_tracks[t].mute.store(m); }
EMSCRIPTEN_KEEPALIVE void engine_set_solo(int t, int s) { g_tracks[t].solo.store(s); }
EMSCRIPTEN_KEEPALIVE float engine_get_vol(int t) { return g_tracks[t].volDb.load(); }
EMSCRIPTEN_KEEPALIVE float engine_get_pan(int t) { return g_tracks[t].pan.load(); }
EMSCRIPTEN_KEEPALIVE void engine_set_biquads(int n) { g_biquads.store(n < 0 ? 0 : (n > kMaxBiquads ? kMaxBiquads : n)); }
EMSCRIPTEN_KEEPALIVE void engine_set_lookahead(int frames, int fixed) { g_lookahead.store(frames); g_fixedLookahead.store(fixed); }

EMSCRIPTEN_KEEPALIVE float engine_take_peak(int t) { return g_tracks[t].peak.exchange(0.f); }
EMSCRIPTEN_KEEPALIVE float engine_take_master_peak() { return g_masterPeak.exchange(0.f); }
EMSCRIPTEN_KEEPALIVE int engine_state() { return g_state.load(); }
EMSCRIPTEN_KEEPALIVE double engine_late_blocks() { return g_lateBlocks.load(); }
EMSCRIPTEN_KEEPALIVE double engine_quanta() { return g_quanta.load(); }
EMSCRIPTEN_KEEPALIVE double engine_transport_frame() { return (double)g_transportFrame.load(); }
EMSCRIPTEN_KEEPALIVE double engine_start_ctx_time() { return g_startCtxTime.load(); }
EMSCRIPTEN_KEEPALIVE double engine_start_count() { return g_startCount.load(); }
EMSCRIPTEN_KEEPALIVE int engine_lookahead() { return g_lookahead.load(); }
EMSCRIPTEN_KEEPALIVE int engine_take_min_margin() { return g_minMargin.exchange(1 << 30); }
EMSCRIPTEN_KEEPALIVE int engine_clock_ok() { return g_clockOk.load(); }
EMSCRIPTEN_KEEPALIVE double engine_clipped() { return g_clipped.load(); }
EMSCRIPTEN_KEEPALIVE int engine_workers() { return g_numWorkers; }
EMSCRIPTEN_KEEPALIVE double engine_worker_busy(int i) { return g_workerBusyMs[i].load(); }  // ms busy per second
EMSCRIPTEN_KEEPALIVE double engine_worker_loops(int i) { return g_workerLoops[i].load(); }

// Copies the audio-thread time histogram (10 us bins) into out[kHistBins+1] and clears it.
EMSCRIPTEN_KEEPALIVE void engine_take_hist(uint32_t* out) {
  for (int i = 0; i <= kHistBins; ++i) out[i] = g_hist[i].exchange(0);
}
// Mean audio-thread us per quantum from the Date.now fallback since the last call; spikes in *spikes.
EMSCRIPTEN_KEEPALIVE double engine_take_date_mean_us(uint32_t* spikes) {
  double sum = g_dateSumMs.exchange(0);
  uint32_t n = g_dateCount.exchange(0);
  *spikes = g_dateSpikes.exchange(0);
  return n ? sum * 1000.0 / n : -1;
}
EMSCRIPTEN_KEEPALIVE int engine_hist_bins() { return kHistBins + 1; }

// Times the audio-thread mix for 32 tracks on the calling thread (a worker or main): us per quantum.
EMSCRIPTEN_KEEPALIVE double engine_bench_mix(int iters) {
  static float L[kQ], R[kQ];
  for (int i = 0; i < 32; ++i) {
    Track& t = g_benchTracks[i];
    t.source = i % kNumSources;
    for (int k = 0; k < kRingFrames * 2; ++k) t.ring[k] = 0.01f * (float)((k * 31 + i) % 97);
    t.seenGen.store(0);
    t.pan.store(-0.5f + i / 32.f);
  }
  double t0 = emscripten_performance_now();
  for (int it = 0; it < iters; ++it) {
    for (int i = 0; i < 32; ++i) g_benchTracks[i].w.store(g_benchTracks[i].r.load() + kQ * 4);
    mixQuantum(g_benchTracks, 32, 0, L, R, false);
  }
  return (emscripten_performance_now() - t0) * 1000.0 / iters;
}

// Times one track's worker render (clip read + n biquads): us per 128-frame block.
EMSCRIPTEN_KEEPALIVE double engine_bench_render(int iters, int nb) {
  static float out[kQ * 2];
  Track& t = g_benchTracks[0];
  double t0 = emscripten_performance_now();
  for (int it = 0; it < iters; ++it) renderBlock(t, out, nb);
  return (emscripten_performance_now() - t0) * 1000.0 / iters;
}

}  // extern "C"

int main() { return 0; }
