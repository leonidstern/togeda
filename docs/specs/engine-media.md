# Audio engine and media spec

Version 0.2, 2026-10-26 (revised after critique-engine-media.md). Scope: everything that makes, moves or draws sound and pixels in C++/Wasm. Sibling specs: product-ux.md (`PUX-n`, what users see and do), collab-data.md (`CD-n`, Loro model, sync, blob storage, backend). IDs are stable: new requirements take new numbers (ENG-117 onward) inside the section they belong to.

**Roadmap change 2026-10-26.** The product is now jam-first (brief update of 10:31, awaiting Leo's confirmation; treated as the working plan). In-browser recording and MIDI (piano roll, synth, drum sampler) move to the second release. The new `jams.md` (IDs `JAM-n`) adds jam upload, jam-to-song tools and the exporter plug-in to the first release. Sections here are not rewritten; only requirements that contradicted `jams.md` were adjusted, with their IDs unchanged: the headings of sections 7, 8 and 15 (now R2, except ENG-119), ENG-62 (R1 release check) and Q14 (answered by JAM-32).

**MVP mixer, Leo 2026-10-26 11:23 ("dont need our effects for now"):** no built-in effects in the first MVP. The mixer is volume, pan, mute, solo and meters only. EQ, compressor, reverb and delay (and the device panel and presets) move to a later release; tracks sent by the exporter plug-in arrive already processed by the desktop DAW. The R32 performance bar is therefore measured without effects for the MVP.


## Summary

One C++20 code base builds three ways: `engine.wasm` (realtime AudioWorklet, render-ahead Wasm Workers and offline export, one shared memory), `media.wasm` (decode, encode, overviews, hashing, in dedicated workers) and a native build (tests, server-side rendering, the v2 connector). The worklet thread does only the cheap, latency-critical part: reading pre-rendered tracks, faders, mute/solo, master chain, meters, recording input and up to 4 monitored tracks. Wasm Workers render each track's clips and devices 11-85 ms ahead. Edits to an ahead track take effect at the render head, so an edit is heard after one lookahead; fader moves are instant. Decoded audio lives in an evictable OPFS cache; originals and recordings live in a separate area the engine never evicts. Engine memory is allocated once (768 MB); the whole tab stays under 2 GB for the 32-track benchmark. A C++ renderer linked with Skia (the CanvasKit build) draws the arrangement, piano roll, mixer and meters on WebGL2 at 60 fps. The engine never touches Loro; a TypeScript bridge turns Loro changes into compact diffs, and local-only state (solo, arm, transport) comes on a separate command channel. Pass mark is the brief's: 32 tracks with built-in effects, no dropouts, on a 2020-era laptop, in Chrome, Edge, Safari and Firefox.

"(verify)" marks a fact taken from a source not re-checked in this pass. Everything to measure first is listed under First spike.

## 1. Targets and test reference

- **ENG-1. Reference machines.** (A) 2020 Windows laptop, Intel Core i5-10210U (4 cores, 8 threads), 8 GB RAM, Windows 11. (B) 2020 MacBook Air M1, 8 GB RAM. Machine A is the floor. Windows browser pairs are tested on A, macOS pairs on B. Release perf checks on A run twice: on mains, and on battery (balanced power plan) after a 10-minute warm-up. Both must pass.
  - Test: every perf result records machine, power state and browser.
- **ENG-2. Browsers.** Current and previous major version of Chrome, Edge, Firefox and Safari on macOS and Windows (Safari macOS only): 7 browser/OS pairs.
  - Test: the release checklist runs R32 (ENG-62) in all 7 pairs.
- **ENG-3. Sample rates.** Playback runs at the device rate the AudioContext reports (PUX-155). 44.1 and 48 kHz are in budget. Other rates play but have no performance target. Exports render at the export rate (ENG-87), so device rate never changes an export.
  - Test: R32 plays without dropouts at 44.1 and 48 kHz.
- **ENG-4. Cross-origin isolation.** The engine refuses to start unless `crossOriginIsolated` is true and reports `ENG_NOT_ISOLATED` to the shell.
  - Test: serving without COOP/COEP yields `ENG_NOT_ISOLATED`, not a crash.
- **ENG-5. Wasm features.** Requires Wasm SIMD128, threads (shared memory, atomics) and bulk memory; checked at start.
  - Test: feature-detect test passes in all supported browsers and fails cleanly with a stubbed missing feature.

Browser gaps: the one sourced table is product-ux section 16. Engine fallbacks for its rows: no Web MIDI (Safari) → computer keyboard only; no `setSinkId` (Firefox, Safari) → system output; no usable `outputLatency` → calibration or 20 ms estimate (ENG-76); no WebGPU → WebGL2. Rows to add to that table (from the critique's MDN check, verify): WebCodecs `AudioDecoder` (Chrome 94, Firefox 130, Safari 26); WebGL2 in OffscreenCanvas (Safari 17+); `getOutputTimestamp` (all four); `latencyHint` ignored by Firefox; shared read-only OPFS sync handles (Chrome 121+ only); `COEP: credentialless` (not Safari).

## 2. Module layout

- **ENG-6. Libraries.** Each has its own CMake target and no upward dependencies:
  - `core`: lock-free queues, memory pools, time types, tempo map, ring-buffer logging. No platform code.
  - `dsp`: filters, oscillators, FFT, resamplers, smoothing.
  - `devices`: synth, drum sampler, EQ, compressor, reverb, delay, limiter, metronome.
  - `graph`: track chains, mixer, PDC, render-ahead scheduler, transport, offline render.
  - `media`: decoders, encoders, peak overviews, page cache, ZIP writer, SHA-256, Signalsmith Stretch wrapper (R2), onset/tempo analysis (R2).
  - `model`: `EngineProject` structs, diff applier, engine snapshot loader.
  - `render`: renderer (Skia), view model, hit testing.
  - `platform/web`, `platform/native`: threads, audio I/O, file access.
  - Test: a CMake check fails the build if `dsp` or `core` include anything from `graph`, `media`, `render` or `platform`.
- **ENG-7. Build outputs.**
  - `engine.wasm`: core, dsp, devices, graph, model, page-cache reader, Stretch wrapper (R2, it runs in render-ahead workers). Offline export runs here too (ENG-86). Built with `-sAUDIO_WORKLET -sWASM_WORKERS`, SIMD, shared memory.
  - `media.wasm`: decoders, encoders, overviews, SHA-256 (CD-76), ZIP writer, onset/tempo analysis (R2). Dedicated workers.
  - `render.wasm`: render and Skia. Own module and heap.
  - Native: all libraries plus the `dawrender` CLI and test runner.
  - Test: CI produces all four; ENG-8 runs on each.
- **ENG-8. Download size.** Brotli: `engine.wasm` ≤ 1.5 MB, `media.wasm` ≤ 1.5 MB, `render.wasm` ≤ 4 MB (Skia is the bulk; verify). `media.wasm` loads on first import, recording or export.
  - Test: CI fails if a limit is exceeded.
- **ENG-9. Third-party code.** MIT, BSD, zlib, Apache-2.0, or public-domain-style (MIT-0, CC0, Unlicense; Q1). Planned: Signalsmith Stretch (MIT, v1.1.0), libopus and libogg (BSD), libFLAC (BSD), dr_wav/dr_flac/dr_mp3 (MIT-0 or public domain), r8brain-free-src (MIT, verify), pffft (BSD-like, verify), Skia (BSD-3), doctest (MIT).
  - Test: a licence scanner in CI fails on GPL, LGPL, AGPL or unknown licences.

## 3. Threads and shared memory

All threads below share `engine.wasm` memory except media workers and the renderer.

1. **Main thread (TypeScript shell).** UI, Loro (CD-6), networking, Web MIDI handler (ENG-37). No audio, no DSP.
2. **Audio thread (Wasm Audio Worklet).** One `process()` per 128-frame quantum.
3. **Render-ahead workers, N of them (ENG-11).** Render ahead tracks; run export jobs at lower priority (ENG-86).
4. **Control worker.** Applies model diffs and local commands, allocates, frees, rebuilds graphs.
5. **I/O worker.** Owns every OPFS sync handle and fills the page cache (ENG-122).
6. **Recorder worker.** Writes takes to disk and nothing else (ENG-74).
7. **Media workers (`media.wasm`), at most 2.** Decode, encode, overviews, hashing, ZIP.
8. **Renderer worker.** OffscreenCanvas (ENG-102).

- **ENG-10. Audio thread rules.** The audio thread never allocates, frees, locks a mutex, calls `Atomics.notify` or `Atomics.wait`, calls into JS, or does I/O.
  - Test: native build aborts on `malloc`/`free`/`pthread_mutex_lock` from the audio thread; a 10-minute fuzzed edit session passes with zero aborts.
- **ENG-11. Worker count.** N = clamp(floor(`navigator.hardwareConcurrency` / 2), 1, 4); the spike may tune it. Reason: on machine A the other threads above plus browser GPU/compositor threads share 4 real cores, and hyperthreads share the SIMD units. Safari caps the reported value (WebKit bug 233381, verify).
  - Test: unit test of the formula; machine A (8 logical) gives N = 4.
- **ENG-12. Queues.** All cross-thread traffic uses single-producer single-consumer lock-free rings in shared memory: commands (control → audio, 4096 slots of 64 bytes), events (audio → control, 4096 slots), MIDI input (main → audio, ENG-37), meters (audio → renderer, latest value plus sequence counter), per-track audio rings (worker → audio).
  - Test: native TSan run of a 1-hour random producer/consumer stress test: no races, no lost messages.
- **ENG-13. Waking workers.** While the transport runs, render-ahead workers wake on a 1 ms `Atomics.wait` timeout and top up their rings; nothing on the audio thread wakes them. When stopped, they block until the control worker calls `Atomics.notify`. Reason: `notify` may take a lock inside the browser (verify per engine).
  - Test: stopped, total worker CPU < 1% of one core. Playing, polling costs ≤ 2% of a core per worker (spike measures).
- **ENG-14. Ownership hand-off.** Large structures (clip lists, note arrays, device graphs) are built by the control worker and published by atomic pointer swap. The old copy returns on the events queue and the control worker frees it.
  - Test: replacing a 10,000-note clip during playback causes no audio-thread spike above 20% of the quantum.
- **ENG-15. AudioContext setup.** One AudioContext per tab, `latencyHint: "interactive"` (Firefox ignores it; verify), device default rate, started on the first user gesture. Output selection via `setSinkId` where supported. The engine reports the actual `baseLatency` and `outputLatency`, never the hint.
  - Test: in each browser the context reaches `running` after one click and reports rate and latencies.
- **ENG-16. Background tabs.** Audio keeps playing in a hidden tab; the renderer stops drawing.
  - Test: hide the tab 5 minutes during R32 playback: zero late blocks, renderer frame count does not advance.

## 4. Render-ahead and the graph

- **ENG-17. Ahead and live tracks.**
  - Ahead: clips and inserts render in workers into a per-track stereo ring of up to 8192 frames.
  - Live: record-armed with monitoring on, or an armed MIDI track receiving input. Live tracks render on the audio thread. At most 4 live tracks; arming a 5th live track is refused with `ENG_LIVE_LIMIT` and the track stays ahead and unmonitored.
  - The audio thread always does: reading ahead rings, volume, pan, mute, solo, metering, PDC alignment, master chain, output.
  - Test: a debug overlay lists each track's mode; a 5th monitored arm returns `ENG_LIVE_LIMIT`.
- **ENG-118. Switching mode.** Ahead → live: the worker stops filling the ring and hands the track's device and voice state to the audio thread (ENG-14). The audio thread plays out what is already in the ring (at most one lookahead), then continues from that exact state on the live chain. No splice, so no click; live input is heard from that point. Live → ahead happens only at the next transport stop or seek.
  - Test: arm with monitoring a synth track holding a pad chord into a reverb during playback: no click above −60 dBFS in the residual; input is heard ≤ lookahead + 10 ms after the arm command.
- **ENG-18. Lookahead.** Default 2048 frames (43 ms at 48 kHz), adapting between 512 and 4096 frames (11-85 ms): up one step after any late block, down one step after 60 s with none.
  - Test: inject a 30 ms stall into one worker: lookahead rises, no gap in a loopback recording.
- **ENG-19. Fader-type changes are instant.** Volume, pan, mute, solo and master changes act on the audio thread with a 5 ms (volume, pan) or 3 ms (mute, solo) ramp.
  - Test: a mute is audible within one quantum plus the ramp in the native harness.
- **ENG-20. Edits on ahead tracks take effect at the render head.** Device parameters, device add/remove, clip and note edits are applied by the worker at the position it is about to render. Already-rendered audio is never discarded or re-rendered (device state such as delay lines, reverb tanks and voices cannot be rolled back). An edit is heard after the current lookahead. Seek, loop wrap and transport start re-render from scratch as usual. Parameter changes are smoothed over 10 ms.
  - Test: a filter cutoff change during playback is audible ≤ current lookahead + 10 ms after the command, with no click above −60 dBFS.
- **ENG-21. Late blocks.** If an ahead ring is empty when needed, the audio thread outputs silence for that track for that quantum, crossfades out and in over 32 frames, counts a late block and raises lookahead (ENG-18).
  - Test: the counter reaches the shell; it stays 0 for 30 minutes of R32 per ENG-65.
- **ENG-22. Worker scheduling.** Tracks go to workers by measured cost (1 s moving average), rebalanced at most once per second.
  - Test: with 4 workers and R32, the busiest worker's load is within 1.5× of the mean.
- **ENG-23. Graph shape (R1).** Audio/MIDI tracks → master. No buses, sends or sidechain.
  - Test: the graph builder rejects any other routing.
- **ENG-24. Sends (R2).** Up to 4 return tracks (PUX-228). One send level per return per track, pre- or post-fader. Returns render on the audio thread after all ahead tracks are summed.
  - Test: a send to a delay return null-tests against an offline reference within −100 dBFS.

## 5. Transport, tempo and timing

- **ENG-25. Time units.** Musical time in ticks at 960 PPQ (int64); audio time in frames (int64) at the running rate; source offsets in source frames.
  - Test: ticks → frames → ticks round-trips with no drift over 10,000 bars.
- **ENG-26. Tempo.** R1: one tempo (20-999 BPM) and one time signature (PUX-72). A tempo change during playback applies at playhead + current lookahead on every track and the click at the same frame. Later, not scheduled (PUX Q4, CD-12): tempo map with step and linear-ramp points and time-signature changes; frames computed per segment from its start, never by accumulating per block.
  - Test (R1): a remote tempo change during R32 playback gives zero late blocks and one common switch frame for all tracks and the click. Test (tempo map, when scheduled): with 100 random tempo points, the frame of bar 500 matches a 128-bit reference within 1 frame.
- **ENG-27. Transport.** Play, stop, seek, loop on/off, record. Play starts at a quantum boundary with a sample-accurate start position. Stop sends note-off to all voices and ramps out over 5 ms.
  - Test: start → stop → start 1,000 times in a fuzz test leaves no stuck notes.
- **ENG-127. Play start (PUX-213).** On play, workers render the first 512 frames of every ahead track at top priority; the audio thread starts at the first quantum after every track has them, then lookahead fills to its normal size in the background. Command to first sample at the output ≤ 100 ms on machine A in Chrome with R32, including output latency.
  - Test: loopback rig, keydown to first sound, 100 starts at random positions in R32: p95 ≤ 100 ms; zero late blocks in the first 2 s.
- **ENG-28. Playhead clock.** The audio thread publishes (context frame, transport frame, tempo) each quantum. The renderer maps it to wall time with `AudioContext.getOutputTimestamp()` so the playhead matches what is heard.
  - Test: on a 60 Hz display the playhead jitters ≤ 1 px at 100 px per beat.
- **ENG-29. Metronome.** Accented downbeat, level, optional 1 or 2 bar count-in. Never in exports.
  - Test: an export with the click on contains no click.
- **ENG-30. Clip launching (R2).** Launch quantize: none, 1/16, 1/4, 1, 2, 4 or 8 bars. A launched clip starts sample-accurately on the next boundary.
  - Test: a launched loop's first sample lands on the bar frame in the native harness.

## 6. Clip playback and looping

- **ENG-31. Audio clips.** Timeline start (ticks), length, source hash, source channel (all, or one channel index for files with more than 2 channels, CD-11 `ch`), source offset (source frames), gain (−inf to +24 dB), fade-in and fade-out (0 to clip length, linear or equal-power), loop on/off with loop start and end in source frames.
  - Test: unit tests render each property against a reference.
- **ENG-32. Unwarped audio (R1).** Audio plays at original speed. Clip starts are in ticks, so a tempo change moves them in seconds: a clip at 10 s moves to 13.3 s at 120 → 90 BPM, and stems with staggered starts drift apart. The engine exposes `frame_at_tick` and `tick_at_frame` so the shell can instead keep clips in place in seconds; which behaviour ships is product-ux's call (PUX-72, open as PUX Q23; default until then: clips keep their bar position).
  - Test: changing tempo 120 → 90 keeps a clip's audio identical; only its start frame moves by the tempo ratio.
- **ENG-33. Declicking.** Every clip edge, split and loop wrap gets a 4 ms equal-power fade unless a longer fade is set.
  - Test: splitting a 1 kHz sine at random points never leaves an edge above −60 dBFS in a high-pass residual.
- **ENG-34. Overlaps.** Where clips overlap on one track, the clip with the later creation time `ct`, then the larger clip ID, plays (CD-28). The bridge passes this order; no automatic crossfade.
  - Test: two overlapping clips render only the higher-order one in the overlap, on every client.
- **ENG-35. MIDI clips.** Notes: start tick, length, pitch 0-127, velocity 1-127. Plus pitch bend, CC 1 and CC 64. Looped clips repeat notes; a note crossing the loop end gets a note-off there.
  - Test: a 1-bar loop played 100 times yields exactly 100× its notes and no overlapping same-pitch voices.
- **ENG-36. Sample-rate conversion.** Sources at another rate are converted once into the decode cache (ENG-52), never in real time.
  - Test: a 44.1 kHz file in a 48 kHz context matches an r8brain offline reference within −100 dBFS.

## 7. MIDI input and the built-in synth (R2, moved from R1 on 2026-10-26)

- **ENG-37. MIDI input.** Web MIDI exists only on the window, so the `onmidimessage` handler copies each message and its timestamp straight into the shared MIDI ring (no `postMessage`, no allocation). Computer-keyboard notes use the same ring. The audio thread maps timestamps to frames with `getOutputTimestamp` and plays each event at its timestamp + 3 ms, so offsets are always positive and jitter becomes fixed delay. An event arriving later than that (main thread busy) plays at the next quantum. Recording places notes by timestamp, so recorded timing survives a busy main thread.
  - Test: hardware loopback, 16ths at 120 BPM: recorded notes within ±2 ms of played time at the 99th percentile (PUX-115), also with the main thread blocked for 100 ms; with an idle main thread, note-to-sound jitter ≤ 1 ms at the 99th percentile.
- **ENG-38. Synth.** One polyphonic subtractive synth:
  - 2 oscillators (saw, square with pulse width, triangle, sine), coarse ±24 semitones, fine ±100 cents, level; plus noise and a sub-oscillator one octave down.
  - polyBLEP band-limiting; aliasing below −80 dB for a 4 kHz saw at 48 kHz.
  - One zero-delay-feedback state-variable filter: low-, high-, band-pass; 12 or 24 dB/oct; 20 Hz-20 kHz; resonance to self-oscillation; key tracking 0-100%.
  - 2 ADSRs (amp, filter), 1 LFO (5 shapes, free or synced; pitch, cutoff, pulse width, amp).
  - 16 voices; oldest-released-first stealing with a 2 ms fade. Mono and legato with glide 0-2 s. Velocity to amp and cutoff.
  - Test: spectrum of each waveform; filter response at 10 settings within ±0.5 dB of the analog prototype; envelope times within 1%.
- **ENG-39. Presets.** Plain parameter maps (paramId → value in the parameter's own unit: dB, Hz, ms, %, as stored in CD-10 `params`) stored in the model. Parameter IDs are stable strings per device `typeVersion` (CD-10). Lists are product-ux's (PUX-116).
  - Test: loading any preset and reading it back is lossless.

## 8. Drum sampler (R2, moved from R1 on 2026-10-26)

- **ENG-40. Pads.** 16 pads on MIDI notes 36-51. Each: sample (hash), gain, pan, tune ±24 semitones and ±100 cents, start/end, amp ADSR, one-shot or gate, reverse, choke group 0-4.
  - Test: a closed hat cuts an open hat in the same choke group within 5 ms.
- **ENG-41. Voices and memory.** 32 voices per instance. Samples load fully, decoded at the running rate. Limits: 30 s per pad, 64 MB per instance, and the project's sampler pool (ENG-68); over a limit the load is refused with `ENG_SAMPLER_FULL`.
  - Test: a 31 s sample is refused; 16 × 30 s stereo at 48 kHz (184 MB) is refused; 16 × 5 s is accepted.
- **ENG-42. Interpolation.** 4-point cubic Hermite when pitched; untransposed playback copies samples.
  - Test: an untransposed pad renders bit-exact to the source.
- **ENG-43. Default kit.** One kit; samples need a redistribution licence (Q4).
  - Test: a licence file per sample is present in the build.

## 9. Built-in effects

- **ENG-44. Smoothing and bypass.** Every continuous parameter smooths over 10 ms; bypass crossfades over 10 ms. Every device reports latency in frames (0 unless noted).
  - Test: sweeping any parameter full range in 50 ms leaves no click above −60 dBFS against a slowly swept reference.
- **ENG-45. Denormals and NaN.** Devices avoid denormal CPU spikes (flush or threshold). A NaN/Inf output resets that device and logs an event.
  - Test: 60 s of silence then a NaN-producing setting: CPU stays ≤ 1.2× steady state, device recovers within one quantum.
- **ENG-46. EQ.** 7 filters (PUX-122): low cut (12/24/48 dB/oct), low shelf, 3 bells, high shelf, high cut (12/24/48). Gain ±24 dB, Q 0.1-18, 20 Hz-20 kHz. Minimum-phase, zero latency, pre-warped biquads. Post-EQ spectrum (2048-point FFT, 30 Hz) goes to the renderer only while the EQ panel is open.
  - Test: response at 50 random settings within ±0.5 dB of the analog prototype below 0.45 × sample rate.
- **ENG-47. Compressor.** Threshold −60 to 0 dB, ratio 1:1 to ∞:1, attack 0.1-100 ms, release 10-2000 ms, knee 0-12 dB, makeup −12 to +24 dB, auto-makeup, dry/wet. Peak or RMS, stereo-linked. Lookahead 0/1/5 ms, reported for PDC. Gain reduction goes to the renderer. No external sidechain in R1.
  - Test: static curve at 4:1 / −20 dB within 0.2 dB of theory; attack to 63% within 10%.
- **ENG-48. Reverb.** 8-line feedback delay network with input diffusion. Pre-delay 0-200 ms, size, decay 0.2-20 s, high and low damping, width 0-100%, dry/wet. Modulation uses a fixed seed (deterministic).
  - Test: RT60 within 15% of the decay setting at 1 kHz; two renders are bit-identical.
- **ENG-49. Delay.** Stereo, 1 ms-4 s free or synced (1/64 to 4 bars, dotted, triplet), feedback 0-100% with soft saturation, ping-pong, high and low cut in the loop, dry/wet. Synced time follows tempo with a 50 ms glide.
  - Test: a 1/4-note delay at 120 BPM puts the echo at 24,000 frames (48 kHz) ±1.
- **ENG-50. Master limiter (not in the MVP; with the effects release, off by default).** True-peak (4× oversampled detection), last on master, ceiling default −1 dBTP, can be turned off. 1.5 ms lookahead, reported for PDC.
  - Test: a +6 dBFS sweep comes out with true peaks ≤ ceiling + 0.1 dB.
- **ENG-51. Inserts.** Up to 8 devices per track and on master.
  - Test: adding a 9th is refused with an error code.

## 10. Media: storage, import, decode

- **ENG-52. OPFS areas.** Four folders per browser profile:
  - `originals/<hash>`: imported files as uploaded and recorded takes as FLAC. The engine never evicts them; collab-data removes one only after the server confirms the hash (CD-77, CD-79).
  - `recordings/`: takes in progress (ENG-74). Deleted only after the FLAC in `originals/` is verified (ENG-80).
  - `cache/`: decoded PCM keyed by (hash, rate; plus channel for sources with more than 2 channels, stored one mono file per channel), Opus proxies (ENG-128), peaks, freezes. Re-derivable. Evicted least-recently-used, skipping open projects, when a write fails for quota or usage passes 80% of `navigator.storage.estimate()`.
  - `exports/`: export output until downloaded (ENG-125).
  - Decoded format: int16 only if the source is ≤ 16-bit and no rate conversion happened; float32 otherwise. Interleaved, 64 KB pages.
  - Test: record a take offline, fill the quota with other projects' caches, reconnect: the take uploads intact and cache entries were evicted instead. A warm cache plays without re-decoding; deleting `cache/` triggers re-decode from `originals/` or the blob server.
- **ENG-122. One I/O owner.** Firefox and Safari lock a file per sync access handle, and shared read-only handles exist only in Chrome 121+ (verify). So the I/O worker opens every OPFS sync handle and serves all reads and writes through shared memory: page-cache fill, writes of imported originals and FLAC takes to `originals/`, decode writes, overview input, sample-level reads (ENG-60), export reads and writes. Only exception: the recorder worker owns its own file in `recordings/`. Across tabs (two projects sharing a hash), the I/O worker holds a Web Lock `opfs:<path>` per open handle; a tab that finds the lock taken reads with async `getFile()` and waits for the lock before writing.
  - Test: in Firefox and Safari, play a project while exporting it, with a second tab open on another project that uses one of the same files: no errors, zero page misses.
- **ENG-53. Page cache.** Fixed 256 MB in `engine.wasm` memory. The I/O worker fills it from `cache/`, 2 s ahead of the playhead per active clip.
  - Test: R32 (24 four-minute stereo audio tracks) plays with zero page misses at the playhead; a miss counter reaches the shell.
- **ENG-128. Proxy playback (CD-84).** On cold open a clip may play from its Opus proxy (`opus-v1`, 160 kbps, decoded into `cache/` at the running rate) until its original is decoded. The engine switches to the original at the next loop pass, clip boundary, seek or transport start, sample-aligned (Opus pre-skip removed), with a 10 ms crossfade if the switch falls mid-clip. Export never reads proxies (ENG-86); ENG-91 applies only once every original is loaded.
  - Test: open the reference project on a throttled link: playback starts on proxies; when originals arrive, the switch leaves no click above −60 dBFS and no timing shift above 1 frame against the original.
- **ENG-54. Formats (R1).** WAV (PCM 8/16/24/32-bit, float 32/64, WAVE_FORMAT_EXTENSIBLE, RF64), AIFF/AIFC (uncompressed), MP3, FLAC, Ogg Opus (PUX-80, same list as the server probe in CD-79). Ogg Vorbis only if a permissive decoder passes review and PUX-80 and CD-79 add it in the same change. M4A/AAC: not in R1 (Q2). Mono and stereo are kept; more channels import as separate mono clips.
  - Test: a 60-file corpus decodes within −120 dBFS (lossless) or −90 dBFS (lossy, against the library's reference output).
- **ENG-55. BWF placement.** The engine reports each WAV's `bext` time reference in frames. Default (PUX-80): place at the recorded time. If the earliest reference in one drop is 1 hour or more (Pro Tools style 01:00:00:00 starts), the whole drop is placed relative to its earliest file instead, at the drop position.
  - Test: a file with reference 96,000 at 48 kHz lands 2.0 s from project start; 4 stems at 01:00:00:00 + 0/2/4/8 s land at the drop position + 0/2/4/8 s.
- **ENG-56. Import speed.** On machine A, a 4-minute 320 kbps MP3 decodes, converts and caches in ≤ 2 s; a 4-minute 24-bit WAV in ≤ 1 s. At most 2 files decode in parallel.
  - Test: timed in CI on the reference runner; manual check on machine A.
- **ENG-57. Limits.** One file up to 2,000,000,000 bytes (decimal 2 GB, not GiB) or 3 hours (PUX-84, CD-78). Larger files are refused before decode.
  - Test: a 2.1 GB WAV is refused before decode starts.
- **ENG-58. MIDI file import (engine-ready; ships only if PUX Q21 says yes).** Standard MIDI Files type 0 and 1: notes, velocities, track names. Tempo map ignored.
  - Test: a type 1 file with 8 tracks becomes 8 MIDI clips with matching note counts.

## 11. Waveform overviews

- **ENG-59. Peak levels.** Per source file, per channel min/max peaks at 64, 512, 4096 and 32768 source frames per peak (source rate, so server and clients at any device rate build identical peaks), int8 pairs. About 0.8 MB for 4 minutes stereo at 48 kHz. Cached in `cache/` by hash, never in the CRDT; the server builds the same format (CD-81).
  - Test: build ≤ 300 ms for a 4-minute file on machine A; cached load ≤ 20 ms.
- **ENG-60. Zoomed-in drawing.** Below 64 frames per pixel the renderer reads PCM from the page cache.
  - Test: zoom to sample level on a cached clip draws samples within one frame.
- **ENG-61. Live waveform while recording.** Peaks for a recording clip build incrementally and reach the renderer at 30 Hz.
  - Test: during a 1-minute take the drawn waveform trails the input by ≤ 100 ms.

## 12. CPU budget

- **ENG-62. R32 benchmark.** In the repo: 32 tracks at 120 BPM, 4 minutes. 24 stereo audio tracks (continuous clips); 6 synth tracks averaging 8 sounding voices; 2 drum sampler tracks. Every track: EQ + compressor. 8 tracks add a delay, 4 a reverb. Master: EQ, compressor, limiter. This is the brief's "32 tracks with built-in effects". R1 ships no synth or sampler, so the R1 release check runs R32-A: R32 with its 8 instrument tracks replaced by stereo audio tracks; full R32 is the R2 check.
  - Test: loads in Wasm and native builds; the profiler reports 32 tracks and 87 device instances.
- **ENG-63. Device cost limits** (stereo, 128 frames, machine A, Chrome): EQ ≤ 8 µs, compressor ≤ 6 µs, delay ≤ 6 µs, reverb ≤ 40 µs, limiter ≤ 10 µs, synth voice ≤ 4 µs, sampler voice ≤ 1.5 µs, audio clip read ≤ 3 µs.
  - Test: CI micro-benchmarks (native and Wasm in headless Chrome) on the fixed runner. Runner limit = machine A limit × (runner R32 DSP time ÷ machine A R32 DSP time); the ratio is re-measured in the weekly machine A run (ENG-100). Fail above limit + 20%.
- **ENG-64. Totals.** R32 DSP sums to about 1.0 ms per 2.67 ms quantum at 48 kHz (the ENG-63 limits added up), spread over workers. Audio thread average ≤ 30% of the quantum (0.8 ms), 99.9th percentile ≤ 60%. Each worker ≤ 50% of a core. Measured: in the native build on machine A always; in a browser only where the worklet has a high-resolution clock (`performance` is not defined for worklets; verify per browser). Elsewhere the browser is judged by ENG-65 and ENG-66.
  - Test: native and (where measurable) browser percentiles on machine A meet the limits.
- **ENG-65. No dropouts.** R32 plays 30 minutes with zero late blocks and no gaps on a loopback recording while the user scrolls and zooms, in all 7 pairs, on mains and on battery (ENG-1).
  - Test: scripted release check; an offline detector checks the loopback capture for gaps.
- **ENG-66. Load and overload.** Engine load = the highest busy fraction among render-ahead workers (timed with `performance.now()`) and the audio thread where measurable. `ENG_OVERLOAD` fires, naming the 3 costliest tracks, when load stays above 80% for 2 s, when the worst ring margin stays below 25% of lookahead for 2 s, or on any late block. The engine never drops tracks. Where Chrome exposes `AudioContext.playbackStats` (experimental, Chrome 146+, verify), its underrun count feeds the dropout counter (PUX-181); elsewhere the counter shows late blocks only (Q11).
  - Test: a synthetic 64-track project raises `ENG_OVERLOAD` within 3 s in all four browsers.
- **ENG-67. Freeze.** Local to this device (PUX-127): the track renders offline to `cache/` and plays as a clip. Any edit to the track, by anyone, drops the freeze and emits `freeze_dropped`.
  - Test: a frozen R32 synth track costs ≤ 5 µs per quantum; a remote edit to it emits `freeze_dropped` within 1 s.

## 13. Memory budget

- **ENG-68. Engine heap.** `engine.wasm` memory is allocated once at start, 768 MB, and never grows (growth with shared memory slows every heap access from JS, and Wasm memory never shrinks). Plan: page cache 256 MB, sampler pool 128 MB, ahead rings 16 MB (64 KB per track up to the 256-track project limit, CD-16), delay and reverb lines ≤ 40 MB, model structs ≤ 100 MB (live project plus one export or preview instance), voice/event pools and slack 228 MB. Pools are preallocated; the audio thread never allocates.
  - Test: R32 with an export running hits no allocation failure; a 10-minute edit fuzz shows no pool exhaustion.
- **ENG-69. Other heaps and the whole tab.** Media workers: at most 2, ≤ 128 MB each (decoders and encoders stream). `render.wasm` ≤ 256 MB plus GPU textures ≤ 256 MB. Whole tab, R32 playing with an export running: ≤ 2.0 GB.
  - Test: on machine A with 10 other tabs open, tab memory (browser task manager) ≤ 2.0 GB and zero late blocks; `performance.measureUserAgentSpecificMemory` in Chrome, manual elsewhere.
- **ENG-70. Low memory.** If the 768 MB allocation fails at start, the engine starts with 512 MB (page cache 128 MB, sampler pool 64 MB) and raises `ENG_LOW_MEMORY`.
  - Test: a forced allocation failure in a test build starts in 512 MB mode and plays R32.

## 14. Plug-in delay compensation

- **ENG-71. PDC.** A track's latency is the sum of its devices' latency. Every track is delayed to the largest track latency. Master latency shifts the output and the playhead clock. Range 0-16,384 frames (headroom for v2 plug-ins).
  - Test: an impulse on 32 tracks with random latencies sums to one aligned impulse at master.
- **ENG-72. Latency changes.** The engine recomputes PDC and crossfades over 10 ms.
  - Test: toggling compressor lookahead during playback: no click above −60 dBFS, no timing shift after the fade.
- **ENG-73. Live tracks.** Monitored live tracks are not delayed for PDC. Their recordings are aligned by ENG-76.
  - Test: recorded alignment test passes with PDC active.

## 15. Recording, latency, devices (R2, moved from R1 on 2026-10-26, except ENG-119, which R1 needs for playback)

- **ENG-74. Input path.** The shell opens the input with `getUserMedia({audio: {echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: 2}})` into the engine's AudioWorkletNode. The audio thread copies input into a 4 s ring. A dedicated recorder worker writes it to `recordings/` as float32 WAV, flushed every 1 s. Ring overflow raises `ENG_RECORD_OVERFLOW` (a test failure, never silent). Storage full stops the take cleanly, keeps what was written, raises `ENG_STORAGE_FULL` (PUX-93).
  - Test: record 10 minutes while importing four 1 GB WAVs: zero overflow; file length equals elapsed frames exactly.
- **ENG-75. Crash safety.** A tab crash loses at most the last 1 s. Each take file in `recordings/` starts with a small header (project, track, start tick, rate, channels, latency offset) so a partial take can be placed. On next load the partial file is offered for recovery (PUX-102).
  - Test: kill the tab after 60 s: a ≥ 59 s clip is recoverable.
- **ENG-76. Alignment.** Recorded audio shifts earlier by the round-trip latency. Source: calibration (ENG-77) if present; else `baseLatency + outputLatency` plus an input estimate where exposed; else 20 ms with a warning.
  - Test: with calibration, a loopback recording of the click lands within ±1 ms of the grid.
- **ENG-77. One-click calibration.** The user loops output to input (cable, or speaker to mic). The engine plays a 2 s logarithmic sweep three times and cross-correlates input with output. Pass: all 3 correlation peaks above threshold and spread ≤ 0.5 ms (cable) or ≤ 2 ms (acoustic) (PUX-96); result = median. Otherwise "no signal" or "unreliable", never a number. Stored locally per (input, output, rate, browser), not in the project.
  - Test: on machine A with a cable, 10 runs agree within ±0.5 ms; with no cable the result is "no signal".
- **ENG-78. Monitoring.** Off by default. When on, input runs through the track's devices on the audio thread (live mode, ENG-17). The engine reports the round-trip number the shell shows (PUX-90).
  - Test: the reported number agrees with a loopback measurement within 2 ms in each browser. Target numbers come from the spike.
- **ENG-79. Channels.** Record left, right or stereo from the first two input channels. More channels depend on the browser (Q6).
  - Test: "right" on a stereo input records only the right channel.
- **ENG-80. Recording result.** Every 250 ms during a take the engine emits `recording_progress {temp_id, start_tick, frames}`, which the shell sends as the 4 Hz presence `rec` field (CD-45, PUX-88). On stop it emits `recording_done {temp_id, frames, rate, channels, start_tick, latency_applied, passes}` (`passes` is stored as the clip's `takes`, CD-11). A media worker (`media.wasm`, which holds the FLAC encoder and SHA-256, ENG-7) then encodes the take to 24-bit FLAC in `originals/` (PUX-103), checks the FLAC decodes to the same 24-bit samples, computes the hash (CD-76), hands it to collab-data for upload (CD-85), and only then deletes the float file.
  - Test: a placeholder update arrives every 250 ms; the clip enters the model once, with the final hash; the FLAC decodes bit-exact to the 24-bit-quantized take.
- **ENG-126. Loop recording (PUX-101).** Audio: all passes go into one file; `passes` lists pass start frames (the model's `takes`, CD-11); the clip plays the last complete pass via its source offset. MIDI: notes from every pass merge into one clip.
  - Test: 4 passes of a 2-bar loop give one 2-bar clip playing pass 4; selecting pass 2 changes only the source offset.
- **ENG-119. Device and context changes.** The engine watches AudioContext `statechange` (suspended, Safari `interrupted`, closed) and the shell forwards `devicechange`. Within 500 ms it stops the transport (a running take stops and is kept), emits `ENG_DEVICE_CHANGED` with the new state, and can resume on one click without a page reload, creating a new AudioContext if needed.
  - Test (manual, per browser): unplug a USB interface during playback, sleep the laptop 1 minute, plug in headphones: each emits the event within 500 ms, no crash, play works after one click.
- **ENG-120. High output latency.** If `baseLatency + outputLatency` exceeds 80 ms (typical of Bluetooth), the engine emits `ENG_HIGH_OUTPUT_LATENCY` when a track is armed or monitoring turns on.
  - Test: Bluetooth headphones on machine B in Chrome trigger the event (verify that Safari and Firefox report Bluetooth latency).
- **ENG-121. Monitoring safety.** While monitoring is on, the engine mutes monitoring and emits `ENG_FEEDBACK` when a monitored track shows a rising narrow-band peak (FFT bin ≥ 20 dB above the spectrum median) above −6 dBFS for 300 ms. Thresholds are tuned in the spike.
  - Test: laptop mic and speakers, monitoring on, input gain up: muted within 500 ms of onset; a 30-minute vocal and guitar test set causes zero mutes.
- **ENG-129. Voice chat audio path (R2, CD-120, PUX-230).** Voice never enters `engine.wasm`. The shell opens a second `getUserMedia` stream with echo cancellation, noise suppression and auto gain on, sends it over WebRTC (CD-117), and plays remote voices through a separate media element with its own volume. The engine's music input (ENG-74) keeps all processing off. If a browser cannot open one physical input twice with different processing, voice uses the default system mic and the UI says so (Q18).
  - Test: in each browser, record a sine through the interface while in a voice call on the same interface: no gain pumping or gating on the take; voice is heard by the other side.

## 16. Warping (R2)

- **ENG-81. Warp model.** Warp markers (source frame ↔ tick) and a mode: Stretch (Signalsmith Stretch) or Repitch. Pitch ±24 semitones and formant compensation in Stretch mode.
  - Test: a 2-marker clip at 120 BPM played at 100 BPM stays within 1 ms of the grid over 64 bars.
- **ENG-82. Real-time stretching.** Runs in render-ahead workers inside `engine.wasm`. The clip reader asks Stretch for its latency and reads source ahead by that amount, so warping adds no PDC.
  - Test: warped and unwarped copies at original tempo null within −60 dBFS after the onset.
- **ENG-83. Stretch cost.** One stereo stretched track ≤ 60 µs per 128 frames on machine A (spike). Above 16 warped tracks the engine suggests freezing.
  - Test: micro-benchmark.
- **ENG-84. Auto-warp.** On import, a media worker runs onset detection and a tempo estimate and offers a tempo and downbeat. It never warps without the user agreeing.
  - Test: on a 50-loop set with known tempo, ≥ 90% within ±0.5 BPM or a factor of 2.
- **ENG-85. Export quality.** Export uses Stretch's higher-quality settings.
  - Test: two exports are bit-identical; onsets of a warped click track match real-time playback within 1 ms.

## 17. Export: mixdown and stems

- **ENG-86. Offline render.** Export builds a second graph from the chosen snapshot inside `engine.wasm` and runs it on the render-ahead workers at lower priority than playback, so playback and editing continue. Encoding runs in a media worker fed by a shared-memory ring. With transport stopped, export uses all workers.
  - Test: R32 exports at ≥ 4× real time (≤ 60 s) with transport stopped on machine A (PUX-153), and at ≥ 1× real time while R32 plays with zero late blocks.
- **ENG-87. Formats and rate.** WAV 16/24-bit or 32-bit float; FLAC 16/24-bit; Ogg Opus 96-320 kbps (PUX-150). The export graph runs at the export rate (44.1 or 48 kHz, default the project rate, PUX-155), decoding sources at that rate when `cache/` lacks them; the final mix is never resampled. Opus always renders at 48 kHz. 16-bit gets TPDF dither. MP3: Q3 / PUX Q22.
  - Test: each format opens in a reference decoder with the expected header; A (device at 44.1 kHz) and B (48 kHz) export one version at 48 kHz with the same build: files are bit-identical.
- **ENG-88. Range and tail.** Whole song (bar 1 to last clip end) or loop region. Tail until the output stays below −90 dBFS for 200 ms, capped at 10 s.
  - Test: a song ending in a 5 s reverb exports with a 5 s ±0.5 s tail.
- **ENG-89 (MVP, 2026-10-26).** Stems render from an export snapshot of shared state (saved faders, shared mute, no solo). "For mixing" plays the track alone at unity and centre; "As heard" with its fader, pan and the master fader. Channels: 1 when every clip reads one channel (mono source or `ch`), else 2. Every pass runs from frame 0 to the project's last clip end. WAV is PCM 24-bit or IEEE float 32-bit, no dither, clamped (and counted) at full scale in 24-bit. The 4 ms declick (ENG-33) goes only on clip edges that cut into the source. Code: `native/rt/export.cpp`, native tests in `native/tests/engine/export_test.cpp`.
- **ENG-89 (full, later). Stems.** One file per chosen track, post-inserts and post-fader; mute and solo ignored (the track checklist chooses). Start at bar 1 (default) or range start (PUX-151); all the same length. Option: master chain on each stem (off).
  - Test: summed stems null against the mixdown (master chain off) within −90 dBFS.
- **ENG-125. Export to disk.** Output streams to `exports/` through the I/O worker as it renders; stems go into a streamed, uncompressed ZIP64 file. Before starting, the engine compares the estimated size with `navigator.storage.estimate()` and refuses with the needed size if short. The user gets a disk-backed `File` from `getFile()` (or the save picker in Chrome). Export memory beyond ENG-68 is ≤ 64 MB. Cancel or a finished download deletes the file.
  - Test: 32 stems × 10 minutes × 32-bit float (about 7.4 GB) exports in Firefox and Safari within ENG-69; the ZIP opens in macOS Archive Utility and Windows Explorer.
- **ENG-90. Determinism.** Two exports of one snapshot in one build are bit-identical. Wasm and native agree within −120 dBFS.
  - Test: CI exports golden projects twice in Wasm and once natively; compares hashes and residuals.
- **ENG-91. Real time vs export.** At equal device and export rate, with no edits during playback, the master output captured in a test build equals the export within −90 dBFS after PDC alignment.
  - Test: capture and compare; any late block in the capture fails the test.
- **ENG-92. Loudness report.** After export: integrated LUFS (ITU-R BS.1770-4), loudness range, true peak (PUX-153), shown in the dialog and written into Session info.txt. Never normalise stems or the mastering mix.
  - Test: EBU Tech 3341 signals within ±0.1 LU.
- **ENG-93. Progress and cancel.** Progress at least every 250 ms; cancel within 200 ms.
  - Test: cancel at 50% leaves no file in `exports/` or the downloads list.

## 18. Mixer and metering

- **ENG-94. Track strip.** Volume −inf to +6 dB (engine takes dB; fader law is product-ux's), pan with −3 dB constant-power law, mute (shared), solo (local, ENG-117; solo in place, solo overrides mute on the soloed track). Phase invert is engine-ready but has no model field (CD-9) or control (PUX-120) in v1, so it stays off.
  - Test: centre pan of a mono source gives −3.01 dB per side ±0.01 dB.
- **ENG-95. Meters.** Per track and master: sample peak (1.5 s hold, 20 dB/s fall), RMS (300 ms). Master adds true peak and short-term LUFS. Written each quantum; the renderer reads at its frame rate. Clip lights latch above 0 dBFS until cleared.
  - Test: a 0 dBFS sine shows −0.0 dB peak and −3.0 dB RMS ±0.1 dB.
- **ENG-96. Output safety.** The final output is hard-clipped at 0 dBFS and checked for NaN before it leaves the engine. Feedback is handled by ENG-121.
  - Test: an injected NaN never reaches the AudioWorklet output; a +6 dBFS signal leaves at ≤ 0 dBFS.

## 19. Native build and tests

- **ENG-97. Native targets.** CMake on macOS (clang), Windows (clang-cl only), Linux (clang, CI). Dev audio backend: miniaudio (MIT-0 or public domain; verify variant).
  - Test: CI builds all three on every merge.
- **ENG-98. `dawrender` CLI.** Reads an engine snapshot (ENG-123) plus a folder of blobs named by hash; writes a mixdown or stems. The C++ never links Loro: the server's media-jobs converts a Loro snapshot to an engine snapshot with a small native Rust tool (change request to collab-data). Used for golden tests and server renders (R2 and v2, CD media-jobs).
  - Test: `dawrender golden/R32.esnap --out mix.wav` matches the Wasm export within −120 dBFS.
- **ENG-99. Test layers.** Unit tests (doctest) for dsp, devices, tempo, queues. Golden audio: 30 projects against stored WAVs with per-test tolerance. Wasm: same suites in headless Chrome and Firefox. TSan and ASan natively.
  - Test: CI green on all layers before merge; golden updates need a reviewer.
- **ENG-100. Perf tests.** Micro-benchmarks and R32 nightly on the fixed runner; weekly on machine A (also re-measures the ENG-63 ratio). Regression above 10% fails the nightly.
  - Test: per-commit results dashboard.

## 20. Renderer

- **ENG-101. Stack.** C++ in `render.wasm`, linked against Skia's web build (CanvasKit). WebGL2 by default in R1. WebGPU (Skia Graphite/Dawn) behind a flag until Graphite is production-ready (Q7).
  - Test: renders on WebGL2 in all four browsers; the WebGPU flag works in Chrome.
- **ENG-102. Thread.** Runs in a worker on an OffscreenCanvas with WebGL2 (all four browsers; Safari 17+). Main-thread fallback stays for browsers without it.
  - Test: feature detect picks the worker path in all 7 pairs.
- **ENG-103. Views.** Arrangement (tracks, clips, waveforms, MIDI previews, grid, playhead, others' playheads (PUX-44), loop region, markers (PUX-77), recording placeholders (PUX-88), comment pins from the shell), piano roll, drum pads, mixer, meters, device panels with EQ curve and spectrum, compressor gain reduction; clip grid in R2. Panels, menus and dialogs stay in TypeScript.
  - Test: visual snapshot tests per view.
- **ENG-104. Frame budget.** 60 fps. Renderer CPU per frame ≤ 8 ms at the 95th percentile and ≤ 14 ms at the 99th, R32 at 1920×1080, device pixel ratio 2, during scroll and zoom. On 120 Hz displays, 120 fps when cost allows, else steady 60.
  - Test: frame profiler passes in each of the 7 pairs (Windows on A, macOS on B).
- **ENG-105. Damage-based drawing.** Only changed regions redraw. Stopped and idle: 0 frames per second. Playing: only playhead, meters and recording waveforms redraw.
  - Test: idle tab CPU/GPU ≤ 2% on machine A.
- **ENG-106. Tiles.** Waveforms cached as GPU tiles per zoom level, invalidated by clip edit or zoom change.
  - Test: horizontal scroll at constant zoom reuses ≥ 90% of tiles.
- **ENG-107. Input and hit testing.** The shell forwards pointer and key events. The renderer returns hit results (object id, part: clip body, edge, note, fade handle) and drag previews. The shell commits edits.
  - Test: hit-test unit tests on a fixed scene; pointer-to-highlight ≤ 1 frame.
- **ENG-108. Remote cursors.** Draws collaborators' cursors and selections from the shell (ticks and track ids).
  - Test: 10 remote cursors at 30 Hz add ≤ 1 ms per frame; the CD-60 maximum (8 editors plus 50 viewers, 58 cursors) adds ≤ 2 ms.
- **ENG-109. Text and fonts.** One bundled UI font covering Latin, Greek and Cyrillic (licence Q8). CJK and emoji fallback fonts download on demand the first time such text appears and do not count toward ENG-8. Skia paragraph layout; no layout in JS.
  - Test: a Latin-only project never downloads a fallback; CJK and emoji track names render without missing glyphs after it loads.

## 21. How engine and renderer read the project

- **ENG-110. Model bridge.** The Loro doc lives on the main thread (CD-6). A TypeScript bridge subscribes to Loro change events and sends a compact binary diff (id, field, value) to `engine.wasm` and `render.wasm`. Neither Wasm module links Loro.
  - Test: replaying 1,000 random Loro edits gives an `EngineProject` equal to one built from a fresh snapshot.
- **ENG-123. Engine snapshot load.** For open, version preview (CD-71) and restore, the bridge builds one binary engine snapshot (tracks, devices, clips, notes, tempo) in a single pass over the doc; the control worker loads it into a fresh `EngineProject`. No replay of per-field diffs. The same format feeds `dawrender` (ENG-98).
  - Test: R32 goes from Loro doc ready to playable in ≤ 300 ms on machine A.
- **ENG-124. Version swap.** Switching the engine between the live doc and a version preview during playback keeps the play position, with ≤ 100 ms of silence.
  - Test: swap 20 times during R32 playback: each gap ≤ 100 ms, no clicks above −60 dBFS.
- **ENG-111. Engine project structs.** `EngineProject` holds tracks, devices, parameters, clips, notes and tempo in flat arrays indexed by stable model ids. The control worker applies diffs and publishes per ENG-14. Local and remote edits take the same path.
  - Test: a remote edit during playback causes no late blocks.
- **ENG-112. Edit-to-sound latency.** A model change is applied in the engine ≤ 10 ms (p95) after the Loro event, then heard after the current lookahead on ahead tracks (ENG-20) or within one quantum for fader-type values (ENG-19).
  - Test: note insert on an ahead track in a test build: p95 from Loro event to rendered output ≤ 10 ms + lookahead + 3 ms.
- **ENG-113. Gestures.** During a knob or fader drag the shell sends values straight to the engine at up to 120 Hz and to others as presence `drag` values (CD-49). Only the release value is written to the model (CD-31). Remote drag values apply as temporary values and drop on release or after 1 s without update. While I drag a parameter, model values for it are ignored.
  - Test: A drags a fader while B listens: smooth audio on both sides, the same final value on both after release.
- **ENG-117. Local state channel.** Transport (play, stop, seek, record), loop region, solo, arm, monitoring, input channel, metronome and count-in, freeze, clip and scene launches (R2), input and output device, and the calibration result (ENG-76, ENG-77) reach the engine only as shell commands, never through the model (CD-20, PUX-3). Mute is shared and comes from the model.
  - Test: A solos, arms and moves the loop region; B's engine receives no command and its state hash is unchanged.
- **ENG-114. Engine never writes the model.** It emits events (recording, freeze, overload, device changes, analysis results); the shell decides what to write.
  - Test: `engine.wasm` exports no model-write API.
- **ENG-115. Renderer view model.** Own view structs fed by the same diffs, plus transient UI state (zoom, scroll, selection, drag previews) from the shell.
  - Test: undo of a clip move redraws from the diff alone.
- **ENG-116. Missing media.** A clip whose audio is not yet available plays silence and draws as a placeholder with progress. It starts within one quantum after its pages are ready, with a 10 ms fade-in.
  - Test: open a shared project on a throttled network: playback starts at once and clips fade in as they arrive.

## Depends on

- **collab-data.md**
  - Units per CD-4; Loro on the main thread (CD-6); overlap order `ct` then ID (CD-28) passed by the bridge (ENG-34).
  - Local-only state (CD-20) reaches the engine only through ENG-117.
  - Originals in OPFS `originals/` kept until the server confirms the hash (CD-77, CD-79); the engine never evicts them (ENG-52).
  - Presence carries `recording_progress` (ENG-80) and drag values (CD-49, ENG-113).
  - `dawrender` reads the engine snapshot (ENG-123), not a Loro snapshot; media-jobs runs a native Loro-to-engine-snapshot converter (agreed in CD-93).
  - Cold open plays Opus proxies first (CD-84), handled by ENG-128.
  - Parameter values in their own units under stable IDs (CD-10, ENG-39); audio clip source channel `ch` (CD-11, ENG-31).
- **product-ux.md**
  - PUX-153: the 60 s export holds with transport stopped; while playing, ≥ 1× real time (ENG-86).
  - PUX-72: tempo change with staggered unwarped clips (ENG-32). Suggest an option "keep audio in place", and "set project tempo first" when imported files carry tempo.
  - Messages for: `ENG_LIVE_LIMIT`, `ENG_DEVICE_CHANGED`, `ENG_HIGH_OUTPUT_LATENCY`, `ENG_FEEDBACK`, `ENG_RECORD_OVERFLOW`, `ENG_STORAGE_FULL`, `ENG_OVERLOAD`, `ENG_LOW_MEMORY`, `ENG_SAMPLER_FULL`, `freeze_dropped`.
  - Headset warning: when input and output look like one Bluetooth headset (device labels), warn that opening its mic lowers playback quality (macOS call profile). The engine cannot detect this.
  - Add the browser rows listed in section 1 to the section 16 table.
  - Exposed parameters, presets, fader law, meter scales, edit gestures, computer-keyboard MIDI map.
- **Backend.** COOP `same-origin` and COEP `require-corp` on every page and asset (ENG-4). Consequences: sign-in by redirect, not popup (COOP cuts `window.opener`); avatars proxied same-origin; CORS or CORP on every blob and asset (CD-83, CD Q20). `COEP: credentialless` is not in Safari (verify), so it is not an option. A CI test loads every page and asset with isolation on in all four browsers.

## First spike

Measure before building on it. Each result goes back into this spec.

1. Wasm Audio Worklets with shared memory in current Safari and Firefox (Q9); largest shared memory Safari allows, and OPFS sync handles in its workers (Q13).
2. Audio-thread timing per browser: is there a high-resolution clock in the worklet; does Chrome's `playbackStats` report underruns (ENG-64, ENG-66, Q11).
3. Worker wake-up: 1 ms polling cost vs `notify` (ENG-13); worker count on A and B (ENG-11).
4. Actual `baseLatency`/`outputLatency` per browser, and monitored round trip (ENG-15, ENG-78).
5. Cost of forcing the AudioContext to the project rate (Q16).
6. Input/output on separate devices: drift over 10 minutes (Q17).
7. Web MIDI timestamp precision per browser (ENG-37).
8. Disk-backed download of a multi-GB OPFS file in Safari and Firefox (ENG-125).
9. Signalsmith Stretch cost on machine A (ENG-83); Skia Graphite on Wasm (Q7).
10. Feedback-detector thresholds (ENG-121); Bluetooth latency reporting (ENG-120).
11. Per-browser track budget for R32-style tracks in each of the 7 pairs (PUX-193); play-start time (ENG-127).
12. R2: one input opened twice with different processing (ENG-129, Q18).

### Spike results, 2026-10-26 (items 1-4 and 11, partly)

Code: `engine/spike` in browser-daw (PR #1), page at staging `/spike/`. 32 stereo audio tracks, volume/pan/mute/solo, no effects, N = clamp(cores/2, 1, 4) render-ahead workers, 2048-frame lookahead. Raw results: `../engine-spike/`.

| Browser | Machine | 32 tracks | 256 tracks | Headroom (biquads/track at 32 tracks) | base + output latency | Play start |
|---|---|---|---|---|---|---|
| Safari 27.0.1 | Leo's Mac, 8 threads | 0 late blocks | clean | 128 (workers 31%) | 2.7 + 0.4 ms (output not believable) | 10 ms (likely low) |
| Chrome 155 | Leo's Mac, 12 threads | 0 late blocks | clean | 32; 64 gave 46 late blocks at 41% worker load | 5.3 + 8 ms | 20 ms |
| Chromium 153 headless | Linux VM, 4 vCPU | 0 late blocks | clean | 8-16 (VM noise) | 10 + 32 ms | 48 ms |

Findings:
- Item 1: Wasm Audio Worklets with shared memory work in Safari 27 and Chrome. A 768 MB fixed heap starts; extra shared memories up to 4 GB allocate in both. Firefox, Edge and Windows are not measured yet (Leo had only these two browsers).
- Item 2: neither Chrome nor Safari has `performance.now()` in the worklet. The page estimates the mean from `Date.now()` deltas (Chrome ~30 us per quantum at 32 tracks; Safari's values jump 0-150 us, unusable). The same mix timed on the main thread is 6 us per quantum (0.2%). Chrome's `AudioContext.playbackStats` exists (underrunEvents, averageLatency) and reported 0 underruns; Safari has none.
- Item 3: 1 ms polling costs under 1% of a core per worker at 32 tracks. New: on macOS, workers miss their deadlines while under half busy (Chrome at 16-64 biquads, Safari at 128), so the limit is thread scheduling (likely QoS or efficiency cores), not CPU. The MVP (no effects) is far from it. Before effects return, try: longer lookahead (4096+ frames), more workers than cores/2, shorter waits, and spreading heavy tracks.
- Item 4: Safari's `outputLatency` (0.4 ms) is not usable; keep the calibration or 20 ms estimate fallback (ENG-76).
- Item 11: play start is 10-48 ms, inside ENG-127's 100 ms.
- The main thread must wake the workers after play: the audio thread never notifies (ENG-13), and a worker that went to sleep just before the play request otherwise sleeps until its timeout.

## Open questions

- **Q1. Public-domain-style licences.** dr_libs and miniaudio are public domain or MIT-0. Is MIT-0/CC0/Unlicense acceptable? If not, the WAV/MP3/FLAC decoders need replacing.
- **Q2. AAC/M4A (R2 candidate).** Proposal: WebCodecs `AudioDecoder` (all four browsers per the critique; verify) plus a permissive MP4 demuxer (licence to verify). Results may differ per browser, so peaks and exports could differ between collaborators.
- **Q3. MP3 export.** LAME is LGPL. Same question as PUX Q22.
- **Q4. Default drum kit.** Who records or licenses the samples, under what licence?
- **Q5. Closed:** loop recording per PUX-101 (ENG-126).
- **Q6. Multi-channel input.** Which browsers expose more than 2 input channels, and do Firefox and Safari resample a mic at a rate other than the context reliably? (PUX Q12.)
- **Q7. WebGPU via Skia Graphite.** Production-ready for Wasm by our release? If not, WebGL2 only in v1.
- **Q8. Fonts.** Is SIL OFL acceptable for bundled fonts? Not in the brief's list.
- **Q9. Wasm Audio Worklets in Safari and Firefox.** Spike item 1.
- **Q10. Closed:** no automation in R1 (PUX-126); schema is ready (CD-12). Update 2026-10-26: automation is specified in `automation.md` (audio-thread volume and pan lanes AUT-30, bridge parameter events AUT-40).
- **Q11. Dropouts outside Chrome.** Without an underrun API, is the late-block counter plus a loopback rig per release enough? Spike item 2.
- **Q12. Closed:** `cache/` is evicted automatically, `originals/` never (ENG-52).
- **Q13. Safari memory.** Does Safari allocate a 768 MB shared memory reliably? Spike item 1.
- **Q14. Answered (jams.md JAM-32):** O11 Session jam files carry no BWF; placement comes from the jam map (`jam.json`). Its "Save as WAV stems" writes BWF with time reference 0 (JAM-38).
- **Q15. Closed:** server renders start in R2 (CD media-jobs), so `dawrender` must be production quality by R2.
- **Q16. Project-rate playback.** Creating the AudioContext with `sampleRate` = project rate would make playback identical for everyone and keep one decode cache per project. Cost: browser resampling to the device, extra latency unknown. PUX-155 currently says device rate. Decide after spike item 5.
- **Q17. Separate input and output devices.** A USB mic with laptop speakers can drift tens of ms over 10 minutes (verify). Compensate, or warn? Spike item 6.
- **Q18. Voice and music on one input (R2).** Can each browser open the same audio interface twice, once with voice processing on (voice) and once off (recording), without the processing leaking into the take? Spike item 12; fallback in ENG-129.
- **Q19. V2 connector link.** Nobody has specified the browser-to-helper connection yet: transport (WebSocket or WebTransport to localhost), Chrome's local-network-access permission prompt and CSP `connect-src` (CD-104), audio round-trip budget for a plug-in on a live track, and how the client with the plug-in renders and uploads the copy others hear (PUX-241). Needs a design pass before V2 work starts.

## Review log

Critique items, in order.

1. accepted: ENG-20 rewritten; edits on ahead tracks apply at the render head with no rollback; test is now "≤ lookahead + 10 ms, no click".
2. accepted: ENG-52 splits OPFS into `originals/` (never evicted by the engine), `recordings/`, `cache/` (evictable), `exports/`; offline-record-plus-full-quota test added; Q12 closed.
3. accepted: new ENG-122, one I/O worker owns every sync handle, Web Locks plus `getFile()` across tabs; Firefox/Safari test added.
4. accepted in part: exports render at the export rate (ENG-87, ENG-3) and A/B exports must be bit-identical; forcing the AudioContext to the project rate is Q16 for the spike, since PUX-155 chose device-rate playback.
5. accepted: N = clamp(floor(cores/2), 1, 4); export ≥ 4× only with transport stopped, ≥ 1× while playing; battery and warm-up runs added (ENG-1, ENG-65); Safari tests moved to machine B.
6. accepted: dedicated recorder worker, `ENG_RECORD_OVERFLOW`, 10-minute record-while-importing test; device drift is Q17.
7. accepted: ENG-37 rewritten (shared ring from `onmidimessage`, fixed 3 ms offset, timestamp-based recording); one target, ±2 ms p99 per PUX-115, with a blocked main thread.
8. accepted: new ENG-118 defines the switch; it plays out the ring and continues from the same state instead of a crossfade, so there is no splice; 4 live tracks max.
9. accepted: new ENG-117 local state channel; concurrent takes follow CD-28 via ENG-34.
10. accepted: new ENG-119 (context and device changes), ENG-120 (high output latency), ENG-121 (feedback mute); the headset-mic warning goes to product-ux because the engine cannot detect it.
11. accepted: export runs in `engine.wasm` on the worker pool, shares the page cache, and has model memory budgeted (ENG-86, ENG-68); new ENG-125 streams to OPFS with ZIP64 and a quota check; Stretch moved into `engine.wasm` (it was wrongly in `media.wasm`).
12. accepted: product-ux has since aligned formats, returns, stem start and calibration; this spec now matches: 7-filter EQ, PUX-96 pass rule in ENG-77, stems start at bar 1 or range start, MP3 left to Q3/PUX Q22, R1 single tempo.
13. accepted in part: ENG-55 places Pro Tools style (≥ 1 h) batches relative to their earliest file; ENG-32 states the drift and offers tick/frame conversion; the tempo-change and set-tempo-first prompts are product-ux decisions (PUX-72), passed on in Depends on.
14. accepted: isolation consequences (redirect sign-in, same-origin avatars, CORS/CORP, no credentialless in Safari, CI test) listed under Depends on: Backend.
15. accepted: new ENG-123 (binary engine snapshot, ≤ 300 ms) and ENG-124 (version swap ≤ 100 ms silence); remote tempo change test in ENG-26.
16. accepted with a different number: engine heap fixed at 768 MB with no growth, media workers capped at 2 × 128 MB, whole tab ≤ 2.0 GB (the itemised sum; 1.8 GB left no margin); summary corrected.
17. accepted: ENG-64 says where each number can be measured; ENG-66 defines load and overload from worker timing and ring margin, plus Chrome `playbackStats` where present; Q11 is a spike item.
18. accepted: my table removed; product-ux section 16 is the one table, with rows to add listed; ENG-102 now uses OffscreenCanvas in all four; ENG-15 reports real latency because Firefox ignores the hint; M4A dropped from R1 (Q2 now proposes WebCodecs).
19. accepted: int16 only when the source is ≤ 16-bit and not resampled (ENG-52).
20. accepted: hard clip at 0 dBFS (ENG-96); the loudness/feedback guard is ENG-121.
21. accepted: the audio thread never calls `notify`; workers poll at 1 ms while playing (ENG-10, ENG-13).
22. accepted: numbers or exact comparisons for ENG-85, ENG-63 (ratio defined), ENG-78, ENG-91, ENG-116, ENG-104 (7 pairs) and ENG-112.
23. accepted in part: tempo ramps and signature changes moved to R2, normalization cut, 96 kHz target dropped, fallback fonts on demand, MIDI file import gated on PUX Q21, Windows build is clang-cl only; rejected cutting FLAC and Opus export, because PUX-150 ships them and FLAC is needed for recorded takes (PUX-103).
24. accepted in part: `dawrender` reads the engine snapshot and a native converter handles Loro, so the C++ never links Loro (ENG-98); rejected blocking sign-off, because collab-data.md now exists and is referenced throughout.
25. accepted: `recording_progress` every 500 ms and 24-bit FLAC takes (ENG-80).

Also changed to match collab-data (not raised by the critique): ENG-113 now commits only the release value (CD-31) and uses presence drag values (CD-49); Q15 closed by CD media-jobs.

Reconciliation pass, 2026-10-26: cross-spec fixes are listed in README.md (Reconciliation log).
