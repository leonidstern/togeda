# Building Togeda Bridge

`bridge/` is the desktop helper that hosts plug-ins for the browser. The
browser talks to it over a WebSocket on `127.0.0.1:47800` (`wss` and `ws`;
Safari needs `wss`). A browser pairs once with a six-digit code and then
authenticates with an HMAC of a shared token.

Pairing is the only trust step, so it is guarded: a code lasts 5 minutes,
and after 3 wrong codes Bridge stops pairing ("Pairing paused") until someone
chooses New Pairing Code in its window. Only pages from the origins in
`kOrigins` (`bridge/src/core/Bridge.cpp`) may connect. Local builds (no CI
run number) also let in the Vite dev server and preview
(`http://localhost:5173`, `:4173`); released builds don't, so for those set
`DAW_BRIDGE_ORIGINS`. A new DAW address goes in `kOrigins`. Fields in page
messages are read with type checks (`str`, `num`, `flag`): a field of the
wrong type reads as its default and never ends the process.

| Part | Where |
|---|---|
| Server, pairing, chains, plug-in scan, Places, updates | `bridge/src/core` (shared by every platform) |
| Mac app (AU, VST3, CLAP; Sparkle updates; scan helper) | `bridge/src/mac` |
| Windows app (VST3, CLAP; own updater) | `bridge/src/win` |
| Headless build for tests and CI | `bridge/src/headless` |

Plug-in scanning (`core/Scan.cpp`): VST3 bundles with a
`Contents/Resources/moduleinfo.json` are read from it without loading the
plug-in. Everything else is opened by helper processes (`--scan <format>
<list> <out>`), four at a time and 16 files each, at below normal priority.
A helper writes one JSON line per file as it goes; the bridge restarts it
after the file it crashed or hung on (60 s without progress). Those files are
skipped until Rescan (`Host::retrySkipped`), and the window lists them
(`BridgeStatus::skipped`). The e2e checks this with copies of the test CLAP
named "Hangs" and "Crashes" (`DAW_BRIDGE_SCAN_TIMEOUT_MS` shortens the wait).

Offline rendering (exports, Commit) goes through `bridge.render()` in
`web/src/arrange/bridge/client.ts`: Togeda Bridge loads its own copy of the
track's chain (track id `render:<n>:<track>`) and the page streams blocks
through it on the live protocol, as fast as the plug-ins go, with the
chain's latency taken out. Live playback keeps its own chain.

A plug-in whose process call fails (VST3 `process()` error,
`CLAP_PROCESS_ERROR` or a CLAP that won't start processing, an AU render
error such as Apple's out-of-process AU service quitting) is stopped after
3 failed blocks in a row (`Slot::stopped`, `core/Chain.cpp`): it is never
called again and passes its latency-delayed dry signal, as bypass does, so
the track stays aligned. Bridge sends the chain's status again with that
slot `"stopped"` and why (`error`); the card offers Reload, which sends the
chain from the project and `{"t":"reload","track","key"}`, and Bridge makes
a new plug-in while the stopped one plays on. A render chain with a stopped
slot sends no more audio, so the export or Commit fails naming it. The
headless build's `DAW_BRIDGE_TEST_BREAK=n` makes its first Test Delay fail
from its n-th block (`n+`: every Test Delay); `tests/stopped-e2e.mjs` and
`web/scripts/plugin-stopped-e2e.mjs` use it.

`web/src/arrange/prints.ts` builds on it for exports with **Plug-ins:
Printed** and for Commit Track (`commit.ts`): it prints every chain that
plays, in the engine's render order, feeding each one the input the engine
makes with the prints so far in it (`_daw_export_input`, the mix before Main
for Main), then hands the prints to the engine (`_daw_export_print`,
`daw::Prints` in `engine/src/export.cpp`), which plays them in place of the
chains for every pass. Prints start 2 s before the range so reverbs and
compressors are already going. `web/scripts/prints-e2e.mjs` checks it all
with the headless Bridge's test plug-ins (local only: CI's web job has no
Bridge).

## Build

```sh
# Headless, any platform (Linux has the built-in test plug-ins only)
cmake -S bridge -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build --target daw-bridge-headless
node bridge/tests/bridge-e2e.mjs build/daw-bridge-headless test

# Mac app, universal, macOS 12 and later
cmake -S bridge -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  "-DCMAKE_OSX_ARCHITECTURES=arm64;x86_64" -DCMAKE_OSX_DEPLOYMENT_TARGET=12.0
cmake --build build

# Windows app, x64
cmake -S bridge -B build -A x64 && cmake --build build --config Release
```

`-DDAW_BRIDGE_VST3=OFF` and `-DDAW_BRIDGE_CLAP=OFF` skip the VST3 SDK and
CLAP for a quicker build.

The headless build reads its settings from the environment (see the top of
`bridge/src/headless/main.cpp`): `DAW_BRIDGE_CODE` fixes the pairing code,
`DAW_BRIDGE_FORMATS` picks `au`, `vst3`, `clap` or `test`, `DAW_BRIDGE_PORT`,
`DAW_BRIDGE_DATA`, `DAW_BRIDGE_ORIGINS`, `DAW_BRIDGE_PICK` and the plug-in
paths.

## CI and releases

The `Bridge` workflow runs only when `bridge/` changes. Pull requests get the
Linux job (end-to-end test with the VST3 SDK's sample delay and our test
CLAP). On `main` the macOS and Windows jobs also run, and the publish job:

- **Mac:** signed with Developer ID, notarized and stapled when the secrets
  `MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`, `APPLE_ID`, `APPLE_TEAM_ID` and
  `APPLE_APP_PASSWORD` are set; ad hoc signed otherwise.
- **Windows:** not code signed yet.
- **Updates:** with `SPARKLE_PRIVATE_KEY`, both builds are signed (Ed25519)
  and published with the update feeds to the Pages site
  https://bridge.togeda.app (`appcast.xml` for Sparkle on the Mac,
  `windows.json` for the Windows updater). The latest builds are always at
  `/Togeda-Bridge-macos.zip` and `/Togeda-Bridge-windows.zip`; the version is
  `0.1.<run number>`. bridge.togeda.app is a custom domain on the Pages project
  `togeda-bridge`; its old address https://togeda-bridge.pages.dev keeps
  serving the same files, because builds made before the switch (2026-10-28) check there.
