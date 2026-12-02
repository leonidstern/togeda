#!/bin/bash
# Builds Togeda.app around the GPUI editor (Mac shell plan, Leo 2026-12-01): one process with the editor, the
# Swift shell and the C++ engine (libtogeda_engine), laid out as Apple expects:
#
#   Togeda.app/Contents/
#     Info.plist                       crates/app/macos/Info.plist.in
#     MacOS/Togeda                     the GPUI app (cargo --features native); also the engine's helpers
#     Frameworks/libtogeda_engine.dylib
#     Frameworks/Sparkle.framework     loaded at run time by the shell (macshell/swift/Updates.swift)
#     Helpers/Togeda Helper.app        plug-in scans (native/helpers/Helper.cpp)
#     Helpers/Togeda Plug-ins.app      plug-ins in their own process, with their windows (PluginHelper.mm)
#     Resources/AppIcon.icns
#
# Usage: crates/app/macos/bundle.sh [--dev] [--out DIR]
#   --dev   "Togeda Dev" (com.leonidstern.dawbridge.dev, no updates): runs beside an installed Togeda.app.
#           Set DAW_BRIDGE_PORT too, since the installed one holds 47800.
# Env: BUILD (bundle version, default 0), SIGN_ID (codesign identity for a release: hardened runtime and timestamp; else this Mac's Apple Development or Developer ID identity, else ad hoc),
#      FEED and ED_KEY (Sparkle; the release values come from bridge.yml).
set -euo pipefail
cd "$(dirname "$0")/.."
APP_DIR=$PWD
ROOT=$(cd ../.. && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
OUT=$TARGET/bundle
NAME=Togeda
BUNDLE_ID=com.leonidstern.dawbridge
DEV=0
while [ $# -gt 0 ]; do
  case $1 in
    --dev) DEV=1; NAME="Togeda Dev"; BUNDLE_ID=com.leonidstern.dawbridge.dev ;;
    --out) OUT=$2; shift ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
  shift
done
[ "$(uname)" = Darwin ] || { echo "bundle.sh builds the Mac app; run it on a Mac" >&2; exit 1; }
BUILD=${BUILD:-0}
VERSION=0.1.$BUILD
FEED=${FEED:-https://bridge.togeda.app/appcast.xml}
ED_KEY=${ED_KEY:-}
if [ $DEV = 1 ]; then ED_KEY=""; fi # no updates for a dev build: Sparkle stays unloaded without a key

echo "== GPUI app with the engine (release)"
cargo build --release --features native
EXE=$TARGET/release/gpui-timeline
ENGINE=$(ls -t "$TARGET"/release/build/togeda-engine-*/out/build/libtogeda_engine.dylib "$TARGET"/release/build/togeda-engine/*/out/build/libtogeda_engine.dylib 2>/dev/null | head -1 || true)
if [ -n "${TOGEDA_ENGINE_LIB:-}" ]; then ENGINE=$TOGEDA_ENGINE_LIB/libtogeda_engine.dylib; fi
[ -f "$ENGINE" ] || { echo "libtogeda_engine.dylib not found" >&2; exit 1; }
CMAKE_BUILD=$(cd "$(dirname "$ENGINE")" && pwd)

echo "== Helpers (same CMake build as the engine)"
cmake --build "$CMAKE_BUILD" --target DawBridgeHelper DawPluginHelper
HELPER=$(find "$CMAKE_BUILD" -maxdepth 2 -name "Togeda Helper.app" -type d | head -1)
PLUGINS=$(find "$CMAKE_BUILD" -maxdepth 2 -name "Togeda Plug-ins.app" -type d | head -1)
SPARKLE=$(find "$CMAKE_BUILD/_deps" -maxdepth 2 -name Sparkle.framework -type d | head -1)
[ -d "$HELPER" ] && [ -d "$PLUGINS" ] || { echo "helper apps not found in $CMAKE_BUILD" >&2; exit 1; }

APP="$OUT/$NAME.app"
C="$APP/Contents"
echo "== $APP"
rm -rf "$APP"
mkdir -p "$C/MacOS" "$C/Frameworks" "$C/Helpers" "$C/Resources"
cp "$EXE" "$C/MacOS/Togeda"
cp "$ENGINE" "$C/Frameworks/"
ditto "$HELPER" "$C/Helpers/Togeda Helper.app"
ditto "$PLUGINS" "$C/Helpers/Togeda Plug-ins.app"
if [ -n "$SPARKLE" ]; then
  ditto "$SPARKLE" "$C/Frameworks/Sparkle.framework"
  # Not sandboxed: Sparkle's XPC services aren't needed (as in the old app's CMake).
  rm -rf "$C/Frameworks/Sparkle.framework/Versions/B/XPCServices" "$C/Frameworks/Sparkle.framework/XPCServices"
fi
cp "$ROOT/crates/app/macos/AppIcon.icns" "$C/Resources/"
# Inter for what the engine draws itself (a cut list's titles; the editor has its own copy built in).
mkdir -p "$C/Resources/fonts" && cp "$ROOT"/crates/app/fonts/Inter-* "$C/Resources/fonts/"
sed -e "s|@BUNDLE_ID@|$BUNDLE_ID|" -e "s|@NAME@|$NAME|g" -e "s|@VERSION@|$VERSION|" -e "s|@BUILD@|$BUILD|" \
    -e "s|@FEED@|$FEED|" -e "s|@ED_KEY@|$ED_KEY|" "$APP_DIR/macos/Info.plist.in" > "$C/Info.plist"
plutil -lint "$C/Info.plist" >/dev/null

# Only the bundle's own places: drop the build folder's rpath the engine crate adds for cargo runs.
install_name_tool -delete_rpath "$(dirname "$ENGINE")" "$C/MacOS/Togeda" 2>/dev/null || true

# Without SIGN_ID, a keychain identity of this Mac's if it has one: macOS keeps the microphone answer (asked because
# the output interface also has inputs) per signature, and an ad hoc signature changes with every build.
LOCAL_ID=${SIGN_ID:-}
if [ -z "$LOCAL_ID" ]; then
  LOCAL_ID=$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Apple Development: .*\)"/\1/p' | head -1)
fi
if [ -z "$LOCAL_ID" ]; then
  LOCAL_ID=$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)
fi
echo "== Signing (${LOCAL_ID:--})"
SIGN=(codesign --force --timestamp=none --sign "${LOCAL_ID:--}")
if [ -n "${SIGN_ID:-}" ]; then SIGN=(codesign --force --timestamp --options runtime --sign "$SIGN_ID"); fi
ENT="$ROOT/crates/app/macos/DawBridge.entitlements"
if [ -d "$C/Frameworks/Sparkle.framework" ]; then "${SIGN[@]}" "$C/Frameworks/Sparkle.framework"; fi
"${SIGN[@]}" "$C/Frameworks/libtogeda_engine.dylib"
"${SIGN[@]}" --entitlements "$ENT" "$C/Helpers/Togeda Helper.app"
"${SIGN[@]}" --entitlements "$ENT" "$C/Helpers/Togeda Plug-ins.app"
"${SIGN[@]}" --entitlements "$ENT" "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP ($VERSION)"
