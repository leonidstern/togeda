#!/usr/bin/env bash
# The monkey and drag fuzzer (agentic UI testing options 5, 10 and 11, docs/dev/native.md "The monkey"): seeded runs
# on the hostile project (mkproject --hostile: 50 tracks, about 500 clips, MIDI, takes, automation, sections) for every
# feature (`shots --monkey --focus`, Leo 2026-12-04 "lots of monkey cases … for each feature … and fast"), and one
# that goes anywhere, at three window sizes (960x600, 1440x900, 2560x1440), several at a time. Each feature's first run
# sweeps first (every command, control and right-click row once, each undone); the round ends with what it touched
# ($MONKEY_OUT/coverage.txt and a `coverage:` line, `shots --monkey-coverage`). A failing run is shrunk to a short
# script, kept in $MONKEY_OUT beside the project it opens, ready to fix and move into crates/app/scenarios.
#
#   crates/app/scenarios/monkey.sh              every focus, today's seed (the day of the year), 3 runs a size
#   crates/app/scenarios/monkey.sh roll takes   only those
#   MONKEY_SIZES=960x600 MONKEY_SEED=7 MONKEY_RUNS=20 MONKEY_STEPS=300 MONKEY_JOBS=4 MONKEY_OUT=dir NO_BUILD=1 ...
set -eo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
BIN="$ROOT/target/release"
[ "${NO_BUILD:-0}" = 1 ] || cargo build --release -q --manifest-path "$ROOT/Cargo.toml" -p gpui-timeline --features shots --bin shots --bin mkproject
TMP="$(cd "$(mktemp -d)" && pwd -P)"  # resolved: macOS writes /var/folders as /private/var/folders in the scripts
trap 'rm -rf "$TMP"' EXIT
OUT="${MONKEY_OUT:-$ROOT/target/monkey}"
mkdir -p "$OUT"
"$BIN/mkproject" "$TMP/hostile" --hostile >/dev/null
SEED="${MONKEY_SEED:-$((10#$(date +%j) * 100))}"
FOCUSES=("$@")
[ ${#FOCUSES[@]} -gt 0 ] || FOCUSES=(any clips fades tracks takes roll mixer loop sections automation tempo picture detail plugins chat browser keys)
JOBS="${MONKEY_JOBS:-$(( ($(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4) + 1) / 2 ))}"
export BIN TMP SEED
export RUNS="${MONKEY_RUNS:-3}" STEPS="${MONKEY_STEPS:-120}"

# One focus at one size: its own home and output folder, so runs side by side share nothing.
one() {
  local focus=$1 size=$2 tag="$1-$2" flag=()
  [ "$focus" = any ] || flag=(--focus "$focus")
  local seed=$SEED
  case "$size" in 1440x900) seed=$((SEED + 25)) ;; 2560x1440) seed=$((SEED + 50)) ;; esac
  mkdir -p "$TMP/home-$tag"
  HOME="$TMP/home-$tag" "$BIN/shots" --monkey "$TMP/hostile/Demo Song/Demo Song.togeda" "${flag[@]}" --seed "$seed" \
    --runs "$RUNS" --steps "$STEPS" --size "$size" --out "$TMP/out-$tag" 2>/dev/null | grep -E '^(ok|FAIL|     )' | sed "s#^#$size  #" || true
}
export -f one
start=$(date +%s)
for f in "${FOCUSES[@]}"; do for s in ${MONKEY_SIZES:-960x600 1440x900 2560x1440}; do echo "$f $s"; done; done \
  | xargs -P "$JOBS" -n 2 bash -c 'one "$0" "$1"' | tee "$TMP/lines"
fails=0
# The failing scripts open the hostile project by path: keep it beside them.
for d in "$TMP"/out-*; do
  ls "$d"/monkey-*.test >/dev/null 2>&1 || continue
  [ -d "$OUT/hostile" ] || cp -R "$TMP/hostile" "$OUT/hostile"
  for f in "$d"/monkey-*.test; do
    sed "s#$TMP/hostile#$OUT/hostile#g" "$f" > "$OUT/$(basename "$f" .test)-${d##*out-}.test"
    fails=$((fails + 1))
  done
done
# A run that stopped answering (killed after MONKEY_RUN_LIMIT s) has no script: it fails the round all the same.
fails=$((fails + $(grep -c 'stopped answering' "$TMP/lines" || true)))
"$BIN/shots" --monkey-coverage "$OUT" "$TMP"/out-* || true
echo "monkey: $(grep -c '  ok ' "$TMP/lines" || true) runs passed, $fails failed, ${#FOCUSES[@]} focuses, $(( $(date +%s) - start )) s"
[ $fails = 0 ] || { echo "failing scripts in $OUT"; exit 1; }
