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
| `rust` | `cargo test` of every default crate but the app (`togeda-macshell` on a Mac) | 5 min |
| `gpui` | the GPUI editor's own tests, `-p gpui-timeline --lib --tests` (Mac only) | 3 min |
| `torture` | `midi_torture` with 6,000 rounds in release (`TORTURE_ROUNDS`), then `undo_everything` with 10 rounds on the day's seed (`UNDO_ROUNDS`, `UNDO_SEED`), then `kill_recover` with 150 kills (`KILL_ROUNDS`, `KILL_SEED`) | 4 min |
| `native` | the whole `native/` tree in Release, then `ctest`: labels `engine`, `bridge` and `nightly` | 10-20 min build, 2 min tests |
| `sanitize` | one sanitizer build of `native/` a night, in turn, then `ctest` of the same labels (below) | 15-25 min build, 10 min tests |
| `perf` | `perf-native.mjs` (Mac) and `perf-engine.mjs`, then `tooling/nightly/baseline.mjs` | 5 min |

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
`record(section, metrics)`. Two scripts collect them:

- `web/scripts/perf-engine.mjs`: the C++ engine (`player_bench` best of 7, `round2_bench` best of 3, and
  `engine_bench`'s JSON lines once it is in the tree: each `{"bench", "mean_us", "p99_us", "budget_us", "ok"}` becomes
  two numbers, and a missed budget is a warning). A new engine bench prints one row per measure and gets parsed here.
- `web/scripts/perf-native.mjs`: the editor (opening a 100 x 50 project, one edit, a tempo change, the window
  offscreen: open, a frame's work, a frame to pixels). A new editor measure is a `key=value` line from `bench` or
  `shots`, added to its `metrics`.

A new script goes beside them as `perf-<part>.mjs` and gets a line in `tooling/nightly/run.sh`'s `perf` step and in
`perf-stage.sh` (local-tests' own nightly). Give every metric a noise floor: a change smaller than that is never
flagged, however big in percent.

## The baseline

Main's numbers are kept on the runner in `~/.togeda-nightly/history/<date>-<sha>.json` (one a date, the newest 30, only
from nights whose tests all passed). Each night `baseline.mjs` takes every number's median over the last 7 nights, writes
`baseline.json` and compares with `perf-compare.mjs`: more than 20% worse (`LIMIT`) and more than its noise floor is a
`WORSE` line and a warning annotation. The median keeps one noisy night from raising a flag, or from hiding a slow one.
A slowdown that is meant (a better but slower algorithm) leaves the baseline by itself after four nights.
