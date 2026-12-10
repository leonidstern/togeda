#!/usr/bin/env bash
# The performance stage of local-tests.sh (--perf, and every night): the native editor (perf-native) and the C++
# engine's benches (perf-engine). Each writes its numbers to <out>/perf.json with the computer's load
# and busiest processes at that moment; then perf-compare.mjs compares them
# with the previous run's perf.json (normally last night's) and flags anything
# more than 20% worse, into <out>/perf.txt. About 10 minutes (more on a busy
# Mac).
#
#   web/scripts/perf-stage.sh http://localhost:4173/ <out dir>

set -o pipefail
APP="$1"; OUT="$2"
[ -n "$APP" ] && [ -n "$OUT" ] || { echo "usage: $0 <app url> <out dir>"; exit 2; }
WEB="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$OUT/perf"
OUT="$(cd "$OUT" && pwd)" # absolute: the children run in web/, where a relative path would point elsewhere
export PERF_JSON="$OUT/perf.json"
rm -f "$PERF_JSON"
RESULTS=()
kill_tree() { local c; for c in $(pgrep -P "$1" 2>/dev/null); do kill_tree "$c"; done; kill "$1" 2>/dev/null || true; }
# name, time limit in seconds, then env assignments. In a process group of its
# own, stopped at the limit with what it started (browsers, benches).
run_perf() {
  local name="$1" limit="$2"; shift 2
  local t; t=$(date +%s)
  set -m; (cd "$WEB" && exec env "$@" node "scripts/$name.mjs" "$APP") >"$OUT/perf/$name.log" 2>&1 & local pid=$!; set +m
  ( sleep "$limit"; kill -- "-$pid" 2>/dev/null ) & local dog=$!
  disown "$dog" 2>/dev/null # no "Terminated" notice when it's stopped below
  if wait "$pid"; then r=Pass; else r=Fail; fi
  kill_tree "$dog"; kill -- "-$pid" 2>/dev/null || true
  local secs=$(( $(date +%s) - t ))
  local line="$r    $name ($secs s)"
  if [ "$r" = Fail ]; then
    if [ "$secs" -ge "$limit" ]; then line="$line: stopped after its $limit s"
    else line="$line: $(grep -m1 -E 'FAIL|Error|error' "$OUT/perf/$name.log" | cut -c1-160)"; fi
  fi
  RESULTS+=("$line"); echo "  $line"
}

T0=$(date +%s)
# The native editor on a 100x50 project: open, one edit, a tempo change, a long history, the window offscreen, Session
# View and the piano roll (perf-native; builds
# its release benches first, so the first night takes longer).
run_perf perf-native 1500
# The C++ engine's benches: the player, a bounce, snapshots, stems, warps, decode, plug-in lanes (perf-engine; builds an
# engine-only release tree in build-perf-engine first, then about 2 min).
run_perf perf-engine 900
# `togeda info` alone and through serve, and two user devices' CPU a block (perf-cli; uses build-bridge's togeda-render,
# built there first if missing).
run_perf perf-cli 900

{
  echo "Performance stage: $(( ($(date +%s) - T0) / 60 )) min"
  for l in "${RESULTS[@]}"; do echo "  $l"; done
  if [ -f "$PERF_JSON" ]; then node "$WEB/scripts/perf-compare.mjs" "$PERF_JSON"; else echo "No perf.json: every script failed (logs in $OUT/perf/)"; fi
} > "$OUT/perf.txt" 2>&1
cat "$OUT/perf.txt"
for l in "${RESULTS[@]}"; do case "$l" in Fail*) exit 1 ;; esac; done
exit 0
