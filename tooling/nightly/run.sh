#!/usr/bin/env bash
# The nightly: Rust tests, a longer MIDI torture run, every registered C++ test (ctest) and the performance numbers
# compared with the median of the last 7 nights. A failed step doesn't stop the rest; the exit code is 1 if any
# failed. Each step logs to <out>/<name>.log and one line goes into <out>/summary.md (and GITHUB_STEP_SUMMARY).
# About 15 min on a warm Mac or laptop; the first native build adds 10 to 20 min.
#
#   tooling/nightly/run.sh [out dir]        (default nightly-results/<UTC date>)
#
# Steps: rust, gpui (Mac only), torture, native, sanitize, fuzz, perf (perf-native on a Mac with the GPUI libraries,
# perf-engine, perf-cli).
# Env:
#   NIGHTLY_ONLY="torture native"   run only these steps (rust gpui torture native sanitize fuzz perf)
#   NIGHTLY_SANITIZE=thread         this night's sanitizer build (default by the day of the year: address (with
#                                   undefined), thread, realtime in turn); =0 leaves the step out
#   KILL_ROUNDS=<n>                 kills of kill_recover (default 150, the test's own is 12)
#   NIGHTLY_PERF=0                  leave the performance step out
#   NIGHTLY_KEEP=1                  add this night's perf.json to the history, if every test step passed
#   NIGHTLY_HISTORY=<dir>           perf.json history (default ~/.togeda-nightly/history)
#   TORTURE_ROUNDS=<n>              rounds of the MIDI torture test (default 6000, the test's own is 1500)
#   UNDO_ROUNDS=<n>, UNDO_SEED=<n>  rounds of undo_everything (default 10, a new seed each day of the year; the test's own is 1)
#   PROPTEST_CASES=<n>              runs of each property test (undo_interleaved, load_fuzz, midi_in_fuzz; default 1000)
#   FUZZ_SECONDS=<n>                seconds of each coverage-guided fuzz target (default 120; =0 leaves the step out)
#   NIGHTLY_FUZZ_CORPUS=<dir>       what the fuzzers found worth keeping, grown night to night (default ~/.togeda-nightly/fuzz)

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
# Homebrew's Clang (RealtimeSanitizer, libFuzzer) finds the Mac's SDK, libc++ included, only through SDKROOT: without
# it the sanitize and fuzz steps' probes failed to link and the steps said skipped.
[ $DARWIN = 1 ] && [ -z "${SDKROOT:-}" ] && SDKROOT=$(xcrun --show-sdk-path 2>/dev/null) && export SDKROOT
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
  cargo test --locked "${pkgs[@]}" || return 1
  # The small player heard through TOGEDA_OUT_WAV (no sound card needed), test plug-ins only.
  TOGEDA_PLUGIN_FORMATS=test DAW_BRIDGE_FORMATS=test cargo test --locked -p togeda-play
}
gpui() { cargo test --locked -p gpui-timeline --lib --tests; }
torture() {
  TORTURE_ROUNDS=${TORTURE_ROUNDS:-6000} cargo test --locked --release -p togeda-project --test midi_torture &&
    UNDO_SEED=${UNDO_SEED:-$(date +%j)} UNDO_ROUNDS=${UNDO_ROUNDS:-10} cargo test --locked --release -p togeda-project --test undo_everything &&
    KILL_SEED=$((10#$(date +%j))) KILL_ROUNDS=${KILL_ROUNDS:-150} cargo test --locked --release -p togeda-editor-core --test kill_recover -- --test-threads=1 &&
    PROPTEST_CASES=${PROPTEST_CASES:-1000} cargo test --locked --release -p togeda-project --test undo_interleaved &&
    PROPTEST_CASES=${PROPTEST_CASES:-1000} cargo test --locked --release -p togeda-editor-core --test load_fuzz --test midi_in_fuzz
}
# Coverage-guided fuzzing (docs/dev/nightly.md "Fuzzing"): each cargo-fuzz target in fuzz/ for FUZZ_SECONDS, then the
# MIDI byte parser's libFuzzer build, all starting from what earlier nights kept. Needs a nightly Rust with cargo-fuzz,
# and for the C++ one a Clang with libFuzzer (Homebrew's llvm on a Mac); without them the part says skipped. A crash
# leaves its input in <out>/fuzz-<target>/ (rerun: cargo +nightly fuzz run <target> <file>).
fuzz() {
  local secs=${FUZZ_SECONDS:-120} keep=${NIGHTLY_FUZZ_CORPUS:-$HOME/.togeda-nightly/fuzz} rc=0 t
  if cargo +nightly fuzz --version >/dev/null 2>&1; then
    for t in togeda_file midi_file midi_in app_message; do
      mkdir -p "$keep/$t" "$OUT/fuzz-$t"
      case $t in  # first night: start from the repo's own files
        togeda_file) [ -n "$(ls -A "$keep/$t")" ] || cp crates/fixtures/parity/*.togeda "$keep/$t/" ;;
        midi_file) [ -n "$(ls -A "$keep/$t")" ] || find crates -name '*.mid' -size -64k -exec cp {} "$keep/$t/" \; ;;
      esac
      echo "fuzz: $t for $secs s"
      (cd fuzz && cargo +nightly fuzz run --no-cfg-fuzzing "$t" "$keep/$t" -- -max_total_time="$secs" -rss_limit_mb=4096 \
        -artifact_prefix="$OUT/fuzz-$t/" -print_final_stats=1) || { echo "FAIL fuzz target $t: input in $OUT/fuzz-$t/"; rc=1; }
    done
  else
    echo "fuzz (Rust) skipped: no nightly Rust with cargo-fuzz (rustup toolchain install nightly; cargo install cargo-fuzz)"
  fi
  local cxx=""
  for c in clang++-21 clang++-20 /opt/homebrew/opt/llvm/bin/clang++ /usr/local/opt/llvm/bin/clang++ clang++; do
    command -v "$c" >/dev/null || continue
    if echo 'extern "C" int LLVMFuzzerTestOneInput(const unsigned char*, unsigned long) { return 0; }' |
      "$c" -x c++ -fsanitize=fuzzer - -o "$OUT/.fuzz-probe" >/dev/null 2>&1; then cxx=$(command -v "$c"); break; fi
  done
  if [ -n "$cxx" ]; then
    mkdir -p "$keep/midi-parser" "$OUT/fuzz-midi-parser"
    cmake -S native -B build-fuzz -G Ninja -DCMAKE_BUILD_TYPE=RelWithDebInfo -DTOGEDA_FUZZ=ON -DCMAKE_CXX_COMPILER="$cxx" \
      -DCMAKE_C_COMPILER="${cxx%++}" -DTOGEDA_TESTS=ON >/dev/null && cmake --build build-fuzz --target midi-parser-fuzz &&
      build-fuzz/midi-parser-fuzz "$keep/midi-parser" -max_total_time="$secs" -artifact_prefix="$OUT/fuzz-midi-parser/" \
        -print_final_stats=1 || { echo "FAIL fuzz target midi-parser: input in $OUT/fuzz-midi-parser/"; rc=1; }
  else
    echo "fuzz (C++) skipped: no Clang here with libFuzzer (Homebrew's llvm on a Mac)"
  fi
  return $rc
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
    "$c" --version 2>/dev/null | grep -qi clang || continue  # CXX may be GCC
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
  # `togeda`'s round trip and user devices' CPU (perf-cli), with the night's togeda-render when it was built.
  if [ -x build-nightly/togeda-render ] && [ "$NATIVE_BUILT" = 1 ]; then
    TOGEDA_RENDER=$ROOT/build-nightly/togeda-render node web/scripts/perf-cli.mjs || rc=1
  else
    node web/scripts/perf-cli.mjs || rc=1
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
want fuzz && [ "${FUZZ_SECONDS:-}" != 0 ] && test_step fuzz fuzz
if want perf && [ "${NIGHTLY_PERF:-1}" != 0 ]; then
  step perf perf
  if [ -f "$OUT/perf.txt" ]; then { echo '```'; cat "$OUT/perf.txt"; echo '```'; } >> "$OUT/summary.md"; fi
fi

[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$OUT/summary.md" >> "$GITHUB_STEP_SUMMARY"
exit $FAILED
