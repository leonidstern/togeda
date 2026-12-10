# The nightly

**Every test, every night, and the numbers that say whether Togeda got slower.**

`.github/workflows/nightly.yml` runs at 02:30 UTC on the Mac Studio's heavy runner copy (`togeda-mac-heavy`), so it
costs no Actions minutes and never holds up a pull request. A night when main didn't change is skipped; Actions ›
Nightly › Run workflow runs it by hand (any branch, `force` to repeat a tested commit). It takes about 9 minutes
warm (more after a change that rebuilds `native/`). The run is red when a test fails; a slowdown is a warning in its summary, never a failure. The results folder
is the run's artifact for a day.

The same script runs on any computer:

```sh
tooling/nightly/run.sh                       # everything, into nightly-results/<date>
NIGHTLY_ONLY="native perf" tooling/nightly/run.sh /tmp/n   # some steps
```

## What runs

| Step | What | Time |
|---|---|---|
| `rust` | `cargo test` of every default crate but the app (`togeda-macshell` on a Mac), then `togeda-play` (the player heard through `TOGEDA_OUT_WAV`) | 5 min |
| `gpui` | the GPUI editor's own tests, `-p gpui-timeline --lib --tests` (Mac only) | 3 min |
| `torture` | `midi_torture` with 6,000 rounds in release (`TORTURE_ROUNDS`), then `undo_everything` with 10 rounds on the day's seed (`UNDO_ROUNDS`, `UNDO_SEED`), then `kill_recover` with 150 kills (`KILL_ROUNDS`, `KILL_SEED`), then the property tests `undo_interleaved`, `load_fuzz` and `midi_in_fuzz` with 1,000 runs each (`PROPTEST_CASES`) | 5 min |
| `native` | the whole `native/` tree in Release, then `ctest`: labels `engine`, `bridge` and `nightly` | 10-20 min build, 2 min tests |
| `sanitize` | one sanitizer build of `native/` a night, in turn, then `ctest` of the same labels (below) | 15-25 min build, 10 min tests |
| `fuzz` | each cargo-fuzz target in `fuzz/` and the MIDI byte parser's libFuzzer build for 2 minutes (`FUZZ_SECONDS`), from what earlier nights kept | 10 min |
| `perf` | `perf-native.mjs` (Mac), `perf-engine.mjs` and `perf-cli.mjs`, then `tooling/nightly/baseline.mjs` | 5 min |

## Sanitizers, golden renders, the transport probe, kills

Picked from what open-source DAWs and plug-in hosts test with (Leo 2026-12-04, recs 1-5 of the testing survey):

- **Sanitizers** (`sanitize`): `-DTOGEDA_SANITIZE=address` (AddressSanitizer with UndefinedBehaviorSanitizer),
  `thread` (ThreadSanitizer) or `realtime` (RealtimeSanitizer) builds the whole tree; the day of the year picks one
  (`NIGHTLY_SANITIZE` names it, `=0` skips). `sanitizer_canary` must be stopped by it (`WILL_FAIL`), so a build where
  the sanitizer isn't armed is red. RealtimeSanitizer stops a test when code marked `DAW_NONBLOCKING` locks, allocates
  or makes a system call while it runs; `DAW_RT_TRUSTED_BEGIN/END` turn it off for their span (`daw/rt.h`). It needs
  Clang 20+ (Homebrew's `llvm` on a Mac; without it the step says skipped). `native-dropout-test` stays out (it
  measures time); third-party code's undefined behavior is suppressed in `tooling/nightly/ubsan.supp`, one line each.
  Under ThreadSanitizer `rt_alloc.h` counts no allocations (its runtime owns operator new).
- **Golden renders** (`golden_render_test`, label `engine`, CI too): a mix, three kinds of stem and the test tone's
  notes rendered from made-up sources and compared with `native/tests/engine/golden/*.flac` within 2 steps of 24 bits.
  A change meant to change the sound records them again with `TOGEDA_GOLDEN_RECORD=1 build/golden_render_test
  native/tests/engine/golden` and says so in its pull request.
- **Transport probe** (`transport-probe-test`, label `bridge`): the CLAP test plug-in writes every block's transport
  to the file in `TEST_CLAP_PROBE`, and the test checks song position, tempo, signature, bar start, bar number, playing
  and loop against the tempo map through ramps, steps, signature changes, a loop and a locate.
- **Kill and recover** (`crates/editor_core/tests/kill_recover.rs`): a child process edits, keeps the hidden copy and
  saves; it is killed with SIGKILL at random moments, and the next launch must open the file and the copy, offer
  Recover exactly when the copy is newer and bring back every kept edit.

## Property tests and fuzzing

Leo 2026-12-06 ("yes" to property tests for undo, fuzzing project loading and MIDI input, and an audio-thread check
that fails):

- **Property tests** (proptest; `cargo test` runs a few dozen cases each, the nightly 1,000): `undo_interleaved`
  (crates/project) mixes random edits, Undos, Undo History jumps and Redos and checks the project against a plain
  history list after every press; `load_fuzz` (crates/editor_core) writes odd values into real projects (any key of
  any map, tree nodes moved or deleted), saves them and opens them as the app does, snapshot included; `midi_in_fuzz`
  sends any controller messages through MidiIn, MIDI Map and takes into a real project and checks what lands is valid
  MIDI. A failure is shrunk to the shortest input that still fails and kept in the test's `.proptest-regressions`
  file, which reruns it first: commit that file with the fix.
- **Coverage-guided fuzzing** (`fuzz/`, cargo-fuzz; not a workspace member, needs `rustup toolchain install nightly`
  and `cargo install cargo-fuzz`): `togeda_file` (a .togeda's bytes opened as the app opens one), `midi_file` (MIDI
  file import), `midi_in` (controller messages into takes), `app_message` (the engine's messages to the editor).
  `cd fuzz && cargo +nightly fuzz run --no-cfg-fuzzing togeda_file -- -max_total_time=300` (loro 1.19 doesn't build with `cfg(fuzzing)`). The nightly keeps each target's corpus in
  `~/.togeda-nightly/fuzz/<target>` so it grows; a crash's input lands in the results folder.
- **The MIDI byte parser** (native/io/Midi.cpp): `midi-parser-fuzz-test` (label `bridge`, 20,000 random streams in
  half a second) checks every message it passes on is complete, valid MIDI and the same however the bytes are split
  into packets; `-DTOGEDA_FUZZ=ON` with a Clang that has libFuzzer (Homebrew's `llvm`) builds `midi-parser-fuzz`, the
  coverage-guided one.
- **The audio thread at build time**: with Clang 20+ (Apple Clang 21 in Xcode 27) a lock, allocation, wait or static
  local inside a `DAW_NONBLOCKING` function is a build error (`-Werror=function-effects`), so CI fails on it. A call
  the compiler can't see into that is safe goes between `DAW_RT_UNSEEN_BEGIN/END` (diagnostics only, RealtimeSanitizer
  still checks it) or, if RealtimeSanitizer must look away too, `DAW_RT_TRUSTED_BEGIN/END`; `daw::rtIs(s, "text")`
  compares a string without char_traits. RealtimeSanitizer (`sanitize`, one night in three) checks the same code while
  the tests run; it needs Homebrew's `llvm` on the Mac Studio.

Not in the nightly, on purpose: the native app's workflow scripts and guide pictures (UI tests stay local:
`local-tests.sh --native`), `plugin-reopen-test` (it opens every installed plug-in, iLok windows included) and the
browser e2e tests (`local-tests.sh`).

## Where a new test goes

- **Rust**: a `#[test]` in the crate, or a file in `crates/<crate>/tests/`. `cargo test` finds it; nothing to register.
  A test that needs release speed or a long run reads a size from the environment and keeps a short default for CI.
- **C++ in the engine** (`native/tests/engine/`): `add_executable` + `add_test` in `native/CMakeLists.txt`'s engine
  block. CI's `engine-native` job and the nightly both run it.
- **C++ in the app** (`native/tests/`): add its name to the `bridge` list (fast, also run by `bridge.yml` once listed
  there) or to the `nightly` list (slow, fuzz, longer than about 10 s: nightly only). Both register with ctest.
- A test passes or fails by its exit code and prints `FAIL <why>` on the first line that failed.

## Where a new bench goes

Numbers go into `perf.json` through `web/scripts/perf-lib.mjs`: `metric(value, unit, better, noise)` and
`record(section, metrics)`. Three scripts collect them:

- `web/scripts/perf-engine.mjs`: the C++ engine (`player_bench` best of 7, `round2_bench` best of 3, and
  `engine_bench`'s JSON lines once it is in the tree: each `{"bench", "mean_us", "p99_us", "budget_us", "ok"}` becomes
  two numbers, and a missed budget is a warning). `round2_bench longpeaks` is a 2-hour stereo file's peaks, what a film
  mix costs before its waveform shows. In a full native build (the nightly's `build-nightly`) `native-edit-bench` adds the
  engine while editing: a snapshot every 30 ms on 5,000 clips played from disk (setSong, the output's cycles, CPU);
  `native-load-bench` stays by hand, it takes every core. A new engine bench prints one row per measure and gets parsed here.
- `web/scripts/perf-native.mjs`: the editor (opening a 100 x 50 project, one edit, a tempo change, the window
  offscreen: open, a frame's work, a frame to pixels). `bench --history` makes 2,000 edits, then times save and open
  and gives the file's size (a long history is what Loro's memory grows with). `mkproject --views` (32 MIDI tracks x 16
  full scenes, a clip of 20,000 notes) gives Session View's and the piano roll's frames, `shots … plugins:2000` the
  browser with a big studio's plug-ins and `mkproject --chat 1000` the Chat's. `bench --history` then adds 100 agent runs
  and times what turning on an agent feature costs (the walk for agents' runs and `what_is_left`). A new editor measure is a
  `key=value` line from `bench` or `shots`, added to its `metrics`.
- `web/scripts/perf-cli.mjs`: `togeda` for agents. `togeda info` on the big project alone (a new process opens the
  file) and through `togeda serve` (it stays open), first and median of 10. And two user devices' CPU (an effect, a
  four-voice synth with every voice sounding) from `togeda device test`, as microseconds a 128-sample block at 48 kHz:
  devices run in the app's audio thread, so a slow one makes dropouts. `togeda loop` on a minute of made-up drums,
  `togeda similar` over 40 files cold and cached (one file's fingerprint from the two), `togeda export --dawproject` of
  mkproject's demo, and `io_bench` (crates/editor_core/src/bin): opening that DAWproject and the big project's AAF round
  trip (sequence, write, open). Its server runs in a home folder of its own.

More (Leo 2026-12-07, "do recs" 1, 3, 4, 6, 9 on what still had no number): perf-native gives Track View's frame with
12 full cards (`mkproject --cards 12`: 24 parameters each kept in the project, so no engine is needed), drags on the
timeline press to drawn (`shots timed:drag…`: the session's first edit apart, then the median of 3 clip moves, fades,
edge trims and Option-copies) and the app's start (`crates/app/macos/launch-bench.sh` on the Mac's Togeda Edge: size and
time to main, plus first window, engine ready, project open and memory where there is a window server); perf-cli gives
the Demo Song's mix bounced with no plug-ins, with two Apple AUs printed and Commit Track (with the headless plug-in
host), and `listen`, `music` and `compare --deep` on it.

Visual fluency (Leo 2026-12-07, "do recs" 1, 3, 5, 6 on the fluency profiles; not 2 pacing, 4 GPU time, 7 signposts):
perf-native runs two-second motions through `shots run:<kind>`, one input a frame at 120 Hz with 8 ms of clock between
frames: on the big project a scroll, a Cmd+wheel zoom in and out, a clip carried across the window and back, the Detail
View's edge up and back and playing (the playhead moving, the page turning, the meters); on the full Session View a
scroll and playing with a scene launched. Each frame is timed as the app pays for it (its input and what that queued,
then the frame; work sent off the window's thread left out, as in `timed:`), giving p50, p99 and the frames over 8.3 ms
(a 120 Hz frame). Jumps count frames where a control changed size when the motion doesn't size it or moved other than
the rest that moved (Leo's no-layout-jumps rule as a number; words, clips, lanes and anything cut by a scroll are left
out); a jump fails nothing yet but is flagged night to night. Wave flips: the big project's zoom again with
`media:fake` (peaks as the media store writes them, samples on call), from 100 px a beat in past the finest peak and out:
frames where a clip's waveform went from its samples to its peaks for a frame or two and back (the zoom flicker). The clock moves on without running work inline
(`advance_clock` did, and waited there for real threads: a 26 ms frame that wasn't the app's). The steps' order fixes
the fake clock, so the 5 s backup tick (housekeeping.rs, on the window's thread, about 20 ms on the big project) lands
in the clip drag every night. The real window on a screen is a by-hand check: `node crates/app/macos/present-bench.mjs`
with Togeda open records Instruments' Animation Hitches for 10 s while you do the motion and prints the refresh rate,
the time between frames the display showed (p50/p95/p99), late frames and Togeda's hitches.

Waste (Leo 2026-12-07, "write benches on speed, waste cleanup"): the shots binary counts allocations, so every `frame`
also gives `frame.allocs` and `frame.alloc_kb` (what drawing one frame allocated); perf-native records them for the
arrangement, Session View and the piano roll at rest, where a still frame should allocate little. `bench --leak` opens
the big project 200 more times and makes 100 undo/redo rounds of 50 edits, and gives the memory each added (opens should
add nothing; undo adds the history's own operations, about 1.5 MB). perf-engine adds the engine's CPU stopped and
playing with no edits, what it costs doing nothing. The window's idle frames aren't measured: GPUI's redraw requests
can't be read headless.

A new script goes beside them as `perf-<part>.mjs` and gets a line in `tooling/nightly/run.sh`'s `perf` step and in
`perf-stage.sh` (local-tests' own nightly). Give every metric a noise floor: a change smaller than that is never
flagged, however big in percent.

## The baseline

Main's numbers are kept on the runner in `~/.togeda-nightly/history/<date>-<sha>.json` (one a date, the newest 30, only
from nights whose tests all passed). Each night `baseline.mjs` takes every number's median over the last 7 nights, writes
`baseline.json` and compares with `perf-compare.mjs`: more than 20% worse (`LIMIT`) and more than its noise floor is a
`WORSE` line and a warning annotation. The median keeps one noisy night from raising a flag, or from hiding a slow one.
A slowdown that is meant (a better but slower algorithm) leaves the baseline by itself after four nights.
