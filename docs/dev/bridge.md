# The app's C++ (native/)

`native/` (once `bridge/` and `engine/`) is the C++ of the desktop app, called just **Togeda** on Mac and Windows (Leo
2026-11-09, "rename app to just Togeda, without bridge"; it was Togeda Bridge).
"Bridge" stays the code's name for the part that hosts plug-ins for the
browser: the folder, class names, `togeda-bridge://`, bridge.togeda.app, the
Windows registry key and data folder `Togeda Bridge` (so settings carry over). The
page talks to it over a plain WebSocket on `127.0.0.1:47800` (no TLS, loopback only). A page pairs once with a
six-digit code and then authenticates with an HMAC of a shared token.

Pairing is the only trust step, so it is guarded: a code lasts 5 minutes,
and after 3 wrong codes Bridge stops pairing ("Pairing paused") until someone
chooses New Pairing Code in its window. Only the editor's origin
(`http://127.0.0.1:47801`, `appOrigin`) may connect, plus the origins in
`DAW_BRIDGE_ORIGINS` (the `togeda` CLI's plug-in host, tests). Local builds
(no CI run number) also let in the Vite dev server and preview
(`http://localhost:5173`, `:4173`, `kDevOrigins` in
`native/services/Bridge.cpp`); released builds don't. No site's origin is
let in: browsers don't use the app's plug-ins (B3). Fields in page
messages are read with type checks (`str`, `num`, `flag`): a field of the
wrong type reads as its default and never ends the process.

| Part | Where |
|---|---|
| The real-time core: mixer, player, export, warp streams; thread priorities | `native/rt` |
| Media: decode, peaks, proxies, FLAC, stretch, beats | `native/media` |
| MIDI and the sound output | `native/io` |
| Plug-ins: AU, VST3, CLAP, chains, helpers' shared memory, scans, outboard gear | `native/plugin_host` |
| What the socket offers: Bridge, the native engine, exports, media store, project folders, uploads, sign-in | `native/services` |
| The WebSocket server and the block layout | `native/wire` |
| Files, processes, zip | `native/base` |
| The C interface for the GPUI app (`include/togeda_engine.h`) | `native/capi` |
| The plug-in and scan helper processes | `native/helpers` |
| togeda-render, togeda-picture, togeda-listen, daw-media, daw-bridge-headless | `native/tools` |
| The download page published to bridge.togeda.app | `native/site` |
| Tests and benches (`engine/` for the core's) | `native/tests` |

One CMake tree (`native/CMakeLists.txt`): each folder is a library that links only the ones under it, so a tool or
helper carries only what it uses. The Windows app (WebView2 window, WASAPI output, its updater) waits on the
`park/windows` branch (Leo 2026-12-01, option 7 of the native map); nothing on main builds it, and the Windows
notes below describe that branch.

Plug-in scanning (`plugin_host/Scan.cpp`): VST3 bundles with a
`Contents/Resources/moduleinfo.json` are read from it without loading the
plug-in. Everything else is opened by helper processes (`--scan <format>
<list> <out>`), four at a time and 16 files each, at below normal priority.
A helper writes one JSON line per file as it goes; the bridge restarts it
after the file it crashed or hung on (60 s without progress). Those files are
skipped until Rescan (`Host::retrySkipped`), and the window lists them
(`BridgeStatus::skipped`). The e2e checks this with copies of the test CLAP
named "Hangs" and "Crashes" (`DAW_BRIDGE_SCAN_TIMEOUT_MS` shortens the wait).

One scan per computer (Leo 2026-11-28, iLok's licence and sign-in windows
kept popping up): besides its own data folder's cache, every Togeda on the
computer (the app, agents' hidden apps, the headless plug-in host, tests)
reads and adds to a shared one (`~/Library/Caches/Togeda/vst3-scan.json`,
`clap-scan.json`; Windows `%LOCALAPPDATA%\Togeda\Plug-in Scan`; Linux
`~/.cache/togeda`; `DAW_BRIDGE_SCAN_SHARED` points elsewhere or is "off"). A
file read anywhere isn't opened again while its date is the same, and one
that crashed or hung (a licence window) is skipped everywhere until Rescan;
skips found with a shortened timeout stay local. Before, each new data folder
opened every plug-in again and iLok ran its checks for each protected one.
`daw-bridge-headless` loads only the test plug-ins unless `DAW_BRIDGE_FORMATS`
asks for real ones, and helpers (scan and plug-in) end when the bridge that
started them is gone, even with their main thread stuck in a licence window.

The shared files are in the person's real home (from the user database, not
`$HOME`; Leo 2026-12-03): tests and agents' runs give their commands a
made-up HOME, which used to mean a cache of their own and a fresh scan that
opened every plug-in, each SSL plug-in's activation failing with a "Fatal
Error" dialog. Runs with a shortened timeout still skip what the others found
crashing or hanging.

Plug-ins that didn't load (`RemoteHost.cpp`, same day): a load that failed in
a helper (the plug-in's error, not started in time, its process ended) is kept
by id in `load-failed.json` beside the shared scans (`DAW_BRIDGE_LOAD_FAILED`:
another file, or "off"). With nobody at the app (`setPluginsAttended(false)`:
the headless host, `togeda-play`, tests) it fails at once with a line saying
so and is never opened again; the app (the engine on the Mac main queue) tries
it again, once for all the slots that want it at that moment, so one failure
is one message, and a load that works or a Rescan takes it off the list. A
card whose plug-in didn't load offers Reload, like one that stopped. The CLI's
tests run with `TOGEDA_PLUGIN_FORMATS=test`.

CLAP extensions are checked before use: one with a function missing counts as
none (Pro-Q 3's CLAP gives a tail with no `get`, which crashed its helper as it
loaded; `clap-host-test`).

At launch (speed fix, 2026-11-30) a project's plug-ins don't wait for the
scan: the last scan's list is kept in the data folder's `plugin-list.json`
(each plug-in's `Host::recipe`, so VST3 and CLAP can be made without their
scan; `Bridge::loadKnownPlugins` `learn()`s them) and loaded before the scan
starts; each format's results replace its part as they come (`scanning`
stays true until the last), and a slot that failed from the old list is
tried again then. The formats are listed side by side (a thread each), the
first scan at user-initiated QoS, Rescan in the background. Nothing is
opened to make the list.

Offline rendering (exports, Commit) goes through `bridge.render()` in
`crates/applink/src/client.rs`: the app loads its own copy of the
track's chain (track id `render:<n>:<track>`) and the page streams blocks
through it on the live protocol, as fast as the plug-ins go, with the
chain's latency taken out. Live playback keeps its own chain.

A plug-in whose process call fails (VST3 `process()` error,
`CLAP_PROCESS_ERROR` or a CLAP that won't start processing, an AU render
error such as Apple's out-of-process AU service quitting) is stopped after
3 failed blocks in a row (`Slot::stopped`, `plugin_host/Chain.cpp`): it is never
called again and passes its latency-delayed dry signal, as bypass does, so
the track stays aligned. Bridge sends the chain's status again with that
slot `"stopped"` and why (`error`); the card offers Reload, which sends the
chain from the project and `{"t":"reload","track","key"}`, and Bridge makes
a new plug-in while the stopped one plays on. A render chain with a stopped
slot sends no more audio, so the export or Commit fails naming it. The
headless build's `DAW_BRIDGE_TEST_BREAK=n` makes its first Test Delay fail
from its n-th block (`n+`: every Test Delay); `tests/stopped-e2e.mjs` uses it.

`web/src/arrange/prints.ts (deleted with the web editor)` builds on it for exports with **Plug-ins:
Printed** and for Commit Track (`commit.ts`): it prints every chain that
plays, in the engine's render order, feeding each one the input the engine
makes with the prints so far in it (`_daw_export_input`, the mix before Main
for Main), then hands the prints to the engine (`_daw_export_print`,
`daw::Prints` in `native/rt/export.cpp`), which plays them in place of the
chains for every pass. Prints start 2 s before the range so reverbs and
compressors are already going.

## The Mac app around the window (Bridge redesign, Leo 2026-11-08 "do recs")

- A normal app (`NSApplicationActivationPolicyRegular`): Dock icon always;
  closing the window keeps it running; Window › Togeda (Cmd+0).
- No Bridge menu. The menu bar icon (`_item.visible`) shows only with
  Settings › General › Show in the menu bar (`ShowInMenuBar` default).
- One Togeda Settings window (Cmd+,) with tabs General, Plug-ins,
  Places (`fillSettings`, rebuilt only when what the tab lists changes; the
  CPU line updates in place).
- No pairing in the app's UI (Leo 2026-11-30, B3: browsers never reach the
  app, `PLUGINS_HERE` in web/src/arrange/bridge/name.ts (deleted with the web editor)). The panel
  (services/Panel.cpp) says "Plug-ins ready" with Open Togeda; it shows the code
  only while a page waits for one (`tabWaiting`, which skips the window's
  connection `Client::app`): a dev user's page on the local stack, seen in
  the menu bar panel or the Windows tray flyout. Tests pair with
  `DAW_BRIDGE_CODE`. Pairing itself (Bridge.cpp, pairings.json) stays for
  them.
- Wording: messages say "the Togeda app" (`kApp` in Bridge.cpp, `app` in
  Panel.cpp), on Windows too. Inside the
  window the page calls it "Plug-ins" (web/src/arrange/bridge/name.ts (deleted with the web editor)).
- Snapshots: `DAW_BRIDGE_SNAPSHOT_STATE` takes Panel.cpp's states (`ready`,
  `tab`, `connected`, …), `menu-<state>`, `settings` and
  `settings-plugins|midi|places`;
  `DAW_BRIDGE_DATA` points the app at a made-up data folder (pairings.json,
  settings.json), so pictures never show this Mac's own.

## The Togeda window (Mac)

The Mac app is **Togeda**: the GPUI editor and this engine in one process (docs/dev/native.md). The old web-view
window (a `WKWebView` served from `127.0.0.1:47801`, with its page server, menus and web updater) was deleted
(Leo 2026-12-01, "recs" on the web removal page, step 3). The editor reaches the services through
`togeda_engine_connect` (direct calls with the page's messages, no socket; the loopback WebSocket stays only for
headless hosts and tools, docs/dev/native.md), so what follows still holds for the services it calls.

The page files this document names (`web/src/…`) went with the web editor on 2026-12-02; the native editor does
their part now. Where to look instead:

| The page's file | Now |
|---|---|
| `arrange/songFile.ts` (the .togeda zip) | `crates/project/src/file.rs` |
| `arrange/songFolder.ts`, `songMerge.ts`, `openFile.ts` | `crates/editor_core` `autosave.rs`, `bringin.rs`; `crates/app/src/app/open.rs` |
| `localProjects.ts`, `outbox.ts`, `kept.ts` | `crates/editor_core/src/projects.rs`, `crates/sync/src/outbox.rs`, `crates/editor_core/src/edit.rs` (Kept/) |
| `arrange/native.ts`, `arrange/bridge/worker.ts` | `crates/app/src/app/native.rs` (the engine is in process; there is no page worker) |
| `media/app.ts`, `media/worker.ts` | `crates/editor_core/src/media_sync.rs` over `services/MediaStore.h` |
| `arrange/prints.ts`, `nativeExport.ts`, `commit.ts` | `crates/editor_core` `export.rs`, `commit.rs`, `process.rs` |
| `arrange/warp.ts` | `crates/editor_core/src/warp_plan.rs` |
| `app.ts` `busy()` | the editor's busy list into `crates/macshell/src/quit.rs` `stopping_text` |

- Sign-in and kept state: Google sign-in on the web (`signInOnWeb`: the app
  makes the PKCE verifier, opens Supabase's authorize in the person's browser, studio.togeda.app/signed-in
  hands the code back as `togeda-bridge://auth`, and the app trades it: services/SignIn.h; the app is the session's
  only holder and refreshes it on `sessionRefresh`, kept in the Keychain, the rest of the app's
  state in app-state.json, services/AppState.h; each project's docs handed over as working copies in Docs/,
  services/DocStore.h, docs/dev/doc-store.md; what the page kept in IndexedDB to work offline (presets, settings,
  voice notes, the outbox, pending uploads: web/src/kept.ts (deleted with the web editor)) in Kept/, services/KeptStore.h). Shared links use
  `WEB_ORIGIN` (studio.togeda.app), never the local address.
- The services allow the origin (`ORIGINS` in deploy-staging.yml); Supabase
  must list `togeda://auth` under Authentication → URL Configuration →
  Redirect URLs.
- Songs in a folder (`services/SongFolders.h`, rec 3): the window's page
  (`web/src/arrange/songFolder.ts (deleted with the web editor)`) sends `songOpen` (project id and name;
  answers the folder and the hashes already in Audio Files), `songWrite`
  (the song file or one sound, base64 pieces of at most 4 MB in order, the
  last puts the file in place), `songReveal` and `songClose`; `songMove
  {project, to}` hands a folder to the project Stop Sharing made on this Mac
  and `songLock {project, on}` is Lock to This Mac (`song` answers `locked`;
  a locked project's files are never uploaded or made into quick copies by
  the app). Each project tab's page has its own connection and its own
  open project (`openSongs_`, a heartbeat and inbox per tab); `songFront`
  tells Bridge which tab is in front (its folder is the one Show in Finder
  and agents' `window` asks mean). Only the
  window's connection (`appOrigin`) may; names go through `safeName`, folders
  are kept by project id in `song-folders.json` in Bridge's data folder (a
  renamed song renames its folder when the name is free; a folder deleted in
  Finder starts again). The song file is written 4 s after edits settle (at
  least every minute while they don't) and when the window closes; sounds
  once per hash, every 30 s for new ones. A copy only: browser storage and the
  server stay as they are. The save sheet starts in the song's Bounced Files.
  `tests/song-folders-e2e.mjs` (Linux CI; headless takes
  `DAW_BRIDGE_APP_ORIGIN` and `DAW_BRIDGE_SONGS`).
- Alternatives (Leo 2026-11-30, recs 1, 5, 6; the GPUI app makes them groups since 2026-12-07, docs/dev/agents.md "Groups
  and versions", and nothing it runs asks for these messages): `songOpen` with `altOf` keeps
  a project in its Main's `Alternatives/<name>/` (song file, Backups,
  heartbeat and inbox there; `.togeda-alt.json` names it), its sounds in the
  Main's Audio Files; Audio Files, Bounced Files and Picture are the Main's. A
  project the index doesn't know whose note an agent wrote (`togeda alt`,
  `togeda fold`) becomes that alternative on open (`findAlt`). `songAlts`
  lists a Main's alternatives with read tokens, `songFold` is Combine into One
  Project (sounds once by hash, Bounced Files into `Bounced Files/<name>/`,
  the rest of the folder to the Trash through `Platform::trash`, else
  `<root>/.Trash`), `songForget` is Empty Trash on an alternative, and
  `songLatest` offers the newest project folder to an empty window instead of
  a new Demo Song. `tests/alternatives-e2e.mjs`.
- Quick copies and uploads from the folder (cloud upload picks 5 and 6):
  `songQuick` makes a sound's opus-v1 once (kept in `quick/` in Bridge's data
  folder) for the window to send before the originals. The window claims each
  original (`POST /v1/blobs/check`) and hands the claim over with
  `songUpload`; `services/Uploads.h` sends it from Audio Files (hashed again
  first) to Togeda's own edge and api only (`kUploadHosts`;
  `DAW_BRIDGE_UPLOAD_HOSTS` adds a local stack's), one at a time, in parts
  above 16 MB, with only the upload token
  (the edge, and the api's complete with `X-Upload-Token`), through
  NSURLSession on a Mac (`services/Http.mm`, nothing in Low Data Mode) and plain
  HTTP in the headless build. The queue is `uploads.json` in the data folder
  (a multipart upload's parts too), so it goes on after a restart; network
  failures try again up to 5 minutes apart; a refused token is `failed` and
  the window claims it again. `uploads` messages tell the window how each
  goes; `songUploadsPause` holds new ones while the window exports; Quit says
  how many are left. Test: `tests/uploads-test.cpp` (Linux CI).
- The song file (`web/src/arrange/songFile.ts (deleted with the web editor)`): `<Song>.togeda` is a zip
  (the DAWproject exporter's writer, stored) of `togeda.json` (format,
  project id, name), `song.loro` (the song with its history), `comments.loro`
  and `plugins/<sha256>` (each plug-in setting the song uses, as Togeda keeps
  it); its audio is in Audio Files. Backups are copies of it. The first
  version's `.togeda` (a bare song snapshot) still opens. DAWproject is for
  importing only (Leo 2026-11-08): nothing in the folder is a DAWproject.
- Opening files (`Bridge::offerFile`, `web/src/arrange/openFile.ts (deleted with the web editor)`): the
  Mac app's document types (`.togeda` Owner, `.dawproject` Viewer, rank
  Default; Info.plist), `application:openFiles:` and File › Open… (Cmd+O; the
  page has no Cmd+O) offer the file; the window's connection takes the list
  (`opens`, pushed `opensWaiting`) and reads the file and, for a `.togeda`,
  the files directly in the `Audio Files` beside it in pieces (`openRead`),
  nothing else. A `.togeda` of a song this Mac has or can open online opens
  it and offers the file's new edits (`web/src/arrange/songMerge.ts (deleted with the web editor)`: counted
  by op per author from the version vectors; a version "Before bringing in
  <file>" first, since imported edits can't be an Undo step; the docs import
  the file's song and comments and `adoptPeers` sends its authors' edits like
  this browser's other tabs'). A song still only here takes any file's edits
  (they go up at Share and the api binds the unknown peers then). An online
  song takes only edits whose peers the server already binds to this person
  (the removed `GET /v1/projects/{id}/peers`) or that are this browser's own peers: CD-55
  refuses another account's peers (`bad_peer`, and the song could never sync
  past them) and would bind a never-sent peer to this account for good, so
  its real author is refused later; such a file opens as a new song instead. Any other `.togeda`
  becomes a new local song (its docs seeded into IndexedDB with
  the authors' peers as retired peers, so all of them go up when it's
  shared; plug-in settings into `kept` and, through `storeFxState`, the
  outbox). A `.dawproject` becomes a new local song through the importer.
  `tests/open-file-e2e.mjs` (Linux CI, headless `DAW_BRIDGE_OFFER`) and
  the file and bring-in tests in `crates/project/src/file.rs` and `crates/editor_core/src/bringin.rs`.
- Songs only on this computer (`web/src/localProjects.ts (deleted with the web editor)`; Leo 2026-11-08
  "online only after sharing"): in the window every New Project starts here,
  with its id made here; the sync client makes the empty song itself
  (`SyncOptions.local`, the old server genesis in TS, a `sys:` commit Undo
  leaves out) and connects to nothing. `api()` answers a local song's
  project calls at once (409 "only on this computer"), the outbox keeps its
  writes, the media pipeline keeps its audio as pending uploads
  (`localOnly`), plug-in settings are kept in `web/src/kept.ts (deleted with the web editor)`. Share's
  **Put Online and Share** (`putOnline`) makes the project with
  `{id, name, genesis: "client"}` (`client_genesis`: the server never makes
  a start of its own) and fires `togeda:online`: the sync clients join, the
  outbox and the pending uploads go.
- What waits for the network (`crates/sync/src/outbox.rs`): Save Version, Move to
  Trash and Restore, and preset saves and changes are api calls kept in
  IndexedDB in order and sent on `online`, every 30 s and at page start; each
  can be sent twice safely (ids made in the page: `POST .../versions` with
  `id`, `at` and the page's version vector `vv` in hex, which the api places
  exactly and answers 409 "not here yet" until the server has those edits;
  `POST /v1/presets` with `id`). Presets, their bodies and settings are kept
  per account in `web/src/kept.ts (deleted with the web editor)` for loading offline.
  The api's side: `crates/sync/tests/stack.rs` (`tools/stack.sh`).
## The Togeda window (Windows)

Leo 2026-11-10, "go recs" on the Windows spec (W1: recs 1a, 2a, 3a, 8a,
10a, 11a; 9c unsigned). Togeda in a WebView2 window (`src/win/Studio.cpp`),
the Mac window's twin (this section describes the parked `park/windows` branch; `DAW_BRIDGE_WEB_DIR`, `pack-web.py`
and the page server exist only there now):

- **Page.** The web build (web/dist) is packed by `tools/pack-web.py` into
  one file (`core/WebPack.h`: "TGWP1\0", then u32 path length, path, u64
  size, bytes) that CMake puts in Togeda.exe as RCDATA 2 when
  `-DDAW_BRIDGE_WEB_DIR` is set. First start unpacks it into
  `<data>/Web/app-<build>/`; the parked `park/windows` branch keeps its own copy of the page server
  (AppServer, Winsock) and updater (WebUpdate: newer builds from studio.togeda.app's app-files.json, SHA-256 each),
  which serve it on 127.0.0.1:47801.
- **WebView2.** The SDK nupkg (BSD-3) comes through FetchContent and its
  loader is linked statically, so Togeda.exe stays one file; the runtime
  ships with Windows 10 and 11. The working copy (IndexedDB, OPFS) is in
  `%LOCALAPPDATA%\Togeda Bridge\WebView2`. Timers aren't throttled hidden or
  covered (browser arguments), DevTools only in local builds or with the
  `TogedaInspector` registry value, no browser keys, the right-click menu cut
  to text editing, other sites open in the browser, downloads through the
  save dialog (Bounced Files first), the page's process restarts on the same
  project (`togeda.recovered`).
- **Frame (rec 2a).** No title bar (`WM_NCCALCSIZE`), the DWM shadow kept, a
  4 px band above the page resizes the top edge. The page draws the menu
  row (`web/src/winBar.ts (deleted with the web editor)`, html class `in-win`): the Mac menu bar's menus
  (`browserMenus(true)` in main.tsx, with Open, Open Recent, Close, Full
  Screen and the Window menu), the project's name and the caption buttons;
  `app-region: drag` makes its empty space the title bar
  (`IsNonClientRegionSupportEnabled`). Per-monitor DPI v2 for this window
  only; plug-in editors stay system aware.
- **Close (rec 3a).** ✕, Alt+F4 and File › Close Window ask the app
  (`Host::closeAsked`): with a browser paired and connected the window closes
  and the app stays in the notification area (one balloon), otherwise it
  quits. File › Exit and the tray's Exit always quit. Both ask first when
  the page says playback or an export would stop (`busy`), then wait for the
  page's flush (3 s at most). The tray icon shows only while a browser uses
  plug-ins, the window is closed, or the `ShowInNotificationArea` registry
  value is set.
- **Sign-in.** Google refuses embedded web views, so `signIn` opens the
  default browser; Supabase sends it back to `togeda://auth?…`, which starts
  Togeda.exe; a second start forwards its arguments to the running one with
  `WM_COPYDATA` and the window gets the address (`signInReturned`).
- **Install (rec 8a).** A CI build started outside
  `%LOCALAPPDATA%\Programs\Togeda` copies itself there and starts the copy
  (local builds and `--portable` don't). Every start registers `.togeda`,
  `.dawproject` (only when nothing else has it) and `togeda://` for this
  user; the installed copy also adds the Start menu shortcut and the
  uninstall entry (`--uninstall`: keys, shortcut and program folder go;
  projects, settings and the working copy stay). The updater (`Updater.cpp`)
  still swaps the .exe in place.
- **Projects (rec 10a).** `Music\Togeda`, or `%USERPROFILE%\Togeda` when
  Music is under OneDrive, or the `ProjectsFolder` registry value. Recent
  projects are `<data>/recent.json` (File › Open Recent) and Windows' own
  recent list for the Jump List, with a New Project task (`--new-project`).
- **Reliability.** A watchdog thread writes `hangs.log` when the main thread
  doesn't answer for 4 s; the window's place is kept per screen setup.
- **Native and plug-ins apart (W2, Leo 2026-11-10 "go w2").** See
  [Native on Windows](#native-on-windows-w2) and
  [Plug-ins in their own process](#plug-ins-in-their-own-process-leo-2026-11-08-redesign-rec-8).
- **Not yet (W3).** Outboard gear.

## The window's media (no WebAssembly)

Leo 2026-11-30, "so can all be native instead and remove webassembly?", picks 1 and 2. In the Togeda window on a
Mac the page's media worker and `media.wasm` are not loaded: `services/MediaStore.h` does what
`web/src/media/worker.ts` did, with the same engine media code built natively (decode, resample, peaks, SHA-256,
FLAC, Opus quick copies, warp renders, calibration). The layout is the worker's, under `<data>/Media`:
`originals/<sha256>`, `cache/<sha256>.json` (Meta), `.peaks-v1`, `@<rate>.f32`, `@<rate>.pxy`. Every window on the
Mac shares it; a file the store hasn't got is first taken from the project's Audio Files (`locate`).

- **Connection.** The page asks the window's authed session `{t:"mediaKey"}` (only the window's origin gets one),
  opens a second WebSocket and sends `{t:"mediaAuth", key}`; from then on that socket takes only
  `{t:"media", id, op, project, ...}`. A request's bytes go first as binary frames `[u32 id][u32 0] + bytes`, a
  result's bytes the same way before `{t:"media", id, result | error}` (`result.bytes: true`; samples are planar).
  A long read never holds up the window's other messages. Writes run one at a time on one thread, reads on another.
  Ops: import, hash, take, warp, pcm, peaks, storePeaks, storeProxy, meta, original, calSignal, calibrate.
  Page side: `web/src/media/app.ts (deleted with the web editor)` (`AppMedia`, the pipeline's `backend`).
- **Page mode.** `appOnly` (main.tsx: the window on a Mac): no engine module (`engine.noModule()`), the snapshot goes
  straight to Native, warps are rendered in the app (`warps.appOnly`: beats and hits only from the app), media
  entries hold peaks and read samples from the app on demand (`media.appOnly`). Exports, Commit Track, Consolidate,
  Render with Plug-in and Combine into Kit are made by the app (`nativeExport.ts`); `prepareExport` gives a stub
  (`appExport`) that answers only the channel count (0: the app picks), the length and the end; any other call says
  "This print isn't made in the Togeda app yet" (outboard gear prints, for now).
- **Native finds sounds** in Audio Files, else the store's original (`Bridge::soundFile`), else the quick copy
  (`MediaStore::quickCopy`, a WAV made over the decoded Opus copy), so a file still arriving plays. Demo `gen:`
  stems are synthesized by the page and handed to the app once; the song names them by their real hash
  (`Media.nativeHash`).
- **Test:** `native/tests/media-e2e.mjs` (daw-bridge-headless with a window origin).
- The engine and media Wasm are removed everywhere (Leo 2026-11-30, "delete it, don't care now about Windows"): browsers load no engine, and the Windows window has no engine or media until it gets a native one (W3 and later).

## The native engine (Mac)

The Togeda window's engine (Leo 2026-11-08 "do 6"; always on since B1, Leo
2026-11-30: no Playback Engine switch; with Leo's "remove webassembly" no window
or browser loads the engine Wasm, see [The window's media](#the-windows-media-no-webassembly)).
If Native can't start, the window says why and plays nothing. Native plays the song in the app's process with the same
C++ engine the page once ran as Wasm (`native/rt`, `daw::Player`, built natively with
`-ffp-contract=off` as for the engine tests), through Apple's default output
unit at 48 kHz float (Core Audio converts to the device's rate):

- `services/NativeEngine.h`: takes the page's ESN1 snapshot (as
  `daw_project_load` does, read once per `setSong`; each publish copies it)
  and `[engine source id, sha256]` pairs; three loader threads (`kLoaders`)
  decode files side by side from the song's Audio Files
  (`SongFolders::audioFile`, engine media decoders, resampled to 48 kHz,
  whole in memory) and a publisher thread publishes a new snapshot with what
  arrived, at most every 50 ms (`kPublishGap`). A file's place on disk is
  looked up once (not on every edit); a missing one again at Play. Snapshot
  hand-over and transport as in the engine's player (`native/rt/player.cpp`). A file that
  isn't in the folder plays silent and is reported once; Play looks again.
- `io/NativeOut.h`: the Mac output, ALSA on Linux (`io/NativeOutAlsa.cpp`: libasound opened at run time, so PipeWire
  and PulseAudio through their ALSA plug-ins; `TOGEDA_OUT_DEVICE` picks the device, `none` the null clock), or a
  real-time null clock (no sound card, and always in the headless build) for tests. `TOGEDA_OUT_WAV=<file>` keeps
  what any of them played as a 32-bit float WAV, so a Linux test with no sound card listens to the real playback path
  (`TOGEDA_OUT_WAV=heard.wav togeda-play <project>`; native-out-test checks it frame for frame).
- Linux devices (io/AlsaLib.h, one dlopen of libasound for all of them): the Audio menu's Output Device lists ALSA's
  outputs (`default`, PipeWire/PulseAudio, each card as `plughw:CARD=…`, names from the person's own .asoundrc) and
  moves the output there (what's queued plays out first; a picked device that won't open plays the system's until it
  does); the microphone and the Hardware Interface are ALSA inputs (plugin_host/HardwareAlsa.cpp: `TOGEDA_IN_DEVICE`,
  `TOGEDA_HW_DEVICE` when nothing is picked; a Bluetooth input is skipped as on a Mac); MIDI is the ALSA sequencer
  (io/MidiAlsa.cpp: plugging and unplugging announced, timed sends from a thread of their own, held notes and pedals
  let go when a port closes, is unplugged or Togeda quits; a port plugged back in while open plays again by itself).
  The headless host takes them with `DAW_BRIDGE_MIDI=system` and `DAW_BRIDGE_MIC=system`. Tests, silent and with no
  sound card: alsa-midi-test (the test is the controller and the synth on the real sequencer; a container needs
  `--device /dev/snd/seq`, else it skips; timed sends are held to what a thread of the test's own manages on the same
  computer, since a virtual machine's timer is loose) and alsa-io-test (ALSA's file plug-in as microphone, interface
  and outputs: every frame recorded, played and moved exactly once); `native/tests/alsa-loop.sh build/alsa-io-test`
  adds a real-time round trip through a silent PipeWire node whose input hears its output (clicks come back where
  the host clock says they played: 0.07 ms spread, no dropouts, in a container on the Mac Studio).
- Outboard gear on Linux: Hardware Insert and Hardware Instrument run on the Hardware Interface as on a Mac (the same
  HardwareHub; the chain inside the interface's cycle in Native). The ALSA interface keeps its round trip fixed: an
  overrun or underrun on either side starts both streams again in one step, the output two cycles ahead as at first
  (PipeWire's and PulseAudio's ALSA plug-ins can't link the two, and recovering one side or letting the output start
  when its queue fills moved the return by whole cycles); before a Ping or Calibrate the estimate is the device's own
  queues (`AudioDuplex::roundTripHint`: a cycle, what waits to be read and what waits to play, the median of 16 cycles
  after the start), not two cycles and 96 (608 frames where the real one was 1280). A Mac's interface has no hint and
  keeps that estimate. On Linux the plug-ins say "computer" where a Mac's say "Mac" (`kMachine`, `hardware::MACHINE`).
  The limit: through PipeWire's ALSA plug-in the two streams can still start one server cycle apart after a dropout
  (about one in six), and its queues don't show it, so the return is then a whole cycle off until the interface opens
  again or Ping runs again. A card's own device (`hw:`/`plughw:`, linked) starts both in one step every time; Togeda's
  own PipeWire and JACK interfaces run both sides in one graph cycle. Re-reading the queues after a restart and
  padding or skipping to match was tried and caught nothing.
  Test: alsa-io-test under alsa-loop.sh puts a Hardware Insert on the PipeWire loop, as Native runs it, with a
  150 ms stall in the middle: Ping the same three times and equal to the estimate (768 frames at 256 a cycle), every
  click back to the frame at its level; after the stall every click in one place again, to the frame or a whole cycle
  off (2 of 10 runs). On a busy Mac (load over 20) the container's own dropouts can move Ping too.
- PipeWire and JACK on Linux, beside ALSA, all loaded at run time (the app runs without them): Togeda talks to PipeWire
  itself (io/PipeWireLib.h: our own declarations of its MIT ABI, one connection, `pw::Graph` with its nodes, ports,
  links and default devices; outputs and inputs are pw_streams at the Buffer Size as `node.latency`, an interface's
  capture stream drives its playback stream in the same graph cycle (its `roundTripHint` is the graph's delays and
  that cycle; JACK's, its ports' latencies and the cycle), MIDI is one pw_filter "Togeda MIDI"). JACK goes
  only through PipeWire's own libjack (MIT), found beside libpipewire and checked to be PipeWire's; JACK2's library
  (LGPL) is never loaded. Device ids name the system: `pw:<node>`, `jack:<client>`, anything else ALSA; a bare
  `pw:`/`jack:`/`alsa:` is that system's default, "" picks PipeWire when it runs, else ALSA (`TOGEDA_AUDIO_SYSTEM`
  first). The Audio menu's Sound System (PipeWire, JACK, ALSA) moves the output, microphone, interface and MIDI there
  (io/LinuxAudio.h, NativeOutLinux.cpp, plugin_host/HardwareLinux.cpp, io/MidiLinux.cpp: MIDI lists ALSA's ports and
  other programs' PipeWire ports together). JACK plays at JACK's rate (another Engine Rate says so).
  `native/tests/pipewire-loop.sh build/pipewire-io-test` runs its own silent PipeWire with a loop node: clicks back
  exactly, Buffer Size reaching the graph, the interface's round trip the same on every start, JACK, moves between
  systems and MIDI notes back in order; `TOGEDA_INSERT_DEVICE=pw:togeda-loop native/tests/pipewire-loop.sh
  build/alsa-io-test` runs the Hardware Insert check on PipeWire's own duplex (the estimate equal to Ping, every click
  on its frame after the 150 ms stall: 12 runs of 12, where ALSA's PipeWire plug-in can come back a cycle apart);
  pipewire-abi-test holds our declarations to PipeWire's headers where they're
  installed.
- Messages (only from the window's own connection): `nativeOn {project, buffer}`,
  `nativeBuffer {frames}` (answered by `nativeOut {out}`), `nativeOff`, `nativeSong {snap, sources}`, `nativePlay {from}`,
  `nativeStop`, `nativeLoop {on, start, end}`, `nativeLive {i, what, v}`;
  back `native {on, rate, out}` and, 20 times a second while it plays,
  `nativeState {playing, pos, peaks, missing, drops}`; while a take records, `rec` holds its loudest
  sample per 20 ms since the last state (0-255, motion rec 26), so the take's waveform draws as it comes in.
- Buffer Size (Leo 2026-11-09, picks 1-3; Pro Tools' H/W Buffer Size): the
  page asks for 64 to 2048 frames (256 to start, remembered per Mac in
  `togeda.nativeBuffer`); `NativeOut::setBuffer` sets
  `kAudioDevicePropertyBufferFrameSize` on the output unit within the
  device's `BufferFrameSizeRange`, fading out and back in over 128 frames
  while it runs, and again when another output is picked in System Settings
  (the unit's `CurrentDevice` changes). `out` says `{buffer, min, max, rate,
  deviceMs, device}`: deviceMs is the device's latency, safety offset and
  stream latency, so the page's heard playhead (`heardLagMs`) lines up with
  Native's output. `drops {over, plugins, disk}` are the dropouts since the
  last state while playing: `kAudioDeviceProcessorOverload`s, plug-in blocks
  back late, frames of long files not read in time; the Audio menu lists
  them with the page's own. The engine still mixes in 128-frame blocks, so
  at 64 every other cycle does the work; 32 isn't offered until Native
  records. No automatic step up (Leo didn't pick it).
- The page (`web/src/arrange/native.ts (deleted with the web editor)`): `Engine.setNative` keeps writing
  snapshots and hands them over (when they change) with its source table;
  transport, fader drags and meters go to the app; the page has no engine of its own. The playhead moves on at 48 kHz between states.
- Plug-ins (phase 2): the snapshot keeps its links (`TrackPlay::link`,
  `masterLink`) and `nativeSong` carries `links {track id: link}`; Bridge
  wires each to the window's own chain for that track (`wireNative`, the
  same Chain its plug-in windows and `param` messages reach). The engine runs
  `daw::BridgeStreams` (once the Wasm shell's job), and a link thread in
  NativeEngine does the page worker's job (`web/src/arrange/bridge/worker.ts (deleted with the web editor)`):
  send blocks go into `Chain::push`, the chain's processed blocks come back
  through `Chain::setTap` into the return rings, so latency is lined up by
  the chain exactly as in Browser. Native epochs are offset (`kEpochBase`) so
  they never equal the page's own on the same chain. `nativePlay` carries
  the tempo (`bpm`, `num`, `den`) the plug-ins see.
- Main's live loudness (`daw::LiveLoudness`, measured before Mono)
  comes back as `nativeState.loud` (null for none yet);
  `nativeLoudReset`, `nativeMono {on}`.
- Warped clips: `nativeSong.renders` carries each render key's recipe
  (`crates/snapshot/src/warp.rs` `renderSpec`: file, map points, mode,
  transpose, formants) and the sources table names render keys; the loader
  makes the render with `daw::media::renderClip`, the stretch worker's own
  code, so it plays exactly what the page's render plays. Until it's made
  (just edited, or the song just arrived) the clip plays a live warp stream
  (`daw::WarpStreams`, two worker threads, `NativeEngine::planStreams`):
  one per render key and channel, from the file's samples in memory (a
  disk-played file gets a copy, `memCopies_`), Repitch as the map pitched by
  its speed; once the render is in, the stream hands back at the next jump
  (at once when stopped), as in the page. The page's own stream slots aren't
  used here; the app plans its own. Session View clips
  are snapshot pieces, so they play with them. `setSong` lets go of files and
  renders the song no longer uses.
- Long files (30 s and longer, stereo or mono) play from disk as in the
  page: decoded once into `<data>/Native Cache/<sha256>.f32` (interleaved
  float32 at 48 kHz, kept for next time) and paged by a pager thread into a
  96 MB pool (`daw::kPageFrames` pages, `Source::pages`/`pool`), 8 s ahead
  of the playhead (and, in a loop, its start and the `kDeclick` frames past its
  end that fade out under the wrap, whatever the window's length; nothing
  further past the end; a Play while playing keeps the old place's next
  pages wanted until 150 ms after the switch, for its fade-out; Mac check
  2026-12-02, `native-loop-pages-test`); late
  pages fade (`pageFades`). As in the page's streamer, pages are read a page
  at a time across files, heard first first, and with many files the window
  shortens until it asks for at most 60% of the pool (`kWindowPages`: 8 s
  for up to ~18 stereo files, about 0.6 s at 256); before that, from about
  32 files the last ones got no pages and played silent (Ardour benchmark
  2026-11-09). Pages of files no song uses go back to the pool. Play waits
  (silent, or with the old place playing) until the pages of its first
  `kCueFrames` are in, 400 ms at most (`kCueMs`), as the page's `cue()`:
  before, Native started on the next cycle and missed a page right after
  Play (dropout test 2026-11-09).
  The cache folder is kept under 4 GB (`setCacheLimit`, `trimCache` after
  each new copy and at start): least recently used copies go first (a copy's
  time is when it was last decoded or opened), never one a song here uses;
  half-written `.f32.part` files left by an earlier session go too.
- Picture sound: the picture itself plays muted in both engines; its sound
  is the guide track (+ Guide Audio, the video's sound written as a WAV and
  imported like any file), so Native plays it from the song folder's Audio
  Files like any other file (a film-length WAV takes a while to be copied
  there; until then it's listed as missing, as any file).
- Limits: recording (the page refuses it in Native). Not on Windows (CMake
  leaves it out there).
- Live edits (Leo 2026-11-29): the page's `nativeFocus {tracks}` names the
  tracks the person is touching (selected, the MIDI controller's, plug-in
  window open). Their links lead by `latency + kLiveHorizon` (2.5 blocks)
  plus, for each lane that takes their audio (`below_`, from the song's
  routing), its latency and two blocks, instead of `kBaseHorizon` (300 ms):
  a knob, preset or note there is heard about 0.1 s later. A focused link
  that counts a dropout goes back to the safe lead until it's focused again.
  `setState {track, key, data, params}` gives new settings to the playing
  plug-in (Load Preset of the same plug-in, Compare, Undo); the hello's
  `can` lists it and `liveTrack` for the page to check.
- Preset surfing (Leo 2026-11-30, crates/editor_core/src/surf.rs): `presets` lists
  a slot's own presets (factory and preset files), `loadPreset {i}` loads one
  into the playing copy and answers `presetLoaded` (its settings, as `state`),
  and `setState` answers `stateSet {ok, latency}` (one handler, for live edits,
  surfing's steps and Back, and the sound map's kept chains). On a Mac,
  `library {product}` lists a Spectrasonics library's patches from its own
  files (`services/Library.h`, `[folder, name]`, read once on a thread) and
  `libraryPatch {track, key, product, folder, name}` puts one into part 1 of
  the playing Audio Unit's settings (data0 of its property list); the hello's
  `can` lists `library`. No sound map is read. Tests: `library-test`,
  bridge-e2e.
- Live edits 2 (Leo 2026-11-29, "do recs" 1-9 on the second page): the
  page's focus adds every track a touched one plays or sends into
  (`Engine.downstream`), and the Browser worker leads focused links by
  latency + a block + max(1536, round trip p99 x 1.5 + 4 ms + 2 quanta) plus
  the lanes below (`focus` to the worker, back to 300 ms on a dropout).
  Main's and returns' input mixes in the send path ramp fader, pan, send and
  mute moves and take live drags (`BridgeStreams::smooth`, `live`; exports
  leave them off). A jump or a loop change while playing starts a lane
  soft: block flag `kSoft` (4), the chain skips plug-in resets, the stream
  keeps the held notes (a loop change keeps the ones still sounding), a
  one-block pre-roll (gear keeps its own), and without a plug-in on Main a
  jump doesn't hold the output (plug-in tracks play dry until back). A play
  or a jump strikes the notes sounding at its position there, not at the
  pre-roll's start: the pre-roll leaves them out (`Lane::chaseAt`, #894), so
  a slow attack starts where it's heard. Only
  the soft epoch's first block (position 0, carrying the jump's note offs)
  starts it soft: if that block was dropped as late, the chain resets. New
  slots fade in and removed ones fade out (`leaving`, `Chain::sweep`). A
  slot switched on again from fully off (bypass, Low Latency, newly added)
  is reset and run for its latency with the dry signal heard before it
  fades in (`Slot::waking`), so no audio from before plays; an instrument
  gets note offs for what it held then, as a reset may keep its voices
  (Omnisphere), so no note that ended meanwhile plays, and the notes still
  held play again; a MIDI device switched on or off (or added, removed)
  mid-note lets the instrument go of the notes it got and plays the held
  ones through the new path (`Chain::got_`). A sidechain reaches each slot
  delayed by the latency of the slots before it (`Slot::scDelay`).
  A port the window lists in `midiSurface` (`{ports}`: a controller file
  drives it, editor_core surface/) never plays on the `midiThru` track; the
  window still gets its messages, and lights it back with `midiOut`.
  Stopped in Native, the `midiThru` track's chain plays live through
  `Chain::playLive` each output block (epoch `kLiveEpoch`); live MIDI older
  than 250 ms without blocks is dropped. Only while it's of use (speed fix,
  2026-11-30): from a controller's event until 3 s after the last one
  (`kLiveIdleMs`), and on while a note is held or the output still sounds;
  idle, the plug-ins aren't run at all (no reset on waking: the live position
  just waits). On the output's thread a plug-in in a helper process waits at
  most half the output cycle (`BlockTime::deadlineNs`): a block not back by
  then plays silence for that slot and its late answer is dropped before the
  next block goes; MIDI and automation wait in `RemotePlugin` and go with the
  next block sent.
  Stop's tails (#850, Leo 2026-12-11): at Stop the audio thread calls
  `Chain::stopTail` on every wired chain (`tailOf_`): the blocks still
  queued from playing are dropped (`dropBefore_`), the next live block keeps
  the plug-ins' state (no reset, held notes let go) and live blocks run until
  the output is quiet, at most `kTailMs` (10 s).
  Stopped, every chain played live (the `midiThru` track, chains letting go,
  Stop's tails) is mixed as playback mixes (#921, `NativeEngine::mixStopped`):
  in the song's routing order, each track at its fader, pan and VCA as the mix
  had them where the transport stopped (`tailPos_`; volume, pan and VCA
  automation there, `Player::gainsAt`), its mute and solo gates and its sends;
  into the groups and returns it plays into, whose chains take that sum as
  their input (`playLive`'s `inL`/`inR`; a chain fed this way runs and rings
  on too), then into Main's chain and Main's volume (its automation there,
  `Player::mainAt`). Gains move from those values as the player's do (5 ms,
  gates over 256 frames), so a fader dragged while a tail rings is followed.
  So a soloed-out or muted track's tail isn't heard, and a tail under a
  limiter on Main stays under it. The live instrument while stopped goes the
  same way (it comes out of the same chain): through its groups, solo and
  Main's plug-ins, no longer straight to the output.
  A chain too busy for a block (its plug-ins being changed) plays silence for
  its track that block, never its dry input; Main's too. Outboard gear runs
  only in the interface's cycle, so its chain never rings on: what plays
  into it goes past it.
  The handover: the player fades the processed audio it would have played
  out over 128 frames, straight (`Player::hold`, #899), and the tail comes in
  over the same frames on a quarter sine (`Chain::playLive`), so the sum
  stays within about 1.7 dB whether the two are alike (a held synth's own
  release) or not (a reverb further on); straight in dipped 3 dB on unlike
  sounds, a power-keeping pair rose 3 dB on alike ones.
  What's left: chains render up to the horizon ahead (300 ms plus their
  latency, less on a focused lane), so a tail goes on from that much later
  in the music: it can come up to that much early and carry effect of music
  past the stop point (never its dry sound), and a reverb fed louder music in
  those 300 ms rings that much louder. The audio already back from that
  stretch can't be played instead: it holds the dry sound of music never
  heard. Play cuts tails (a new start resets the chains); unwired chains
  stay alive two blocks (`tailKept_`).
- Tests (Linux CI): `tests/native-engine-test.cpp` renders a song through
  NativeEngine in a sound card's odd buffer sizes against `daw::Player` in
  its own blocks (every sample equal) and, paced in real time, a track
  through Test Delay (latency 1000, x1.5) and Main through Test Gain (x0.5)
  against the same song with those gains on the fader and Main (lined up,
  worst difference ~3e-8); `tests/native-e2e.mjs` drives it over the
  window's connection (headless, null output), a chain made by the window
  included.
  `NATIVE_OUT_DEVICE=1 native-engine-test` also opens the Mac's output.

### Local engine tests (not in CI)

The nightly runs them too (ctest label `nightly`, [nightly.md](nightly.md)).
`web/scripts/local-tests.sh` builds these in `build-bridge/` and runs them (step "Native engine", a line each in the
summary); each also runs alone (`build-bridge/<name>`). They live in `native/tests/` and share `native-test-util.h`
(expect, a recording instrument, a WAV reader) and `esn1.h` (an ESN1 writer).

| Test | What it checks | Time |
|---|---|---|
| `native-stuck-notes-test [--seed N] [--steps N]` | two MIDI tracks into recording instruments in chains, random note edits, new and deleted clips, loops, jumps, tempo changes, mutes, stop/play and the controllers' track while playing: no pitch stacked, nothing held once every note is deleted, nothing heard after Stop, a live key while stopped sounds alone | 17 s |
| `native-stop-tail-test` | a note into a 1 s echo, stopped before the echo: the echo is heard after Stop and ends, a note held at Stop is let go and its echo rings on, Play cuts a tail; no click and at most about 1.7 dB over at the handover; the tail's level right after Stop equals the level just before under volume automation 30 dB below the fader and through a group and a plug-in on Main; a muted or soloed-out track has no tail (#921) | 25 s |
| `native-dropout-test [seconds] [buffer]` | 17 tracks (Test Delay chains, a synth, Main through Test Gain, a file streamed from disk) at 64 frames on the null clock while clips move and come, faders, knobs and the focus change every 20-60 ms: 0 overloads, late returns and disk misses; each cycle's render time | 12 s |
| `native-loop-pages-test [seconds] [tracks]` | 32 tracks over 8 files played from disk at 64 frames: loops of 0.25-8 s (off page lines, ending where a clip ends) with edits every 250 ms, then loops moved and played from while playing: no page late at a wrap (the fade past the loop's end) or at a Play while playing (the old place's fade-out); each loop sounds | 40 s |
| `native-rates-test` | at 44.1, 48, 88.2 and 96 kHz: playback equals the export sample for sample, files at other rates resampled to their pitch, a volume step lands on its block, a note's first sample on its frame (playback and print) | 8 s |
| `native-export-edge-test` | zero-length, past-the-end and one-sample ranges, every Engine Rate into every file rate, Tail Until Silent with an endless and a decaying echo, muted/inactive/soloed tracks, a missing file on a muted track, an empty project, 1000 clips, As Heard stems of groups, a VCA and a return summing to the mix, the same export twice | 2 s |
| `native-device-test` | the output unplugged, another plugged in (64, then 512 frames) and asleep (`tests/fake-out.h`), while playing, recording and exporting: playhead, song and take kept, every frame heard once as the export has it, the export during sleep the same to the bit | 6 s |
| `media-corpus-test [--keep]` | 246 made-up audio files (8 to 64-bit, float, 1 to 6 channels, 8 to 192 kHz, extensible, odd chunk orders, BWF, RF64, AIFF/AIFC, FLAC, cut and flipped copies, MP3 and M4A junk) through MediaStore's import, a process each: good ones import right, the rest import or fail with words, no crash or hang, all in a row still take every good one | 8 s |
| `plugin-reopen-test [--all] [--only text]` | every plug-in the host finds: parameters moved, 2 s played, saved, made again in a new process from its settings (and as the app does, settings then values) and compared: parameters within 1e-4, sound to the bit or within its own run-to-run difference. Linux: the test plug-ins and CLAP/VST3 from `DAW_BRIDGE_CLAP_PATH`/`DAW_BRIDGE_VST3_PATH`; Mac: Apple's AUs, `--all` every scanned AU, VST3 and CLAP (license windows can show) | 1 s a plug-in |

The dropout test's number that counts is on the Mac Studio (a shared Linux container's scheduler makes a 1.33 ms
cycle late by itself; the test says so and fails only when the render's own CPU time is over): log in as yourself
(not `togeda-ci`), quit the Togeda app, `cmake -S native -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release &&
cmake --build build-bridge --target native-dropout-test`, then `build-bridge/native-dropout-test 60` (a minute of
edits) and `NATIVE_OUT_DEVICE=1 build-bridge/native-dropout-test 60` (through the real output: its overloads are
Core Audio's).

The device test drives `NativeOut::setEvents` (Lost, Back, Sleep, Wake). The Mac's output (`MacOut`, recs 24) says
them from Core Audio's device-alive listener on its device (Lost), its current-device listener and the system's
default-output listener (Back, once it plays through the new default output), and IOKit's system power notices
(Sleep, Wake: `IORegisterForSystemPower` on a thread with its own run loop). A keeper thread restarts the output
unit on the default output when its device died and another is there, and whenever no cycle came for 2 s while
it should be running (a device that didn't come back after wake). The engine just waits while nothing pulls it,
which keeps the playhead, the song and a take recording; Bridge (`nativeOutEvent`) tells the page "The sound
output went away. Togeda waits where it was" on Lost and sends `nativeOut` on Back and Wake, and the editor says
"Now playing through <device>". Exports never touch the output. Mac only and not run on a Mac yet: the Linux
build checks the engine's side with the fake output. The editor's readers have a corpus of their own in
`crates/editor_core/tests/corpus.rs` (MIDI fuzz, damaged .dawproject, .aaf, .togeda and WAV headers; `cargo test`).

### Mac app basics and reliability (Leo 2026-11-08, best practices)

Now in `crates/macshell` (Quit question, recent projects, hang watchdog) and the editor:

- **Recent songs**: every song file opened (double-click, Open…, Dock drop)
  and each song folder's `.togeda` go into the Mac's recent documents list;
  File › Open Recent and the Dock icon's menu (plus New Project) show them.
- **Opening where you left off**: the window's home page opens the last
  song at once, without asking the server (else the newest song made on this
  computer); offline it does so even after the sign-in token ran out (the
  session kept on disk), and in a browser tab the last song opens when the
  server can't be reached.
- **Never cut off without asking**: Quit and an update's restart (from the
  menu bar panel, Settings or when idle) ask the page what's running
  (the editor's busy list, `crates/macshell/src/quit.rs`) and name it in an
  alert; the update bar's own Restart asked already.
- **About Togeda**: version and build from the bundle, the bundled
  libraries and their licences.
- **The window's place** is kept per screen setup (autosave name from the
  screens' sizes).
- **After a crash or forced quit** (`editor_core/src/crash.rs`: `running.json` marks a launch until a clean quit) a
  project with edits newer than its last save offers Recover (its recovery copy, brought in) or Open Last Saved (the copy moves into Backups as
  `<name> (from crash <stamp>).togeda` before the window opens, since the window's own hidden copy lives at the same
  path and is rewritten on each edit and removed on Save), and
  the project that was loading plug-ins or playing opens in safe mode for the session.
- **Hang watchdog**: a heartbeat from the main thread (4×/s) and from the
  audio output (each I/O cycle, `audio_priority::beat()`); either silent for
  4 s writes a line to `<data>/hangs.log` (kept under 64 KB), for Send
  Feedback to attach later.

### Native on Windows (W2)

Leo 2026-11-10, "go w2" (picks 4d, 6a, 7a; no ASIO). The same engine,
built with MSVC (`engine/` needed only `std::popcount` and a `quiet_NaN`
for its two GCC builtins), plays through WASAPI
(`core/NativeOutWasapi.cpp`):

- **One thread owns the device.** It opens Windows' default output (console
  role), runs it on WASAPI's event in MMCSS "Pro Audio" (critical), and opens
  it again when Buffer Size or Low Latency change (out quietly first, in
  after, 2.7 ms each way), when another output becomes the default
  (`IMMNotificationClient`), or when the device goes away (a 2 s silence or
  a failed buffer: it tries again every 0.5 s).
- **Shared (default).** At 48 kHz on Windows 10 and 11, the low-latency
  shared stream (`IAudioClient3::InitializeSharedAudioStream`): Buffer Size
  in the device's own steps between its minimum and maximum period (often
  128 to 480 at 48 kHz). Otherwise the classic shared stream at 48 kHz float
  with `AUTOCONVERTPCM` (Windows converts) and a buffer of at least two
  device periods (20 ms).
- **Low Latency (Exclusive), the person's switch.** The device at 48 kHz in
  the first format it takes (float 32, int 32 with 24 valid bits, int 24,
  int 16; stereo, else its own channel count), the buffer asked for within
  its minimum period (`AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED` asks again with the
  aligned size). When it can't (another app holds it exclusively, the
  output's Exclusive Mode box is off, no 48 kHz), it plays shared and
  `out.note` says why; the page toasts it once and shows it in the Audio
  menu.
- **Protocol.** `nativeOn {exclusive}`, `nativeMode {exclusive}`, and
  `out` gains `canExclusive`, `exclusive`, `note`. The page remembers the
  switch in `togeda.nativeExclusive`.
- **Overloads.** A shared buffer that ran dry, or a cycle that took longer
  than its period.
- **Priority.** `AudioHelper` threads (the chain link, warp workers) join
  MMCSS "Pro Audio" at time-critical priority; chain threads already did
  (`Realtime.cpp`). There's no workgroup on Windows.
- **Files.** `openFile`, `seekFile`, `tellFile` (`base/Util.h`): UTF-16 names
  and 64-bit seeks, since Windows' `long` is 32 bits and a decoded hour of
  stereo passes 2 GB.
- **Tests.** `native-engine-test` and `remote-host-test` run on the Windows
  runner; `native-out-test` plays a quiet sine through the real output,
  shared, Low Latency and a Buffer Size change, and passes with no output
  (runners have none). Under Wine (mingw `-posix` build, a null ALSA device)
  every one passes.

### CPU priority in Native (Leo 2026-11-08, "priority cpu thing must be best")

Sound gets the CPU before anything else (`rt/AudioPriority.h`):

- The output's I/O thread is Core Audio's own, in the device's audio
  workgroup. `NativeOut` publishes that workgroup
  (`kAudioOutputUnitProperty_OSWorkgroup`, macOS 11+) with the device's
  buffer period; the null clock (tests, Linux) runs real time in a work
  interval of its own and publishes that instead.
- The threads that make sound for it join it: the link to the chains and the
  warp stream workers (`AudioHelper`, time-constraint policy sized from the
  device buffer), and every plug-in chain thread while Native plays
  (`RealtimeThread::followDevice`: it leaves its own audio work interval for
  the device's, and goes back when the output stops). In the browser path the
  chains keep their own intervals.
- Everything else steps aside: the decoder, renders and the Native Cache at
  utility QoS, the disk pager at user-initiated, plug-in scans at background,
  the engine's own server threads at user-initiated.
- App Nap is off for the app (a latency-critical activity held by the shell).
- `DAW_BRIDGE_RT=0` turns it all off and `DAW_BRIDGE_CHAIN_OWN=1` keeps chains
  in their own intervals, for comparisons with `native-load-bench`
  (`tests/native-load-bench.cpp`, not in CI: it takes the whole machine;
  `[seconds] [tracks] [load]`, `NATIVE_OUT_DEVICE=1` for the real output,
  which plays the test song out loud). On an M3 Pro MacBook Pro (12 cores) with all 12
  cores busy at normal priority, 15 s each:

  | Song | Old priorities | Chains in own intervals | Real time + device workgroup |
  |---|---|---|---|
  | 16 tracks × 2 plug-ins, load 300 | 66–122 late I/O cycles, 1–2 overruns | — | 0 late, 0 overruns |
  | 32 tracks × 2 plug-ins, load 1500 | 0–3 dropouts, 65–122 late cycles, 1–25 overruns | 114–320 dropouts | 0 dropouts, 0 late, 0 overruns |

### Plug-ins in their own process (Leo 2026-11-08, redesign rec 8)

With the Togeda window, the native engine and the plug-ins in one app, a
plug-in that crashes must not take the song with it. `plugin_host/RemoteHost.h`
wraps each format's Host: listing and scanning stay as they were, but
`create()` makes the plug-in in a helper process and hands the chain a
`RemotePlugin` that stands in for it.

- Helpers: on a Mac, `Contents/Helpers/Togeda Plug-ins.app`
  (`helpers/PluginHelper.mm`, an agent app: no Dock icon, but its plug-in
  windows open, take the keyboard and follow Keep plug-in windows in front,
  the `front` setting from `setPluginHelperSetting`). It's a second helper
  because the scan helper is background-only and can't show windows. The
  headless bridge is its own helper (`--plugins <format> <dataDir>`;
  `DAW_BRIDGE_PLUGIN_HELPER` points it at another, e.g. the app's, for tests).
  Windows (W2, rec 6a): Togeda.exe itself with `--plugins <format> <dataDir>
  --pipe <in> <out>` (`runPluginsHere` in `src/win/App.cpp`: no window of its
  own, a message-only window for posted work, plug-in editors as usual), in
  a job object that ends every helper with Togeda.
  Linux: `togeda-plugins` (`helpers/PluginHelperLinux.cpp`) beside the app or
  in `../lib/togeda` (`crates/engine` `bundled_plugin_helper`), else the app
  itself (`togeda_engine_run_helper`, the same loop); scans run in
  `togeda-helper` (`helpers/Helper.cpp`, `Scan.h` `scanHelperPath`). Their
  main thread is a poll() run loop (`plugin_host/RunLoopLinux.h`: posted work,
  file descriptors, timers), the one VST3's `Linux::IRunLoop` (on the
  editor's frame, `Vst3EditorX11.cpp`) and CLAP's timer and posix-fd support
  (`ClapHost.cpp`) hang a Linux editor's X connection and redraws on.
  Editors embed into top-level X11 windows (`plugin_host/WindowX11.cpp`,
  `kPlatformTypeX11EmbedWindowID` / `CLAP_WINDOW_API_X11`; XWayland under
  Wayland), libX11 opened at run time so a computer without a screen needs
  nothing (built only where its headers are: `libx11-dev`). They follow
  `front` (`_NET_WM_STATE_ABOVE`) and `shown` (hidden while Togeda isn't in
  front). A window opens where it was last (by title, the frame's corner in
  `plugin-windows.json` in the data folder) while that is on the screen.
  Togeda's keys (`setPluginHelperKeys`) come back from a plug-in window
  through key grabs on our top window (`plugin_host/KeysX11.h`: keys by place,
  Mod is Ctrl, Ctl is Super), so they work while the plug-in's own X window
  has the keyboard; X can't tell a plug-in's text field, so those keys are
  Togeda's there too. Ctrl+W closes the plug-in window. Plug-in
  folders: `~/.vst3`, `/usr/lib/vst3`, `/usr/local/lib/vst3` (and lib64);
  `~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap`, `$CLAP_PATH`. Local test,
  under Xvfb with plug-ins installed: `linux-plugin-window-test` (every
  editor opens, draws, closes as a person would and by Togeda, reopens; the
  first of each format also hands keys back, closes on Ctrl+W and reopens
  where it was moved; with or without a window manager).
- Grouping (`DAW_BRIDGE_PLUGIN_PROCESS`): `plugin` (default: one helper per
  plug-in, all its instances in it, as Logic does), `instance`, `together`
  (one for all) or `off` (in the bridge's process, as before). There's no
  setting in the UI.
  Under `plugin`, copies of one plug-in made at once load side by side (rec 1,
  Leo 2026-12-05): a copy goes to a helper of that plug-in that isn't making
  one, else a new one while there are fewer than `DAW_BRIDGE_PLUGIN_SPREAD`
  (4; 1 is one helper a plug-in), else the one making fewest. A big
  instrument is made on its helper's main thread, so 11 Omnisphere in one
  helper came up one after another, 8.7 s. Each helper still holds only that
  plug-in.
  Prints (export, Render, Commit: `render:` chains) pass `Host::Start::group`
  "print", so their copies sit in helpers of their own (`<key>#print`) that
  end when the print's chain goes: a plug-in crashing in its own teardown
  (Omnisphere, 2026-11-28) then can't take the playing instances with it.
- A helper needs to make a plug-in without scanning: `Host::recipe()` gives
  one line (VST3: bundle, vendor, name; CLAP: the file) and the helper's
  host `learn()`s it before `create()`. AU and Test make it from the id.
- Audio: one shared-memory block per instance (both channels, the block's
  time, the result). The chain thread writes the input, bumps a counter and
  wakes the helper's thread for that instance (real time, `RealtimeThread`),
  which processes in place and bumps the answer (`rt/ShmWait.h`: a shared
  futex on Linux, `__ulock_wait`/`__ulock_wake` on macOS; one syscall each
  way). Everything else (parameters, state, presets, latency, editors) is
  JSON over a socket pair (fd 3 in the helper). Windows has no waiting on a
  shared address across processes: each block is a named file mapping
  (`Local\tgd<pid>-<n>`) with two named auto-reset events beside it, rung
  when `in` or `out` moves, and the JSON goes over two anonymous pipes whose
  handles the helper inherits (only those: `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`).
- A helper that dies closes its socket: every instance in it fails its next
  blocks at once, so the chain stops the slot after `Slot::kFailsToStop`
  blocks and plays it dry with its latency ("its process ended (the plug-in
  crashed)"). One that doesn't answer a block for 2 s is killed the same
  way. Reload makes a new instance in a new helper; the other helpers go on.
- Time limits (Leo 2026-12-02, recs 23): making a plug-in with its settings
  (`create`, a minute: a license check or a big library can take a while,
  as long as the project's loader waits) and letting go of it (`destroy`,
  10 s) are asks with a deadline (`HelperProcess::askWithin`, one watch
  thread for all). Past it the helper is taken as hung on its main thread,
  where every instance in it waits, and is ended: a create fails with
  `kStartTimedOut` ("it didn't start in time"), which Bridge shows as
  `stopped` (the card's "Stopped working" with Reload), and the other
  instances there stop working ("its process was ended: a plug-in in it
  stopped answering"). `DAW_BRIDGE_PLUGIN_START_MS` / `_STOP_MS` set them;
  `DAW_BRIDGE_TEST_HANG=create|destroy` hangs a helper for remote-host-test.
  In-process plug-ins (`DAW_BRIDGE_PLUGIN_PROCESS=off`, Windows) can't be
  ended and have no limit.
- Cost (`tests/remote-host-test.cpp`, M3 Pro, two plug-ins, blocks of 128):
  a round trip of 0.017 ms median, 0.072 ms worst, against 0.001 ms in
  process; the same samples out as in. Windows' events under Wine (no real
  Windows numbers yet): 0.073 ms median, 0.15 ms p99. `native-load-bench` with
  `NATIVE_BENCH_MODES=rt1,oop`, 16 tracks × 2 plug-ins, load 300, all 12
  cores busy, 15 s: 0 dropouts, 0 late cycles, 0 overruns in both.
- Tests: `remote-host-test` (no window or page: same samples, parameters,
  state, presets, latency, a crashing helper, Reload) and `stopped-e2e.mjs`
  (`DAW_BRIDGE_TEST_CRASH=n[:file]` makes a Test Delay abort its process
  after n blocks: the slot stops, the bridge and the track go on in time,
  Reload works).
- The device's workgroup (Leo 2026-12-02, recs 18): a live helper's instance
  threads join the output device's audio workgroup, as the app's chain threads
  do. The app offers it as a Mach send right through its own rendezvous
  service (`com.togeda.workgroup.<pid>`, `plugin_host/Workgroup.cpp`, as
  Chromium's MachPortRendezvousServer); a helper is told
  `{"t":"workgroup","service":…}` when it starts and at every device change
  (`audio_priority::setDeviceListener`), makes its own workgroup from the port
  (`os_workgroup_create_with_port`) and publishes it locally, so
  `RealtimeThread::begin` follows it each block. An export's, Commit's or
  Render's own helpers (Start `group`) start with `DAW_BRIDGE_RT=background`
  and are never told. Mac only, macOS 11+; elsewhere helpers keep their own
  interval.
- Not yet: a plug-in window asking to
  come in front over Togeda may be refused by macOS 14's cooperative
  activation (it's still ordered front).

## Exports made in the app (Leo 2026-11-30, "do 1 and 3 do more native")

In the Togeda window, Export's mix and stems (Mac and Windows) and To Share
(Mac) are made in the app's process and written straight into the project's
Bounced Files (`services/NativeExport.h`, `services/ShareVideo.h`;
web/src/arrange/nativeExport.ts (deleted with the web editor)). The page still decides everything as for
its own export: the ESN1 snapshot of `prepareExport` (mode 1), the passes and
file names, Turn Down, the BWF stamp. It loads each plug-in chain's print
copy (`render:<n>:<track>`) one at a time, as its own prints do, then sends
`exportRun`; the app decodes the files from the folder's Audio Files (warped
clips from the renders the window made), prints a routing level's chains side
by side with the chains tapped (`Chain::setTap`: no block crosses the
connection), and renders the passes with the engine's own export code, so a
mix is the page's export sample for sample. Every answer from the app
that carries a request number needs a case in the client's reply switch, or
the caller waits out the request's time.

- `exportRun {project, snap (base64), sources [[id, sha]], renders, start,
  end, tail, untilSilent, prints [[index, render id]], bpm, num, den, passes
  [{key, name, track, channels, measure, gain, description}], heard, master,
  format (0 int24, 1 float, 2 int16), rate, bext, stampAt, folder, m4a,
  video?}` answers `exportStarted {job, dir}`, then `exportProgress {job, p}`
  and `exportDone {job, files [{key, name, token, channels, peakDb, overs,
  size}], loudness, tail, frames, m4a?, m4aError?, video?}`. A source not in
  the folder answers `exportDone {error: "missing", missing}` at once and the
  page makes the export itself; so does a job with outboard gear (real time).
  One export at a time; `exportCancel {job}`; closing the connection cancels.
- `exportNote {project, folder, name, text}` writes Session info.txt beside
  stems; `exportReveal {token, folder?}` shows a file (or its folder) in the
  Finder or File Explorer. Tokens read back with `openRead` (Add Mix to
  Project Audio).
- M4A of the mix (`exportM4a`): Apple's AAC at 256 kbps (`services/M4a.cpp`).
- To Share (`exportVideo`, `video {picture, name, first, count, fps, w, h,
  bitrate, tc {start, df, top, size}}`): only when the original is in the
  folder's Picture (its `songPicture` token, same size as the linked file).
  The mix is made as 32-bit float into `export-tmp/` in the data folder, then
  `services/ShareVideo.mm` decodes the picture with AVAssetReader, scales each
  frame and draws the burn-in with Core Graphics and Core Text, and writes
  H.264 (the Mac's encoder, keyframes every 2 s) and AAC 256 kbps with
  AVAssetWriter, following the page's worker (video-worker.ts `share`) frame
  for frame. `timecode()` matches timecode.ts `framesToTc`.
- Tests: `native-export-test` (the engine's export, prints, 44.1 kHz, bext,
  stems, missing, cancel, timecode), `tests/native-export-e2e.mjs` (the
  messages; `DAW_BRIDGE_TEST_VIDEO=1` gives the headless app a To Share
  stand-in that writes its job as text).
  The AVFoundation code is only built on a Mac (the Bridge workflow).

### Commit, Consolidate, Render with Plug-in, straight to disk, picked pictures (recs 4, 5, 7)

- `exportRun {…, to: "audio"}` (`exportAudio`): Commit Track (one track, its
  chain printed, the tail cut where it falls silent) and Consolidate (no
  prints): 32-bit float, stamped, written to `export-tmp/<job>`, hashed and
  moved into the project's Audio Files (`SongFolders::placeAudio`: a free
  name, or the file already there with that sha256). `exportDone` files carry
  `hash`, `frames` and `peaks` (peaks-v1, base64, `peaksOf` in Decode.h).
  The page doesn't wait to read them back (Leo 2026-11-30, recs 1, 3, 5, 6,
  7 on Commit and Render): `media.takeMade` keeps the peaks, marks the file
  `app` (the engine's stand-in source with no pages, so Native plays it from
  Audio Files by its sha) and copies it into the page behind
  (`openRead`, `importKnown`, then `loadPcm`). songWrite skips them.
  commit.ts (`commitTracks`: several tracks, 4 at a time, one Undo step),
  clipTools.ts, process.ts.
- What a print decodes (`runExport`): only the files on clips of tracks a
  pass hears (the track and what plays into it; every track for the mix),
  and only from the start's preroll to the end plus tail (`decodeRange`:
  WAV and FLAC seek, a zeroed buffer elsewhere; warp sources whole).
  `runProcess` decodes only the selection. togeda-render skips sources no
  `--print-input(s)` target plays (its decode cache keeps whole files).
- Render with Plug-in keeps its print chain loaded 60 s while the settings
  are the same (`keptRender` in nativeExport.ts; a fresh load once if the
  kept one fails).
- `processRun {project, chain (render:…), hash, ch?, from, to, tail, name,
  description, stampAt, bpm, num, den}`: Render with Plug-in
  (`NativeExport.h runProcess`, process.ts): a stretch of one file through a
  chain loaded for it, the page's length and tail rules, mono in mono out.
- `exportSave {project, folder?, fresh?, name, offset, size, data}`
  (`exportSave`): what the page still makes (AAF, M4A, gear
  prints, video) into Bounced Files a piece at a time (`.<name>.<conn>.part`,
  then a free name); `exportSaved {offset, folder?, done, name, token}`.
  nativeExport.ts saveToBounced, ExportDialog `deliver`.
- A video picked in the window's open panel (Link Video, Add Video) is kept by
  name (`Bridge::picked`, `picked-pictures.json`, 500 at most), so
  `songPicture` finds it outside Picture/ and To Share and picture reading
  work for it. `DAW_BRIDGE_TEST_PICKED` does the same in the headless app.

### Picture reading (rec 6)

`pictureRead {project, picture (songPicture's token), read: cuts | prints |
sound, from?, to?, name?}` (`pictureRead`; `services/PictureRead.h`,
`services/ReadPicture.mm`): AVAssetReader decodes the frames (asked at 256×144,
each frame's 32×18 cell means) and the first sound track (float, its own
rate and channels, at most 8), at play times. `scanPicture` finds cuts and
fingerprints exactly as video-worker.ts `cuts` and `printer` (and
togeda-picture); `readGuide` writes the 24-bit guide WAV with silence before
a late start. Cuts and prints answer `exportDone {cuts?, files [{key
"prints", token, frames}]}` with togeda-picture's prints file (per frame a
float64 second, 144 bytes), read with `openRead` and dropped with
`exportDiscard`; sound goes into Audio Files like Commit (`error "none"`: no
sound). Reads run beside an export. The page (video.ts `appRead`, main.tsx,
nativeExport.ts `pictureInApp`, `guideInApp`) falls back to its worker when
the app can't. `DAW_BRIDGE_TEST_PICTURE=1` gives the headless app an ffmpeg
stand-in for tests (native-export-e2e); nothing that ships
runs ffmpeg.

### More in the app (Leo 2026-11-30, "11,12,13,14,15,16, 8 and 9?")

All window-only (app origin, the project's folder), each with a capability the
page checks and a fallback to the page's own way:

- **Print cache on disk** (12): `loadPrint` hashes a chain's slots and
  plug-in versions (printCache.ts `printKey`; `bridge.printKeyOf(id)`), and
  exportRun's `prints` carry it as `[index, chain, key]`, processRun as `key`.
  NativeExport.cpp `cachedPrint` hashes the chain's whole input first (its
  timeline frame, length, tempo, signature, samples and notes, `print-v1`)
  and keeps the planar print as `<cache>/Prints/<sha256>.f32` (`printCacheDir()`: `~/Library/Caches/Togeda`,
  shared by every project and the `togeda` CLI; lean folders rec 1, 2026-12-03), newest 4 GB (`trimPrintCache`; a `.part` left by a crash goes after a day). A
  linked Print Cache is never used. `togeda.freshPrints` in localStorage
  sends no keys.
- **Measure Loudness** (13): `exportRun {…, to: "measure"}` (`exportMeasure`)
  renders the mix pass only and writes no file (`ExportJob.dir` empty);
  `exportDone` has the loudness and no files. Before it, the window's
  Measure Loudness wrote a mix into Bounced Files.
- **Analysis** (11): `analyze {project, hash, what: beats | hits | levels,
  ch?}` (`analyze`; services/Analyze.h) decodes the file from Audio Files and runs
  findBeats / findHits (all cores but one, `setParallelFor`) or the 128-frame
  levels → `analyzed {frames, at?, bpm?, downbeat?, confidence?, levels?
  (base64 float32)}`. warp.ts `inApp` (beats, hits: Auto-Warp, At
  Transients, Quantize Audio), main.tsx `diskLevelsOf`
  (Strip Silence). `togeda loop`'s ranking stays in loops.ts.
- **Save to Computer** (14): `exportCopy {project, hash, name?}`
  (`exportCopy`) copies the sound from Audio Files into Bounced Files under a
  free name → `exportCopied {token, name}`; the page sends `exportReveal`. A
  clip's WAV (made by the page) goes through `saveToBounced`. Download
  Originals stays the page's: it needs each original in its own storage for
  waveforms and its engine, so an app download would still cross the
  connection once.
- **AAF linked media** (15): `linkedRead {project, url}` (`linkedRead`) maps
  a NetworkLocator (`file:///…`, `file://localhost/…`, percent escapes,
  `/C:/` on Windows) to a path, tries it, then the same name in Audio Files;
  only a regular file starting RIFF, RF64, BW64, FORM or MXF → `linkedFile
  {token, name, size}` (offer kind `linked`, read with openRead). aaf/apply.ts
  `linked`.
- **Apple's decoders** (9): `audioConvert {project, job, name, offset, size,
  data}` (`audioConvert`, Mac: `Platform::decodeAudio` = io/AppAudio.mm
  `macDecodeAudio`, ExtAudioFile) takes a file the page's decoder refused
  ("unsupported format": M4A, AAC, ALAC, CAF…) in 4 MB pieces into
  `export-tmp/convert<job>`, decodes it at its own rate and answers with a
  24-bit FLAC (`daw::media::FlacEncoder`) as a `temp` offer; the page imports
  that as `<name>.flac` (media/index.ts `convert`).
- **Voice notes** (16): `voiceStart {most}`, `voiceLevel`, `voiceStop {keep}`
  (`voiceRecord`, Mac: `macVoiceStart` etc., AVAudioRecorder, mono AAC 32
  kbps at 48 kHz, metering) → `voiceStopped {token, secs}`, the .m4a read
  with openRead and dropped with exportDiscard. voice.ts `VoiceRecorder.app`.
  No echo cancellation (the page's getUserMedia had it): headphones.

### More in the app, part 3 (Leo 2026-11-30, "17,18,19,21,22")

- **Imports from disk** (17): the app remembers every file the window was
  handed (Import's picker, a drop on the window,
  folders 2 levels and 2000 entries deep, Places reads) by name and size
  (`seenLocal`, newest 500). `songAdopt {project, hash, name, size}`
  (`songAdopt`) copies a match into `.adopt-<hex>.part` in the folder,
  checks its SHA-256 and places it like `songWrite` → `songAdopted {done}`;
  `done: false` and songFolder.ts `writeAudio` sends the bytes as before. The
  page still reads and decodes the file for its own storage and waveforms.
- **The app writes the .togeda** (21): `songParts {project, plugins}`
  (`songAssemble`) → `songNeed {need}`: the plug-in settings the current file
  doesn't hold (checked by SHA-256 when the file changed since the app last
  wrote it). The page sends those, song.loro and comments.loro as `songWrite`
  kind `part`, then `songAssemble {project, name, comments, plugins}` →
  `songWritten`. base/Zip.h writes the same stored ZIP as zipwrite.ts, taking
  kept plug-in entries from the old file without reading them into the page.
  Both answer "song-changed" when the file changed outside, as `songWrite`.
  The zip is written on the songs' worker thread (`SongWorker`, in order,
  user-initiated QoS; `SongFolders::startAssemble`/`buildAssembly`/
  `finishAssemble`) and a sound's last `songWrite` piece is hashed there too
  (`placeWritten`); the main thread puts the file in place and answers when
  it's done, and an assembly whose song file changed outside meanwhile is
  dropped with "song-changed".
- **Microphone in Native** (18): `setMic` gives the Bridge a HardwareHub on
  the Mac's default input (plugin_host/HardwareMac.cpp `CoreAudioMic`, inputs only,
  its own `hardware.json` in the data folder's `mic/`; headless
  `DAW_BRIDGE_MIC=hw` uses the loop hub). `nativeRec {mic: true}` records
  it as `in` -1 (`nativeMic`); the page keeps one channel. `nativeMicCalibrate`
  → `nativeMicCalibrated {frames}`: NativeEngine `click` plays a 5 ms 1 kHz
  beep (`kClickFrames`) at a known host time, the hub's `frameAt` maps it,
  and the first threshold crossing, refined against the beep, sets
  `setRoundTrip`.
- **Share Copy** (19): `pictureRead {read: "copy", w, h, bitrate, fps}`
  runs ShareVideo with no WAV (`wav` empty: picture only, `count` 0: every
  frame, `keySecs` 1) into `copy.mp4` → a `temp` offer with `w`, `h`, `size`,
  `hash`; nativeExport.ts `copyInApp`, video.ts `shareCopy` (the worker's
  WebCodecs only when the app can't).
- **Main's meters** (22) were already the app's in Native (`nativeMeters`);
  engine.ts `peak()` no longer answers 0 while the web engine isn't loaded.

## Keys in the app (Leo 2026-11-30, "make shortcuts desktop native as well", recs 1, 2, 3 and 5)

In the GPUI app the editor owns the keys (`crates/app/src/commands.rs`); the plug-in windows hand Togeda's keys back to it.

- **Plug-in windows**: in the app's own plug-in windows Togeda's keys run unless a
  text field there types, Cmd chords go to the menu bar, and arrows, Tab, Esc and Delete stay the
  plug-in's (`Keys.h pluginKeepsKey`). Helpers get the keys to hand back (`setPluginHelperKeys`, message
  `keys`; not Cut, Copy, Paste, Select All or Cmd+W) and send `{t: "key", combo, repeat}` (no `inst`) to the
  app's reader, which calls `onPluginHelperKey`.
- `Keys.h` names a key press as the page does (US key places, keypad as Num0…NumEnter, Delete for both deletes).

## Drum kits in AUSampler (Leo 2026-11-30, sample cutting pick 5)

A Togeda kit is Apple's AUSampler (`AU:aumu:samp:appl`) whose state is an XML
plist the page wrote (web/src/arrange/sampler.ts (deleted with the web editor)), each sound as
`<string>togeda-audio:<sha256></string>`. `Bridge::localKit` puts the path of
that file in the project's Audio Files on this Mac in its place, in a chain's
new slot and in setState, by `SongFolders::audioFile`. While any sound isn't
there the slot answers "failed" ("its sounds aren't on this computer yet")
and isn't made: AUSampler swaps a whole kit for a sine when one file is
missing, silently, and would hand that back as its state. The window writes
a kit's sounds into the song folder with the clips' audio (`Model.trackCopyNeeds`
names them; before that the app's own kits stayed silent, slice check
2026-11-30) and sends the chain again when they land (songFolder `onSongAudio`). Measured on the
Mac (2026-11-30): XML is taken as it is, in process and in a helper alike;
about 0.1 s to load in a helper; keys above 120 play out of tune; no
one-shot, so the release is 60 s and each note lasts as long as its slice;
it streams 32-bit float WAVs with gaps from about 0.43 s on (AVAudioEngine
too), so pads are 24-bit PCM (`padWav`); at velocity 127 it plays 7.3 dB
under the file, which each zone's gain gives back (`KIT_GAIN_DB`).

## Outboard gear (Leo 2026-11-09, "do 1-3" on the external hardware page)

Hardware Insert and Hardware Instrument are plug-ins of the built-in format
"Hardware" (`plugin_host/Hardware.h`), made in the app's own process (never in
Togeda Plug-ins), so cards, presets, Commit Track, Render with Plug-in and
exports go through them as through any plug-in.

- `HardwareHub` opens the audio interface (`AudioDuplex`: one Core Audio
  IOProc on the device at 48 kHz, `plugin_host/HardwareMac.cpp`) while any
  hardware plug-in exists, and keeps 1.37 s of every channel each way by io
  frame. The interface picked is saved in `hardware.json` with this Mac's id.
- R, the round trip, is Delay (measured by Ping, or typed), or while Delay
  is 0 `HardwareHub::trip()`: Calibrate's measurement for this interface and
  buffer size, else two cycles and 96 frames. Plug-ins hear when it changes
  (`HardwareHub::listen`).
- In Native (Leo 2026-11-11, pick 1) a live chain with gear runs inside the
  interface's I/O cycle (`Chain::cycle`, a `CycleClient` of the hub, `Cycler`
  in Host.h): the chain's thread processes a new epoch's pre-roll itself and
  queues the rest; each cycle runs the whole chain on the positions due now,
  a cycle's worth, with `tCycleIo` set, so the gear sends into this cycle
  (`writeCycle`) and reads this cycle's input R frames after each position
  went out (`sample`). The plug-in's latency is just R (608 frames at 256,
  352 at 128 before Calibrate) and its lead two cycles and 1024 frames. Its
  output goes back to the chain's thread through a record ring (no
  allocation or locks in the cycle; the slot lock is only tried) and on to
  the engine's return ring. A cycle that couldn't take the slot lock leaves
  its positions to the next, which runs them without the gear first, so
  later positions keep their place. Plug-ins next to the gear in that chain
  run in the I/O cycle too, at the cycle's size.
- Elsewhere (the page's own stream in Browser, renders) chains run ahead of
  playback and plug-ins as fast as they can; gear can't. `Plugin::pace`
  (called by `Chain::run` outside the slot lock) waits until the interface
  has played a block's audio out and recorded what came back. The
  plug-in's latency is R plus a pipe of one block and two interface cycles
  (about 0.1 s), so the chain lines it up as any latency.
- `Plugin::lead` goes to the engine as `BridgeLink::cue` (worker.ts word 14,
  `NativeEngine::linkThread`): at play the engine waits that much longer for
  the first blocks. A live stream's pre-roll isn't sent to the gear.
- A render chain (export, Commit) takes an output pair over from live
  playback while it runs, and paces in real time.
- Hardware Instrument sends MIDI Clock (24 a beat on the song's tempo map,
  `plugin_host/MidiClock.h`, EB-P9) for
  the moment each place goes out, timed on the host clock
  (`MidiPorts::sendAt`, a CoreMIDI timestamp), starting on a sixteenth with
  Song Position and Continue; the hub sends Stop once playback passes the
  last clock.
- A hardware plug-in's settings keep the Mac it was set up on. On another
  computer it passes the track through with no latency, its card says where
  the gear is, and a render chain with it reports the slot `away` (the page
  fails the export naming it). The page's `hw` message (`here`, `port`,
  `ping`) does what parameters can't.
- Tests: `DAW_BRIDGE_HW=loop:<frames>` makes the headless build's test gear
  (8 in, 8 out, outputs back into inputs at half level, a test synth on
  inputs 7-8); `tests/hardware-e2e.mjs` checks Ping, alignment to the frame,
  real time, collaborators and MIDI Clock.

### Recording in Native (Leo 2026-11-10, recording recs 1, 2, 4 and 8)

- `nativeRec {track | pair}` starts a take; `nativeRecStop` answers
  `nativeTake {start, frames, lost}` and the page reads the stereo float32
  with `nativeTakeRead {offset}` (1 MiB pieces), then `nativeTakeDone`.
- From a track: the player taps that track after its fader into an SPSC ring
  (`kRecRing`), and a recorder thread writes it, at timeline frames, with no
  latency to correct.
- From the interface: the hub's input ring is read at io frame
  `hub.frameAt(host time when timeline frame X goes out) + roundTrip`, so a
  take lands where it was played when the Mac's output is the interface.
  `HardwareHub::roundTrip` is what `hwCalibrate {out, in}` (a Ping from an
  output pair to an input pair) measured on this interface at this buffer
  size (`roundTrips` in hardware.json), else an estimate (`measured: false`
  in hwStatus).
- `nativeMonitor {track, pair}` mixes the newest frames of an input pair into
  Main at the track's gain and pan (no plug-ins yet); -1 turns it off.
- With the headless build's null output and the test gear, the null output
  plays into Out 1-2, as when the Mac's output is the interface.
  `tests/native-record-e2e.mjs` checks a take from a track, Calibrate, a
  take from In 1-2, a Hardware Insert in Native (latency = the round trip,
  the song through it on the beats) and monitoring.

## Build

```sh
# Headless, any platform (Linux has the built-in test plug-ins only)
cmake -S native -B build -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build --target daw-bridge-headless
node native/tests/bridge-e2e.mjs build/daw-bridge-headless test

# Mac app, universal, macOS 12 and later
cmake -S native -B build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  "-DCMAKE_OSX_ARCHITECTURES=arm64;x86_64" -DCMAKE_OSX_DEPLOYMENT_TARGET=12.0
cmake --build build

# Only the engine libraries, their tests and daw-media (media-jobs' image, CI's engine job)
cmake -S native -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DTOGEDA_ENGINE_ONLY=ON
```

`-DDAW_BRIDGE_VST3=OFF` and `-DDAW_BRIDGE_CLAP=OFF` skip the VST3 SDK and
CLAP for a quicker build.

The headless build reads its settings from the environment (see the top of
`native/tools/daw-bridge-headless.cpp`): `DAW_BRIDGE_CODE` fixes the pairing code,
`DAW_BRIDGE_FORMATS` picks `au`, `vst3`, `clap` or `test`, `DAW_BRIDGE_PORT`,
`DAW_BRIDGE_DATA`, `DAW_BRIDGE_ORIGINS`, `DAW_BRIDGE_PICK` and the plug-in
paths.

## CI and releases

The `Bridge` workflow runs on pull requests that change `native/` and are
ready (not drafts): the Linux job (end-to-end test with the VST3 SDK's sample
delay and our test CLAP). Nothing runs on a push to `main`. A release is a
manual run on `main` (Actions › Bridge › Run workflow): the macOS
job, then the publish job (Leo 2026-11-29: macOS minutes count 10x, and a
build on every merge was most of the repo's Actions use). The publish job keeps the last published Windows build and feed on the site:

- **Mac:** the native GPUI app (`crates/app/macos/bundle.sh`), universal; the download page is `native/site/index.html`. Signed with Developer ID, notarized and stapled when the secrets
  `MACOS_CERT_P12`, `MACOS_CERT_PASSWORD`, `APPLE_ID`, `APPLE_TEAM_ID` and
  `APPLE_APP_PASSWORD` are set; ad hoc signed otherwise.
- **Windows:** not code signed yet.
- **Updates:** with `SPARKLE_PRIVATE_KEY`, both builds are signed (Ed25519)
  and published with the update feeds to the Pages site
  https://bridge.togeda.app (`appcast.xml` for Sparkle on the Mac,
  `windows.json` for the Windows updater). The latest builds are always at
  `/Togeda-macos.zip` (Togeda.app) and `/Togeda-windows.zip` (Togeda.exe); the
  old `/Togeda-Bridge-macos.zip` and `/Togeda-Bridge-windows.zip` redirect
  there. An installed "Togeda Bridge.exe" keeps its file name when it updates;
  Sparkle renames an installed "Togeda Bridge.app" to Togeda.app. The version is
  `0.1.<run number>`. bridge.togeda.app is a custom domain on the Pages project
  `togeda-bridge`; its old address https://togeda-bridge.pages.dev keeps
  serving the same files, because builds made before the switch (2026-10-28) check there.
