#!/usr/bin/env bash
# The performance stage of local-tests.sh (--perf, and every night): the
# timeline benches, streaming 64 and 128 files from disk, two collaboration
# probes, the relay with a slow database, the agents' headless command line
# (perf-headless), the conventions bench with an agent (conventions-bench) and the Bridge's plug-in stress test. Each writes its numbers to <out>/perf.json with the computer's load
# and busiest processes at that moment; then perf-compare.mjs compares them
# with the previous run's perf.json (normally last night's) and flags anything
# more than 20% worse, into <out>/perf.txt. About 10 minutes (more on a busy
# Mac), plus making the streaming test's files once (4.4 GB in
# ~/.cache/togeda-tests/perf-audio).
#
#   RELAY_BIN=... DATABASE_URL=... [BRIDGE_BIN=...] [PERF_PORT=8106] \
#     web/scripts/perf-stage.sh http://localhost:4173/ <out dir>
#
# Ports: PERF_PORT to PERF_PORT+5 for its relays and the database proxy; the
# Bridge test needs 47800 free (it is skipped without BRIDGE_BIN).

set -o pipefail
APP="$1"; OUT="$2"
[ -n "$APP" ] && [ -n "$OUT" ] && [ -n "$RELAY_BIN" ] && [ -n "$DATABASE_URL" ] || { echo "usage: RELAY_BIN=... DATABASE_URL=... $0 <app url> <out dir>"; exit 2; }
WEB="$(cd "$(dirname "$0")/.." && pwd)"
P="${PERF_PORT:-8106}"
mkdir -p "$OUT/perf"
export PERF_JSON="$OUT/perf.json"
rm -f "$PERF_JSON"
RESULTS=()
kill_tree() { local c; for c in $(pgrep -P "$1" 2>/dev/null); do kill_tree "$c"; done; kill "$1" 2>/dev/null || true; }
# name, time limit in seconds, then env assignments. In a process group of its
# own, stopped at the limit with what it started (relays, browsers).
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
# Five of zoom-bench's cases (scroll, pinch, long pinch, wheel notches, super
# zoom): all ten take 5 to 10 minutes on a busy Mac. ZOOM_ONLY=ABCDEFGHIJ for all.
run_perf zoom-bench 420 "RELAY_PORT=$P" "ONLY=${ZOOM_ONLY:-ADEHI}"
run_perf timeline-bench 240 "RELAY_PORT=$P"
run_perf perf-streaming 720 "RELAY_PORT=$((P + 1))"
run_perf perf-collab 360 "RELAY_PORT=$((P + 2))"
run_perf perf-relay 180 "RELAY_PORT=$((P + 3))" "PROXY_PORT=$((P + 4))"
# The agents' headless command line (togeda: a command, batch, serve, bounce, stems, analyze, compare, music; about 30 s).
run_perf perf-headless 180
# Conventions bench with an agent (Claude Code headless, five delivery specs; a few minutes, uses your Claude plan):
# its scores go in perf.json, so a worse night shows. CONVENTIONS_AGENT=off skips it.
if [ "${CONVENTIONS_AGENT:-claude}" != off ] && command -v claude >/dev/null; then
  run_perf conventions-bench 1800 "AGENT=${CONVENTIONS_AGENT:-claude}"
else
  line="Skip    conventions-bench: no claude command (or CONVENTIONS_AGENT=off)"
  RESULTS+=("$line"); echo "  $line"
fi
if [ -n "${BRIDGE_BIN:-}" ]; then
  run_perf bridge-cpu 180 "RELAY_PORT=$((P + 5))"
else
  line="Skip    bridge-cpu: no headless Bridge (port 47800 in use by the Togeda Bridge app?)"
  RESULTS+=("$line"); echo "  $line"
fi

{
  echo "Performance stage: $(( ($(date +%s) - T0) / 60 )) min"
  for l in "${RESULTS[@]}"; do echo "  $l"; done
  if [ -f "$PERF_JSON" ]; then node "$WEB/scripts/perf-compare.mjs" "$PERF_JSON"; else echo "No perf.json: every script failed (logs in $OUT/perf/)"; fi
} > "$OUT/perf.txt" 2>&1
cat "$OUT/perf.txt"
for l in "${RESULTS[@]}"; do case "$l" in Fail*) exit 1 ;; esac; done
exit 0
