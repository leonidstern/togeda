# Audio engine spike

First spike from `engine-media.md`: C++20 engine compiled with Emscripten Wasm Audio Worklets
(`-sAUDIO_WORKLET -sWASM_WORKERS`, SIMD, fixed 768 MB shared heap). No effects.

- Audio thread (`process()` in `engine.cpp`): reads each track's ring, volume (dB), pan (-3 dB
  constant power), mute, solo (solo in place) with a one-quantum ramp, per-track and master peak
  meters, NaN guard and hard clip. Counts late blocks (ENG-21) and adapts the lookahead 512-4096
  frames (ENG-18).
- Render-ahead workers (`workerLoop`): N = clamp(cores / 2, 1, 4) Wasm Workers, tracks assigned
  round-robin. While playing they poll on a 1 ms `Atomics.wait` timeout (ENG-13); while stopped
  they block until the main thread notifies. Play primes every track to 512 frames first (ENG-127).
- Test material: 16 generated 8-second stereo loops (kick, hats, pentatonic plucks); tracks above
  16 reuse them an 8th note later.
- Headroom load: "biquads per track" runs N low-pass biquads per track in the workers on a scratch
  copy (the audio stays dry), standing in for future effects.

## Build and run

From the repo root, with emsdk active:

    emcmake cmake -S engine -B build-wasm -G Ninja -DCMAKE_BUILD_TYPE=Release
    cmake --build build-wasm --target daw_spike
    cp build-wasm/daw_spike.js build-wasm/daw_spike.wasm web/public/spike/
    python3 engine/spike/serve.py 8080   # serves web/public/spike with COOP/COEP
    open http://127.0.0.1:8080/

The page is `web/public/spike/index.html`; staging serves it at `/spike/` (the deploy copies the
build in). `run_bench.js` drives the benchmark in headless Chromium with Playwright:
`node engine/spike/run_bench.js http://127.0.0.1:8080/ full result.json`.

## Benchmark (Run benchmark button, about 3 minutes)

1. Micro: 32-track mix per quantum and one track's render, timed on the main thread.
2. 32 tracks, 45 s. 3. 32 tracks with a busy main thread (30 ms of every 50 ms), 20 s.
4. Track ramp 64, 128, 256 (10 s each, stops at the first late block).
5. Headroom: 32 tracks with 8, 16, 32, 64, 128 biquads per track (8 s each).
6. Play-start latency, 10 starts at random positions.

Measured: late blocks, worker busy %, smallest ring margin, audio-thread time (histogram where the
worklet has `performance.now`, otherwise a Date.now mean estimate), `baseLatency`,
`outputLatency`, `playbackStats` (Chrome), AudioContext clock vs wall clock, shared-memory probe.

## Results so far

Linux container, headless Chromium 153, 4 vCPUs, 2 workers, 44.1 kHz (not a reference machine):
32 tracks 0 late blocks; 256 tracks clean; audio thread about 15-50 us per 2.9 ms quantum; base
latency 10 ms + output 32 ms; play start about 48 ms; headroom 8-16 biquads per track before
late blocks, which here come from the shared VM starving workers, not from DSP cost.
