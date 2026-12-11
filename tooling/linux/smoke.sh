#!/usr/bin/env bash
# Starts the Togeda app on Linux with no screen (Xvfb, software Vulkan) and checks that it opens the Demo Song with the
# engine running, then quits it. CI's linux-app job runs it; locally, in the Docker box (tooling/linux/Dockerfile):
#   tooling/linux/smoke.sh target/debug/gpui-timeline
set -euo pipefail
app=${1:?usage: smoke.sh <path to gpui-timeline>}
home=$(mktemp -d)
log="$home/app.log"
display=:${SMOKE_DISPLAY:-97}
Xvfb "$display" -screen 0 1600x1000x24 >/dev/null 2>&1 &
xvfb=$!
trap 'kill "$xvfb" 2>/dev/null || true; [ -n "${pid:-}" ] && kill -9 "$pid" 2>/dev/null || true' EXIT
sleep 1
HOME="$home" DISPLAY="$display" "$app" >"$log" 2>&1 &
pid=$!
# The project opens, then the engine starts after the first frames (app/run.rs).
for _ in $(seq 60); do
  grep -q "engine in this process" "$log" && break
  kill -0 "$pid" 2>/dev/null || { cat "$log"; echo "smoke: the app quit"; exit 1; }
  sleep 1
done
grep -q "opened .*Demo Song" "$log" || { cat "$log"; echo "smoke: no Demo Song"; exit 1; }
grep -q "engine in this process" "$log" || { cat "$log"; echo "smoke: the engine didn't start"; exit 1; }
sleep 3
kill -0 "$pid" 2>/dev/null || { cat "$log"; echo "smoke: the app quit after opening"; exit 1; }
cat "$log"
echo "smoke: the app opened the Demo Song with the engine on Linux"
