#!/usr/bin/env bash
# Checks AppRun's desktop integration with a stub app, no AppImage tools or downloads: the entry in the app list
# names the AppImage (a path with a space), the icons and file types are installed, togeda-bridge:// and .togeda open
# with Togeda, a link reaches the app as its argument, a second start changes nothing, and a moved AppImage is
# written again. Needs a C compiler; uses desktop-file-validate, xdg-mime and gio when installed.
#   crates/app/linux/integration-test.sh
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
export HOME=$W/home
unset XDG_DATA_HOME XDG_CONFIG_HOME TOGEDA_NO_DESKTOP_INTEGRATION
mkdir -p "$HOME"
fail() { echo "FAIL: $*" >&2; exit 1; }

# The AppDir as appimage.sh lays it out, with a stub app that writes its arguments down.
A=$W/Togeda.AppDir
mkdir -p "$A/usr/bin" "$A/usr/share/applications" "$A/usr/share/mime/packages" "$A/usr/share/togeda"
cat > "$W/stub.c" <<'C'
#include <stdio.h>
#include <stdlib.h>
int main(int c, char **v) {
  FILE *f = fopen(getenv("RAN"), "a");
  for (int i = 1; i < c; i++) fprintf(f, "%s ", v[i]);
  fprintf(f, "\n");
  fclose(f);
  return 0;
}
C
cc -O1 -o "$A/usr/bin/togeda" "$W/stub.c"
install -m 755 "$HERE/AppRun" "$A/AppRun"
cp "$HERE/togeda.desktop" "$A/usr/share/applications/"
cp "$HERE/togeda-mime.xml" "$A/usr/share/mime/packages/togeda.xml"
for s in 256 512; do install -D -m 644 "$HERE/icons/togeda-$s.png" "$A/usr/share/icons/hicolor/${s}x${s}/apps/togeda.png"; done
printf '0.1.42' > "$A/usr/share/togeda/version"
export RAN=$W/ran.txt

# The AppImage file itself: AppRun only needs $APPIMAGE to name a file.
mkdir -p "$HOME/My Apps"
IMG="$HOME/My Apps/Togeda-x86_64.AppImage"
: > "$IMG"
APPIMAGE=$IMG "$A/AppRun" --first
grep -qx -- '--first ' "$RAN" || fail "the app didn't get its arguments"
D=$HOME/.local/share/applications/togeda.desktop
[ -f "$D" ] || fail "no desktop entry"
grep -qx "Exec=\"$IMG\" %U" "$D" || fail "Exec doesn't name the AppImage: $(grep ^Exec "$D")"
grep -qx "TryExec=$IMG" "$D" || fail "TryExec doesn't name the AppImage"
grep -q '^MimeType=x-scheme-handler/togeda-bridge;application/x-togeda;' "$D" || fail "no link or file types"
[ -f "$HOME/.local/share/icons/hicolor/512x512/apps/togeda.png" ] || fail "no icon"
[ -f "$HOME/.local/share/mime/packages/togeda.xml" ] || fail "no file types"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$HERE/togeda.desktop" && desktop-file-validate "$D"; fi

# A second start writes nothing.
before=$(stat -c %Y "$D")
sleep 1.1
APPIMAGE=$IMG "$A/AppRun" --second
[ "$(stat -c %Y "$D")" = "$before" ] || fail "a second start wrote the entry again"

# Opt-out.
rm -rf "$HOME/.local/share/applications"
TOGEDA_NO_DESKTOP_INTEGRATION=1 APPIMAGE=$IMG "$A/AppRun"
[ ! -e "$D" ] || fail "TOGEDA_NO_DESKTOP_INTEGRATION=1 still integrated"

# Moved: the entry follows.
mv "$IMG" "$HOME/Togeda.AppImage"
IMG=$HOME/Togeda.AppImage
APPIMAGE=$IMG "$A/AppRun"
grep -qx "Exec=\"$IMG\" %U" "$D" || fail "the entry didn't follow the moved AppImage"

if command -v xdg-mime >/dev/null; then
  [ "$(xdg-mime query default x-scheme-handler/togeda-bridge)" = togeda.desktop ] || fail "togeda-bridge:// doesn't open Togeda"
  [ "$(xdg-mime query default application/x-togeda)" = togeda.desktop ] || fail ".togeda doesn't open Togeda"
fi
# The file type by name, as file managers read it (shared-mime-info through GIO; xdg-mime may ask `file` instead).
if command -v gio >/dev/null; then
  printf 'PK\003\004' > "$W/a.togeda"
  t=$(gio info -a standard::content-type "$W/a.togeda" | sed -n 's/.*standard::content-type: //p')
  [ "$t" = application/x-togeda ] || fail ".togeda is $t, not application/x-togeda"
fi

# A link opened the way a browser opens it reaches the app (through the entry's Exec, here the stub via a wrapper
# AppImage file that runs AppRun).
if command -v gio >/dev/null; then
  printf '#!/bin/sh\nAPPIMAGE="$0" exec "%s/AppRun" "$@"\n' "$A" > "$IMG" && chmod +x "$IMG"
  : > "$RAN"
  link=togeda-bridge://open/p/0f8fad5b-d9cb-469f-a165-70867728950e
  gio open "$link" 2>/dev/null || true
  for _ in $(seq 50); do grep -q "$link" "$RAN" && break; sleep 0.1; done
  grep -q "$link" "$RAN" || fail "a togeda-bridge:// link didn't reach the app"
  echo "link opened: $(cat "$RAN")"
fi
echo "OK: desktop integration"
