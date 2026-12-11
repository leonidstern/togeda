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
#     Helpers/cli/                     the `togeda` command for agents (crates/cli) and the tools it runs beside it:
#                                      togeda-render, daw-bridge-headless and togeda-picture. The live player
#                                      togeda-play is not here: it ships only with the npm CLI (Leo 2026-12-03).
#                                      The app points ~/.togeda/bin/togeda at it when it starts (editor_core::cli_shim).
#     Resources/AppIcon.icns
#
# Usage: crates/app/macos/bundle.sh [--dev] [--universal] [--out DIR]
#   --dev   "Togeda Dev" (com.leonidstern.dawbridge.dev, no updates): runs beside an installed Togeda.app.
#           Its engine takes port 47810 (the installed one holds 47800; DAW_BRIDGE_PORT picks another).
#   --edge  "Togeda Edge" (com.leonidstern.dawbridge.edge, no updates, port 47820): the latest main, which edge.yml
#           builds and installs on the Mac Studio after each merge, beside the installed Togeda.app.
#   --universal   arm64 and x86_64 in one app (releases up to 2026-12-11; the release is Apple silicon only since,
#           Leo "only apple silicon": bridge.yml builds on an arm64 runner without it).
#           Builds the app, the engine and the helpers once per architecture and joins them with lipo.
# Env: BUILD (bundle version, default 0), SIGN_ID (codesign identity for a release: hardened runtime and timestamp; else this Mac's Apple Development or Developer ID identity, else ad hoc),
#      SIGN_KEYCHAIN (the keychain SIGN_ID is in, when it isn't on the user's search list), COMMIT (written as TogedaCommit),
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
UNIVERSAL=0
while [ $# -gt 0 ]; do
  case $1 in
    --dev) DEV=1; NAME="Togeda Dev"; BUNDLE_ID=com.leonidstern.dawbridge.dev ;;
    --edge) DEV=1; NAME="Togeda Edge"; BUNDLE_ID=com.leonidstern.dawbridge.edge ;;
    --universal) UNIVERSAL=1 ;;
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

# The engine's CMake build stamps the version into the engine and the helpers (crates/engine/build.rs).
export TOGEDA_BUILD=$BUILD

# build_one <cargo target or ""> : sets EXE, ENGINE, HELPER, PLUGINS, SPARKLE and CLI_DIR (the command and its tools) for that build.
build_one() {
  local triple=$1 rel=$TARGET/release
  if [ -n "$triple" ]; then
    rel=$TARGET/$triple/release
    echo "== GPUI app with the engine (release, $triple)"
    cargo build --release --features native --target "$triple"
  else
    echo "== GPUI app with the engine (release)"
    cargo build --release --features native
  fi
  EXE=$rel/gpui-timeline
  ENGINE=$(ls -t "$rel"/build/togeda-engine-*/out/build/libtogeda_engine.dylib "$rel"/build/togeda-engine/*/out/build/libtogeda_engine.dylib 2>/dev/null | head -1 || true)
  if [ -n "${TOGEDA_ENGINE_LIB:-}" ]; then ENGINE=$TOGEDA_ENGINE_LIB/libtogeda_engine.dylib; fi
  [ -f "$ENGINE" ] || { echo "libtogeda_engine.dylib not found" >&2; exit 1; }
  local cmake_build
  cmake_build=$(cd "$(dirname "$ENGINE")" && pwd)
  echo "== Helpers (same CMake build as the engine)"
  cmake --build "$cmake_build" --target DawBridgeHelper DawPluginHelper
  HELPER=$(find "$cmake_build" -maxdepth 2 -name "Togeda Helper.app" -type d | head -1)
  PLUGINS=$(find "$cmake_build" -maxdepth 2 -name "Togeda Plug-ins.app" -type d | head -1)
  SPARKLE=$(find "$cmake_build/_deps" -maxdepth 2 -name Sparkle.framework -type d | head -1)
  [ -d "$HELPER" ] && [ -d "$PLUGINS" ] || { echo "helper apps not found in $cmake_build" >&2; exit 1; }
  echo "== The togeda command and its tools"
  cmake --build "$cmake_build" --target togeda-render daw-bridge-headless togeda-picture
  # The command's own profile (Cargo.toml [profile.cli]): no debug info, stripped, whole-program LTO.
  if [ -n "$triple" ]; then cargo build --profile cli -p togeda-cli --target "$triple"; else cargo build --profile cli -p togeda-cli; fi
  CLI_DIR=$rel/bundle-cli
  rm -rf "$CLI_DIR" && mkdir -p "$CLI_DIR"
  cp "${rel%/release}/cli/togeda" "$CLI_DIR/"
  local t f
  for t in $CLI_TOOLS; do
    f=$(find "$cmake_build" -maxdepth 2 -type f -name "$t" | head -1)
    [ -n "$f" ] || { echo "$t not found in $cmake_build" >&2; exit 1; }
    cp "$f" "$CLI_DIR/"
  done
  # Only the bundle's own places: drop the build folder's rpath the engine crate adds for cargo runs. On a
  # copy, and before lipo: each architecture's build has its own folder there.
  cp "$EXE" "$EXE.bundle"
  EXE=$EXE.bundle
  install_name_tool -delete_rpath "$(dirname "$ENGINE")" "$EXE" 2>/dev/null || true
}

CLI_TOOLS="togeda-render daw-bridge-headless togeda-picture"
if [ $UNIVERSAL = 1 ]; then
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  build_one x86_64-apple-darwin
  X_EXE=$EXE X_ENGINE=$ENGINE X_HELPER=$HELPER X_PLUGINS=$PLUGINS X_CLI_DIR=$CLI_DIR
  build_one aarch64-apple-darwin
else
  build_one ""
fi
# A release updates itself: without Sparkle it would be the last version an installed copy ever gets.
if [ -n "$ED_KEY" ] && [ -z "$SPARKLE" ]; then echo "Sparkle.framework not found in the engine's CMake build" >&2; exit 1; fi

APP="$OUT/$NAME.app"
C="$APP/Contents"
echo "== $APP"
rm -rf "$APP"
mkdir -p "$C/MacOS" "$C/Frameworks" "$C/Helpers/cli" "$C/Resources"
cp "$CLI_DIR"/* "$C/Helpers/cli/"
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
if [ -n "${COMMIT:-}" ]; then plutil -insert TogedaCommit -string "$COMMIT" "$C/Info.plist"; fi
plutil -lint "$C/Info.plist" >/dev/null

if [ $UNIVERSAL = 1 ]; then
  # The second build's copies are in place (arm64): join each binary with its x86_64 twin.
  join() { lipo -create "$1" "$2" -output "$1.fat" && mv "$1.fat" "$1"; }
  join "$C/MacOS/Togeda" "$X_EXE"
  join "$C/Frameworks/libtogeda_engine.dylib" "$X_ENGINE"
  join "$C/Helpers/Togeda Helper.app/Contents/MacOS/Togeda Helper" "$X_HELPER/Contents/MacOS/Togeda Helper"
  join "$C/Helpers/Togeda Plug-ins.app/Contents/MacOS/Togeda Plug-ins" "$X_PLUGINS/Contents/MacOS/Togeda Plug-ins"
  for t in togeda $CLI_TOOLS; do join "$C/Helpers/cli/$t" "$X_CLI_DIR/$t"; chmod 755 "$C/Helpers/cli/$t"; done
  for f in "$C/MacOS/Togeda" "$C/Frameworks/libtogeda_engine.dylib" "$C/Helpers/Togeda Helper.app/Contents/MacOS/Togeda Helper" \
      "$C/Helpers/Togeda Plug-ins.app/Contents/MacOS/Togeda Plug-ins" "$C/Helpers/cli/togeda" "$C/Helpers/cli/togeda-render" \
      "$C/Helpers/cli/daw-bridge-headless" "$C/Helpers/cli/togeda-picture"; do
    archs=" $(lipo -archs "$f") "
    case "$archs" in *" arm64 "*) ;; *) echo "$f has no arm64 ($archs)" >&2; exit 1 ;; esac
    case "$archs" in *" x86_64 "*) ;; *) echo "$f has no x86_64 ($archs)" >&2; exit 1 ;; esac
  done
fi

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
if [ -n "${SIGN_KEYCHAIN:-}" ]; then SIGN+=(--keychain "$SIGN_KEYCHAIN"); fi
ENT="$ROOT/crates/app/macos/DawBridge.entitlements"
if [ -d "$C/Frameworks/Sparkle.framework" ]; then "${SIGN[@]}" "$C/Frameworks/Sparkle.framework"; fi
"${SIGN[@]}" "$C/Frameworks/libtogeda_engine.dylib"
# The command's tools: the headless plug-in host loads plug-ins, so it takes the helpers' entitlements.
for t in togeda togeda-render togeda-picture; do "${SIGN[@]}" "$C/Helpers/cli/$t"; done
"${SIGN[@]}" --entitlements "$ENT" "$C/Helpers/cli/daw-bridge-headless"
"${SIGN[@]}" --entitlements "$ENT" "$C/Helpers/Togeda Helper.app"
"${SIGN[@]}" --entitlements "$ENT" "$C/Helpers/Togeda Plug-ins.app"
"${SIGN[@]}" --entitlements "$ENT" "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP ($VERSION)"
