#!/usr/bin/env bash
# Togeda's heavy tests on your own computer instead of GitHub Actions (Leo
# 2026-10-29): the 17 browser end-to-end tests that used to run in CI's smoke
# job (and newer ones, such as streaming from disk; with the Togeda Bridge
# app closed, the Bridge's: plug-ins, MIDI, presets, prints, Clip FX), then
# the 43 workflow scenarios (scripts/scenarios-e2e.mjs, perf-test
# scenarios.md). Builds what it needs, starts its own services, stops them at
# the end, and writes web/test-results/<date>/summary.txt (one line per test)
# and scenarios/report.html (each scenario's checks and pictures). The nightly
# run also measures performance (scripts/perf-stage.sh) into perf.json and
# compares it with the night before's (perf.txt, and at the end of summary.txt).
#
#   web/scripts/local-tests.sh                 everything, about 20 to 25 min
#   web/scripts/local-tests.sh --e2e           only the browser tests
#   E2E_ONLY="menus-e2e presets-e2e" web/scripts/local-tests.sh --e2e   only those
#   E2E_SHOTS=/tmp/shots ...                   their screenshots there (guide images)
#   web/scripts/local-tests.sh --scenarios     only the scenarios (or some: --scenarios LP-03 MX-08)
#   web/scripts/local-tests.sh --native        only the native app's workflow scripts (crates/app/scenarios, about 1 min
#                                              after the build; part of every full run, before the browser tests)
#   web/scripts/local-tests.sh --perf          only the performance numbers, about 10 min
#   PERF=1 web/scripts/local-tests.sh          everything, then the performance numbers
#   web/scripts/local-tests.sh --nightly-on    every night at 04:00, when main changed (launchd on a Mac), with PERF=1
#   web/scripts/local-tests.sh --nightly-off
#
# Needs (docs/dev/setup.md, "Tests on your computer"): Postgres 16, Rust,
# Node 22 with pnpm, CMake and Ninja, ffmpeg (the picture fixtures). Settings: DATABASE_URL (default: a togeda_tests
# database on the local Postgres as you), CHROME=1 runs the scenarios in
# Google Chrome (AAC and M4A work there, not in Chromium), STACK_RELAY_PORT
# moves the stack's relay off 8080 (another app's dev server there).

# launchd and bash don't load zsh's Homebrew and nvm setup: find the tools here.
for b in /opt/homebrew/bin/brew /usr/local/bin/brew; do [ -x "$b" ] && { eval "$("$b" shellenv)"; break; }; done
# Homebrew keeps postgresql@16's psql and pg_isready off the path.
for d in /opt/homebrew/opt/postgresql@16/bin /usr/local/opt/postgresql@16/bin; do [ -d "$d" ] && PATH="$d:$PATH"; done
[ -d "$HOME/.cargo/bin" ] && PATH="$HOME/.cargo/bin:$PATH"
if ! command -v node >/dev/null && [ -s "${NVM_DIR:-$HOME/.nvm}/nvm.sh" ]; then . "${NVM_DIR:-$HOME/.nvm}/nvm.sh" >/dev/null 2>&1; fi
export PATH

set -eo pipefail
# The tests' togeda commands don't start a serve of their own settings that would outlive them (and take the
# person's commands for 30 minutes): headless-speed-test checks that in a HOME of its own.
export TOGEDA_AUTOSERVE=0
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
WEB="$ROOT/web"
MODE=all
IDS=()
case "${1:-}" in
  --e2e) MODE=e2e; shift ;;
  --scenarios) MODE=scenarios; shift; IDS=("$@") ;;
  --perf) MODE=perf; shift ;;
  --native) MODE=native; shift ;;
  --nightly) MODE=nightly; shift ;;
  --nightly-on|--nightly-off) MODE="${1#--}"; shift ;;
  "") ;;
  *) echo "usage: $0 [--e2e | --scenarios [ids...] | --native | --perf | --nightly-on | --nightly-off]"; exit 2 ;;
esac

# ---------- Nightly: launchd runs --nightly at 04:00; it tests a clean copy of main ----------

LABEL=app.togeda.local-tests
# One run at a time on this computer (any clone, the nightly copy too): two
# runs share the ports and the togeda_tests database.
LOCK=/tmp/togeda-tests.lock
lock_pid() { local p; p="$(cat "$LOCK/pid" 2>/dev/null)"; [ -n "$p" ] && kill -0 "$p" 2>/dev/null && echo "$p"; }
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
if [ "$MODE" = nightly-on ]; then
  if [ "$(uname)" != Darwin ]; then
    echo "Not a Mac: add this line with crontab -e instead:"
    echo "0 4 * * * /bin/bash -lc '$WEB/scripts/local-tests.sh --nightly'"
    exit 0
  fi
  mkdir -p "$HOME/Library/LaunchAgents" "$WEB/test-results"
  cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array><string>/bin/bash</string><string>-lc</string><string>"$WEB/scripts/local-tests.sh" --nightly</string></array>
  <key>EnvironmentVariables</key><dict><key>PATH</key><string>$PATH</string></dict>
  <key>StartCalendarInterval</key><dict><key>Hour</key><integer>4</integer><key>Minute</key><integer>0</integer></dict>
  <key>StandardOutPath</key><string>$WEB/test-results/nightly.log</string>
  <key>StandardErrorPath</key><string>$WEB/test-results/nightly.log</string>
</dict></plist>
EOF
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  launchctl bootstrap "gui/$(id -u)" "$PLIST"
  echo "Nightly tests on: 04:00 each night when main changed (a Mac asleep then runs them when it wakes)."
  echo "Results: $WEB/test-results/, a notification when they finish. Off: $0 --nightly-off"
  exit 0
fi
if [ "$MODE" = nightly-off ]; then
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  rm -f "$PLIST"
  echo "Nightly tests off."
  exit 0
fi
if [ "$MODE" = nightly ]; then
  # A copy of main beside the repo, so your own branch and files are never touched.
  cd "$ROOT"
  git fetch -q origin main
  SHA="$(git rev-parse origin/main)"
  LAST="$WEB/test-results/.nightly-sha"
  if [ -f "$LAST" ] && [ "$(cat "$LAST")" = "$SHA" ]; then echo "$(date): main unchanged ($SHA), no run"; exit 0; fi
  if [ -n "$(lock_pid)" ]; then echo "$(date): another run is going (PID $(lock_pid)), no run"; exit 0; fi
  COPY="$HOME/Library/Caches/togeda-nightly"
  [ "$(uname)" = Darwin ] || COPY="${XDG_CACHE_HOME:-$HOME/.cache}/togeda-nightly"
  if [ -d "$COPY/.git" ] || [ -f "$COPY/.git" ]; then git -C "$COPY" checkout -q --detach "$SHA"; else git worktree add -q --detach "$COPY" "$SHA"; fi
  OUT_ROOT="$WEB/test-results" PERF="${PERF:-1}" "$COPY/web/scripts/local-tests.sh" && ok=1 || ok=0
  echo "$SHA" > "$LAST"
  RES="$(ls -td "$WEB"/test-results/20* | head -1)"
  line="$(sed -n 2p "$RES/summary.txt" 2>/dev/null)"
  if [ "$(uname)" = Darwin ]; then osascript -e "display notification \"$line\" with title \"Togeda tests $([ $ok = 1 ] && echo passed || echo found failures)\"" || true; fi
  exit 0
fi

if ! mkdir "$LOCK" 2>/dev/null; then
  if [ -n "$(lock_pid)" ]; then echo "Another run of local-tests.sh is going (PID $(lock_pid)). Wait for it to finish, then run this again."; exit 1; fi
  rm -rf "$LOCK"; mkdir "$LOCK"
fi
echo $$ > "$LOCK/pid"

# ---------- Results folder ----------

OUT="${OUT_ROOT:-$WEB/test-results}/$(date +%Y-%m-%d-%H%M)"
mkdir -p "$OUT/e2e"
ln -sfn "$OUT" "${OUT_ROOT:-$WEB/test-results}/latest"
# Keep the newest 14 runs' results (about 10 MB each).
ls -td "${OUT_ROOT:-$WEB/test-results}"/20* 2>/dev/null | tail -n +15 | while read -r d; do rm -rf "$d"; done
LOG="$OUT/run.log"
say() { echo "$*" | tee -a "$LOG"; }
step() { say ""; say "== $* =="; }
T0=$(date +%s)

# ---------- The native app's workflow scripts: offscreen, no services ----------

if [ "$MODE" = all ] || [ "$MODE" = native ]; then
  step "Native app"
  "$ROOT/crates/app/scenarios/run.sh" > "$OUT/native.txt" 2>&1 || true
  tee -a "$LOG" < "$OUT/native.txt"
fi
native_summary() {
  [ -f "$OUT/native.txt" ] || return 0
  echo "Native app: $(grep -c '^ok' "$OUT/native.txt") of $(grep -cE '^(ok|FAIL)' "$OUT/native.txt") scripts pass"
  grep -E '^FAIL|^error' "$OUT/native.txt" | sed 's/^/  Fail /' || true
}
if [ "$MODE" = native ]; then
  native_summary > "$OUT/summary.txt"; cat "$OUT/summary.txt"
  rm -rf "$LOCK" # nothing else was started: the services' cleanup below never runs
  if grep -q 'Fail' "$OUT/summary.txt"; then exit 1; fi
  exit 0
fi

# ---------- Services: free ports first, everything we start is stopped at the end (by PID) ----------

PIDS=()
# Everything the tests write to a temp folder (local R2 uploads, Bridge data,
# browser profiles) goes in one folder that is deleted at the end.
# Short, under /tmp: Chrome's socket paths in it must stay under 104 characters on a Mac.
RUN_TMP="$(mktemp -d /tmp/togeda-tests.XXXXXX)"
export TMPDIR="$RUN_TMP"
# pnpm as CI runs it: the version the root package.json pins. Through PATH,
# so the tests' own `pnpm exec wrangler` get it too.
PNPM_V="$(sed -n 's/.*"packageManager": *"pnpm@\([0-9.]*\)".*/\1/p' "$ROOT/package.json")"
REAL_PNPM="$(command -v pnpm || true)"
if [ -z "$REAL_PNPM" ] || [ "$(cd / && "$REAL_PNPM" --ignore-workspace -v 2>/dev/null)" != "$PNPM_V" ]; then
  PNPM_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/togeda-tests/pnpm-$PNPM_V"
  [ -x "$PNPM_DIR/node_modules/.bin/pnpm" ] || (mkdir -p "$PNPM_DIR" && cd "$PNPM_DIR" && npm install -s --no-save --prefix "$PNPM_DIR" "pnpm@$PNPM_V" >/dev/null)
  REAL_PNPM="$PNPM_DIR/node_modules/.bin/pnpm"
fi
mkdir -p "$RUN_TMP/bin"
printf '#!/bin/sh\nexec "%s" "$@"\n' "$REAL_PNPM" > "$RUN_TMP/bin/pnpm"
chmod +x "$RUN_TMP/bin/pnpm"
export PATH="$RUN_TMP/bin:$PATH"
OWN_DB=""
# With their children (wrangler runs workerd under pnpm), by PID.
kill_tree() { local c; for c in $(pgrep -P "$1" 2>/dev/null); do kill_tree "$c"; done; kill "$1" 2>/dev/null || true; }
TEST_PID=""
cleanup() {
  # The test running when the run stops: its relay, media-jobs and workerd too.
  [ -n "$TEST_PID" ] && kill -- "-$TEST_PID" 2>/dev/null || true
  for p in ${PIDS[@]+"${PIDS[@]}"}; do kill_tree "$p"; done
  sleep 1
  rm -rf "$RUN_TMP"
  # The test database goes too (made fresh at the start of each run).
  [ -n "$OWN_DB" ] && psql "$OWN_DB" -qc "drop database if exists togeda_tests with (force)" >/dev/null 2>&1 || true
  # An if, not &&: a false test as the trap's last command made every run exit 1
  # under set -e, so the nightly always said "found failures".
  if [ "$(cat "$LOCK/pid" 2>/dev/null)" = "$$" ]; then rm -rf "$LOCK"; fi
}
trap cleanup EXIT INT TERM
up() { (echo > "/dev/tcp/127.0.0.1/$1") 2>/dev/null; }
wait_http() { for _ in $(seq "${2:-60}"); do curl -sf "$1" >/dev/null 2>&1 && return 0; sleep 1; done; say "not up: $1"; return 1; }
# The stack's relay: 8080, or STACK_RELAY_PORT when another app has 8080.
RELAY="${STACK_RELAY_PORT:-8080}"
# The stack's ports and the ones the browser tests start their own relays and
# media-jobs on. With the lock held no other run is going, so a Togeda process
# there (anything started from this repo) was left by a stopped run and is
# stopped; another app's is reported.
for p in "$RELAY" 47971 47972 8081 8082 4173 8120 8086 8089 8091 8092 8093 8094 8095 8096 8097 8098 8099 8100 8101 8102 8103 8104 8105 8106 8107 8108 8109 8110 8111; do
  up "$p" || continue
  for pid in $(lsof -tiTCP:"$p" -sTCP:LISTEN 2>/dev/null); do
    case "$(ps -o command= -p "$pid")" in *"$ROOT/"*) echo "Port $p: stopping a Togeda process left by an earlier run (PID $pid)"; kill "$pid" 2>/dev/null ;; esac
  done
  sleep 1
  if up "$p"; then echo "Port $p is in use by $(lsof -nP -iTCP:"$p" -sTCP:LISTEN | awk 'NR==2 {print $1" (PID "$2")"}') (your own local stack?). Stop it, then run this again."; exit 1; fi
done
# The media edge takes the first free port from 8787 (another app may hold it).
EDGE=8787
while up "$EDGE"; do EDGE=$((EDGE + 1)); done
export MEDIA_PORT="$EDGE"
# Pages look for Togeda Bridge on 47800 only: with the Togeda Bridge app open
# there, the Bridge's browser tests and the scenarios that need Bridge are
# skipped (they never use your app).
BRIDGE_FREE=1
up 47800 && BRIDGE_FREE=0

# Postgres, and a database of its own.
if ! pg_isready -q -h localhost 2>/dev/null; then
  if command -v brew >/dev/null; then brew services start postgresql@16 >/dev/null 2>&1 || true; fi
  for _ in $(seq 20); do pg_isready -q -h localhost 2>/dev/null && break; sleep 1; done
  pg_isready -q -h localhost || { echo "Postgres isn't running on localhost:5432 (brew install postgresql@16)."; exit 1; }
fi
if [ -z "${DATABASE_URL:-}" ]; then
  # A fresh togeda_tests database each run, dropped again at the end.
  OWN_DB="postgres://$(whoami)@localhost:5432/postgres"
  DATABASE_URL="postgres://$(whoami)@localhost:5432/togeda_tests"
  psql "$OWN_DB" -qc "drop database if exists togeda_tests with (force)" >/dev/null
  psql "$OWN_DB" -qc "create database togeda_tests"
fi
export DATABASE_URL
export MEDIA_TOKEN_SECRET=local-media-secret

# ---------- Builds ----------

step "Builds"
cd "$ROOT"
say "engine tools (daw-media)"
cmake -S native -DTOGEDA_ENGINE_ONLY=ON -B build -G Ninja -DCMAKE_BUILD_TYPE=Release >>"$LOG" 2>&1
cmake --build build --target daw-media >>"$LOG" 2>&1
BRIDGE_BIN=""
if [ "$BRIDGE_FREE" = 0 ]; then
  say "headless Togeda Bridge: skipped, port 47800 is in use (the Togeda Bridge app?): quit it to run the Bridge tests and scenarios"
elif say "headless Togeda Bridge (its test plug-ins)" && cmake -S native -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release >>"$LOG" 2>&1 && cmake --build build-bridge --target daw-bridge-headless >>"$LOG" 2>&1; then
  BRIDGE_BIN="$ROOT/build-bridge/daw-bridge-headless"
else say "  the Bridge didn't build: its tests and the scenarios that need it are skipped (see run.log)"; fi
# togeda-render: the headless command line's bounce and analysis (scripts/headless-e2e.mjs).
HEADLESS_OK=0
if say "togeda-render (agents' headless bounce)" && cmake -S native -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release >>"$LOG" 2>&1 && cmake --build build-bridge --target togeda-render daw-bridge-headless >>"$LOG" 2>&1; then
  HEADLESS_OK=1
else say "  togeda-render didn't build: the headless test is skipped (see run.log)"; fi
say "services (api, relay, media-jobs)"
(cd services && cargo build --locked -p relay -p api -p media-jobs >>"$LOG" 2>&1)
say "web app"
# The workspace (web, edge/media, edge/pages) in one install.
(cd web && pnpm install --frozen-lockfile >>"$LOG" 2>&1 \
  && VITE_API_URL=http://localhost:8081 VITE_RELAY_URL=ws://localhost:$RELAY/v1 VITE_MEDIA_URL=http://localhost:$EDGE pnpm build >>"$LOG" 2>&1 \
  && pnpm exec playwright install chromium >>"$LOG" 2>&1)

# ---------- The stack: api (migrations), dev users, relay, the built app ----------

step "Stack"
S="$ROOT/services/target/debug"
API_PID=""
api_up() { # env assignments for the api; stops the one going first
  if [ -n "$API_PID" ]; then kill_tree "$API_PID"; for _ in $(seq 50); do up 8081 || break; sleep 0.2; done; fi
  env PORT=8081 "$@" "$S/api" >>"$OUT/api.log" 2>&1 & API_PID=$!; PIDS+=($API_PID)
  wait_http http://localhost:8081/healthz 60
}
api_up
psql "$DATABASE_URL" -q -v ON_ERROR_STOP=1 -f db/seeds/dev.sql >>"$LOG" 2>&1
PORT="$RELAY" SUPABASE_URL= "$S/relay" >"$OUT/relay.log" 2>&1 & PIDS+=($!)
wait_http "http://localhost:$RELAY/healthz" 30
cd "$WEB"
npx vite preview --port 4173 --strictPort >"$OUT/preview.log" 2>&1 & PIDS+=($!)
wait_http http://localhost:4173/ 30
APP=http://localhost:4173/
say "up: api :8081, relay :$RELAY, app :4173"

# ---------- The browser tests (CI's smoke job runs only smoke, sync and media) ----------

# The media edge, for the presets test and the scenarios (started once).
EDGE_PID=""
edge_up() {
  [ -n "$EDGE_PID" ] && return 0
  (cd "$ROOT/edge/media" && exec pnpm exec wrangler dev --local --port "$EDGE" --persist-to "$RUN_TMP/r2" \
    --var "APP_ORIGIN:http://localhost:4173,http://127.0.0.1:47971" --var "MEDIA_TOKEN_SECRET:$MEDIA_TOKEN_SECRET" >>"$OUT/edge.log" 2>&1) & EDGE_PID=$!; PIDS+=($EDGE_PID)
  wait_http "http://localhost:$EDGE/healthz" 90 || true
}

E2E_RESULTS=()
E2E_SKIPPED=""
run_e2e() { # name, then env assignments
  local name="$1"; shift
  # E2E_ONLY="menus-e2e presets-e2e": only the browser tests named (a change that touches a few).
  if [ -n "${E2E_ONLY:-}" ] && [[ " $E2E_ONLY " != *" $name "* ]]; then return 0; fi
  local t=$(date +%s)
  # In a process group of its own: what a test leaves behind (wrangler's
  # workerd outlives pnpm) is stopped with it, so the next test gets the port.
  # E2E_SHOTS=<dir>: the tests that take a screenshots folder write theirs there (guide images to re-shoot).
  set -m; env "$@" node "scripts/$name.mjs" "$APP" ${E2E_SHOTS:+"$E2E_SHOTS"} >"$OUT/e2e/$name.log" 2>&1 & local pid=$!; set +m
  TEST_PID=$pid
  if wait "$pid"; then r=Pass; else r=Fail; fi
  kill -- "-$pid" 2>/dev/null || true
  # Until they're gone: a Bridge still closing holds 47800, which the next test's needs.
  for _ in $(seq 50); do kill -0 -- "-$pid" 2>/dev/null || break; sleep 0.2; done
  kill -9 -- "-$pid" 2>/dev/null || true
  TEST_PID=""
  local line="$r    $name ($(( $(date +%s) - t )) s)"
  [ "$r" = Fail ] && line="$line: $(grep -m1 -E '^ *FAIL|Error|error' "$OUT/e2e/$name.log" | cut -c1-140)"
  E2E_RESULTS+=("$line"); say "  $line"
}
if [ "$MODE" = all ] || [ "$MODE" = e2e ]; then
  step "Browser tests"
  R="RELAY_BIN=$S/relay"; M="MEDIA_JOBS_BIN=$S/media-jobs"; D="DAW_MEDIA=$ROOT/build/daw-media"
  run_e2e dawproject-e2e "$R"
  run_e2e main-checks-e2e "$R"
  run_e2e inserts-e2e "$R"
  run_e2e collections-e2e "$R"
  run_e2e automation-e2e "$R"
  run_e2e bitwig-recs-e2e "$R"
  run_e2e scenes-arrange-e2e "$R"
  # Editing details (each about 10-50 s, silent): several selected tracks, group tracks, mix groups and VCAs, the
  # tempo track, Session View clicks, Strip Silence, clip tools, the QoL picks, Quantize Audio, Ardour's details.
  run_e2e tracks-e2e "$R"
  run_e2e groups-e2e "$R"
  run_e2e mixgroups-e2e "$R"
  run_e2e tempo-e2e "$R"
  run_e2e session-e2e "$R"
  run_e2e strip-e2e "$R"
  run_e2e clip-tools-e2e "$R"
  run_e2e qol-e2e "$R"
  run_e2e quantize-e2e "$R"
  run_e2e ardour-details-e2e "$R"
  run_e2e ardour-edits-e2e "$R"
  # Sample cutting (Leo 2026-11-30): Quantize Audio's hits fixed by hand and Separate, Separate Clip at Transients
  # and on Grid (silent, about 15 s).
  run_e2e cutting-e2e "$R"
  run_e2e waitlist-e2e "API_BIN=$S/api"
  run_e2e picture-pins-e2e "$R"
  run_e2e picture-tools-e2e "$R"
  run_e2e share-picture-e2e "$R" "$M" "$D"
  run_e2e voice-e2e "$R" "$M"
  run_e2e range-e2e "$R"
  run_e2e paste-e2e "$R"
  run_e2e play-cursor-e2e "$R"
  run_e2e undo-e2e "$R"
  run_e2e jam-e2e "$M" "$D"
  run_e2e collab-e2e
  run_e2e qol-together-e2e
  run_e2e tracks-copy-e2e
  run_e2e share-links-e2e "API_BIN=$S/api" "EDGE_PORT=$EDGE"
  # Reviews and albums: each starts its own media edge on $EDGE; the api writes covers through it.
  api_up "MEDIA_EDGE_URL=http://localhost:$EDGE" || true
  run_e2e review-e2e "$R" "$M" "$D" "MEDIA_PORT=$EDGE"
  run_e2e album-e2e "$R" "$M" "$D" "MEDIA_PORT=$EDGE"
  run_e2e local-review-e2e "$M" "$D" "MEDIA_PORT=$EDGE"
  api_up || true
  run_e2e solo-sync-e2e
  run_e2e offline-history-e2e
  run_e2e song-merge-e2e
  # Live agent edits (Leo 2026-11-28): an agent's edit while playing (muted) lands on the next bar, Before / After
  # flips it, a corrupt or foreign project file never empties the song.
  run_e2e live-agent-e2e
  # New from an agent plays muted until it's done (Leo 2026-11-30).
  run_e2e agent-hold-e2e
  # Sounds to try (Leo 2026-11-30, sound options recs 1-6): the clip's line, a step heard only here, Keep, Undo.
  run_e2e sound-offers-e2e
  run_e2e chat-pins-e2e
  run_e2e offline-project-e2e
  run_e2e share-copy-e2e
  run_e2e browser-e2e
  run_e2e places-big-folder  # Places with 5,000 files and a subfolder of 5,000 more: no long tasks (about 10 s)
  run_e2e switch-e2e         # another project opened in the same page (switchProject), Back and Forward
  # The Bridge's: a plug-in that stops working, MIDI controllers, plug-in tracks, printed
  # plug-ins, Clip FX and presets (the headless Bridge, built above unless the app holds 47800).
  if [ -n "$BRIDGE_BIN" ]; then
    B="BRIDGE_BIN=$BRIDGE_BIN"
    run_e2e hardware-e2e "$R" "$B" RELAY_PORT=8095
    run_e2e midi-e2e "$R" "$B"
    run_e2e bridge-e2e "$R" "$B"
    run_e2e prints-e2e "$R" "$B"
    # Instruments on MIDI tracks (Leo 2026-11-28): picker, playing, printed export (Test Synth).
    # Preset surfing on a plug-in card (Leo 2026-11-30): steps play only for you, Esc, Keep, Before surfing.
    # An agent's attached picture plays in the window without Link Video (needs togeda-picture, Mac).
    if [ "$(uname)" = Darwin ] && cmake --build build-bridge --target togeda-picture >>"$LOG" 2>&1; then run_e2e agent-picture-e2e "$B"; fi
    # The window's Export made in the app, into Bounced Files (Leo 2026-11-30, "do 1 and 3 do more native").
    run_e2e app-export-e2e "$B"
    # The Mac window with no WebAssembly engine: import, waveform, Native play, Commit Track, no engine requests (Leo 2026-11-30).
    run_e2e window-nowasm-e2e "$B"
    # The editor tests ported to the window harness (window-harness.mjs: daw-bridge-headless as the Togeda window, no Wasm).
    # piano-roll-e2e and clip-gain-e2e need no server; arrange-e2e and picture-e2e put two windows on one online
    # project through the relay (the rest of the ~65 browser tests above are still on the old dev-user page: they wait
    # for the same swap, "To port a test" in window-harness.mjs; collab-e2e is browser-only and needs a rewrite).
    run_e2e piano-roll-e2e "$B"
    run_e2e clip-gain-e2e "$B"
    run_e2e plugin-stopped-e2e "$B"
    run_e2e arrange-e2e "$R" "$M" "$D" "$B"
    run_e2e picture-e2e "$R" "$B"
    # The app uploads from a project's folder (its own media edge on $EDGE).
    # app-upload-e2e used media.html (removed with the Wasm); not run until it moves to the window harness.
    # The project keeps each plug-in's settings in storage: the api with the media edge for
    # this one, then as before. Last, since share-links starts its own edge on $EDGE.
    edge_up
    api_up "MEDIA_EDGE_URL=http://localhost:$EDGE" || true
    run_e2e presets-e2e "$R" "$B"
    api_up || true
  else
    E2E_SKIPPED="the Bridge's 6 tests (port 47800 is in use or the Bridge didn't build)"
  fi
fi

# ---------- Agents' headless command line (scripts/headless/, docs/dev/agents.md) ----------

if [ "$MODE" = all ] || [ "$MODE" = e2e ]; then
  if [ "$HEADLESS_OK" = 1 ]; then
    step "Headless (agents)"
    run_e2e headless-e2e
    run_e2e groove-bench  # togeda music's drum groove on songs with a known answer
    run_e2e tempo-bench   # the tempo finder on made-up takes (slips, swing, a change, drift) and ~/.togeda/tempo-takes.json
    run_e2e hits-bench    # hits and drum names on made-up drums (ghosts, a chord, soft hats, toms) and ~/.togeda/hits-takes.json
    run_e2e melody-bench  # togeda music's top line and motifs on tunes with a known answer
    run_e2e hearing-bench # the measures that follow the ear (roughness in asper, tilt and bumps, loudness heard, consonance from notes) on sounds with a known answer
    run_e2e techno-bench  # repetitive electronic music: changes on the phrase lines, breakdown, build and drop, the low end's timing, club level and very low bass
    run_e2e vibe-bench    # the vibe read (space, character, tempo, layers, texture, harmony, words) on songs with a known answer
    run_e2e ear-bench     # togeda listen's transitions, monotony and onsets on a song with a known form
    run_e2e section-bench # section cuts found from the sound alone, on songs with known sections
  else
    E2E_SKIPPED="${E2E_SKIPPED:+$E2E_SKIPPED; }the headless test (togeda-render didn't build)"
  fi
  # MIDI torture (Leo 2026-11-28): random edits by the thousand, merges, aliases, big clips, .mid fuzz, 16 agents
  # writing one project at once; no browser or server (about 40 s).
  run_e2e midi-torture-test
  # CLI gaps (Leo 2026-11-29): route, group, VCA, mix groups, tempo map, Insert/Delete Time, conform; commit where
  # togeda-render and the plug-in host are built (about 10 s).
  run_e2e cli-gaps-test
  # Headless speed recs 1-4 (Leo 2026-11-29): serve starting by itself, the warm-up, the Omnisphere host queue,
  # music --bars, in a HOME of its own (about 20 s).
  run_e2e headless-speed-test
  # Agent guardrails (Leo 2026-11-30, recs 1-6): serve's key, a run asked from a comment kept to its project,
  # links and lasting steps on the person's word, comments as data (about 60 s).
  run_e2e agent-guard-test
  # Comments on pieces for agents (Leo 2026-11-29, comment menu recs 1-4): notes, plug-ins, the version heard,
  # an asked agent's thread on its commits (about 5 s).
  run_e2e comment-pieces-test
  # Loops from recordings (Leo 2026-11-29): a made-up jam's bars and seams, a picked loop bounced and its seams
  # checked (never played), copy keeping warp, sounds hearing a loop's tempo over its name (about 6 s).
  [ "$HEADLESS_OK" = 1 ] && run_e2e loop-test
  # Sample cutting for agents (Leo 2026-11-30): split --hits/--every/--at, hits, trim and slip, heal, cut, normalize,
  # reverse, consolidate where togeda-render is built (about 8 s, silent).
  run_e2e cutting-test
  run_e2e sampler-test
  run_e2e drum-sort-test
  # Sound groups (Leo 2026-11-30, "do recs" 1, 2, 4): score groups, tidy, kit --tracks/--pad/--update (kit parts
  # where togeda-render is built; about 15 s, silent).
  run_e2e sound-groups-test
  # Sound options (Leo 2026-11-30, "do recs" 1-6): `offer` on a clip and a kit's pad, matched levels, keep, replace,
  # clear, refusals (about 10 s, silent).
  run_e2e sound-offers-test
  # Render torture: extreme MIDI projects bounced through togeda-render, each WAV checked (about 20 s).
  [ "$HEADLESS_OK" = 1 ] && run_e2e render-torture-test
  [ "$HEADLESS_OK" = 1 ] && run_e2e sound-map-test   # kept Omnisphere chains read as new copies do (Mac with Omnisphere, about 1 min)
  # Plug-in torture: real AUs (Apple's, plus free ones if installed) through the headless host (about 1 min).
  [ "$HEADLESS_OK" = 1 ] && run_e2e plugin-torture-test
fi

# ---------- The native engine's local tests (native/tests, docs/dev/bridge.md "Local engine tests") ----------

run_native() { # a test program in build-bridge, then its arguments; a line in the summary as the browser tests'
  local name="$1"; shift
  if [ -n "${E2E_ONLY:-}" ] && [[ " $E2E_ONLY " != *" $name "* ]]; then return 0; fi
  local t=$(date +%s) r=Pass
  env DAW_BRIDGE_CLAP_PATH="$ROOT/build-bridge/test-clap" "$ROOT/build-bridge/$name" "$@" >"$OUT/e2e/$name.log" 2>&1 || r=Fail
  local line="$r    $name ($(( $(date +%s) - t )) s)"
  [ "$r" = Fail ] && line="$line: $(grep -m1 -E '^FAIL' "$OUT/e2e/$name.log" | cut -c1-140)"
  E2E_RESULTS+=("$line"); say "  $line"
}
if [ "$MODE" = all ] || [ "$MODE" = e2e ]; then
  step "Native engine"
  NATIVE_TESTS="native-stuck-notes-test native-dropout-test native-loop-pages-test native-rates-test native-export-edge-test native-device-test media-corpus-test plugin-reopen-test"
  # shellcheck disable=SC2086
  if (cd "$ROOT" && cmake -S native -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release >>"$LOG" 2>&1 \
      && cmake --build build-bridge --target $NATIVE_TESTS test-clap-delay >>"$LOG" 2>&1); then
    run_native native-stuck-notes-test   # stuck-note fuzz: edits, loops, jumps, tempo, mutes, stop and thru while playing (about 17 s)
    run_native native-dropout-test       # edits while playing at 64 frames on the null clock: 0 overloads, late returns, disk misses (about 12 s)
    run_native native-loop-pages-test    # short loops and Plays while playing over 32 paged tracks at 64 frames: no page late (about 40 s)
    run_native native-rates-test         # 44.1/48/88.2/96 kHz: playback = export, resampled files, automation and note timing (about 8 s)
    run_native native-export-edge-test   # export edges: ranges, every rate, endless tails, mutes, empty, 1000 clips, routed stems, twice (about 2 s)
    run_native native-device-test        # the output unplugged, changed and asleep while playing, recording and exporting (about 6 s)
    run_native media-corpus-test         # 246 odd, cut and damaged audio files through the app's import (about 8 s)
    run_native plugin-reopen-test        # every plug-in's settings and sound through save and reopen (test, CLAP; Apple's AUs on a Mac)
  else
    E2E_SKIPPED="${E2E_SKIPPED:+$E2E_SKIPPED; }the native engine's tests (they didn't build, see run.log)"
  fi
fi

# ---------- The scenarios, with the media edge, media-jobs and the headless Bridge ----------

if [ "$MODE" = all ] || [ "$MODE" = scenarios ]; then
  step "Scenarios"
  edge_up
  PORT=8082 MEDIA_EDGE_URL="http://localhost:$EDGE" DAW_MEDIA="$ROOT/build/daw-media" "$S/media-jobs" >"$OUT/media-jobs.log" 2>&1 & PIDS+=($!)
  wait_http http://localhost:8082/healthz 30 || true
  RELAY_BIN="$S/relay" BRIDGE_BIN="$BRIDGE_BIN" MEDIA_URL="http://localhost:$EDGE" OUT="$OUT/scenarios" FIXTURES="$WEB/scenario-fixtures" \
    BROWSER_CHANNEL="$([ "${CHROME:-}" = 1 ] && echo chrome)" \
    node scripts/scenarios-e2e.mjs "$APP" ${IDS[@]+"${IDS[@]}"} 2>&1 | tee "$OUT/scenarios.log" | grep -E '^[A-Z]{2}-[0-9]{2} |-> ' || true
fi

# ---------- Performance: numbers into perf.json, compared with the last run's ----------

if [ "$MODE" = perf ] || { [ "$MODE" = all ] && [ "${PERF:-0}" = 1 ]; }; then
  step "Performance"
  RELAY_BIN="$S/relay" BRIDGE_BIN="$BRIDGE_BIN" PERF_PORT=8106 "$WEB/scripts/perf-stage.sh" "$APP" "$OUT" 2>&1 | tee -a "$LOG" || true
fi

# ---------- One summary ----------

{
  echo "Togeda local tests · $(git -C "$ROOT" rev-parse --short HEAD) $(git -C "$ROOT" rev-parse --abbrev-ref HEAD) · $(date '+%Y-%m-%d %H:%M') · $(( ($(date +%s) - T0) / 60 )) min"
  fails=0
  for l in ${E2E_RESULTS[@]+"${E2E_RESULTS[@]}"}; do case "$l" in Fail*) fails=$((fails + 1)) ;; esac; done
  if [ ${#E2E_RESULTS[@]} -gt 0 ]; then
    echo "Browser tests: $(( ${#E2E_RESULTS[@]} - fails )) of ${#E2E_RESULTS[@]} pass"
    for l in "${E2E_RESULTS[@]}"; do echo "  $l"; done
  fi
  if [ -n "$E2E_SKIPPED" ]; then echo "  Skipped: $E2E_SKIPPED"; fi
  if [ -f "$OUT/native.txt" ]; then echo; native_summary; fi
  if [ -f "$OUT/scenarios/summary.txt" ]; then echo; cat "$OUT/scenarios/summary.txt"; echo "Report: $OUT/scenarios/report.html"; fi
  if [ -f "$OUT/perf.txt" ]; then echo; cat "$OUT/perf.txt"; echo "Numbers: $OUT/perf.json"; fi
} > "$OUT/summary.txt"
echo; cat "$OUT/summary.txt"
grep -q '^Fail\|^  Fail' "$OUT/summary.txt" && exit 1 || exit 0
