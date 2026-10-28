# Critique: engine-media.md v0.1

Reviewer stance: adversarial, realtime audio engineer. 2026-10-26.
Inputs: brief.md, engine-media.md, product-ux.md (collab-data.md does not exist yet).
Browser facts below were checked against MDN browser-compat-data (main branch, 2026-10-26) unless marked "verify".

Count: 3 blocker, 14 major, 8 minor.

---

1. **Blocker. ENG-20 (and ENG-14, ENG-111). "Discard rendered audio past the playhead and re-render" cannot work for devices with state.**
   Problem: a compressor envelope, reverb tank, delay line, synth voices and filter states have already advanced to the end of the ahead ring (up to 90 ms). To re-render from playhead + 256 frames you need each device's state *as it was* at that frame. You do not have it. Snapshotting per block is not affordable (a 4 s stereo delay line is 1.5 MB per snapshot). Re-rendering from the advanced state gives a time-smeared, clicky splice; the −60 dBFS splice test will fail on reverb and delay tracks.
   Fix: drop rollback. Rule: on ahead tracks, device and note edits take effect at the render head (latency = current lookahead, 11-90 ms), like REAPER's anticipative FX. Only stateless clip *source* reads may be spliced. Optional: a track whose device panel is open and being dragged switches to live mode (see item 8). Rewrite ENG-20's test as "parameter change audible ≤ lookahead + 10 ms, no click above −60 dBFS".

2. **Blocker. ENG-80, ENG-52, Q12. A recorded take is moved into the evictable decode cache before upload is confirmed.**
   Problem: the recorded WAV is the only copy of irreplaceable audio until upload succeeds (offline recording is a roadmap scenario, PUX-92). ENG-80 moves it into the decode cache; Q12 proposes LRU eviction of that cache. One eviction pass while offline loses the take. This breaks "a dropped connection never loses work". Same for imported files dropped while offline (PUX-52) if only the decoded copy is kept.
   Fix: two OPFS areas. `originals/` (recordings and offline imports) is never evicted by the app until the server confirms the hash, and is counted separately in quota warnings. `cache/` (decoded PCM, peaks, freezes) is re-derivable and evictable. Call `navigator.storage.persist()` before the first recording. Test: record offline, fill quota with other projects' caches, reconnect: the take uploads intact.

3. **Blocker. ENG-53, ENG-52, ENG-60, ENG-74, ENG-86. OPFS sync access handles take an exclusive lock per file in Firefox and Safari.**
   Problem: `createSyncAccessHandle()` locks the file; a second handle throws `NoModificationAllowedError`. The shared-read `mode: "read-only"` option exists only in Chrome 121+ (not Firefox, not Safari, per MDN compat data). The spec has several readers of the same decoded file: the page-cache filler, the overview builder, the renderer's sample-level read (ENG-60), export (ENG-86), and a second tab (PUX-55 older tab, or two different projects that share a content hash). In Firefox and Safari these collide and playback or export fails.
   Fix: one "I/O owner" worker per tab holds every sync handle and serves all reads into shared memory. Across tabs, coordinate with the Web Locks API (`navigator.locks`) and fall back to async `getFile()` reads for the non-owner tab. Test: in Firefox and Safari, play a project while exporting it and while a second tab opens a project that shares one audio hash: no errors.

4. **Major. ENG-3, ENG-52, ENG-87, ENG-90 vs PUX-150. There is no project sample rate, so collaborators hear and export different results.**
   Problem: each machine runs at its own device rate. Collaborator A at 44.1 kHz and B at 48 kHz get different synth aliasing, reverb, delay rounding and freeze files; exports differ; the decode cache is per-rate so switching devices re-decodes every file (minutes for 24 tracks). PUX-150 says "sample rate = project rate", which the engine does not define.
   Fix: create the AudioContext with an explicit `sampleRate` (option supported in Chrome 74+, Firefox 61+, Safari 14.1+). Recommend a fixed project rate (default 48 kHz, stored in the model) and let the browser resample to the device. Measure the extra output latency this adds per browser in the first spike. Decode cache then has one key per project rate. Test: A on a 44.1 kHz device and B on 48 kHz export bit-identical mixdowns.

5. **Major. ENG-11, ENG-64, ENG-86. CPU numbers do not add up on machine A.**
   Problem: (a) The i5-10210U is 4 cores / 8 threads. N = hardwareConcurrency − 2 = 6 render workers, plus audio thread, control worker, renderer worker, main thread, media workers, and the browser's GPU and compositor threads: about 11 busy threads on 4 real cores. Hyperthreads share the SIMD units the DSP needs. (b) Safari clamps `hardwareConcurrency` to 4 or 8 (WebKit bug 233381), so the formula is wrong there. On M1, extra workers land on efficiency cores. (c) ENG-64 says R32 costs 1.0 ms per 2.67 ms quantum on one core, i.e. 2.7× real time per core. ENG-86 asks for ≥ 4× real time export *while playback continues*. That needs 2 more cores than machine A has spare. (d) No test condition for battery or a heat-soaked laptop, where the 10210U drops to about 1.6 GHz.
   Fix: N = clamp(floor(hardwareConcurrency / 2), 1, 4), tuned by the spike. Export target: ≥ 2× real time with transport stopped, ≥ 1× while playing (still beats PUX-152). Run R32 tests on battery after a 10-minute warm-up.

6. **Major. ENG-74, ENG-75. The recording writer can starve.**
   Problem: the take is written by "a media worker", the same pool that decodes imports (ENG-56 runs 4 in parallel, a 2 GB WAV takes many seconds). If a long decode occupies the worker, the 4 s ring overflows and audio is lost silently. Also not covered: input and output on different devices (USB mic + laptop speakers) drift apart by tens of ms over a 10-minute take; Firefox and Safari may refuse or resample a mic stream at a rate different from the context (verify).
   Fix: a dedicated recorder worker that does nothing else; overflow raises `ENG_RECORD_OVERFLOW` and is a test failure. Measure drift between separate input/output devices over 10 min and either compensate or warn. Test: record 10 min while importing four 1 GB WAVs; zero overflow.

7. **Major. ENG-37 vs PUX-115. Live MIDI timing goes through the main thread.**
   Problem: Web MIDI is available only on the window, not in workers. Notes therefore pass through the same thread as Loro, networking and the TypeScript UI. A remote snapshot import or GC pause of 50-200 ms delays or bunches notes while the user plays. ENG-37 also says "placed at the next quantum, sample offset from timestamp", but the timestamp is already in the past by then, so the offset is undefined. Targets conflict: PUX-115 "within 2 ms", ENG-37 "jitter ≤ 3 ms std dev".
   Fix: the `onmidimessage` handler writes straight into a shared-memory ring (no postMessage, no allocation). The engine maps event timestamps to frames with a fixed small delay (for example 3 ms) so offsets are positive and jitter becomes constant latency. Keep heavy Loro work off the main thread (collab-data decision). One agreed number: recorded MIDI within ±2 ms of played time at the 99th percentile with a main thread blocked for 100 ms.

8. **Major. ENG-17. Switching a track between ahead and live mode is unspecified.**
   Problem: arming with monitoring "flips to live within 50 ms", but the ahead ring holds up to 90 ms of audio rendered with state that is already in the future. Where does the live chain start, what happens to reverb tails and held synth notes, and who owns the device state during the switch? PUX-113 says armed MIDI tracks receive all inputs by default, so several tracks may flip at once, all landing on the audio thread.
   Fix: define the switch: the live chain takes over the device state at the ring's end, the audio thread crossfades over 10 ms, tails may be cut and that is acceptable. Cap live tracks (for example 4) with an error code. Test: arm a synth track holding a pad chord and a reverb tail during playback: no click above −60 dBFS.

9. **Major. ENG-110, ENG-94 vs PUX-3, PUX-121. The engine has no path for local-only state.**
   Problem: PUX makes play, stop, loop region, solo and clip launches personal. Arm, monitoring, metronome and count-in must be too. ENG-110 feeds the engine only from the shared Loro document. If solo or arm go through it, one user's solo mutes the band for everyone. Also: two users recording on the same track at once produce overlapping clips, and ENG-34 ("later start wins") silently hides one take.
   Fix: add ENG requirement "local state channel": a separate command set from the shell for solo, arm, monitoring, loop region, transport, metronome, never written to the model. For concurrent recordings, the engine emits each take; product-ux decides placement (new lane or new track), never hidden overlap. Test: A solos and arms; B's engine state is unchanged.

10. **Major. Missing: real audio-device situations a laptop user hits on day one.**
   Problem: no requirements for: AudioContext `statechange` (suspended, Safari's `interrupted`, laptop sleep); default output changing when headphones are plugged in; Bluetooth headphones (150-300 ms latency; on macOS opening the AirPods mic switches them to a low-quality call profile, so playback suddenly sounds like a phone call); acoustic feedback when a user turns monitoring on with laptop mic and speakers. PUX's "Audio device disconnected" row has no engine behaviour behind it.
   Fix: add requirements: engine reports state and device changes within 500 ms, stops transport cleanly, resumes without reload; detects Bluetooth output (high `outputLatency`) and warns before recording; warns before opening a Bluetooth headset's mic; mutes monitoring if sustained feedback is detected (narrow-band level rising above −6 dBFS for 300 ms). Each with a manual release test.

11. **Major. ENG-7, ENG-86, ENG-89. Export cannot run as written and big stem exports will fail.**
   Problem: (a) ENG-7 puts `graph` and `devices` only in `engine.wasm`, but ENG-86 runs export in a media worker running `media.wasm`. (b) Export also needs its own page cache, which ENG-68/69 do not budget. (c) 32 stems of a 10-minute song at 32-bit float is about 7 GB; PUX-151 delivers one ZIP. Built in memory this crashes the tab; above 4 GB it needs ZIP64. Firefox and Safari have no folder picker, so the file must come from disk-backed storage.
   Fix: export runs a second instance of `engine.wasm` in a worker (no code duplication). Stream every stem and the ZIP to OPFS, then hand the user a disk-backed `File` from `getFile()`. Use ZIP64. Check quota before starting and show the needed size. Test: 32 stems × 10 min × 32-bit float in Safari and Firefox on machine A without exceeding the memory budget.

12. **Major. Contradictions with product-ux.md.** Each needs one owner and one answer:
   - Export formats: PUX-150 promises MP3 320 kbps; ENG-87 has no MP3 encoder (Q3, LAME is LGPL) but adds FLAC and Opus that PUX does not list.
   - Stem start: ENG-89 "project time 0" vs PUX-151 "range start". Stem options: PUX has "include track effects" (default on), ENG has none.
   - EQ: ENG-46 says "6 bands" but lists 7; PUX-122 says 8 bands.
   - Returns: ENG-24 up to 4; PUX-228 2 by default, up to 8.
   - Calibration: ENG-77 three 2 s chirps, median, ±0.5 ms; PUX-96 click train, 6 of 8 clicks, spread ≤ 1 ms (cable) or ≤ 3 ms (acoustic). Different signal, pass rule and failure rule.
   - Tempo: PUX-72/73 one tempo and one time signature in R1; ENG-26 builds ramps and signature changes.
   Fix: engine-media states the engine capability; product-ux states what ships; both reference the same id. Suggested defaults: no MP3 until Q3 closes; stems start at range start; 8-band EQ (low cut, low shelf, 4 bells, high shelf, high cut); chirp method with PUX's quality line.

13. **Major. ENG-32, ENG-55. Imported stems drift apart when the tempo is fixed after import.**
   Problem: unwarped clips are anchored in ticks but their audio is not stretched. The roadmap case: import O11 Session stems, then set the correct project tempo. Every stem start scales by the tempo ratio, so a stem starting at 10 s moves to 13.3 s at 120 → 90 BPM, and the stems no longer line up. Also, BWF time references are often absolute (Pro Tools sessions start at 01:00:00:00), so ENG-55 drops stems an hour into the song.
   Fix: (a) on multi-file import, place stems relative to the earliest time reference in the batch; (b) offer "set project tempo first" when import metadata carries a tempo; (c) changing tempo with unwarped audio clips in the project asks "keep audio in place (seconds) or move with the grid (beats)". Test: import 4 stems with staggered BWF starts, change tempo, stems still null against the original mix.

14. **Major. ENG-4 and Depends on. Cross-origin isolation has costs the spec does not list.**
   Problem: COOP `same-origin` cuts `window.opener` for OAuth sign-in popups. COEP `require-corp` blocks third-party images (avatars from Google/GitHub), embeds and any CDN without CORP/CORS. `COEP: credentialless` would ease this but Safari does not support it (MDN compat data). These hit sign-in, presence avatars and blob URLs, not just the engine.
   Fix: list in Depends on: redirect-based sign-in (no popups), avatars proxied or served same-origin, all blob and asset responses with CORS or CORP, and a CI test that loads every page and asset with isolation on in all four browsers.

15. **Major. ENG-110, ENG-112. No bulk load path and no global-edit spike test.**
   Problem: opening a project, previewing an old version (PUX-142, < 5 s) or restoring one rebuilds the whole `EngineProject`. Replaying it as thousands of id-field-value diffs on the control worker has no time target. Separately, a collaborator's tempo change (PUX-72, applied within 500 ms) invalidates all 32 tracks at once, and the spec only tests single-edit spikes.
   Fix: add "load full snapshot into EngineProject in ≤ 300 ms for R32 on machine A" (binary snapshot, not diffs) and "swap to another version during playback with ≤ 100 ms silence". Add a test: remote tempo change during R32 playback, zero late blocks.

16. **Major. ENG-68, ENG-69, Summary. Memory budget is understated for an 8 GB machine A.**
   Problem: the summary says "about 1 GB". The spec's own numbers: engine heap up to 900 MB, 4 parallel media workers × 256 MB, renderer 256 MB + 256 MB GPU, plus Loro and the browser: about 2.5-3 GB in one tab, on an 8 GB Windows laptop that also runs Chrome tabs and Zoom. Shared Wasm memory must declare its maximum up front; growth with threads forces Emscripten's slower growable-heap access paths, and Wasm memory never shrinks, so ENG-70's recovery frees nothing to the OS.
   Fix: set a whole-tab budget (proposal: ≤ 1.8 GB for R32) with a test on machine A with 10 other tabs open. Allocate engine memory once at start (no growth during a session), cap media workers at 2 in parallel, and make the page cache the elastic part. State Safari's maximum shared memory as a spike result (Q13).

17. **Major. ENG-21, ENG-64, ENG-65, ENG-66, Q11. Load and dropout measurement methods are missing.**
   Problem: the late-block counter sees engine misses only, not output underruns. The audio-thread percentiles need a high-resolution clock inside the AudioWorklet, but HR-Time's `performance` is defined for Window and Worker scopes, not worklets (verify per browser); `Date.now()` is too coarse. As written, ENG-64 and ENG-66 cannot be measured in the browser.
   Fix: Chrome 146+ exposes `AudioContext.playbackStats` (experimental) with underrun counts: use it there and feed PUX-181's dropout counter. Elsewhere, time the audio thread from a shared-memory counter written by a worker, or measure in the native build and keep the loopback gap detector for release checks. Make Q11 a spike task with this plan.

18. **Minor. Browser gap table (section 1) is stale and disagrees with product-ux section 16.**
   Problem: WebCodecs `AudioDecoder` ships in Safari 26 (Chrome 94, Firefox 130). `outputLatency` is Safari 18.4+ and Firefox 70+. `setSinkId` is Chrome/Edge 110+ only. `getOutputTimestamp` is in all four (Safari 14.1+). WebGL2 in OffscreenCanvas is Safari 17+, so the renderer can run in a worker everywhere (ENG-102 test only names Chrome and Firefox). Firefox ignores `latencyHint` (not supported per MDN), which matters for ENG-15.
   Fix: one shared table in one spec, each row with a source and check date. Use WebCodecs plus a permissive MP4 demuxer to close Q2 (AAC/M4A) instead of `decodeAudioData` (verify demuxer licence).

19. **Minor. ENG-52 vs ENG-36. int16 storage breaks the resampling test.**
   Problem: a 16-bit 44.1 kHz file resampled to 48 kHz and stored back as int16 is re-quantized (noise around −98 dBFS), so it cannot match the reference "within −100 dBFS".
   Fix: int16 only when no rate conversion happened; otherwise float32.

20. **Minor. ENG-96. Output safety clip at +6 dBFS protects nothing.**
   Problem: +6 dBFS is louder than full scale; the OS mixer clips anyway; with the limiter off a feedback blast still reaches ears at full scale.
   Fix: hard-clip at 0 dBFS and add a "sudden loudness" guard (output above −3 dBFS RMS for 500 ms after a monitoring change mutes and warns). Links to item 10.

21. **Minor. ENG-10 vs ENG-13. `Atomics.notify` on the audio thread may take a lock.**
   Problem: engines implement notify with a waiter list behind a mutex (true of V8's futex emulation; verify per engine). That contradicts "never locks a mutex".
   Fix: workers poll with `Atomics.wait` timeouts of 1-2 ms while playing, or the audio thread sets a flag and the control worker notifies. Measure audio-thread cost of each option in the spike.

22. **Minor. Vague or untestable requirements.**
   - ENG-85 "the documented tolerance": give a number.
   - ENG-63 "scaled by a calibration factor": define how the factor is computed.
   - ENG-78 test has no pass mark: give one (for example ≤ 25 ms Chrome on machine B).
   - ENG-91 "excluding the master limiter if disabled in one": unclear; state the exact comparison.
   - ENG-116 "next loop pass": what if loop is off? Say "within one quantum after its pages are ready, with a 10 ms fade-in".
   - ENG-104 has no per-browser pass rule; ENG-112 "measured end to end" has no number.

23. **Minor. Scope creep beyond the agreed roadmap.**
   ENG-26 tempo ramps and signature changes (PUX-73 puts them out of R1), ENG-92 loudness normalization, FLAC and Opus export, 96 kHz support (ENG-3), CJK/emoji fallback fonts (ENG-109, a CJK font alone can be 10+ MB against ENG-8's size gate), MIDI file import (ENG-58), two Windows toolchains (ENG-97).
   Fix: mark each "engine-ready, not in R1" or cut. Keep Freeze (ENG-67): it is the escape hatch for the 32-track target.

24. **Minor. ENG-98 vs ENG-110; Depends on. `dawrender` needs Loro natively.**
   Problem: "Neither Wasm module links Loro", but native `dawrender` reads a Loro snapshot, so the native build must link Loro (Rust, C FFI) or use a converted format. Also every Depends-on item points to collab-data.md, which does not exist yet.
   Fix: state that the native build links Loro through its C API, or that collab-data exports an engine snapshot format. Block spec sign-off on collab-data.md.

25. **Minor. ENG-80 vs PUX-88. Collaborators cannot see a growing recording.**
   Problem: PUX-88 shows a growing "Recording" clip to others within 1 s; the engine emits only `recording_done`. Also the take is uploaded as 32-bit float WAV (about 230 MB per 10 min stereo).
   Fix: emit `recording_progress {temp_id, start_tick, frames}` every 500 ms for the shell to write a placeholder. Upload as FLAC 24-bit (lossless for 24-bit interfaces, about half the size); keep the float file locally.
