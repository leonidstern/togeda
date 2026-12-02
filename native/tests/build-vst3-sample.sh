#!/bin/sh
# Builds the VST3 SDK's sample "ADelay" into $1 (a folder for DAW_BRIDGE_VST3_PATH),
# for the end-to-end test. Same SDK version as native/CMakeLists.txt.
set -eu
out="$1"
# Its own folder each run: the Mac Studio's runner copies share one TMPDIR and build side by side.
work="$(mktemp -d "${TMPDIR:-/tmp}/vst3-sample.XXXXXX")"
trap 'rm -rf "$work"' EXIT
git clone -q --depth 1 --branch v3.8.1_build_84 https://github.com/steinbergmedia/vst3sdk "$work/sdk"
git -C "$work/sdk" submodule update -q --init --depth 1 base cmake pluginterfaces public.sdk
cmake -S "$work/sdk" -B "$work/build" -G "${CMAKE_GENERATOR:-Ninja}" -DCMAKE_BUILD_TYPE=Release \
  -DSMTG_ENABLE_VSTGUI_SUPPORT=OFF -DSMTG_ENABLE_VST3_HOSTING_EXAMPLES=OFF \
  -DSMTG_CREATE_PLUGIN_LINK=OFF -DSMTG_RUN_VST_VALIDATOR=OFF >/dev/null
cmake --build "$work/build" --config Release --target adelay >/dev/null
# On some Macs (the Mac Studio's runner, Xcode 27) the SDK's post-build step leaves moduleinfo.json
# empty; run its moduleinfotool again, which writes it.
mi="$work/build/VST3/Release/adelay.vst3/Contents/Resources/moduleinfo.json"
if [ ! -s "$mi" ] && [ -x "$work/build/bin/Release/moduleinfotool" ]; then
  "$work/build/bin/Release/moduleinfotool" -create -version 3.8.1.0 \
    -path "$work/build/VST3/Release/adelay.vst3" -output "$mi"
fi
mkdir -p "$out"
cp -R "$work/build/VST3/Release/adelay.vst3" "$out/"
echo "built $out/adelay.vst3"
