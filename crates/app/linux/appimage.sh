#!/usr/bin/env bash
# Togeda for Linux as one AppImage (x86_64): the GPUI app with the engine (cargo --features native), the engine's
# libtogeda_engine.so beside it, the desktop entry, the file types and the icon. Run on Linux (CI's Linux job or
# tooling/linux's container on a Mac).
#
#   crates/app/linux/appimage.sh            -> dist/Togeda-x86_64.AppImage
#
# Layout inside:
#   AppRun                                   puts Togeda in the app list and makes it the togeda-bridge:// opener
#   togeda.desktop, togeda.png, .DirIcon     what appimagetool and desktops read at the top
#   usr/bin/togeda                           the app (rpath $ORIGIN/../lib)
#   usr/lib/libtogeda_engine.so              the engine
#   usr/lib/togeda/togeda-plugins, togeda-helper   plug-ins in their own processes, scans (when the build has them)
#   usr/share/applications/togeda.desktop    Exec=togeda %U (AppRun writes the AppImage's own path when it installs it)
#   usr/share/mime/packages/togeda.xml       .togeda, .dawproject, .aaf, .als
#   usr/share/icons/hicolor/{256,512}/apps   the Slab
#   usr/share/togeda/version                 0.1.<build>
#   usr/share/fonts/togeda/Inter-*           for what the engine draws itself (the editor has its own copy built in)
#
# Not inside: FFmpeg. Picture and video run the person's own ffmpeg and ffprobe as separate programs (TOGEDA_FFMPEG,
# TOGEDA_FFPROBE point elsewhere); FFmpeg is LGPL/GPL, so it is never bundled. Without it the app works and the picture
# features say to install it (sudo apt install ffmpeg).
#
# Updates: with ED_KEY (the base64 public half of the update key, bridge.yml's `key` job) and BUILD the app checks
# https://bridge.togeda.app/linux.json hourly and replaces this file (crates/updates). Without them it never updates,
# like a Mac build without Sparkle.
#
# Env: BUILD (default 0), ED_KEY (default none), OUT (default dist), EXE (a built app to package instead of building;
#      its engine .so is looked for beside it and in the build folders, or give ENGINE), APPIMAGETOOL / RUNTIME (local
#      copies of the two pinned downloads below).
# The app's own `togeda` command isn't inside: on Linux it comes from npm (@leonidstern/togeda).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
HERE=$ROOT/crates/app/linux
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
OUT=${OUT:-$ROOT/dist}
BUILD=${BUILD:-0}
VERSION=0.1.$BUILD
ED_KEY=${ED_KEY:-}
ARCH=x86_64

[ "$(uname -s)" = Linux ] || { echo "appimage.sh runs on Linux (tooling/linux/ has a container for a Mac)" >&2; exit 1; }
[ "$(uname -m)" = $ARCH ] || { echo "only $ARCH is packaged (Linux x64; no arm64, Leo 2026-12-03)" >&2; exit 1; }

# Pinned tools (MIT): appimagetool 1.9.1 and the type2 runtime 20251108, checked by SHA-256.
TOOL_URL=https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
TOOL_SHA=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
RUNTIME_URL=https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
RUNTIME_SHA=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}/togeda-appimage
fetch() { # fetch <url> <sha256> <name> -> path
  local f=$CACHE/$3
  if [ ! -f "$f" ] || [ "$(sha256sum "$f" | cut -d' ' -f1)" != "$2" ]; then
    mkdir -p "$CACHE"
    curl -fsSL --retry 3 -o "$f.part" "$1"
    [ "$(sha256sum "$f.part" | cut -d' ' -f1)" = "$2" ] || { echo "$3: checksum doesn't match" >&2; rm -f "$f.part"; exit 1; }
    chmod +x "$f.part" && mv "$f.part" "$f"
  fi
  echo "$f"
}
TOOL=${APPIMAGETOOL:-$(fetch $TOOL_URL $TOOL_SHA appimagetool-1.9.1)}
RUNTIME=${RUNTIME:-$(fetch $RUNTIME_URL $RUNTIME_SHA runtime-20251108)}

if [ -z "${EXE:-}" ]; then
  echo "== GPUI app with the engine (release, build $BUILD)"
  # The engine crate's rpath names its build folder; $ORIGIN/../lib is the AppImage's.
  (cd "$ROOT" && TOGEDA_BUILD=$BUILD TOGEDA_UPDATE_KEY=$ED_KEY \
    RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-rpath,\$ORIGIN/../lib" \
    nice -n 10 cargo build --release --features native --bin gpui-timeline)
  EXE=$TARGET/release/gpui-timeline
fi
[ -x "$EXE" ] || { echo "no app at $EXE" >&2; exit 1; }
ENGINE=${ENGINE:-}
if readelf -d "$EXE" | grep -q 'libtogeda_engine'; then
  if [ -z "$ENGINE" ]; then
    ENGINE=$(ls -t "$(dirname "$EXE")"/libtogeda_engine.so "$TARGET"/release/build/togeda-engine-*/out/build/libtogeda_engine.so "$TARGET"/release/build/togeda-engine/*/out/build/libtogeda_engine.so 2>/dev/null | head -1 || true)
  fi
  [ -f "$ENGINE" ] || { echo "libtogeda_engine.so not found (give ENGINE)" >&2; exit 1; }
  readelf -d "$EXE" | grep -q 'ORIGIN/../lib' || { echo "$EXE has no \$ORIGIN/../lib rpath: build it with this script" >&2; exit 1; }
fi
# The plug-in helpers, from the engine's CMake build when it has them: togeda-plugins runs plug-ins and their windows
# in their own processes, togeda-helper scans. Without them the app runs plug-ins in its own process.
HELPERS=()
if [ -n "$ENGINE" ]; then
  CMAKE_BUILD=$(dirname "$ENGINE")
  # The engine's build is Ninja (crates/engine/build.rs), whose target list `--target help` doesn't print.
  if grep -qs 'togeda-plugins' "$CMAKE_BUILD/build.ninja" "$CMAKE_BUILD/Makefile"; then
    echo "== Plug-in helpers"
    nice -n 10 cmake --build "$CMAKE_BUILD" --target togeda-helper togeda-plugins
    HELPERS=("$CMAKE_BUILD/togeda-helper" "$CMAKE_BUILD/togeda-plugins")
  else
    echo "== No plug-in helpers in the engine's build: plug-ins will run in the app's process"
  fi
fi

APPDIR=$(mktemp -d)/Togeda.AppDir
trap 'rm -rf "$(dirname "$APPDIR")"' EXIT
echo "== $APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/lib" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/mime/packages" \
  "$APPDIR/usr/share/togeda" "$APPDIR/usr/share/fonts/togeda"
install -m 755 "$EXE" "$APPDIR/usr/bin/togeda"
[ -z "$ENGINE" ] || install -m 755 "$ENGINE" "$APPDIR/usr/lib/libtogeda_engine.so"
for h in "${HELPERS[@]}"; do install -D -m 755 "$h" "$APPDIR/usr/lib/togeda/$(basename "$h")"; done
install -m 755 "$HERE/AppRun" "$APPDIR/AppRun"
install -m 644 "$HERE/togeda.desktop" "$APPDIR/togeda.desktop"
install -m 644 "$HERE/togeda.desktop" "$APPDIR/usr/share/applications/togeda.desktop"
install -m 644 "$HERE/togeda-mime.xml" "$APPDIR/usr/share/mime/packages/togeda.xml"
for s in 256 512; do
  install -D -m 644 "$HERE/icons/togeda-$s.png" "$APPDIR/usr/share/icons/hicolor/${s}x${s}/apps/togeda.png"
done
install -m 644 "$HERE/icons/togeda-256.png" "$APPDIR/togeda.png"
ln -s togeda.png "$APPDIR/.DirIcon"
cp "$ROOT"/crates/app/fonts/Inter-* "$APPDIR/usr/share/fonts/togeda/"
printf '%s' "$VERSION" > "$APPDIR/usr/share/togeda/version"
strip --strip-debug "$APPDIR/usr/bin/togeda" ${ENGINE:+"$APPDIR/usr/lib/libtogeda_engine.so"} "$APPDIR"/usr/lib/togeda/* 2>/dev/null || true

mkdir -p "$OUT"
DEST=$OUT/Togeda-$ARCH.AppImage
echo "== $DEST ($VERSION)"
# No FUSE in containers and CI: the tool runs from its own extracted copy. No update info is embedded: Togeda's own
# updater reads the feed (zsync files aren't published).
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=$ARCH VERSION=$VERSION \
  "$TOOL" --no-appstream --runtime-file "$RUNTIME" "$APPDIR" "$DEST"
ls -l "$DEST"
