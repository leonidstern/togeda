#!/usr/bin/env bash
# The nightly: Rust tests, a longer MIDI torture run, every registered C++ test (ctest) and the performance numbers
# compared with the median of the last 7 nights. A failed step doesn't stop the rest; the exit code is 1 if any
# failed. Each step logs to <out>/<name>.log and one line goes into <out>/summary.md (and GITHUB_STEP_SUMMARY).
# About 15 min on a warm Mac or laptop; the first native build adds 10 to 20 min.
#
#   tooling/nightly/run.sh [out dir]        (default nightly-results/<UTC date>)
#
# Steps: rust, gpui (Mac only), torture, native, perf (perf-native on a Mac with the GPUI libraries, perf-engine).
# Env:
#   NIGHTLY_ONLY="torture native"   run only these steps (rust gpui torture native perf)
#   NIGHTLY_PERF=0                  leave the performance step out
#   NIGHTLY_KEEP=1                  add this night's perf.json to the history, if every test step passed
#   NIGHTLY_HISTORY=<dir>           perf.json history (default ~/.togeda-nightly/history)
#   TORTURE_ROUNDS=<n>              rounds of the MIDI torture test (default 6000, the test's own is 1500)
#   UNDO_ROUNDS=<n>, UNDO_SEED=<n>  rounds of undo_everything (default 10, a new seed each day of the year; the test's own is 1)

set -uo pipefail
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=${1:-nightly-results/$(date -u +%Y-%m-%d)}
HISTORY=${NIGHTLY_HISTORY:-$HOME/.togeda-nightly/history}
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
: > "$OUT/summary.md"
FAILED=0 TESTS_FAILED=0 NATIVE_BUILT=0
DARWIN=0; [ "$(uname)" = Darwin ] && DARWIN=1
# cmake's FetchContent unpacks with a UTF-8 locale only.
if [ -z "${LC_ALL:-}" ]; then if [ $DARWIN = 1 ]; then export LC_ALL=en_US.UTF-8; else export LC_ALL=C.UTF-8; fi; fi

want() { [ -z "${NIGHTLY_ONLY:-}" ] || [[ " $NIGHTLY_ONLY " == *" $1 "* ]]; }
# fail_line <log>: the failing test's line, most telling first (ctest's list, a Rust test, a compiler error, a panic).
fail_line() {
  { grep -A3 -E '^The following tests FAILED' "$1" | grep -m1 -E '^[[:space:]]+[0-9]+ - '
    grep -m1 -E '^test .* \.\.\. FAILED|^FAIL|error(\[E[0-9]+\])?:|panicked' "$1"
    grep -m1 -E 'FAILED|error|panicked' "$1"; } 2>/dev/null | head -1 | sed 's/^[[:space:]]*//' | cut -c1-140
}
# fail_detail <log>: ctest's failed tests with their output, else the log's last 80 lines.
fail_detail() {
  if grep -q -E '^The following tests FAILED' "$1"; then
    sed -n '/^The following tests FAILED/,$p' "$1"
    # ctest --output-on-failure prints a failed test's output after its ***Failed line, up to the next test.
    awk '/\*\*\*(Failed|Timeout|Exception)/{on=1} /Start +[0-9]+:/{on=0} /^The following tests FAILED/{on=0} on' "$1" | tail -150
  else
    tail -80 "$1"
  fi
}
# step <name> <command...>: runs it with its output in <name>.log and records Pass or Fail.
step() {
  local name=$1; shift
  local t=$SECONDS r=Pass
  "$@" >"$OUT/$name.log" 2>&1 || r=Fail
  local line="$r  $name ($((SECONDS - t)) s)"
  [ "$r" = Fail ] && { FAILED=1; line="$line: $(fail_line "$OUT/$name.log")"; }
  echo "$line" | tee -a "$OUT/summary.md"
  # The artifact keeps the whole log one day; the job's own log keeps what failed, readable without downloading it.
  # stop-commands: a test's own output never runs as a workflow command.
  [ "$r" = Fail ] && { local tok="nightly-$RANDOM$RANDOM"; echo "::group::$name: what failed"; echo "::stop-commands::$tok"
    fail_detail "$OUT/$name.log"; echo "::$tok::"; echo "::endgroup::"; }
  [ "$r" = Fail ]
}
test_step() { step "$@" && TESTS_FAILED=1; return 0; }

rust() {
  local pkgs=(-p togeda-project -p togeda-editor-core -p togeda-snapshot -p togeda-sync -p togeda-applink -p togeda-cli -p togeda-video)
  [ $DARWIN = 1 ] && pkgs+=(-p togeda-macshell)
  cargo test --locked "${pkgs[@]}"
}
gpui() { cargo test --locked -p gpui-timeline --lib --tests; }
torture() {
  TORTURE_ROUNDS=${TORTURE_ROUNDS:-6000} cargo test --locked --release -p togeda-project --test midi_torture &&
    UNDO_SEED=${UNDO_SEED:-$(date +%j)} UNDO_ROUNDS=${UNDO_ROUNDS:-10} cargo test --locked --release -p togeda-project --test undo_everything
}
native() {
  cmake -S native -B build-nightly -G Ninja -DCMAKE_BUILD_TYPE=Release \
    && cmake --build build-nightly \
    && NATIVE_BUILT=1 \
    && ctest --test-dir build-nightly --output-on-failure --timeout 600 --parallel 1  # serial: the bridge tests share ports
}
perf() {
  export PERF_JSON=$OUT/perf.json
  rm -f "$PERF_JSON"
  local rc=0
  if [ $DARWIN = 1 ]; then node web/scripts/perf-native.mjs || rc=1; else echo "perf-native skipped: needs a Mac"; fi
  if [ -f build-nightly/CMakeCache.txt ] && [ "$NATIVE_BUILT" = 1 ]; then
    ENGINE_BUILD=$ROOT/build-nightly ENGINE_BUILD_READY=1 node web/scripts/perf-engine.mjs || rc=1
  else
    node web/scripts/perf-engine.mjs || rc=1
  fi
  local keep=()
  # Only a complete night joins the history: every test passed and both collectors gave all their numbers.
  [ "${NIGHTLY_KEEP:-}" = 1 ] && [ $TESTS_FAILED = 0 ] && [ $rc = 0 ] && keep=(--keep)
  if [ -f "$PERF_JSON" ]; then  # macOS bash 3.2: an empty array is "unbound" under set -u
    node tooling/nightly/baseline.mjs "$PERF_JSON" "$HISTORY" ${keep[@]+"${keep[@]}"} || rc=1
  fi
  return $rc
}

# Steps run as functions in this shell, so native can tell perf that its build is ready.
want rust && test_step rust rust
[ $DARWIN = 1 ] && want gpui && test_step gpui gpui
want torture && test_step torture torture
want native && test_step native native
if want perf && [ "${NIGHTLY_PERF:-1}" != 0 ]; then
  step perf perf
  if [ -f "$OUT/perf.txt" ]; then { echo '```'; cat "$OUT/perf.txt"; echo '```'; } >> "$OUT/summary.md"; fi
fi

[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$OUT/summary.md" >> "$GITHUB_STEP_SUMMARY"
exit $FAILED
