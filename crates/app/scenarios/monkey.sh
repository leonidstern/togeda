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
#   MONKEY_PROJECT="$HOME/Music/Togeda/X/X.togeda"   a real project instead: a copy of its folder (never the original)
#
# Every press, key, command and menu row is watched frame by frame (`flicker:`, MONKEY_FLICKER=0 leaves it out) and
# checked for layout problems it brings (`nolooks:`, MONKEY_LOOKS=0); a release build's step times go to
# $OUT/budget.tsv and the kinds of step whose median is over 100 ms (press to settled) or 8.3 ms (a frame) are listed.
# Runs at nice 15 and a quarter of the cores by default, so the Mac stays usable (Togeda Edge, Live).
set -eo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
BIN="$ROOT/target/release"
[ "${NO_BUILD:-0}" = 1 ] || nice -n 15 cargo build --release -q -j "$(( ($(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4) + 1) / 2 ))" --manifest-path "$ROOT/Cargo.toml" -p gpui-timeline --features shots --bin shots --bin mkproject
TMP="$(cd "$(mktemp -d)" && pwd -P)"  # resolved: macOS writes /var/folders as /private/var/folders in the scripts
trap 'rm -rf "$TMP"' EXIT
OUT="${MONKEY_OUT:-$ROOT/target/monkey}"
mkdir -p "$OUT"
if [ -n "${MONKEY_PROJECT:-}" ]; then
  # A copy of the project's folder: the runs, their replays and the kept scripts open the copy, never the original.
  # Its sounds and the project, not its bounces, backups or a window's heartbeat; an alternative (in Alternatives/)
  # comes with its Main's folder, whose Audio Files it plays.
  REAL="$(cd "$(dirname "$MONKEY_PROJECT")" && pwd -P)"
  SUB=""
  if [ "$(basename "$(dirname "$REAL")")" = Alternatives ]; then SUB="Alternatives/$(basename "$REAL")/"; REAL="$(dirname "$(dirname "$REAL")")"; fi
  mkdir -p "$TMP/hostile"
  rsync -a --exclude 'Backups' --exclude 'Bounced Files' --exclude '.venv' --exclude '.togeda-window' --exclude '.togeda-inbox' \
    --exclude '.togeda-events.jsonl' --exclude '/*.wav' --exclude '.*.unsaved' "$REAL" "$TMP/hostile/"
  PROJECT="$TMP/hostile/$(basename "$REAL")/$SUB$(basename "$MONKEY_PROJECT")"
else
  "$BIN/mkproject" "$TMP/hostile" --hostile >/dev/null
  PROJECT="$TMP/hostile/Demo Song/Demo Song.togeda"
fi
SEED="${MONKEY_SEED:-$((10#$(date +%j) * 100))}"
FOCUSES=("$@")
[ ${#FOCUSES[@]} -gt 0 ] || FOCUSES=(any clips fades tracks takes roll mixer loop sections automation tempo picture detail plugins chat browser keys)
JOBS="${MONKEY_JOBS:-$(( ($(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4) + 3) / 4 ))}"
export BIN TMP SEED PROJECT
export RUNS="${MONKEY_RUNS:-3}" STEPS="${MONKEY_STEPS:-120}"

# One focus at one size: its own home and output folder, so runs side by side share nothing.
one() {
  local focus=$1 size=$2 tag="$1-$2" flag=()
  [ "$focus" = any ] || flag=(--focus "$focus")
  local seed=$SEED
  case "$size" in 1440x900) seed=$((SEED + 25)) ;; 2560x1440) seed=$((SEED + 50)) ;; esac
  mkdir -p "$TMP/home-$tag"
  HOME="$TMP/home-$tag" nice -n 15 "$BIN/shots" --monkey "$PROJECT" "${flag[@]}" --seed "$seed" \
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
# MONKEY_TIMES=1: every step's time (focus-size, step, input ms, frame ms, quads, glyphs) in $OUT/times.tsv.
if [ -n "${MONKEY_TIMES:-}" ]; then
  for f in "$TMP"/out-*/work-*/shots/times.tsv; do
    [ -f "$f" ] || continue
    t=${f#"$TMP"/out-}; t=${t%%/*}
    sed "s#^#$t	#" "$f"
  done > "$OUT/times.tsv"
fi
# Step times of release runs: each kind of step (names and numbers folded out) with at least 3 times, by its median.
for f in "$TMP"/out-*/work-*/shots/budget.tsv; do
  [ -f "$f" ] || continue
  t=${f#"$TMP"/out-}; t=${t%%/*}
  sed "s#^#$t	#" "$f"
done > "$OUT/budget.tsv"
if [ -s "$OUT/budget.tsv" ]; then
  over=$(python3 - "$OUT/budget.tsv" <<'PY'
import re, sys, statistics
kinds = {}
for line in open(sys.argv[1]):
    p = line.rstrip("\n").split("\t")
    if len(p) < 4: continue
    k = re.sub(r"\d+(\.\d+)?", "#", re.sub(r"(@[a-z]+:)[^>|]*", r"\1*", p[1]))
    kinds.setdefault(k, []).append((float(p[2]), float(p[3])))
for k, v in sorted(kinds.items()):
    if len(v) < 3: continue
    mi, mf = statistics.median(x for x, _ in v), statistics.median(y for _, y in v)
    if mi > 100 or mf > 8.3: print(f"  {k}  median {mi:.0f} ms, frame {mf:.1f} ms ({len(v)} times)")
PY
)
  [ -z "$over" ] || { echo "over budget (median of the runs):"; echo "$over"; }
fi
echo "monkey: $(grep -c '  ok ' "$TMP/lines" || true) runs passed, $fails failed, ${#FOCUSES[@]} focuses, $(( $(date +%s) - start )) s"
[ $fails = 0 ] || { echo "failing scripts in $OUT"; exit 1; }
