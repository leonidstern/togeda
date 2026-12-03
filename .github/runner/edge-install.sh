#!/usr/bin/env bash
# Puts a new Togeda Edge in place on the Mac Studio (Leo 2026-12-03, "can i always have edge build?"; edge.yml).
#
#   bash .github/runner/edge-install.sh "<built Togeda Edge.app>"   stage it, then install it unless Edge is open
#   bash .github/runner/edge-install.sh                             install a staged one if Edge isn't open
#
# The runner's user (togeda-ci) isn't an admin, so it can't write /Applications: Edge lives in
# /Users/Shared/Togeda Edge/, which every user of the Mac can open (a link in /Applications points there).
# An open Edge is never replaced under you: its helpers would start from the new build mid-session. The new
# build waits in .next/ and goes in at the next merge's build or the half-hourly check after you quit it.
set -euo pipefail
DIR="${TOGEDA_EDGE_DIR:-/Users/Shared/Togeda Edge}"
APP="$DIR/Togeda Edge.app"
NEXT="$DIR/.next/Togeda Edge.app"

mkdir -p "$DIR/.next"
chmod 755 "$DIR" 2>/dev/null || true
# One caller at a time (a merge's build and the half-hourly check run on different runner copies): flock(2) on an
# fd this shell holds, taken through perl (macOS has no flock command). The lock goes with the process, so a killed
# job never leaves it behind and nobody has to judge it stale.
exec 9>>"$DIR/.lock"
perl -MFcntl=:flock -e 'open(my $f, ">&=", 9) or die "fd 9: $!"; flock($f, LOCK_EX) or die "lock: $!"'
if [ -n "${1:-}" ]; then
  [ -x "$1/Contents/MacOS/Togeda" ] || { echo "$1 isn't a built Togeda Edge.app" >&2; exit 1; }
  rm -rf "$NEXT.tmp"
  ditto "$1" "$NEXT.tmp"
  rm -rf "$NEXT"
  mv "$NEXT.tmp" "$NEXT"
fi
[ -d "$NEXT" ] || { echo "Nothing waiting to install."; exit 0; }
# By executable path (macOS's comm is the whole path), so a shell whose arguments name the app doesn't count.
if ps -axo comm= | grep -qF "/Togeda Edge.app/Contents/"; then
  echo "Togeda Edge is open: the new build waits in $DIR/.next until you quit it."
  exit 0
fi
# Two renames, so the folder never holds half an app; the old one comes back if the second fails.
rm -rf "$APP.old"
[ -d "$APP" ] && mv "$APP" "$APP.old"
if ! mv "$NEXT" "$APP"; then
  [ -d "$APP.old" ] && mv "$APP.old" "$APP"
  echo "Couldn't put the new build in place; the old one stays." >&2
  exit 1
fi
rm -rf "$APP.old"
chmod -R a+rX "$APP"
echo "Installed $APP ($(plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist"), $(plutil -extract TogedaCommit raw "$APP/Contents/Info.plist" 2>/dev/null || echo '?'))"
