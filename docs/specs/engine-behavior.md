# Engine behavior spec (EB)

How Togeda's C++ engine (`native/rt`, `native/include/daw`) must behave, written as rules a test can check.
Each rule says what a Pro Tools, Logic or Live user expects, where it comes from, and the test that checks it.
Requirement IDs are `EB-<area><n>`; test files under `native/tests/engine/` name them in their checks.

Units: frames at the engine rate (48 kHz unless a rule says otherwise). A block is what `Player::process` renders
at once (at most 128 frames); a buffer is what the device asks for (64 to 2048, several blocks).

Reference manuals: Pro Tools Reference Guide (PT), Logic Pro User Guide (LP),
Ableton Live 12 Manual (AL).

## T. Transport

| ID | Rule | Why (reference) |
|----|------|-----------------|
| EB-T1 | Play from frame P: the first output sample is song frame P. The engine adds no latency of its own when no plug-in is in the path. | PT "Playback starts at the cursor"; a DAW with no plug-ins is sample-exact to the timeline. |
| EB-T2 | While playing, the position advances by exactly the frames rendered; after N blocks of any sizes adding to F, position = P + F. | No drift between the playhead and the audio (PT, LP). |
| EB-T3 | The audio at frame X is the same whatever the block size and however the render is split (128, 64, 37, 1 frame blocks give identical samples, declick aside). | Buffer size changes latency only, never the sound (LP "I/O Buffer Size"). |
| EB-T4 | With declick on, play, stop and a locate while playing fade over `kDeclick` (128 frames): no step in the output larger than the audio's own slope. Export leaves declick off and is the song exactly. | Ardour/PT declick the transport; bounces must not be faded. |
| EB-T5 | Stop leaves the position exactly where the last heard sample was (no rounding to a block or beat). | Leo 2026-11-30 "should be exact moment"; Live and LP. |
| EB-T6 | Stopped, the engine outputs silence and zero meters; it never reads clips. | All DAWs. |
| EB-T7 | A locate while playing jumps on the next block; the audio after the jump is the song at the new frame. | PT/LP click in the ruler while playing. |
| EB-T8 | An edit while playing (new snapshot) changes what is heard from the next block, crossfaded over `kDeclick` only where the audio under the playhead changed. | Leo 2026-11-29, live edits 7. |

## L. Loop

| ID | Rule | Why |
|----|------|-----|
| EB-L1 | With loop on and the playhead inside [start, end), playback reaches end and continues at start in the same block: no gap, no repeated or skipped frame, even when end falls mid-block. | Live/LP cycle: seamless loops. |
| EB-L2 | A loop of any length, including shorter than a block and not a multiple of the block, plays exactly: frame k after the wrap is start + k. | Short loops in Live's Session View and LP cycle. |
| EB-L3 | A playhead before the loop start plays through into the loop; one past the end plays on and does not wrap (LP/Live: cycle only affects a playhead that enters it). | LP "Cycle area"; AL "Loop Switch". |
| EB-L4 | At the wrap, a sound that ends at loop end fades out under the start, and the loop start's downbeat plays at full level (not softened). | Player `fadeNewFull_`; LP cycle declick. |
| EB-L5 | Turning the loop off while playing continues past the old end without a jump. Changing the loop bounds while playing takes effect at the next wrap. | Live, LP. |
| EB-L6 | Looping N times gives N identical copies of the loop's audio (no drift, a block-size-independent result). | Loop recording relies on it. |

## TM. Tempo map, bars and click

| ID | Rule | Why |
|----|------|-----|
| EB-TM1 | Steady tempo: quarter at frame f = f * bpm / (60 * rate). | Definition. |
| EB-TM2 | A step at frame F: before F the old tempo, from F the new; quarters are continuous across F. | PT tempo events; LP tempo track. |
| EB-TM3 | A linear ramp from b0 to b1 between quarters q0 and q1: tempo is linear in quarters (beats), and frame-to-quarter is the integral (continuous, monotonic, invertible). | Leo: ramps move with the beats; LP tempo curves. |
| EB-TM4 | Signature changes land on bar lines; `barAt` gives the bar start and the signature for any quarter. 6/8 counts eighths: a bar is 3 quarters. | PT meter events. |
| EB-TM5 | Click: one hit per 1/den note, accent on each bar's first beat, sample-accurate (offset = the frame the beat falls on, rounded the same way at any block size). A beat on a block edge is heard exactly once. | PT Click; LP metronome. |
| EB-TM6 | The click follows the tempo map (steps, ramps, signatures). | All three. |
| EB-TM7 | Count-off length is N bars of the tempo and signature at the record start. The song's first frame comes one beat after the last count tick, plug-in tracks too: their cue (EB-P2) runs during the count. | PT Countoff. |
| EB-TM8 | The click never goes into exports, takes or meters (output only). | Leo 2026-12-02. |
| EB-TM9 | Plug-ins see the tempo, bar and beat of each send block's first frame (`BridgeSendSlot` bpm, beat, bar, sig) from the tempo map. | VST3 ProcessContext / AU host callbacks. |
| EB-TM10 | What a plug-in reads is that: a CLAP plug-in's transport (song position in seconds and beats, tempo, signature, bar start, bar number, playing, loop) matches the tempo map at each block's first frame through ramps, steps, signature changes, a loop wrap and a locate (`transport-probe-test`, the test CLAP plug-in's `TEST_CLAP_PROBE` file). | Ardour's and pluginval's transport checks. |

## M. MIDI timing

| ID | Rule | Why |
|----|------|-----|
| EB-M1 | A note on goes to the instrument at the exact frame of the note's start within its block; note off at its end. Same frames at any block size. | Sample-accurate MIDI (Live, LP, PT). |
| EB-M2 | At one frame, note offs come before note ons (a repeated note retriggers rather than being cut), and controllers come after the offs and before the ons. | Every host. |
| EB-M3 | Chase: after play or a locate into a long note, the instrument gets a note on at the play frame for every note sounding there, and each controller's value there (its last change before the frame, else its first value). | PT/LP MIDI chase; Live. |
| EB-M4 | Nothing hangs: every note on gets a note off, also across a stop, a locate, a loop wrap or an edit that removes the note (`soundingPitches`, `held`). | Stuck notes are the classic DAW bug. |
| EB-M5 | When a block has more events than fit, note offs are kept first, then ons, then controllers thinned to their latest value; order in time is kept; what's dropped is counted. | `fitEvents`. |
| EB-M6 | At a loop wrap, notes still held at the loop end get their note off at the end frame, and the loop start's notes play at the start frame in the same block. | Live loop of a MIDI clip. |

## P. Plug-in hosting (Bridge streams)

| ID | Rule | Why |
|----|------|-----|
| EB-P1 | Latency compensation: a track's processed audio is heard at the same timeline frame as its dry audio would be, whatever the chain's latency (the bridge returns every sample at the position it went in). | PT ADC, LP PDC, Live delay compensation. |
| EB-P2 | At play, the engine holds silence (`prepare` false) until each stream's first audio is back, at most `kCueMax`, then plays from the play frame. | Starting with plug-ins primed. |
| EB-P3 | A block that is not back in time plays the track dry for that quantum and counts one dropout per run; never silence (a return plays silence: a dry reverb return would double the tracks). | Host critique 3. |
| EB-P4 | A play starts its epoch `kPreroll` before the play frame so reverbs and delays ring at the first heard sample. A soft restart while playing (a locate, a loop change) keeps the plug-ins' state and leads in by one `kBridgeBlock`; outboard gear with a cue keeps the full pre-roll. | PT pre-roll. |
| EB-P5 | A loop change the stream can follow keeps the stream (no restart, plug-in state kept); a change it can't follow restarts with the soft flag. | Leo 2026-11-29 live edits 6/9. |
| EB-P6 | A send block carries the instrument's note and controller events at their frames within the block (EB-M1 for plug-ins). | Instruments. |
| EB-P7 | Routing levels: a return or a track others play into waits for its sources' processed audio, so a chain of N plug-in levels plays correctly (each level is one more round trip ahead). Main's plug-ins hear every processed track. | Pro Tools aux/bus chains. |
| EB-P8 | A plug-in that adds gain 1 and latency L leaves the mix bit-identical to no plug-in (once primed). | Null test, what PT users run. |
| EB-P9 | Hardware Instrument's MIDI Clock: tick k at quarter k / 24 of the song's tempo map (within a frame on steady tempo and steps on a block's edge; a block plays at its first frame's tempo, so after a step inside a block its ticks are off by up to the block times the tempo ratio, 512 frames for 120 to 30 BPM at the engine's 128, until the next block), each tick once and in order across steps and ramps, at any block size and Engine Rate; after a locate, a loop going round or a tempo map changed under the playhead (the beat more than a quarter note from the clock) it starts again on a sixteenth with Song Position (k / 6, held at 16,383). Tested by `native/tests/midi-clock-test.cpp`. | Ardour's MIDI clock tests; Logic's and Live's sync to outboard sequencers. |
| EB-P10 | Stop's tails (#850, #921): after Stop every chain rings on from its plug-ins' state until quiet (at most 10 s), mixed as playback mixed at the stop frame: the track's fader, pan and VCA with their automation there, its mute and solo, its sends, the groups and returns it plays into (their chains take it in) and Main's chain and volume (its automation there). Right after Stop the tail's level equals the level just before (a steady sound within 1 dB); a muted or soloed-out track gives none. The handover is the player's straight 128-frame fade-out under the tail's quarter-sine fade-in (within about 1.7 dB, no click). The live instrument while stopped goes the same way. Tests: native/tests/native-stop-tail-test.cpp. | Live, Logic and Pro Tools let effects ring on after Stop, at the mix's level. |

## R. Routing and mixing

| ID | Rule | Why |
|----|------|-----|
| EB-R1 | Fader law: 0.8 → 0 dB, 1 → +6 dB, about -60 dB just above 0.001, silence at 0.001 and below. | values.ts; Live's fader. |
| EB-R2 | Pan is a balance law, unity at center: a centered stereo track is unchanged; full left leaves the left channel at unity and silences the right. | Live/LP stereo balance. |
| EB-R3 | Solo (Live's rules): a soloed track silences the others and their sends; returns stay audible. A soloed return silences other returns and unsoloed tracks' own outputs; sends into it keep running. | AL "Solo"; PT solo-in-place. |
| EB-R4 | Mute on a track others play into silences them too; solo keeps every track a soloed one plays into or that plays into it. | Live groups. |
| EB-R12 | Solo beats mute (Leo 2026-12-08, "play solos even if group/track is off"): every group or track a soloed track plays into by its Output is heard even while muted (activator off), and a muted VCA doesn't hold the soloed track; the soloed track's own Mute still mutes it (#855); their other inputs stay silent. An Inactive track stays silent. The snapshot writes these tracks unmuted (`fill::solo_lifts`). Tests: crates/snapshot/src/fill.rs `solo_tests`. | Live, Pro Tools and Logic keep a muted track silent; Leo's pick. |
| EB-R5 | A route that would close a loop is dropped (in track order) and that track plays to Main. | No feedback (PT won't allow it either). |
| EB-R6 | Pre-fader sends ignore the fader and pan; post-fader sends follow both. | PT/LP send modes. |
| EB-R7 | Automation is straight lines between points, flat before the first and after the last. The engine reads a lane at each block's two ends and ramps between (player.h), so it is exact at block edges; inside a block that holds a lane corner, or on a volume lane (the fader law isn't linear), the result depends on the block grid (open: see Known issues). | AUT spec; all DAWs. |
| EB-R8 | Fader, pan, send, mute and solo changes ramp (no zipper or click): faders, pans and sends follow a 5 ms time constant; mute and solo gates are linear over 256 frames. | Ardour declicked gain. |
| EB-R9 | Summing is plain float addition: N identical tracks at unity sum to N times one (no hidden limiter or normalising). | Leo: no master limiter. |
| EB-R10 | VCA gain multiplies its members' faders; a VCA lane automates it. | PT VCAs. |
| EB-R11 | Cue (Solo/Cue switch in Cue mode, PFL): a cued track's or return's audio after its plug-ins and before its fader, pan, mute and solo is summed into the cue bus at the cue volume; Main is unchanged. A track heard on the cue alone (a sound surfed with Preview to Cue) leaves Main and its sends while there is a cue bus. The bus is playback only and plays on Cue Out, a second pair of the output device; exports, prints, takes and Main's meters never hear it (its own Cue meter does). With Preview to Cue or Click to Cue ticked and Cue Out playing, the browser's previews and the Click play on Cue Out only, else on Main as before. Tests: native/tests/engine/routing_test.cpp (EB-R11), native-click-test, native-out-test (TOGEDA_OUT_WAV keeps the cue pair in `<file>-cue.wav`), crates/snapshot/tests/native.rs. | Live's Cue. |

## X. Render and export accuracy

| ID | Rule | Why |
|----|------|-----|
| EB-X1 | An export of the mix is the playback of the song with declick and live controls off, sample for sample. | "What you hear is what you get" (PT Bounce, LP Bounce). |
| EB-X2 | Every file starts at frame 0 and has `exportLength` frames (to the last clip end). | MVP rule; files line up in another DAW. |
| EB-X3 | AsHeard stems of every track and return that reach Main sum to the mix (float tolerance). | LP "Bounce all tracks"; stems null against the mix. |
| EB-X4 | ForMixing stems are pre-fader, pre-pan, unity; a track whose clips read one channel exports mono. | Export review. |
| EB-X5 | 24-bit and 32-bit float: no dither, 24-bit clamps at full scale; 16-bit adds TPDF dither of ±1 LSB, the same noise every export. Overs are counted. | PT/LP bounce options. |
| EB-X6 | WAV headers are valid (PCM 16/24, float with fact), RF64 past 4 GB. | Interop. |
| EB-X7 | 48 → 44.1 kHz: length = ceil(in * 441 / 480), no delay (a click at frame n lands at n * 44100 / 48000), flat to 20 kHz, ≥ 80 dB stop band. | Files line up. |
| EB-X8 | Loudness: a 997 Hz sine at -20 dBFS on both channels reads -20.0 ±0.1 LUFS integrated; true peak of a 0 dBFS sine ≤ +0.1 dBTP above its sample peak at 48 kHz for a quarter-rate sine. | ITU-R BS.1770-4, EBU Tech 3341 test signals. |
| EB-X9 | An export is deterministic: two runs give the same bytes. | Same file twice (render torture). |
| EB-X10 | A render is the one kept in the repo: a mix, an AsHeard stem, a ForMixing stem, a return's stem and the test tone's notes match `native/tests/engine/golden/*.flac` within 2 steps of 24 bits (`golden_render_test`); a change meant to change the sound records them again (`TOGEDA_GOLDEN_RECORD=1`) and says so. | Hydrogen's reference exports; Surge's golden output. |

## B. Performance budgets (benchmarks, nightly)

Measured by `native/tests/engine/engine_bench.cpp`, one JSON line per measure for the nightly run's perf.json.
Budgets are guards a nightly run fails on; numbers are recorded night to night.

| ID | Measure | Budget (CI Mac Studio / Linux runner) |
|----|---------|----------------------------------------|
| EB-B1 | Player::process, 128-frame block, 16 / 64 / 256 stereo tracks with clips, fades, automation and two returns: mean and p99 µs per block | p99 under 25% of the block's real time (667 µs of 2,667 µs) at 256 tracks (254 tracks + 2 returns: kMaxTracks counts returns) |
| EB-B2 | The same at 64-frame blocks (buffer 64) | p99 under 333 µs (25% of 1,333 µs) at 64 tracks |
| EB-B3 | BridgeStreams::prepare + Player::process with 16 / 63 plug-in lanes (kBridgeLinks 64 incl. a return) (instant fake bridge) | p99 under 25% of the block |
| EB-B4 | Export of a 64-track, 3-minute song: real-time factor | ≥ 50x real time |
| EB-B5 | MIDI: noteEvents for a track of 10,000 notes, per block | p99 under 20 µs |
| EB-B6 | Engine latency: frames from Play to the first song sample with no plug-ins | 0 frames (EB-T1) |
| EB-B7 | Plug-in cue at Play with a chain latency of L (fake bridge answering at once) | ≤ L + 2 blocks + kBridgeBlock, never over kCueMax |
| EB-B8 | No allocation on the audio thread in any of the above (rt_alloc.h hooks) | 0 |

## Known issues found by these tests

- **Plug-ins were told the wrong bar at a bar line (EB-TM10). Fixed.** The send block carries the bar's start as a
  whole number of 1/960 quarters behind the beat, so a block starting a hair before a bar line (a ramp's beats aren't
  whole ticks) came out a tick after it: `barOf` gave the next bar's start while the beat was still in the last, and
  after a loop wrap a bar start one bar early. It now rounds the bar start to the signature's beat grid
  (`native/wire/Protocol.h` `barOf`).
- **A CLAP plug-in's bar number counts every bar at the current signature (EB-TM10, open).** The block header carries
  no bar count, so the host divides quarters by the bar length now in force; after a change from 4/4 to 3/4 the count
  is right only when the earlier bars' quarters divide evenly. Fix option: send the bar number in the header.

- **Automation depends on the block grid (EB-R7, EB-X1).** Volume and pan lanes and clip gain lines are read at
  each block's ends and ramped straight between them. An export on the 128-frame grid matches playback at 128-frame
  blocks exactly, but playback at a 64-sample buffer, or an export of a range that doesn't start on the grid, differs
  by up to 3e-3 (about -50 dB) under a moving volume lane, and about 2e-6 under a clip gain line.
  `render_accuracy_test` reports it as KNOWN BUG. Fix option: read lanes on a fixed 128-frame grid of timeline
  frames (or per sample on a volume lane's corners), so every block size gives the same samples.
- **A click on a tempo step inside a block landed late (EB-TM5/TM6). Fixed.** `clickHits` placed a beat by a
  straight line through the block, so a beat on a tempo step inside the block came up to several frames late (4 at a
  37-frame block, 120 → 60 BPM). It now finds the frame from the tempo map (`native/rt/metronome.cpp`).
- **A note off with no note on (EB-M3, open, harmless).** Chasing at a frame where a note ends exactly sends that
  note's off at the play frame, though its on was never sent. Instruments ignore it.
- **MIDI Clock left the song's beats after a tempo change (EB-P9). Fixed.** Hardware Instrument counted its ticks
  from frame 0 at the block's tempo, ignoring the tempo map: after a step from 120 to 150 BPM at bar 3 its ticks (and
  the synth's beats) were up to 38,400 frames (0.8 s) off and the tick count jumped; after a ramp, 4.6 s off. It now
  counts quarters on the map (`native/plugin_host/MidiClock.h`) and sends every tick once.
