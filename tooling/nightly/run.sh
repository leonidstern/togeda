#!/usr/bin/env bash
# The nightly: Rust tests, a longer MIDI torture run, every registered C++ test (ctest) and the performance numbers
# compared with the median of the last 7 nights. A failed step doesn't stop the rest; the exit code is 1 if any
# failed. Each step logs to <out>/<name>.log and one line goes into <out>/summary.md (and GITHUB_STEP_SUMMARY).
# About 15 min on a warm Mac or laptop; the first native build adds 10 to 20 min.
#
#   tooling/nightly/run.sh [out dir]        (default nightly-results/<UTC date>)
#
# Steps: rust, gpui (Mac only), torture, native, sanitize, perf (perf-native on a Mac with the GPUI libraries,
# perf-engine).
# Env:
#   NIGHTLY_ONLY="torture native"   run only these steps (rust gpui torture native sanitize perf)
#   NIGHTLY_SANITIZE=thread         this night's sanitizer build (default by the day of the year: address (with
#                                   undefined), thread, realtime in turn); =0 leaves the step out
#   KILL_ROUNDS=<n>                 kills of kill_recover (default 150, the test's own is 12)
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
# step <name> <command...>: runs it with its output in <name>.log and records Pass or Fail.
step() {
  local name=$1; shift
  local t=$SECONDS r=Pass
  "$@" >"$OUT/$name.log" 2>&1 || r=Fail
  local line="$r  $name ($((SECONDS - t)) s)"
  [ "$r" = Fail ] && { FAILED=1; line="$line: $(grep -m1 -E '^FAIL|FAILED|error|panicked' "$OUT/$name.log" | cut -c1-140)"; }
  echo "$line" | tee -a "$OUT/summary.md"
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
    UNDO_SEED=${UNDO_SEED:-$(date +%j)} UNDO_ROUNDS=${UNDO_ROUNDS:-10} cargo test --locked --release -p togeda-project --test undo_everything &&
    KILL_SEED=$((10#$(date +%j))) KILL_ROUNDS=${KILL_ROUNDS:-150} cargo test --locked --release -p togeda-editor-core --test kill_recover -- --test-threads=1
}
native() {
  cmake -S native -B build-nightly -G Ninja -DCMAKE_BUILD_TYPE=Release \
    && cmake --build build-nightly \
    && NATIVE_BUILT=1 \
    && ctest --test-dir build-nightly --output-on-failure --timeout 600 --parallel 1  # serial: the bridge tests share ports
}
# One sanitizer build a night (docs/dev/nightly.md "Sanitizers"): the engine, bridge and nightly ctest labels built
# with Clang's AddressSanitizer + UndefinedBehaviorSanitizer, ThreadSanitizer or RealtimeSanitizer. A compiler that
# can't (RealtimeSanitizer needs Clang 20+: Homebrew's llvm on a Mac) skips the step and says so.
sanitize() {
  local kinds=(address thread realtime)
  local kind=${NIGHTLY_SANITIZE:-${kinds[$((10#$(date +%j) % 3))]}}
  local cxx="" c
  for c in ${CXX:-} clang++-21 clang++-20 clang++ /opt/homebrew/opt/llvm/bin/clang++ /usr/local/opt/llvm/bin/clang++; do
    command -v "$c" >/dev/null 2>&1 || continue
    local san=$kind; [ "$kind" = address ] && san=address,undefined
    if echo 'int main(){return 0;}' | "$c" -x c++ -fsanitize=$san - -o "$OUT/.san-probe" >/dev/null 2>&1; then cxx=$(command -v "$c"); break; fi
  done
  rm -f "$OUT/.san-probe"
  [ -n "$cxx" ] || { echo "sanitize ($kind) skipped: no Clang here builds with -fsanitize=$kind"; return 0; }
  local cc=${cxx/clang++/clang}
  # Tests that need the machine's own speed: the dropout test measures time; under ThreadSanitizer (several times
  # slower) native-rates-test's unpaced playback runs ahead of the disk pager and hears silence.
  local skip=native-dropout-test
  [ "$kind" = thread ] && skip="$skip|native-rates-test"
  echo "sanitize: $kind with $cxx"
  export UBSAN_OPTIONS="halt_on_error=1:print_stacktrace=1:suppressions=$ROOT/tooling/nightly/ubsan.supp"
  export ASAN_OPTIONS="detect_leaks=0:abort_on_error=0"  # leaks: plug-in hosts keep what they load on purpose
  export TSAN_OPTIONS="halt_on_error=1:second_deadlock_stack=1"
  ulimit -s 262144 2>/dev/null || ulimit -s hard 2>/dev/null || true  # ASan's bigger frames: bridge_test's deep recursion
  cmake -S native -B "build-sanitize-$kind" -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo -DTOGEDA_SANITIZE=$kind \
      -DCMAKE_C_COMPILER="$cc" -DCMAKE_CXX_COMPILER="$cxx" \
    && cmake --build "build-sanitize-$kind" \
    && ctest --test-dir "build-sanitize-$kind" -L 'engine|bridge|nightly' -E "$skip" \
         --output-on-failure --timeout 1800 --parallel 1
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
want sanitize && [ "${NIGHTLY_SANITIZE:-}" != 0 ] && test_step sanitize sanitize
if want perf && [ "${NIGHTLY_PERF:-1}" != 0 ]; then
  step perf perf
  if [ -f "$OUT/perf.txt" ]; then { echo '```'; cat "$OUT/perf.txt"; echo '```'; } >> "$OUT/summary.md"; fi
fi

[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$OUT/summary.md" >> "$GITHUB_STEP_SUMMARY"
exit $FAILED
