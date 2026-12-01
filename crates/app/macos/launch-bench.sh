#!/bin/bash
# Measures how fast a built Togeda.app launches and what it costs once open, one line per measure with the median,
# so two builds (before and after a change) can be compared:
#
#   crates/app/macos/launch-bench.sh --app "/path/Before/Togeda Dev.app" --label before --project ~/Music/Togeda/Song
#   crates/app/macos/launch-bench.sh --app "/path/After/Togeda Dev.app"  --label after  --project ~/Music/Togeda/Song
#
# Usage: launch-bench.sh [--app APP] [--label NAME] [--runs N] [--project PATH] [--data DIR | --shared-data]
#                        [--purge] [--no-window] [--idle SECONDS]
#   --app APP       the app bundle; default target/bundle/Togeda Dev.app, built with bundle.sh --dev
#                   when it isn't there
#   --runs N        launches per measure (default 5)
#   --project PATH  a project folder or .togeda to open, the same one for both builds; without it the app opens
#                   whatever it opened last
#   --data DIR      the app's data folder for the runs (DAW_BRIDGE_DATA). Default: a folder of the bench's own in
#                   ~/Library/Caches/togeda-launch-bench, so the installed Togeda's data (its app-link.json) is
#                   never written. --shared-data leaves the app on its usual folder.
#   --purge         cold launches: empty the file cache before each one (sudo purge; asks for the password once).
#                   Without it, cold launches are measured only when sudo needs no password.
#   --no-window     only what needs no window: binary and bundle size, libraries, time to main. Chosen by itself
#                   when there is no window server (a CI runner, ssh).
#   --idle SECONDS  how long after launch memory is read (default 10)
#
# What it measures:
#   size, libraries      the executable, the bundle, the libraries the executable links (otool -L)
#   time to main         `Togeda --help`: load, static initializers, main, exit (no window, no engine)
#   first window         process start to the first window on screen (CGWindowList, by a small Swift tool built
#                        once), and the shell's own launch marks when the build has them (log, subsystem
#                        app.togeda.shell)
#   engine ready         process start to the app's "engine in this process" line
#   project open         process start to the app's "opened ..." line (the project read from disk)
#   memory               physical footprint after --idle seconds (vmmap --summary, footprint; a build signed
#                        with the hardened runtime lets neither look without sudo: then only ps's resident size)
# The app is started as its own executable with DAW_BRIDGE_PORT (47875 unless set), beside an installed Togeda,
# and asked to quit after each run (then stopped if it doesn't). Bash 3.2, a Mac only.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
APP_DIR=$(cd "$HERE/.." && pwd)
APP=""
LABEL=""
RUNS=5
PROJECT=""
DATA=""
SHARED=0
PURGE=0
NO_WINDOW=0
IDLE=10
while [ $# -gt 0 ]; do
  case $1 in
    --app) APP=$2; shift ;;
    --label) LABEL=$2; shift ;;
    --runs) RUNS=$2; shift ;;
    --project) PROJECT=$2; shift ;;
    --data) DATA=$2; shift ;;
    --shared-data) SHARED=1 ;;
    --purge) PURGE=1 ;;
    --no-window) NO_WINDOW=1 ;;
    --idle) IDLE=$2; shift ;;
    -h|--help) sed -n '2,35p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift
done
[ "$(uname)" = Darwin ] || { echo "launch-bench.sh measures the Mac app; run it on a Mac" >&2; exit 1; }
case $RUNS in ''|*[!0-9]*|0) echo "--runs wants a number above 0" >&2; exit 2 ;; esac
case $IDLE in ''|*[!0-9]*) echo "--idle wants whole seconds" >&2; exit 2 ;; esac

if [ -z "$APP" ]; then
  APP="${CARGO_TARGET_DIR:-$(cd "$APP_DIR/../.." && pwd)/target}/bundle/Togeda Dev.app"
  if [ ! -d "$APP" ]; then
    echo "== no app at $APP: building it (bundle.sh --dev)" >&2
    "$HERE/bundle.sh" --dev >&2
  fi
fi
[ -d "$APP" ] || { echo "no app at $APP" >&2; exit 1; }
APP=$(cd "$APP" && pwd)
EXE_NAME=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$APP/Contents/Info.plist" 2>/dev/null || echo Togeda)
EXE="$APP/Contents/MacOS/$EXE_NAME"
[ -x "$EXE" ] || { echo "no executable at $EXE" >&2; exit 1; }
VERSION=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist" 2>/dev/null || echo "?")
[ -n "$LABEL" ] || LABEL="$(basename "$APP" .app) $VERSION"

# This build must not be running already; an installed Togeda (another bundle) is left alone.
if pgrep -f "$EXE" >/dev/null 2>&1; then
  echo "$EXE is already running: quit it first" >&2
  exit 1
fi

export DAW_BRIDGE_PORT=${DAW_BRIDGE_PORT:-47875}
WORK=$HOME/Library/Caches/togeda-launch-bench
mkdir -p "$WORK"
if [ $SHARED = 0 ]; then
  [ -n "$DATA" ] || DATA="$WORK/data"
  mkdir -p "$DATA"
  export DAW_BRIDGE_DATA=$DATA
fi
RUN_LOG=$WORK/run.log

# ---- small helpers -------------------------------------------------------------------------------------------

now_ms() { perl -MTime::HiRes=time -e 'printf "%.0f\n", time * 1000'; }

# median of the numbers on stdin; "n/a" when there are none
median() {
  sort -n | awk '{ v[NR] = $1 } END { if (NR == 0) { print "n/a"; exit } if (NR % 2) print v[(NR + 1) / 2]; else printf "%.0f\n", (v[NR / 2] + v[NR / 2 + 1]) / 2 }'
}

# report NAME UNIT VALUES...: one line, the median and every run
report() {
  local name=$1 unit=$2
  shift 2
  local all="$*"
  if [ -z "$all" ]; then
    printf '%-28s %-34s n/a\n' "$LABEL" "$name"
    return
  fi
  local med
  med=$(printf '%s\n' $all | median)
  printf '%-28s %-34s median %s %s   [%s]\n' "$LABEL" "$name" "$med" "$unit" "$all"
}

line() { printf '%-28s %-34s %s\n' "$LABEL" "$1" "$2"; }

# "85.2M" / "1.1G" / "900K" -> MB
to_mb() {
  awk -v v="$1" 'BEGIN { n = v + 0; u = substr(v, length(v)); if (u == "G") n *= 1024; else if (u == "K") n /= 1024; else if (u == "B") n /= 1048576; printf "%.1f\n", n }'
}

# The Swift tool: `window PID SECONDS` prints the ms from the process's start to its first window on screen;
# `quit PID` asks that app to quit (the Quit Apple event, as the Dock sends it).
TOOL=$WORK/launch-bench-tool
build_tool() {
  local src=$WORK/launch-bench-tool.swift
  cat > "$src" <<'SWIFT'
import AppKit
import CoreGraphics
import Foundation

func processStart(_ pid: pid_t) -> Double? {
    var info = kinfo_proc()
    var size = MemoryLayout<kinfo_proc>.stride
    var mib: [Int32] = [CTL_KERN, KERN_PROC, KERN_PROC_PID, pid]
    guard sysctl(&mib, UInt32(mib.count), &info, &size, nil, 0) == 0, size > 0 else { return nil }
    let t = info.kp_proc.p_starttime
    return Double(t.tv_sec) + Double(t.tv_usec) / 1e6
}

func now() -> Double {
    var t = timeval()
    gettimeofday(&t, nil)
    return Double(t.tv_sec) + Double(t.tv_usec) / 1e6
}

let args = CommandLine.arguments
guard args.count >= 3, let pid = Int32(args[2]) else {
    FileHandle.standardError.write("usage: window PID SECONDS | quit PID\n".data(using: .utf8)!)
    exit(2)
}
switch args[1] {
case "quit":
    let ok = NSRunningApplication(processIdentifier: pid)?.terminate() ?? false
    exit(ok ? 0 : 1)
case "window":
    let limit = args.count > 3 ? Double(args[3]) ?? 30 : 30
    guard let start = processStart(pid) else { exit(1) }
    while now() - start < limit {
        if kill(pid, 0) != 0 { exit(1) }  // gone
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
        for w in list {
            let owner = (w[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value
            let layer = (w[kCGWindowLayer as String] as? NSNumber)?.intValue
            if owner == pid, layer == 0 {
                print(Int(((now() - start) * 1000).rounded()))
                exit(0)
            }
        }
        usleep(4000)
    }
    exit(1)
default:
    exit(2)
}
SWIFT
  if [ -x "$TOOL" ] && [ "$TOOL" -nt "$0" ]; then return 0; fi
  xcrun swiftc -O -o "$TOOL" "$src" >/dev/null 2>"$WORK/tool-build.log" || { rm -f "$TOOL"; return 1; }
}

APP_PID=""
stop_app() {
  local pid=$APP_PID
  [ -n "$pid" ] || return 0
  APP_PID=""
  kill -0 "$pid" 2>/dev/null || return 0
  if [ -x "$TOOL" ]; then "$TOOL" quit "$pid" >/dev/null 2>&1 || true; fi
  local i=0
  while kill -0 "$pid" 2>/dev/null && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
  if kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null || true
    i=0
    while kill -0 "$pid" 2>/dev/null && [ $i -lt 30 ]; do sleep 0.1; i=$((i + 1)); done
    kill -KILL "$pid" 2>/dev/null || true
  fi
}
trap 'stop_app' EXIT

# ---- what needs no window ------------------------------------------------------------------------------------

echo "== $LABEL: $APP"
line "architectures" "$(lipo -archs "$EXE" 2>/dev/null || echo "?")"
line "executable size" "$(stat -f %z "$EXE" | awk '{ printf "%.1f MB", $1 / 1048576 }')"
line "bundle size" "$(du -sk "$APP" | awk '{ printf "%.1f MB", $1 / 1024 }')"
LIBS=$(otool -L "$EXE" | awk 'NR > 1 { print $1 }')
LIBS_ALL=$(printf '%s\n' "$LIBS" | grep -c . || true)
LIBS_OWN=$(printf '%s\n' "$LIBS" | grep -v -e '^/usr/lib/' -e '^/System/' | grep -c . || true)
line "libraries linked (otool -L)" "$LIBS_ALL, of them $LIBS_OWN not the system's"
if [ -d "$APP/Contents/Frameworks" ]; then
  line "Contents/Frameworks" "$(ls "$APP/Contents/Frameworks" | tr '\n' ' ')"
fi
line "signature" "$(codesign -dv "$APP" 2>&1 | sed -n 's/^Authority=//p' | head -1 | grep . || echo "ad hoc or none")"

# Time to main and back out: --help loads the program and its libraries, runs static initializers and main's first
# lines, prints and exits. The first run after a build also pays the system's first check of the code.
TIMES=""
i=0
while [ $i -le "$RUNS" ]; do
  t0=$(now_ms)
  "$EXE" --help >/dev/null 2>&1 || true
  t1=$(now_ms)
  if [ $i -gt 0 ]; then TIMES="$TIMES $((t1 - t0))"; else FIRST_HELP=$((t1 - t0)); fi  # run 0 warms the cache
  i=$((i + 1))
done
line "time to main, first run" "$FIRST_HELP ms"
report "time to main (--help, warm)" ms $TIMES

# ---- with a window -------------------------------------------------------------------------------------------

if [ $NO_WINDOW = 0 ] && [ "$(launchctl managername 2>/dev/null || true)" != Aqua ]; then
  NO_WINDOW=1
  echo "== no window server in this session ($(launchctl managername 2>/dev/null || echo unknown))"
fi
if [ $NO_WINDOW = 1 ]; then
  line "first window" "SKIPPED: no window (use a logged-in Mac for it)"
  line "engine ready" "SKIPPED: no window"
  line "project open" "SKIPPED: no window"
  line "memory" "SKIPPED: no window"
  exit 0
fi

HAVE_TOOL=1
build_tool || { HAVE_TOOL=0; echo "== the window tool didn't build ($WORK/tool-build.log): first window from the app's launch marks only" >&2; }

# launch_once: starts the app, fills W (first window ms), E (engine ready ms), O (project open ms), MARK_W and
# MARK_L (the shell's own marks, when the build has them); leaves it running with APP_PID set.
launch_once() {
  W=""; E=""; O=""; MARK_W=""; MARK_L=""
  : > "$RUN_LOG"
  # perl starts the app with no shell in between, says its pid and stamps each line the app prints.
  perl -MTime::HiRes=time -e '
    $| = 1;
    # Fork and exec by hand: open "-|" with a one-element list runs it through the shell, which splits the
    # bundle path at its space ("Togeda Dev.app").
    my $pid = open(my $out, "-|") // die "cannot fork: $!";
    if ($pid == 0) { exec { $ARGV[0] } @ARGV; die "cannot start $ARGV[0]: $!" }
    printf "%.3f PID %d\n", time, $pid;
    while (<$out>) { printf "%.3f %s", time, $_ }
  ' "$EXE" ${PROJECT:+"$PROJECT"} >> "$RUN_LOG" 2>&1 &
  local i=0
  while [ $i -lt 50 ]; do
    APP_PID=$(awk '$2 == "PID" { print $3; exit }' "$RUN_LOG")
    [ -n "$APP_PID" ] && break
    sleep 0.1
    i=$((i + 1))
  done
  [ -n "$APP_PID" ] || { echo "the app didn't start (see $RUN_LOG)" >&2; return 1; }
  if [ $HAVE_TOOL = 1 ]; then
    W=$("$TOOL" window "$APP_PID" 30 2>/dev/null || true)
  else
    sleep 5
  fi
  sleep 1  # the lines after the window (a late engine line) and the log's own delay
  local start
  start=$(awk '$2 == "PID" { print $1; exit }' "$RUN_LOG")
  E=$(awk -v s="$start" '/engine in this process/ { printf "%.0f\n", ($1 - s) * 1000; exit }' "$RUN_LOG")
  O=$(awk -v s="$start" '$2 == "opened" { printf "%.0f\n", ($1 - s) * 1000; exit }' "$RUN_LOG")
  local marks
  marks=$(log show --last 2m --style compact --predicate "subsystem == \"app.togeda.shell\" AND category == \"launch\" AND processID == $APP_PID" 2>/dev/null || true)
  MARK_W=$(printf '%s\n' "$marks" | sed -n 's/.*first window \([0-9][0-9]*\) ms.*/\1/p' | head -1)
  MARK_L=$(printf '%s\n' "$marks" | sed -n 's/.*shell launch \([0-9][0-9]*\) ms.*/\1/p' | head -1)
}

# measure KIND: RUNS launches; KIND cold empties the file cache before each.
measure() {
  local kind=$1 ws="" es="" os="" mws="" mls="" fps="" vms="" rss="" n=0
  while [ $n -lt "$RUNS" ]; do
    if [ "$kind" = cold ]; then sudo purge; sleep 2; fi
    launch_once || break
    ws="$ws $W"; es="$es $E"; os="$os $O"; mws="$mws $MARK_W"; mls="$mls $MARK_L"
    if [ "$kind" = warm ]; then
      sleep "$IDLE"
      local vm fp
      vm=$(vmmap --summary "$APP_PID" 2>/dev/null | sed -n 's/^Physical footprint:[[:space:]]*\([0-9.]*[KMGB]\).*/\1/p' | head -1 || true)
      [ -z "$vm" ] || vms="$vms $(to_mb "$vm")"
      fp=$(footprint -p "$APP_PID" 2>/dev/null | sed -n 's/.*Footprint:[[:space:]]*\([0-9.]*\) *\([KMG]\)B.*/\1\2/p' | head -1 || true)
      [ -z "$fp" ] || fps="$fps $(to_mb "$fp")"
      rss="$rss $(ps -o rss= -p "$APP_PID" | awk '{ printf "%.1f", $1 / 1024 }')"
    fi
    stop_app
    sleep 1
    n=$((n + 1))
  done
  report "first window ($kind)" ms $ws
  report "engine ready ($kind)" ms $es
  report "project open ($kind)" ms $os
  report "mark: shell launch ($kind)" ms $mls
  report "mark: first window ($kind)" ms $mws
  if [ "$kind" = warm ]; then
    report "memory after ${IDLE} s (vmmap)" MB $vms
    report "memory after ${IDLE} s (footprint)" MB $fps
    report "resident after ${IDLE} s (ps rss)" MB $rss
  fi
}

# One launch nobody counts: the first after a build pays the system's check of the code and any permission prompt.
launch_once || true
stop_app
sleep 1

if [ $PURGE = 1 ]; then sudo -v; fi
if [ $PURGE = 1 ] || sudo -n true 2>/dev/null; then
  measure cold
else
  line "cold launches" "SKIPPED: need sudo purge (run with --purge)"
fi
measure warm
