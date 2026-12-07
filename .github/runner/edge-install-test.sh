#!/usr/bin/env bash
# edge-install.sh: three installers at once (two builds and a half-hourly check) take turns under the lock and
# leave one whole Togeda Edge.app and nothing waiting. Runs anywhere: plutil and ditto are stubbed.
#   bash .github/runner/edge-install-test.sh
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/b/Togeda Edge.app/Contents/MacOS" "$T/bin"
touch "$T/b/Togeda Edge.app/Contents/MacOS/Togeda"; chmod +x "$T/b/Togeda Edge.app/Contents/MacOS/Togeda"
printf '#!/bin/sh\necho 0.1.1\n' > "$T/bin/plutil"
printf '#!/bin/sh\nsleep 1; cp -R "$1" "$2"\n' > "$T/bin/ditto"   # slow, so the three overlap
chmod +x "$T/bin/"*
export PATH="$T/bin:$PATH" TOGEDA_EDGE_DIR="$T/inst"
start=$(date +%s)
bash "$here/edge-install.sh" "$T/b/Togeda Edge.app" > /dev/null & a=$!
bash "$here/edge-install.sh" "$T/b/Togeda Edge.app" > /dev/null & b=$!
bash "$here/edge-install.sh" > /dev/null & c=$!
wait $a; wait $b; wait $c
took=$(( $(date +%s) - start ))
[ -x "$T/inst/Togeda Edge.app/Contents/MacOS/Togeda" ] || { echo "FAIL: no installed app"; exit 1; }
[ ! -e "$T/inst/.next/Togeda Edge.app" ] || { echo "FAIL: a build still waits"; exit 1; }
[ ! -e "$T/inst/Togeda Edge.app.old" ] || { echo "FAIL: the old app was left behind"; exit 1; }
[ "$took" -ge 2 ] || { echo "FAIL: the two staging copies ran side by side (${took}s)"; exit 1; }
echo "ok: three installers took turns (${took}s)"
