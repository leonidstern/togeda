# The native Mac app

How the Mac app is put together today. The editor is Rust (GPUI); the engine is the C++ in `native/`; a small Swift
layer does what only AppKit can. The browser page (`web/`) is for listening and reviewing, see CLAUDE.md.

## The one process

`Togeda.app` runs one process:

- the **editor**: the GPUI app in `crates/app` (windows, timeline, panels, project model through `crates/project`),
- the **engine**: `libtogeda_engine.dylib`, the C++ in `native/` built with `-DDAW_BRIDGE_EMBED=ON` by
  `crates/engine/build.rs`. It plays the project, hosts plug-ins, stores media and uploads (the old web-view app, deleted 2026-12-01, did the same),
- the **Swift shell**: `crates/macshell`, for the Quit question, recent projects, login launch, links, files and updates.

The app's `native` feature (`crates/app/Cargo.toml`) turns on the engine and the shell (`crates/app/src/app/native.rs`).
Without it the editor connects to a running Togeda app instead.

The editor's own code is in the library: `crates/app/src/main.rs` only calls `gpui_timeline::app::run()`, and
`src/app/` holds the window (`timeline.rs`: the timeline view and its edits; `shell.rs`: the panels round it;
`open.rs`: reading a project and `--check`; `timeline_edit.rs`: selected time, clipboard, the insert line; `timeline_menu.rs`: right-click menus; `run.rs`: arguments and start; `draw.rs`, `bench.rs`, `native.rs`,
`native_menus.rs`). Tests and other binaries reach the same code through the library.

What needs no window is in `crates/editor_core` (no GPUI in its dependencies, so it builds and tests on Linux too):
`session`, `edit`, `ranges`, `samples`, `import`, `prefs`, `timefmt`, `fixture`, and the geometry and edit plans of
`lanes`, `roll`, `session_view`, `mixer::values` and `panels::timecode`. `crates/app` re-exports each under its old
path (`gpui_timeline::edit`, `crate::lanes::geo`), so callers did not change. New logic that draws nothing goes there;
a module that imports `gpui` stays in `crates/app`.

## Helper processes

Both are started by the engine and live in `Togeda.app/Contents/Helpers/` (laid out by `crates/app/macos/bundle.sh`):

- **Togeda Plug-ins**: one helper per plug-in, with its window (`native/helpers/PluginHelper.mm`). A crash stops
  only that plug-in.
- **Togeda Helper**: plug-in scans (`native/helpers/Helper.cpp`, `native/plugin_host/Scan.cpp`), so a bad plug-in
  can't take the scan down.

The editor's own binary also serves as a helper: `main()` calls `togeda_engine_run_helper` first.

## The crates

One Cargo workspace at the root (`Cargo.toml`, one `Cargo.lock`, one `rust-toolchain.toml`, one `target/`).
`services/` keeps its own workspace.

| Path | Package | What | Depends on |
|---|---|---|---|
| `crates/app` | `gpui-timeline` | The GPUI editor; binary `gpui-timeline`, tool `mkproject` | editor_core, project, sync, applink, snapshot, video; optional engine and macshell |
| `crates/editor_core` | `togeda-editor-core` | The editor without GPUI: opening a project for the engine, clip edits and save jobs, selected time, lane, piano roll and Session View geometry, mixer values, timecode | project, applink, snapshot |
| `crates/project` | `togeda-project` | Reads and edits a `.togeda` (Loro) in plain Rust, same rules as `web/src/arrange/model.ts` | none of ours |
| `crates/snapshot` | `togeda-snapshot` | Writes the engine's ESN1 snapshot from a project | project, applink |
| `crates/sync` | `togeda-sync` | The api client: a project's docs over plain calls (`docs.rs` push/pull), versions, uploads, the outbox; `PROTOCOL` (`consts.rs`) | none of ours |
| `crates/applink` | `togeda-applink` | Client of the engine: direct connections in this process, or its loopback WebSocket | none of ours |
| `crates/cli` | `togeda-cli` | The Rust `togeda` command line (binary `togeda`) | project |
| `crates/video` | `togeda-video` | Picture decoding with AVFoundation, frame cache, a fake source for tests | none of ours |
| `crates/engine` | `togeda-engine` | Builds `native/` with CMake and links `libtogeda_engine` | none of ours |
| `crates/macshell` | `togeda-macshell` | Safe Rust calls to the Swift shell; no-ops off macOS | none of ours |
| `crates/device` | `togeda-device` | User devices: reads, checks and compiles a `.togeda-device` file into the program the engine's Togeda format runs | none of ours |
| `crates/play` | `togeda-play` | A project played live through the engine with no window (`togeda play`, `togeda tui`) | editor_core, engine |
| `crates/fixtures` | (no crate) | Projects and the TypeScript model's frozen answers the crates' tests read | |

`default-members` leaves out `crates/engine` (CMake) and `crates/macshell` (needs swiftc). Name them with `-p`, or
they come with the app's `native` feature.

## How the editor reaches the engine

Through direct connections (step 9c of the Mac shell plan): `togeda_engine_connect` in
`native/include/togeda_engine.h` opens one, `togeda_engine_conn_send` hands it a message and `togeda_engine_conn_close`
ends it; what the engine sends comes back through a callback. They carry the same messages the loopback WebSocket
carries (crates/applink `msg.rs`), so nothing above the transport changed, but there is no socket, port, pairing or
`app-link.json` read: the editor's main connection is let in as the window when it opens. On the C++ side a
`LocalConnection` (capi/Engine.cpp) is a `Connection` with no socket, handed to `Bridge::openLocal`, `localText`,
`localBinary` and `closeLocal`, the same handlers the server calls. When the engine stops, every direct connection
hears it closed and nothing reaches the bridge after that.

The app registers the opener once its engine started (`app/native.rs` `opener`, `applink::conn::set_local`), and
`Client::open` waits for it. The loopback WebSocket on `127.0.0.1:47800` stays for the tests' and tools' headless
hosts and for an editor whose own engine couldn't start (another Togeda holds the port): then it finds that one
through `<data>/app-link.json` (`{port, origin, id, token}`, mode 0600) and its HMAC hello (`crates/applink/README.md`).
The other direct calls only start, feed and stop the engine: `togeda_engine_run_helper`, `_start`, `_port`,
`_offer_file`, `_uploads_pending`, `_set_plugin_keys` and `_stop`.

## The Swift boundary

`crates/macshell/swift/*.swift` (`Shell.swift`, `System.swift`, `Updates.swift`) export functions with
`@_cdecl("togeda_shell_*")`. `crates/macshell/build.rs` compiles them with `swiftc` (through `xcrun`) into a static
library, `libTogetaShell.a`, and links it with the Swift runtime and AppKit. `crates/macshell/src/mac.rs` declares
the C functions and wraps them in safe Rust. Sparkle is loaded at run time by `Updates.swift`.

## The shell off a Mac

On Linux the same `mac::` calls do the shell's work in Rust, so the editor calls them without cfg and Linux builds
never need Swift (`crates/macshell/src/desktop.rs`). The parts a Windows app can take as they are:

- **Questions and the open dialog** (`host.rs`): `confirm`, `ask_save` and `open_panel` queue an `Ask` and wake the
  app (`Req::Shell`); `crates/app/src/app/desktop_shell.rs` answers them with GPUI's `Window::prompt` and
  `prompt_for_paths` (the XDG portal), one at a time; a question is the kit's confirmation sheet (`install` sets
  GPUI's prompt builder: default on the right, Return and Esc). `reveal` is GPUI's `reveal_path`, `about` a notice
  with the licences, and rows saying "Finder" say "Folder" off a Mac (`kit::menu::os_words`).
- **Quit**: the menu's Quit and the window's close button call `mac::request_quit()`, which asks the
  `on_should_quit` hook (the save question, then what's still running); `reply_quit(true)` quits through GPUI. On a
  Mac `request_quit` is false and NSApp asks the hook as before.
- **Open Recent** (`recent.rs`): `recent-projects.txt` in the data folder (`$XDG_DATA_HOME/togeda`, or
  `$DAW_BRIDGE_DATA`), newest first, 20 kept.
- **Open at Login** (`autostart.rs`): `$XDG_CONFIG_HOME/autostart/togeda.desktop`, starting `$APPIMAGE` (else this
  program) with `--at-login`, which `launched_at_login` reads.
- **Files and togeda-bridge:// links** (`single.rs`): the packaging's `togeda.desktop` (`Exec=togeda %U`) starts a
  new process; `mac::launch_args` hands its links over `$XDG_RUNTIME_DIR/togeda[-<port>].sock` to the running
  Togeda (`serve_links` → native.rs `route`, the Mac's `on_open_urls` path) and that process ends. With no Togeda
  running, the first project file is opened and the other links follow once the app runs.

Without an app (tests, tools: no waker set) every call does what it did before: nothing, or the default answer.
The sign-in session goes in the desktop's keyring (GNOME Keyring, KWallet: the Secret Service) through
`crates/engine/src/keyring.rs`, keyring-core and its zbus store, all Rust (no libsecret: it is LGPL), handed to the
engine as `togeda_engine.h`'s `secret_read`/`secret_write`; with no keyring answering, the 0600 file. The rest of the
engine's side is `native/capi/EngineLinux.cpp`: uploads and link downloads through libcurl (`services/HttpCurl.cpp`),
web addresses with `xdg-open` and Show in Folder through the file manager's FileManager1 interface.
`native/tests/linux-shell-test.cpp` checks curl, the keyring test is in crates/engine.

## Picture

`crates/video` is the editor's picture: an AVFoundation source (`src/av.rs` over `src/shim/`), a frame cache that
decodes on its own thread, and a fake source for tests. Cut lists (the picture made of code) play and render in
`native/services/CutRender.mm`, in the engine.

In the editor (`crates/app/src/picture.rs`, `picture_mount.rs`), as the guide's [picture chapter](../guide/04-picture.md):

- **The picture track** (`editor_core::picture_row`, `app/timeline_picture_row.rs`, `app/draw_picture.rs`; web
  `Picture.tsx` PictureRow and `canvas.ts` drawPicture) is the band's top row under the ruler while the project has a
  picture. Its header is a track's (Leo 2026-12-05, "do recs" A on the picture track page): 64 pt (`pr::H`) on
  `editor_core::header`'s grid, painted with draw_header's `boxed`/`value_box`/`io_box` and `kit::hot`: row 1 Picture,
  the cut chip and Chat, Show and Lock where M S R sit; row 2 the file as an Output chooser (opens the track's menu),
  this person's offset and Sync where volume and pan sit; row 3 (`LINE3`) the rate, size and start timecode, or the
  last play's late frames (warning, opens Pass) or a failing 2-pop (warning, checks again). Start Timecode and the
  guide audio are rows of the track's menu. `pr::parts` places every box and `part_at` is the press map (its test
  presses each). A press anywhere on the header picks the picture (`Doc::pick_picture`, D2): the header and lane a
  step lighter, like a selected track, and the Detail View's Track View shows the picture's cards
  (`app/picture_view.rs`, B: the docked picture or Show Here, Timing, Cut, Display, Share; each control runs the
  command the menus run); picking a track lets it go. The lane is the arrangement's: bar grid lines under a filmstrip
  that runs tile to tile in an R2 well, its tiles parted by `kit::line::grid_v(Well)`, and the cut marks 1 pt
  `warning` ticks at its top and bottom (`CUT_TICK`). The strip has its own reader (`filmstrip.rs`, a thread of its
  own: tiles at their size in device
  pixels, 16 M pixels kept, least recently drawn go first), never the window's. On each change of the tiles the
  timeline asks for the shown ones middle first, then one zoom step in and out and a screen each side to read while
  idle; what neither list holds is forgotten, so a zoom never waits on the zoom before's tiles. A tile without its
  picture yet borrows the nearest made one at its place. On a Mac a tile comes from AVAssetImageGenerator at its size,
  the keyframe nearest within half a tile (`FrameSource::thumb_at`, av_shim.m `tv_thumb`): about 12 ms on any file,
  against 26 to 200 ms for a full frame and a shrink (Leo 2026-12-04, recs 1-5 on the filmstrip zoom page). A click on the strip shows that frame
  (snapped); a right-click anywhere on the row opens the track's menu. The ruler's bar row has a 1 pt tick at each
  whole minute of the picture's clock and no labels (`ruler_ticks`, D1). Scripts: `@picture`, `@picture|lane`
  (timeline_targets.rs); state `picture_picked`, `detail_picture`, `burn_in` (scenarios/picture-track.test).
- **The picture window** (`picture.rs`, `app/timeline_picture_win.rs`; web PictureWindow and PictureDock) floats over
  the timeline: at first at its right edge, 560 wide. Its title (Picture and the sync chip) drags it, any edge or
  corner sizes it with the picture's shape kept (at least 200 wide), a double-click on the title fills the window and
  back (Full Screen Picture). The title bar is a kit panel title row (D3, `INSET_PANEL`, a line across under it): Pin,
  Dock or Float, Window ▾ and Hide are Tools; Set Offset… is in the Window menu and the Track View's Timing. Dock puts
  the picture in the Detail View right of the clip or track (at most 45 % of it), or first in the picture's own Track
  View, with Float. The burn-in reads the project's picture timecode (`picture::burn_in`, D4: the picture's `tc` and
  the project's rate), as the toolbar does, not the file's own count. Nothing the window says moves its layout (Leo 2026-12-05, pin "be sure out of sync message wont
  jump"): the sync chip is a slot as wide as "Out of Sync by 9999 Frames" (`P_SYNC_CHIP`, one line, never cut: longer words grow it), and Pin's hint, a failing 2-pop and the last
  play's late frames are one-line boxes over the picture at fixed spots (top, top, foot), never rows that push it
  (scenarios/picture-track.test keeps `picture_frame` while Pin's hint shows). The place, width and dock are
  this person's (`Person::win`, `dock`); the View menu's sizes set the width. Moving or trimming a clip shows the frame
  at the dragged edge.
- **Cut marks**: the project's `videoCuts` (found once by the app, shared) are 1 pt yellow (`warning`) ticks at the
  filmstrip's top and bottom. With Snap on, a dragged clip's start or end, or a trimmed edge, lands on a cut within 8 px (`edit::MARK_PX`)
  before the grid. **Option+Shift+.** and **Option+Shift+,** go to the next or previous cut, and to the picture's first
  and last frames (`picture_mount::stops`).
- **2-pop**: with head pops (`videoPops`), opening the picture and a click on its line check the head pop against the
  leader's flash (`check_pop`: a reader of its own, off the main thread, about 50 frames around the pop; the flash
  finder is `conform.ts` `findFlash` on 16 x 9 brightness prints). The line says in sync, or how many frames early or
  late and where the flash is. Adding the pops (a WAV on a Pops track) is still the web's.
- **Pins**: **Pin**, then a click on a spot or a drag over a box, then the comment (Enter or **Comment**; Esc or
  **Cancel** drops it). It's a time comment at the playhead with the `spot` piece, as `collab.ts` `commentOnPicture`
  writes it. Pins show on their frame, numbered as in the Chat, a dot while playing; drag your own to move it
  (`Editor::move_spot`: only the author, as the api's comment rules allow). Pins are read again only when the doc changes. Not here
  yet: sizing a box from its edges, the faded pin through the rest of its shot, and opening a pin's card from it.

## Waveforms and deep zoom

The timeline zooms in as far as the web's (`clampZoom`): 16 px a sample at 48 kHz, or 4000 px a bar when that is
deeper (`samples::max_ppb`). Its waveforms come from each file's peaks (`project::Peaks`, finest 64 frames a peak)
until a pixel covers less than half the finest peak; then they come from the file's own samples, read from the app's
media store (`Media::pcm`) in chunks of 65,536 frames for the part on screen (`crates/editor_core/src/samples.rs`, the
newest 64 chunks kept). A frame asks for what it lacks and draws the peaks stretched meanwhile; the window fetches
after the frame and redraws as each chunk arrives. A pixel with a sample or more draws its lowest to highest sample;
past that, the curve the samples play (Lanczos-windowed sinc, as canvas.ts `sampleAt`) filled to the center line.
Deep in, a clip can be millions of pixels wide: the painter draws only its part near the screen and places what's
inside it from beats in f64.

## The info bar

`crates/app/src/info.rs` is the web's info bar (InfoBar.tsx, info.ts): an `Info` global holds the words, and the bar,
its own view, redraws only when they change. The timeline writes what the pointer is over (`Over`, `words`) and the
drag in progress (`drag_words`) on each pointer move; a control gets words with `info::tip(element, words)`, the
web's `data-info`. Positions read as bar.beat.sixteenth through the tempo map (`crates/editor_core/src/timefmt.rs`).

## Selection and right-click menus

`crates/app/src/app/timeline_edit.rs` is the page's selected time and insert line (`Doc::range`, `Doc::insert`; the edits
in `ranges.rs` and `project::edit::clipboard`). `timeline_menu.rs` is the page's `canvasMenu`, `rulerMenu` and
`trackMenu`: a clip, selected time, an empty lane, the ruler and a header each get their items as `kit::menu::MenuItem`s
(with submenus), listing only what the native editor does today. Every build draws them as the kit's `kit::menu::Menu`
(Leo 2026-12-05, "make right clicks menu ours too"; they were the Mac's NSMenus from 2026-12-01): the owner keeps the
open menu in a field and draws it on render, it takes the keyboard while open (arrows, Return, Esc, Tab, typed letters)
and gives it back on close, and a submenu opens under the pointer. Session View's, the panels' and the drop-downs' menus
are the same. Add Comment… and Ask Agent… start a comment on that place
in the Chat's box (`Doc::compose`, `panels::state::Draft`); an ask starts with @Claude, as in a browser.

## Clip View and fades

`crates/app/src/panels/clip.rs` is the page's `ClipProps`: in the Detail View's place while an audio clip is selected
(the piano roll takes it for a MIDI clip, the device chain otherwise). Start, End, Length, Gain, the fades in ms and
Seg. BPM are typed fields that go in on Return (one named Undo step each); the math behind them (fades in source
frames, trims that keep the audio in place, the text each field shows) is `crates/editor_core/src/clipprops.rs`. The
timeline view's clips carry their fades in beats (`project::Clip::fades`); `draw.rs` shades them with their curve and
puts the handles on the waveform's top corners for the selected clips and the one under the pointer; a handle is a
hit zone (`Zone::FadeIn`/`FadeOut`) and its drag is `Plan::Fade`. D and G, Delete Fades and Clip Gain ±1 dB are
commands (`commands.rs`), also in the clip menu's Fades and Clip Gain submenus. Not yet: the curve's diamond (bending
a fade), the Fades… sheet.

The clip verbs of Pro Tools' Edit and Clip menus are `editor_core::clipverbs` (plans: Crossfade F and Remove Crossfade,
Trim Clip ▸ to Selection / Start and End to the insert line / End to Next / Start to Previous, Normalize's gains,
Reverse's mirrored place) with `timeline_verbs.rs` writing each as one named Undo step; Heal and Reverse's file switch
are `project::edit::verbs`. Repeat…, Normalize… and Rename Clip… ask one value in a small floating panel (`Ask`);
Normalize reads the file's levels and Reverse its samples through the app (`live.levels`, `live.pcm`, then `import`).
Lock Clip is Pro Tools' Time Lock: `clipverbs::movable` keeps locked clips out of a move, nudge or trim (an
Option-copy still works) and the status line says so; a locked or muted clip's name bar reads "Locked · Muted · Name".
The menu bar follows the project (`commands::MenuState`, set by `Timeline::sync_menus`): Undo and Redo carry the step's
name, Mute Clip, Lock Clip and the Timebase pair carry check marks, Make Inactive flips to Make Active,
and Clip Color and Track Color are submenus of the twelve names. Not built: Close Gaps (Leo removed Remove Gaps and
Quantize Clip Starts; Close Gaps stays with the other Time ▸ items), Spot, Trim by dragging past the window edge.

Warping by the audio's own tempo is `crates/editor_core/src/warp_plan.rs` (web tempo.ts and main.tsx `warpLoop`,
`autoWarp`, `autoWarpSong`): a tempo from the file's name, its ACID chunk or a loop's length (a found tempo is whole;
8 bars at 87.5 warp at 88 with a marker at each end), and Auto-Warp's marker on every bar from the app's beats
(`Live::beats`, Analyze.cpp findBeats, octave-settled toward the project's tempo). `app/timeline_warp.rs` reads the
audio or beats and writes each plan as one Undo step: loops up to 30 s warp right after an import or a drop from
the browser (their own "Warp" step), Clip View's Warp on a clip with no tempo yet guesses (a song: Auto-Warp), and
Auto-Warp is in Clip View's Beats row and the waveform's menu. Clip View shows Speed, Transpose (not in Re-Pitch),
Formants (Complex) and the markers with Remove All while warped; the render job carries transpose and formants to the
engine (`snapshot::warp`). The waveform zooms (Cmd or Option+scroll, a drag on the bar numbers, double-click for the
whole clip), scrolls, and a drag across it selects time on the clip (`warp_view::View`, `zoom_at`, `ruler_drag`).
The browser has no Project Audio list (Leo 2026-12-02, removed with its Unused filter, double-click add, Load Demo
Song and Export's Add the mix to Project Audio), and no Tracks, Recordings or Places sections; the five plug-in
Collections are always open. The browser is Bitwig's: a source icon row (sections, then the Collections as color
squares), search, plug-in filters (`editor_core::plugin_filters`: Kind, Vendor, Category from scan tags, Format), and a
plug-in row's › opens its sounds in the list (`BrowserPanel::inside`: Library through `client.library`, Its Presets from
`.aupreset`/`.vstpreset` files in ~/Library/Audio/Presets, Mine); a sound row drags or double-clicks in as a `PluginDrag`
with `sound`, and `DevicePanel::add_with_sound` adds the plug-in, waits for it to load and keeps that sound. A My Library file (`GET /v1/library`, downloaded from the project it came in and checked by its
SHA-256) drag from the browser onto a track at the drop's grid line once fetched (`browser::FileDrag`,
`Timeline::drop_browser_file`, `Timeline::fetch_then_import`, a 1 px accent drop mark). A click on a My Library file
previews it to this person only: `nativePreview` decodes it in the engine, which adds it
after Main at about -3 dB on the next beat while playing (`NativeEngine::preview`); the panel's foot is the preview bar
with Preview on Click (`editor_core::browse`). Its line is the file's waveform (`peaks` in the answer,
`NativeEngine::previewPeaks`); a press or drag on it sends `nativePreviewSeek {at}` (0..1), and a press before it plays
sends `nativePreview` with `at`.

## Loop Playback

The loop is this person's own, in beats (`crates/editor_core/src/looping.rs`: L, I and O, the play strip's grabs and
drags, the brace's label). The ruler is three strips as on the web: sections, bar numbers, and the play strip at its
foot with the loop brace (`draw.rs` `paint_brace`; blue while on, grey while off, lines down the tracks while heard).
`app/timeline_loop.rs` keeps it per project in prefs (`loop:<path>`) and hands it to the engine (`Live::set_loop`,
bridge `nativeLoop`, sent again after each snapshot since the tempo map places it in frames). In the play strip a
press on a brace end drags that end, inside the loop moves it, outside draws a new loop once held 300 ms or moved;
a click plays from there.

## Sections

A section is its marker up to the next one (`crates/editor_core/src/sections.rs`: pills, made-up names, a section's
time). `draw.rs` `paint_sections` draws them as pills in the ruler's top strip (number for the first nine, the name
unless another DAW made it up, its color with dark words, a padlock when locked to its time) and a faint line down the
tracks. `app/timeline_sections.rs`: a click goes there, a drag moves the marker, Option-click deletes it, a
double-click renames it in place (or adds one on an empty spot, named in turn, unless playing), 1 to 9 go to sections
1 to 9, and the ruler's right-click menu adds Play from, Loop, Rename, Section Color, Lock to Time, Duplicate, Move
Earlier/Later, Delete Section Marker and Delete Section and Its Time (`project::edit` `copy_song_range`,
`delete_song_range`). Clip, Track and Section Color are a row of color squares in the menu itself, no names (`MenuItem::colors`).
The browser's Sections list drags a section above or below another to move its time there, Option-drag copies it
(`sections::drop_to`, `Timeline::drop_section`; a 1 px accent line marks the drop).

## Overview

The strip above the ruler (`crates/editor_core/src/overview.rs`: the strip's length, what a press holds, a drag, track
rows; `app/timeline_overview.rs` draws it): the whole project, a thin line per track with its clips (squeezed, then
sharing device pixel rows when there are many), every other section lighter, the loop along the top, the playhead and a
blue box for what the timeline shows. Drag the box to scroll (it keeps its size; the strip keeps its length while held),
an end of it to zoom, click elsewhere to go there, double-click to fit the project. Cmd+Option+O (View › Show or Hide
Overview) shows or hides it, per person (prefs `overview`). The tracks' lines are drawn into one picture
(`overview::raster`, `timeline_overview.rs` `Kept`), made again only when the project, the strip's size or its length
changes: a rectangle per clip was 5,000 quads every redraw in a 100 x 50 project, half of the redraw.

## Tempo track

A row under the ruler that stays put (`crates/editor_core/src/tempo_track.rs` its geometry and typed values,
`app/timeline_tempo.rs` the edits, `draw.rs` `paint_tempo`): signatures as tags along its top, the tempo as a line with
each change as a square. Double-click adds a change at that height (on a change removes it, in the top strip types a
signature), a drag moves one (Shift: fine), Option-click or Delete removes it, the menu switches Step or Ramp, types a
tempo or signature, hides the row and clears the changes. It shows when the project has changes until the person
chooses (View › Show or Hide Tempo Track, prefs `tempoTrack`). Rows that stay put under the ruler add to
`View::band_h`; `View::top()` is where the tracks start.

## Section notes

Togeda Notes, notes for agents on sections (Leo 2026-12-02, in place of the Plan row; named Togeda Notes in the app): what the person types after "@" in a
section's name ("Verse @dark, sparse") is kept apart as the marker's `about` (`project::edit::split_note`,
`Editor::rename_marker_typed`; the name stays "Verse" in exports, scenes and AAF markers), and Lock from Claude is the
marker's `noAgent` (`set_marker_no_agent`; `project::locks::song_locks` turns locked sections into bars for the CLI's
guard). `app/timeline_notes.rs` is the band under the ruler (below the tempo track) that shows each note in full, wrapped
to the section's width (up to 3 lines; the band grows by lines), with "Locked from Claude" first on a locked section;
`draw_notes.rs` paints it and shades locked sections down every track. A double-click there edits the note; its
right-click menu is the section's (Add/Edit Togeda Note…, Lock from Claude). The band shows while any section has a
note or a lock. The Sections list shows the same text under each name (`sections::note_text`). An older project's Plan
row is folded in once on open (`Editor::fold_plan`: vibe words become notes, marks comments at their bar, locked bars
lock the sections they touch; the score plan keeps chords, energy, cues, examples and what a check heard).

## Main's row

Main (web main.tsx `pinOf`, Headers.tsx MasterRow) is a track-height row that is not one of `Rows`' tracks. Its place is
editor_core/rows.rs `main_top`: right under the last track while the tracks fit, at the bottom of the arrangement when
they don't, the tracks scrolling behind it (`main_scroll_max` is the vertical scroll range, so the last track ends at
Main's top). `draw.rs` paints the tracks inside a shorter area when Main is pinned, then Main's lane (no clips, the
playhead through it) and header (white strip, "Main", the volume knob and its dB). The knob works like a track's (drag,
Shift fine, double-click 0 dB; one Undo step through `mixer::write_volume` on `MAIN_ID`); Main has no pan, as on the
web. `timeline_main.rs` holds the pointer side: `in_main(y)` is asked before any hit test that takes a canvas y
(`slot_at`, clip hits, ranges, the right-click menu), so Main is never a track. Main's inserts and meter are built (see Header buttons and inserts); its height is `rows.main_h()`, which the `main_*`
helpers take, so Main grows with its plug-ins. Main's automation is built like a track's (below). Not built: Mono and
Bypass, the loudness line, its height grip; no right-click menu.

Main's automation: Main is still not one of `Rows`' tracks, so the lane code names it with `lanes::geo::MAIN` (a `usize::MAX`
track index, `RowFrame::ti`) and a node, the project's Main track (`ops::main_node`, `song.master_id`; not the mixer's
`MAIN_ID` key). Its block is the row plus its own automation rows (`Rows::with_main_autos`, `main_block_h()`,
`main_auto_top(k)`); `main_top`, `main_pinned`, `main_scroll_max` and `over_main` take that block height, so the rows stay
pinned with Main at the bottom. A lane is placed by `Geo::main_row(top, h)` (a focus row at the given top under the
arrangement, whatever the scroll), the same way an own row is. `lanes::Env::main` carries Main's top and height
(`Timeline::main_span`); `Lanes::under` checks Main's block first, so presses, hover words, the picker and Read/Off/Hide
all reach it, and `Frame::main` lets `paint(.., main = true)` draw Main's lanes inside Main's own mask (`draw.rs`).
`Lanes::own_counts(tl, main)` ends with Main's count (`rows_of` splits it off). The picker lists Volume and the plug-in
parameters (no Pan: Main has none). Read, Off, Touch and Latch work: a drag of Main's header knob records into its lane
(`Mix::auto_lane_of` maps the `MAIN_ID` key to the node). The engine already plays Main's volume lane
(`snapshot::autos` with `main_id`, record kind 0 on index -1); plug-in lanes are the host's, as for tracks.
Test: `tests/lanes.rs` `main_has_lanes_like_a_track_and_plays_its_volume`, `rows.rs` and `geo.rs` unit tests.

## Track headers

Track actions on the headers (`crates/editor_core/src/header.rs`: chips, hit zones, the toast words; `app/timeline_header.rs`).
A double-click on a name types a new one in place (Return keeps, Esc leaves; also Rename Track… in the menu). Chips after
the name (on its line) say Inactive and Time (Headers.tsx's words, with their info-bar text); an inactive header's
name, knobs and M/S fade. A round Record Enable button sits left of M and S on audio tracks (red dot, red when armed, this
person's, one track at a time). The header's right-click menu adds Timebase ▸ (Bars: Follows the Tempo, Time: Stays at Its
Time, Set All Tracks to Bars/Time) and Make Inactive / Make Active, which acts on all selected tracks when the clicked
one is among them, one Undo step, said in the info bar. Protect Track was removed (Leo 2026-12-03: nobody else edits a
project); an older file's `protect` / `tempoProtect` keys are ignored.

## Header buttons and inserts

The corner left of the ruler holds "+ Audio" and "+ MIDI" (kit button look, `FILL_3`) and the track count under them
(`crates/editor_core/src/inserts.rs` has the geometry and words, `app/timeline_inserts.rs` paints and handles them). Both
add a track after the selected one, the same `new_track` the right-click menu's New Audio Track / New MIDI Track use;
New MIDI Track also has Cmd+Option+Shift+T (Track menu). While the clip launcher overrides the arrangement the corner
shows Back to Arrangement instead. There is no "+ Video": the native app has no Link Video flow yet, so the web's
track count stands in its place.

Each header shows its track's inserts one per line, as the web's Inserts.tsx does, under the knobs and the automation picker
and across the header (`inserts.rs`: X 10, width 240, first line at 64 px, 16 px lines 2 px apart): a square (accent
while on, an outline while off), the plug-in's full name without maker or format, a rack as one line, dimmed when off.
Every plug-in shows: there is no "+N" and no "N more". The header grows to fit them (`inserts::height`, the web's
`autoHeight`): at least `TRACK_H` (64 px), else the lines' own height, so a track with one insert is 84 px and each
further one adds 18. `Rows` holds a height per track (`Rows::with_heights`, `track_h_of(ti)`, `with_main`, `main_h()`);
`open.rs` `rows_of` builds them from `inserts::counts(song)` (Data keeps the counts as `fx`, so a relayout for take
lanes or automation rows needs no song). Everything that was uniform asks `track_h_of(ti)`: tops, `at`, `track_at`,
`span`, `visible`, `moved`, clips and their fades, selection, ghosts, take and automation lanes (under the taller row),
hit tests (`edit::hit`, `Geo::range`), the launcher's strips, scrolling and pins. Rows past the last still count in the
default `track_h`. A click selects the track (the device chain follows it), the square turns a plug-in on or off
(`set_fx_bypass`, one Undo step). Only a name wider than the line (about 35 letters) is cut with "…" (the web wraps it;
a native measure for the height is not built). Not yet: each insert's latency in ms, drag to reorder, the insert menu.
The "+" line and an insert's Swap… (like Track View's gaps, its Add Plug-in and Session View's empty instrument box)
show the browser's Plug-ins, as Bitwig's browser does (Leo 2026-12-07): `DevicePanel` keeps the waiting `Pick` and
emits `PickInBrowser`; the Shell shows the browser (hiding it again after, if it was hidden) and keeps
`BrowserPanel::placing` (the strip's words) and `Doc::plugin_place` (the header's accent line, or the outline of the
insert a Swap… replaces) in step with it; the browser's double-click or Return goes through `DevicePanel::place`.
There is no pop-up picker.

Main's header takes the same inserts (Main's own chain, `song.main`, the same lines, bypass square and height) and a
level meter at its right edge: the engine's output level (`Mix::meters` under `MAIN_ID`, the Session View strip's source;
tracks have no meter in the timeline header). Main's automation lanes are built (see Main's row).

## Share

**File › Share…** (`crates/app/src/panels/share.rs`; the sentences and the work are `crates/editor_core/src/share.rs`):

- **Signed out**: **Sign In with Google**. Sign-in is the engine's (`native/services/SignIn.h`): the editor sends
  `signIn` over the app link, the engine opens the person's browser, studio.togeda.app/signed-in hands the code back
  as `togeda-bridge://auth`, the editor passes that link on (`signInBack`) and the engine keeps the session in the
  app's state (the Keychain on a Mac). The editor reads the session from there for each call and never stores a
  token.
- **Only on this computer** (the api doesn't know the project's id): **Put Online and Share**. By default a clean
  copy goes up under a new id (`clean_song`: the project as it is now, only the audio it plays, a Not sent list
  with **Choose Files…**); **Include history** puts the project itself online with its named versions. The api
  makes the project, the docs go up through the api (`sync::docs::push`, in pieces), each audio file is claimed
  (`blobs/check`), sent to the media edge (`sync::Edge`) and completed. A clean copy is noted in the app's state
  (`togeda.sharedCopies`), so Share opens its people and link from then on. Then the window moves to the copy, as
  the web does (`crates/editor_core/src/share_copy.rs`, web `shareCopy.ts`): `put_online` hands back the copy's docs
  (`Online::copy`); `place` writes them as a project beside the original (a folder with the project's folder name,
  its `.togeda` with the online id, the comments and the audio it plays, made aside and moved in last) and renames
  the original's folder and file to "<Name> (before sharing)" (the open document follows; a failed step puts back
  what it moved). The app's projects list (`togeda.localProjects`) then names the original that way with
  `sharedAs` set and doesn't list the copy. The shell opens the copy in the window's place (`moved_to_copy`) and says
  "The project is online. This window now has the online copy; “<Name> (before sharing)” stays on this Mac." Without
  the app shell it says where the copy is.
- **Online**: the project link's mode (Off, listen, comment; an old edit link shows as comment) and address with
  **Copy Link**. No invites, roles or member list (Leo 2026-12-03: sharing is for listening).
- **Stop Sharing…** (the owner of the online project; the button here, File › Stop Sharing…, `editor_core::stop_sharing`,
  web `stopSharing.ts`): a confirm with the online copy moved to Trash or deleted now. Then, before anything closes,
  what this Mac lacks comes down: audio originals the project plays or lists (token from `blobs/tokens`, the media
  edge, checked against their hash) into Audio Files, voice notes into the project's `Voice Notes`, plug-in settings
  (`fx-states/<hash>`) into the project file, and each named version as a version saved here (its snapshot's version
  vector). The run asks the window for what it uses now and repeats until nothing new came in, saves the file once
  to prove it takes writes, calls `POST /v1/projects/{id}/stop-sharing {delete}`, and only then gives the open
  project a new id in the same file and folder (history, comments and versions stay; the window keeps playing it,
  and stops sending to the online copy). A failure before the server answers leaves the online project as it was and the
  sheet's line says what failed; files that can't come down are named and **Stop Sharing Anyway** goes on without
  them. The app's projects list names the project again (`with_local`). Not done: the app's own id-to-folder index
  (song-folders.json) isn't told about the new id, and it isn't offered from the "(before sharing)" project, whose
  online copy isn't open here.
  The new file is prepared before the close (named versions' snapshots are imported into the project's history so every
  kept version vector is held, settings and versions saved, the file proven writable by a real save); after the close
  only the new id is written, with a last look for files a collaborator added meanwhile. A close request with no clear
  answer is checked against the server (404/410: closed) and else reported as unknown, never as unchanged.

The services are the one environment's; `TOGEDA_API_URL`, `TOGEDA_MEDIA_URL`,
`TOGEDA_WEB_ORIGIN`, `TOGEDA_SUPABASE_URL` and `TOGEDA_SUPABASE_KEY` name a local stack, and `TOGEDA_DEV_USER` is
its sign-in (no browser). Tests use a local fake api and edge with `sync::fake_docs::FakeDocs` behind the docs routes,
never a real service.
The online copy (`crates/app/src/push.rs`; no relay since 2026-12-03): once the app is connected, a window whose
project is online under its own id (it went up with its history, or opened as an online project) and that the
signed-in person can open (`share::online_here`) keeps that copy current over plain api calls on the app connection's
runtime. The first look asks by version vector (what came meanwhile, and where the server stands); then the owner's
project goes up as saved: after each Save (`EditDoc::saves_done`), after a `push::recheck` (Put Online, a named
version, Send for Review) and when the window closes, only up to the last Save (`EditDoc::saved_song_vv`,
`sync::docs::push_upto`: unsaved edits never go up); the person's comments within 2 s; and both docs are
asked for every 15 s in front, 60 s behind (comments from the listen page, the owner's edits from another Mac; what
comes in re-reads the song, tells every panel and saves the file). Anyone but the owner sees the project View only.
The status line says "Online copy up to date", "Sending…" or "Offline".
Not here yet: voice notes and plug-in settings don't go up, and uploads run in the editor
(not the app's upload queue). Make New Link is the web's still.

### Send for Review

**File › Send for Review…** (`crates/app/src/panels/review.rs`; the work is `crates/editor_core/src/review.rs`, web
`ShareDialog.tsx` ReviewTab, `main.tsx` `sendReviewIn`/`makeMix`, `localProjects.ts` `reviewOnly`): a review's name
(default "<project> v<n>", which sends no label: the api names it "Review v<n>"), email addresses and a link for
anyone, an optional cover (the middle square of a JPEG or PNG, sent as a PNG under 1 MB), how long the links work, Send.
Signed out it signs in as Share does. The app renders the mix (`mix_render::render_in_app`, the export Export uses:
32-bit float WAV plus Apple's AAC copy, plug-ins printed); this side reads the WAV for the waveform levels and the
sync piece, hashes the AAC file, claims it as a `video` file of the project, uploads it, waits until the api says
ready, and `POST /v1/projects/{id}/reviews` with the section names and tempo as `info`. A project only on this Mac first
gets its review-only entry (`POST /v1/projects {only: "reviews"}`, its own id) and sends nothing else; an online project
reviews itself (the api saves its named version with the mix). The sheet ends with each person's link and Copy Link;
the project saves a "Review <name>" version, and the exported files are deleted. Cancel is accepted only until the review's request goes out (`review::Gate`; the sheet then shows no Cancel), and a request that got no answer says the review may exist. A sheet still sending when another opens is kept (`review_behind`) and comes back from File › Send for Review… Not yet: the picture's copy, the
review's preview card, More People on a review already sent, the
number in the default name for an online project (counted from this Mac's "Review" versions), and the `reviews` note
that carries a renamed project's name to its links.

Reviewers' comments come back into the Chat (web `collab.ts` `reviewThreads`/`loadReviews`/`reviewReply`;
`editor_core::reviewback`, `panels/review_back.rs`). The Chat reads `GET /v1/projects/{id}/reviews` (`Api::reviews`) when
it opens and every 30 seconds while it is open, for an online project (or the online copy it was shared as) and for a
project only on this Mac (its review-only entry, under its own id); signed out, offline or with no review sent it stays
as it was. Each reviewer comment is a thread with the id `rv:<comment>`, the reviewer's name as its author, the time
(seconds into the mix, read through the tempo map; `until` makes a range, none is the whole project), "Review v<n>" in
its place line and the team's answers as replies; a comment marked done shows Resolved, internal notes stay out, and a
picture `spot` shows as "Spot on the picture". A click on one shows its time on the timeline. While a reviewer's
comment is the newest message the box offers "Answer <name>" (`POST /v1/projects/{id}/reviews/{review}/comments`). Not
here: Resolve on a reviewer's comment, pins on the timeline for them, voice notes, albums.

### Version mixes and Download Originals

`crates/app/src/online.rs` runs beside the rooms once the app is connected (the logic is `editor_core::version_mix` and
`originals`):

- **A mix with every named version** (B4, web `versionMix`): Save Version… in an online project this person edits
  sends the version to the server (a new UUID, its time and version vector; "not here yet" is tried again for 30 s),
  then the app makes the mix as Send for Review's (`mix_render`), it is uploaded and kept on the version (`PUT
  …/versions/{v}/mix`); the Versions tab says how far it is. Put Online saves a "Put Online" version in the project
  that went up (the clean copy's window once it sees it online). Versions with a mix (matched with the server's by
  name and time) have **Listen**: the mix comes into the app's data folder (`Mixes/<hash>.m4a`), into the app, and
  plays to this person as a one-track project in Preview's place (the banner has Back only).
- **Download Originals** (web `askAbove`, OriginalsBar.tsx): the audio the project plays that the app doesn't have is
  weighed by `/v1/blobs/status`; up to 2 GB comes down by itself into Audio Files (checked against its hash), more
  waits for the bar's **Download Originals** (kept per project in the app's state `togeda.originalsOk`) or **Not
  Now** (this visit). Each file goes into the app as it lands and plays at once. Files the server has no ready copy of
  wait for the next look.
- `TOGEDA_FAKE_ONLINE=1` fills both with made-up state (2.4 GB held, the newest
  named version with a mix) for screen checks with no app or services. Untested on a Mac: decoding the AAC mix for Listen (Apple's decoder), and the downloads
  against the real media edge.

## Design tokens

`design/tokens.json` is the one place a value is written. `node design/tokens.mjs` writes it into
`crates/app/src/kit/theme.rs` and `web/src/theme.css`; `--check` fails when either was edited by hand.
`node .github/ds-check.mjs` checks styling. Rules: [design-system.md](design-system.md).

## Build and test

```sh
cargo test                                          # default members, from the repo root
cargo build --release -p gpui-timeline --features native   # the app with the engine and shell (Mac)
crates/app/macos/bundle.sh                          # Togeda.app, with helpers and Sparkle
```

`crates/editor_core/tests/corpus.rs` (3 s, in `cargo test`) fuzzes the editor's readers: random and damaged .mid
files, cut and flipped .dawproject, .aaf, .togeda and WAV headers, each read within a time limit and without a panic
(`TOGEDA_CORPUS_ROUNDS`, `TOGEDA_CORPUS_SEED` for longer runs). The engine's local tests are in
[bridge.md](bridge.md) "Local engine tests".

`cargo test` needs no Node: the TypeScript model's answers are checked in under `crates/fixtures/` (parity
projects, golden dumps, edit, merge and undo results; [crates/fixtures/README.md](../../crates/fixtures/README.md)).
CI runs the `editor` job when `crates/**`, `tooling/**`, `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` or
`design/tokens.json` change. It tests every default member but the app, and the app's library on a Mac only (GPUI
needs system libraries on Linux).

## Linux

The app builds and runs on Linux (x64 and arm64) from the same code; people get the x64 AppImage (bridge.yml's
`linux-app`, published by a Bridge run with "Also build Linux") since 2026-12-11. What differs:

- **The window draws its own chrome** (`crates/app/src/app/linux_bar.rs`): Linux has no Mac menu bar, so one bar
  across the top holds the menus (the Mac bar's rows from `native_menus::refresh`, moved to Linux's places: no Togeda
  menu, Quit ends File, Settings… ends Edit, About and Check for Updates… end Help) drawn with `kit::menu`, its empty
  space is the title bar, and Minimize, Maximize and Close sit at its right end. The window is undecorated
  (client-side decorations) and its edges resize it. The tab row has no room for Mac window buttons there.
- **Keys**: Ctrl is the command key and Super stands for the Mac's Control (`app/zoom.rs` `os_keys` swaps them as input
  comes in), so the command table, bindings and modifier checks stay in the Mac's words, and menus show Linux's
  ("Ctrl+Shift+S", Alt, Super, Backspace, Enter; `commands::label`).
- **Data folder**: `~/.local/share/togeda` (`$XDG_DATA_HOME/togeda`) in place of Application Support.
- **Picture and video run the person's own `ffmpeg`** (`ffmpeg` and `ffprobe` on PATH, or `TOGEDA_FFMPEG` /
  `TOGEDA_FFPROBE`), as separate programs over pipes, never linked or loaded: Togeda takes permissive licences only and
  FFmpeg is LGPL or GPL, so the app doesn't ship it either. The picture track's frames, filmstrip tiles, timecode,
  Make Playable Copy, Guide Audio and `togeda comments --frames` come from `crates/video/src/ffmpeg.rs` (`FfSource`:
  one ffmpeg decoding forward, a new one on a jump back or more than 2 s ahead); cut marks and Conform's fingerprints,
  Export Video / To Share / Share Copy (the burn-in through ffmpeg's `drawtext`, H.264 through the person's libx264, else
  OpenH264) and an export's M4A copy from `native/services/FfmpegLinux.cpp`. Without ffmpeg each says to install it.
  Decoding asks ffmpeg for the GPU first (`-hwaccel vulkan`, else `vaapi`, found once a run; `TOGEDA_HWACCEL` names
  one or `none`); a codec the GPU can't decode falls back to the CPU inside ffmpeg. The window draws the frames through
  Vulkan either way.
  Still Mac-only here: cut lists and .svg/.html pictures, and `togeda-picture` (agents' stills, sheets, conform).
- **What is still Mac-only**: everything behind `macshell::mac` does nothing on Linux (Open… panel, Open Recent, About,
  updates, confirmations, Show in Finder), as do plug-in windows.
- **Sound**: PipeWire, JACK (PipeWire's own libjack only) and ALSA, picked in the Audio menu's Sound System, all
  loaded at run time (docs/dev/bridge.md "PipeWire and JACK on Linux").

To build and run it on a Mac, in Docker (colima) with the box in `tooling/linux/`:

```sh
docker build -t togeda-linux tooling/linux
docker run --rm -v "$PWD":/src -v togeda-linux-target:/src/target togeda-linux \
  cargo build -p gpui-timeline --features native --bin gpui-timeline
docker run --rm -v "$PWD":/src -v togeda-linux-target:/src/target togeda-linux tooling/linux/smoke.sh target/debug/gpui-timeline
```

Checked on Ubuntu 24.04 and Fedora 43. Fedora's build packages: `gcc-c++ clang cmake ninja-build fontconfig-devel
freetype-devel wayland-devel libxkbcommon-x11-devel libxcb-devel libX11-devel vulkan-loader mesa-vulkan-drivers
openssl-devel libzstd-devel alsa-lib-devel` (and `xorg-x11-server-Xvfb` for smoke.sh).

`smoke.sh` opens the Demo Song with no screen (Xvfb, software Vulkan) and checks the engine starts; CI's `linux-app`
job runs the same build and check on GitHub's Linux runner when the app's code changes.

## Shots with no screen

`shots` draws the editor offscreen through GPUI's headless app and the platform's own renderer (Metal on a Mac, wgpu
on Linux; in a container with no GPU, software Vulkan from `mesa-vulkan-drivers`) and saves PNGs at 2x. No window, no
Screen Recording permission, no screen grab, so it runs on the Mac runner and in the cloud: about 9 ms a 2880x1800
shot on an M5 Max, 51 ms with software drawing. Use it for the guide's and pages' screenshots, for tests that look at
pixels, and for agents that need to see a state:

```sh
cargo build --release -p gpui-timeline --bin shots --features shots
target/release/shots "<project>.togeda" --size 1440x900 --out shots \
  shot:start click:640,175 shot:clip do:ToggleSessionView shot:session key:tab right:640,175 shot:menu
```

Steps run in order: `key:cmd-e` (GPUI keystrokes), `do:<Command>` (a name from `commands.rs`), `click:x,y`,
`right:x,y`, `shift:x,y` / `cmd:x,y` / `alt:x,y` (a click with that key held), `dbl:x,y`, `move:x,y` (points), `resize:WxH` (the window, mid-script), `scroll:x,y,dx,dy` (a trackpad scroll, fractions too),
`drag:x1,y1,x2,y2` (released) and `hold:x1,y1,x2,y2` (still held; points as names too, below), `type:text` (keystrokes), `wait:ms` (the app's
clock), `settle:ms` (real time, for work off the window's thread), `reopen:project` (the view kept and read back, as the next
launch opens it), `engine:fake` (Play and Stop work with no app connected; the playhead stands where play started), `update:ready` (the update bar shows), `loader:<ms>` (the project loader at that moment of its motions, 2 of 12 plug-ins; `loader:off`), `pick:Ask Agent…` (runs a row of the open right-click menu as a click on it does; `pick:Timebase › Set All Tracks to Bars` for a submenu's), `timed:<step>` (how long a press takes to show: the step's
handlers and the frame after it, in ms), `run:<kind>[@<point>][:<frames>]` (a motion, one input a frame for 240 frames at 8 ms of clock each: `scroll`, `zoom`, `drag@clip:Name`, `detail`, `browser` and `headers` (a splitter dragged right and back), `play`, `edge@<point>` (a press carried past the window's right edge and held: the timeline's edge scroll); prints frame times at p50/p95/p99, frames over 8.3 and 16.7 ms, jumps and wave flips (a clip's waveform drawn from its samples, then its peaks for a frame or two, then its samples again, or the other way; `expect:run.wave_flips=0` after it), `SHOTS_RUN_FRAMES=1` each frame's input and draw, `SHOTS_RUN_SHOT=<dir>` its middle frame), `media:fake` (every audio clip gets peaks as the media store writes them and its samples by the next frame, as the app does, so motions draw waveforms the app's way), `view:<px a beat>[@<beat>]` (the timeline at that zoom and beat), `shot:name`; `--bench N` times N more shots. Tests use
`app::Shooter` (src/app/shots.rs) the same way. The editor runs with no Togeda app connected.

On a Mac from GitHub: the manual **Native shots on a Mac** run (native-shots.yml, inputs `ref` and `only`) draws the
guide pictures on the Mac Studio with the Mac's own font and keeps them as its artifact for a day (Linux falls back to Inter).

### Checks without pixels

Most checks don't need a picture (Leo 2026-12-02, after LoopUI's agent CLI). `state` prints what the window shows as
words (`Shell::glance` in shell.rs): `view`, `sheet`, `menu`, `audio_menu`, `plugin_picker`, `detail`, `side`,
`browser`, `panel` (Render with Plug-in, Quantize Audio or Strip Silence open), `menu_items` (the open right-click menu's rows, greyed ones marked), `popups` (every pop-up open now by name, `popup:select-menu`, or `none`), `status` (the message at the bottom), `playing`, `playhead`, `scrub` (a bar-numbers click waiting for Launch Quantize: "20.00 at 8.00"), `zoom`, `cursor` (the pointer's look), `info` (the info bar's words), `tracks`, `clips`, `selected_track`,
`selected_clips`, `selected_clip_names`, `range`, `insert`, `insert_pulses` (the insert line pulses: there is one and nothing plays), `plays_from` (where Play starts
while stopped), `last_step`, and the song as words: `track_names`,
`muted_tracks`, `hidden_tracks`, `group_tracks`, `vca_tracks`, `mix_groups`, `sections` ("Verse@16.00", in beats), `bpm`,
`selected_clip_starts`, `selected_clip_tracks`, `selected_clip_gains`, `selected_clip_fades`, `selected_clip_muted`, `comments`, `draft` (where a menu's Add Comment… or Ask Agent… comments, "(ask)" for the agent), `chat_box` (the Chat box's words), `armed_track`, `comps` (the
selected track's comp: "16.00-32.00 Take 3"), and `looks`: what looks wrong, "" when nothing does (option 6 of the agentic UI testing
page: a window part past the edge or squeezed, the feedback trace's words; a control past the edge, two controls
overlapping, a control under 10 points either way, from `crate::targets::problems`; words cut at a box's edge or
run under the next box instead of ending in "…", from `crate::targets::cut_words`; crates/app/scenarios/looks.test
expects it empty at the smallest window and a big one). `frame` draws one frame the way the app does
(views that didn't change are replayed) and keeps its cost: `frame.ms`, `frame.quads`, `frame.paths`, `frame.glyphs`,
`frame.images`, `frame.shadows`. `expect:` checks one of them: `=` equal, `~` contains, `<` and `>` numbers. A named control measures too: `w@`, `h@`, `x@`, `y@`, `cx@`, `cy@` (its size, sides and middle in
points), `dy@a..b` (how far below a b is), `gap@a..b` (the room from a's right side to b's left), `fill@` (the color 2 points inside its top left corner), `fits@`
and `overlaps`. A failed
expect stops with `check failed: expect:…` and what the window showed. Something new a step can change goes into `glance`.

Saved scripts run with `shots --test a.test [b.test …]`: one step a line, `#` comments, `open:` (a project, found from
the script's folder first) and `size:` lines first, shots in `<script>.shots/`; a line per script and exit 1 when one
failed:

```text
# Select All selects every clip, and a frame stays cheap.
open: Viewer Demo
size: 1440x900
do:SelectAll
expect:selected_clips=7
expect:detail=piano roll
frame
expect:frame.quads<4000
```

### Steps by name

A point can be a name instead of numbers (Leo 2026-12-04, option 2 of the agentic UI testing page), so a script
survives a layout change and reads as what a person does: `click:@Split`, `right:@track:Bass`, `move:@clip:Drums|body`,
`drag:@clip:Bass>@lane:Keys|9`. While `shots` runs, every kit control and every painted control with an accessible name
notes where it was drawn under the words a person reads on it (`crate::targets`, src/targets.rs: `kit::said`, the
`access::Spot` controls such as "Solo Bass" or "Bass volume", icon buttons, `info::tip` words), and the timeline adds
its own parts (app/timeline_targets.rs): `clip:<name>` (the name bar's left end, where a hand grabs it, so a drag to a
bar puts its start there), `clip:<name>|name`, `|body`, `|left`, `|right`, `|fadein`, `|fadeout`, `|xfade` (a crossfade's handle), `|loop`,
`track:<name>` (a free spot in the header) and `track:<name>|foot` (the line that sizes it), `lane:<name>`,
`take:<name>/<n>` (an open take lane), `track:Main`, `lane:Main`, `bar:<n>` (the ruler's bar numbers), `ruler:loop`
(the loop band), `drop area` and `drop area header` (under the last track: its lanes' and its headers' part) and `Detail View edge`. A name matches exactly, then in any case, then by its start; `Name#2` is the
second of several. `@lane:Keys|9.3` is bar 9's third beat on that lane (also `take:` and `ruler:loop`); a drag's
second point can be a move from the first (`drag:@Detail View edge>+0,-200`). `targets` (or `targets:clip:`) lists
what is on screen now; a name that isn't there fails with the names near it. In the app nothing is recorded.
`shots --name a.test` runs a script and prints it with its points as names where one fits (the control under it, a
clip's name bar, else the lane at its bar and beat); read the comments, keep what was meant, and check with `--test`.

### A live window for agents

`shots --serve <project> [--size WxH] [--out DIR]` keeps one window open and reads a step a line from stdin (option 1
of the agentic UI testing page): each answer is what the step prints, then `ok` or `error: …`. An agent uses the app
the way a person would (steps by name, `state`, `targets`, `shot:`), reads what changed, and keeps a use case it found
with `save:path.test`: the steps that worked so far as a script, the looking steps (`state`, `frame`, `targets`,
`shot:`) left out, ready for `--test` and `crates/app/scenarios/`. `quit` or the end of stdin ends it.

```sh
printf 'click:@clip:Bass\nexpect:selected_clip_names=Bass\nsave:bass.test\n' | target/release/shots --serve "Demo Song.togeda"
```

### First-click test

`crates/app/scenarios/first-click/` (option 15 of the agentic UI testing page): tasks.md lists everyday asks of a Pro
Tools or Logic user with the controls that start them (target names, a setup when the task needs a selection).
`first-click.mjs --verify` checks every right control is on screen; `prepare <dir>` writes each task's starting picture,
its targets and asks.md; a fresh agent that knows nothing of the layout answers where it would click first (percent of
the picture), and `score <dir> <answers>` says hit, near (within 16 pt) or miss, with what the point would have pressed.
`.claude/skills/first-click` runs a round.

### Personas and break-it rounds

`crates/app/scenarios/persona/session.sh` keeps a `--serve` window open between an agent's Bash calls (options 4, 12
and 14 of the agentic UI testing page): `start [name] [--hostile]`, `step '<step>'` (says "→ nothing changed" for a
dead press), `look`, `shot`, `save`, `log`, `check`/`score <task>`, `stop`. A step after the editor stopped says so
with its panic line instead of waiting.

- `persona/tasks.md`: everyday tasks of a Pro Tools or Logic user on the Demo Song (comp, split, repeat, loop, section,
  group, gain, deltime, midi, dup, mute), each with its ask, done checks, shortest path and what that DAW does;
  `node persona/score.mjs --verify` runs every shortest path, `score.mjs <task> <log>` scores a session (steps against
  the shortest, wrong turns, the first wrong one).
- `.claude/skills/persona`: an agent plays that person cold, thinks aloud and reports hesitations, the first wrong
  click, wording against Pro Tools/Logic and Nielsen's heuristics plus the UI rules (usability rounds: 3-5 tasks).
- `.claude/skills/break-it`: an agent goes where bugs live (gestures cut short, Undo across held steps, limits, the
  hostile project), checks `sane`, `undo_held`, Undo-all against `song_sig` and Esc restores, and shrinks a failure to
  the shortest failing script.

### The monkey

`shots --monkey <project> [--seed N] [--runs R] [--steps K] [--size WxH] [--out DIR] [--frame-ms MS] [--focus F]`
(options 5, 10 and 11 of the agentic UI testing page) presses what is on screen by name, drags clip parts, edges, fades, bar numbers,
the loop band, knobs and the Detail View's edge with and without Option, Cmd and Shift (`drag.alt:`, `drag.cmd.shift:`),
lets go of some drags after Esc, picks menu rows, types keys, runs commands (none that quit, open files or reach the
network), resizes and scrolls, and checks after each action: nothing panics, `sane` stays "yes", a drag that changed
the song is one Undo step (`song_sig` back exactly), no Undo step stays open past an action (`undo_held`: a knob's
held arrow that never came up), Esc in a timeline drag puts everything back, and with
`--frame-ms` a frame's work stays under it. Each run is its own process with a fresh home. A failing run is shrunk:
actions are left out while it still fails at the same check, each try a `--test` on a fresh copy, and what is left is
written to `<out>/monkey-<seed>.test`. Passing runs leave `<out>/work-<seed>/run.test` to read.

`--focus` keeps three actions in four on one feature (Leo 2026-12-04, "lots of monkey cases … for each feature hence
its cheap to test, and fast"): clips, fades, tracks, takes, roll, mixer, loop, sections, automation, tempo, detail,
plugins, chat, browser, keys (`FOCUSES` in shots_monkey.rs). Each has its way in (Session View, the piano roll on
"Lead 1", take lanes on "Lead Vox", the Chat…; `show:<track>` / `show:clip:<name>` scrolls to it), taken first and
again when the window wandered off, and words that pick its parts on screen and its commands; the fourth action goes
anywhere, so the feature also meets the others. A new feature gets a focus here and what it needs in `--hostile`.

It covers everything (Leo 2026-12-04, "cover everything"). A run that is a feature's first (`--no-sweep` skips it)
sweeps before its random actions: every command of the command table and Help's keyed items once (one greyed with nothing picked is tried on
a clip, a time range, a track, then two clips; one greyed in every way is listed "not runnable here" with the feature
it was greyed in), every kind of control on screen pressed once (its first, one pattern each; a control known only by its hover text is hovered; a command's sheet, such as
Export, is opened and its own controls pressed too, inside the sheet's box, its choices and popup rows before the
buttons that end it, left open so a choice that shows more is followed), and every part's right-click menu opened and
each row picked (a side panel a row opened, such as Quantize Audio, is closed before the next; a track's or lane's
menu opens on up to 12 of them, since it differs with the track), a button that opens a menu (the picture window's
Window ▾) has each row picked, and a panel a command opens (Quantize Audio, Normalize's ask box, Fades) is walked as a
sheet is, opened again on the clip it needed. After the sweep two random actions in five go to something on screen
the run hasn't reached (a strip scrolled into view, a mode's choices) and an open menu's unpicked rows go first (a clip's menu on that clip alone), each action undone and checked like
the random ones. Names fold into patterns (`clip:*|name`, "* volume", "Bar #"; the project's track, clip, marker and plug-in
names as whole words) so 50 tracks count once; a pop-up button is one control whatever option it shows, and words
that say a state ("Show Takes" / "Hide Takes", a strip's route) are one too. What is
never touched on purpose is `EXCLUDED` in shots_monkey.rs with its reason: quitting, closing or switching windows and
tabs, anything on the network (Share, Put Online, Send for Review, Sign In, feedback, updates, links), web pages and
the app's own windows, file pickers, Finder and other project folders (Open, Import, Save a Copy, templates,
alternatives, Trash, a new or earlier cut's video), the picture's sound (the stand-in has none), asking Claude and
Rescan Plug-ins (iLok windows). Separate Clip and Slice to MIDI Track on Grid once made tens of thousands of clips on
the hostile project's hour-long clips and the editor stopped answering for minutes; past 1,000 pieces they now refuse
(`cutting::MAX_PIECES`, scenario on-grid-refuses-past-the-limit). Each run
writes `coverage.json`; `shots --monkey-coverage <out> <dirs or files…>` merges them into `<out>/coverage.txt`
(commands never run and why, controls by kind with the ones never touched, menu rows never picked, EXCLUDED) and
prints `coverage: commands a/b, controls c/d, menu rows e/f`. `MONKEY_TRACE=1` prints each step; a step over 1 s is
always named on stderr.

The steps it writes: `keep:<key>` notes a state value, `same:<key>` checks it is back, `changed:<key>` that it moved;
`hold:…` then `up:<point>` lets go later. `song_sig` is the song's words hashed; `sane` names what no edit should leave
(a clip with no length or before the project, a number that isn't one, two tracks with one id).

`mkproject <dir> --hostile` is the project for it: the stress project grown to a real session's size (50 tracks, about
500 clips; 5,000 stay in perf benches) with names in many scripts and very long, clips one frame and an hour long,
missing audio and a missing plug-in, a tempo ramp from 20 to 999 BPM, a 7/8 bar, nested groups, a MIDI track (notes at
the keyboard's ends, one-tick and bar-long notes, chords), take lanes, automation with jumps and sections with long
names close together, an agent's edit (a commit named `Claude: mix "Bass DI" --volume -6`, for Revert Last Agent
Edit), files with BWF time stamps (Spot to Original Time Stamp), and a picture (`Reel 1 v3.mp4`, two minutes at 23.976 with five cuts; under `shots` its
frames come from `TOGEDA_FAKE_PICTURE`, so the picture window, its track and its commands run too; the `picture` focus).
A scenario whose header has `# project: hostile` runs on that project. `crates/app/scenarios/monkey.sh [focus …]` runs every focus and one going anywhere, today's
seeds, at 960x600, 1440x900 and 2560x1440 (`MONKEY_SIZES`), half the cores at a time (part of `local-tests.sh
--native`), and ends with the round's coverage.txt and `coverage:` line; a failing script goes into
`crates/app/scenarios/` once its bug is fixed. One seed's round (153 runs, 17 focuses) takes about 2½ minutes on the Mac Studio.

What it found: a press outside a track's, clip's or section's name field left the field holding the keys, so Cmd+Z
after a track drag undid the field's typing, not the drag (fixed: the press keeps the typed name, as the Finder does;
`a_press_outside_a_track_name_field_keeps_the_name_and_gives_the_keys_back`).
Then (2026-12-04): a Session View fader, pan or send drag let go outside the view stayed open and the next press's
release wrote it, after that press's own edit, so Undo took back the wrong one (fixed: the release outside ends it,
a press cancels a leftover drag; scenarios/session-drag-let-go-outside.test).
Its "Esc doesn't cancel a drag" failures were the harness's: behind Session View `shots` still offered the timeline's
clips by name, so a held "clip edge" was a press on Solo Safe or a send's pre-fader switch (fixed: the timeline's parts
are targets only while it is in front; Esc mid-drag itself holds, scenarios/esc-mid-drag.test).
And Undo after a section rename "came back wrong": a drag on a volume or pan box saw only moves over the timeline, so
one that went sideways or over something else counted as a click, opened the box for typing and that box took Cmd+Z
(fixed: a held box follows the pointer anywhere, any 3-point move is a drag, an unchanged value writes no step;
`a_sideways_drag_on_a_volume_box_is_a_drag_not_a_click`, scenarios/knob-drag-sideways.test).
The sweep then found: Cmd+Z with Save Version's empty name field in front only rang the bell (fixed: a field with
nothing to undo hands Undo and Redo on to the project; `edit_menu_items_go_to_a_field_that_has_the_keyboard`,
scenarios/undo-past-an-empty-field.test); after the Chat (or a panel whose field had the keyboard) closed, no command
and no Undo ran until a click, the focus being left on a field no longer drawn (fixed: the editor takes the keyboard
back; scenarios/keys-after-a-panel-closes.test); and with thousands of clips picked every redraw and menu refresh
searched the song once per picked clip (fixed: one pass with a set, in the roll's and Clip View's pick, the menus'
`verb_clips`, Render with Plug-in's plan and the trace's glance). Its "Undo of Insert Silence came back wrong" was
the harness's: a comment's time shift of 0 is the same as none (`song_sig` leaves them out). Then Warp on several
clips at once was one Undo step per clip (fixed: the clips' warps are held as one step until the last one is done). Picking thousands of
copies of one recording froze the editor (fixed: the Clip View's render plan counts what it leaves out in one pass;
`many_copies_picked_plan_in_one_pass`). Its "a fade drag mutes a track" was the harness's: a clip's edges and fade
handles scrolled under the track headers were still offered, so the press landed on Mute (now only on screen). A run
that stops answering is killed after `MONKEY_RUN_LIMIT` seconds (300) and fails the round.
Reaching the rest found: Togeda quit when the pointer went over the left edge of a clip one frame long at the
project's start (fixed: `plan_trim` leaves a start that has no room; `a_frame_long_clip_at_the_start_trims_without_a_panic`),
and the toolbar's Snap read "autot" for an adaptive grid with Triplet on (fixed: the choice is offered by its name;
scenarios/snap-shows-triplet-grid-by-name.test). Two more were the harness's: a send knob under History was "dragged"
and the press landed on History's undo-all row (now what an occluding panel covers is not offered: `targets::cover`
on the Chat and History and the picture window), and an Option-press on an automation point deletes it at once, by
design, so Esc-in-a-drag holds don't use Option.

### Workflow scripts

`crates/app/scenarios/*.test` are the web scenarios' editing steps moved to the native app (clip gain, nudge, fades,
Split, copy and paste, sections, Delete Time and Insert Silence, takes and comps, groups, track moves,
Tab and the Detail View, every right-click menu row in menus.test). `crates/app/scenarios/run.sh` runs each on a fresh Demo Song and a fresh home (a script's edits are saved);
`web/scripts/local-tests.sh --native` runs them, and every full run does too. Sound stays with the Rust flow tests in
`crates/app/tests`. A new workflow test is a script here, its points as names (above): the track rows start 20 points
lower on a Mac than on Linux, so numbers that pass on one miss on the other. Numbers stay only where the point
itself is checked (`expect:pixel@…`).

### Native numbers

`web/scripts/perf-native.mjs` (part of local-tests' performance stage) builds `mkproject --big 100x50`, then records in
perf.json: opening the file, one edit (write, read, timeline, save), a tempo change, and the window offscreen (open,
a frame's work, a frame to pixels).


A device's Inside window (crates/app/src/panels/devices_inside.rs) opens in its own window, which the steps above
don't reach: `shots --inside <file.togeda-device> <out.png> [playing] [pick:<block>] [listen:<block>] [size:WxH]` draws
it alone, `playing` with made-up levels and scopes. The guide's `images/device-inside.png` is
`shots --inside` of the Ducking Delay (crates/device's test `DUCK`) with `playing pick:dly`.

## Design judge

**Pictures read against the rules.** `crates/app/scenarios/design-judge/design-judge.mjs` opens the editor's main
screens offscreen (views.md: arrangement, Clip View, piano roll, Track View, Session View, Export, Chat, the Audio
menu, History), saves each at 2x with close-ups cut by `sips` (a close-up is named by its targets, `Play + Import`, or
a box in points), and writes `judge.md`: each view's pictures, what to look at hardest and the window's own `looks`.
A fresh agent judges them against docs/dev/design-system.md's numbered rules and writes a line per finding; `report`
groups them by rule, reading only the round directory it's given (findings.txt must carry judge.md's round id). `--verify` checks every view opens and every close-up finds its targets. The design-judge skill
(.claude/skills/design-judge) runs a round; findings are checked against the code before anything is fixed.

## Feedback tests

**Feedback becomes a failing test.** Send Feedback's trace says what was pressed and what it changed; `shots` writes
the same lines for a script (`trace:<name>` step: the events since the window opened, names kept), and a press says
where it let go when it was a drag ("to x,y") and how it began ("right", "twice", "with shift"). `crates/app/scenarios/
feedback/feedback-test.mjs draft` turns a feedback item (or its lines) into a `shots --test` draft on the Demo Song,
each input line a step and the rest as comments; an agent finishes it (names over points, the check of what should
have happened), and `check` says whether a check's comparison fails (`--runs N` for a bug that comes and goes; an unknown readout is a
broken script, exit 2). A comparison that didn't hold is the one error shots begins `check failed: expect:…` (every other
begins with its step's text), so no expect line can pass for one. `check` runs only scripts that open the fresh Demo Song.
Drafts keep only the item's id and a one-line summary, never the report's words or names: names go back to ids in
comments only, and raw lines need `--names names.json` or `--anonymized`. Pending
ones wait in scenarios/feedback/ (not run); the fix's PR moves its test to scenarios/. `--verify` drafts sample.test's
own trace and replays it to the same input lines. The feedback-test skill runs it.

## Component lab

`lab` (src/lab, src/bin/lab.rs; Leo 2026-12-02, "lets build our storybook like for ds") is the design system's
Storybook: every control of `src/kit/` and the tokens on a page of its own, in every state its API has (tones, sizes,
off, working, long words), drawn by the real kit, never copies.
Timeline parts draw with the arrangement's own painter: Waveforms is `app::paint_lab_clip` (app/draw.rs `paint_clip`,
its fades and gain line) on peaks of sounds made up in src/lab/waves.rs.

```sh
cargo build -p gpui-timeline --bin lab --features shots
target/debug/lab                         # a window: the page list on the left, hover, click and type in the controls
target/debug/lab --shots out/            # every page offscreen as out/<page>.png at 2x, plus out/index.html
target/debug/lab --shots out/ --page seg # one page
target/debug/lab --words                 # each page's cells as words ("Push · Main · Off"), no pixels
```

Pages are `Page`s in `src/lab/pages.rs`; a page lays its states out with `lab::Grid`, which also writes the words.
`every_kit_control_has_a_lab_page` fails when a file in `src/kit/` has no page covering it, so a new control comes
with its page. Pictures grow to the page's height. On Focus ring the pictures Tab to the first control, so the ring
shows; hover and press are only live in the window. Timeline parts and panels get pages in later steps (the outline:
https://claude.ai/artifact/KJYcENhZrb2SuFivcCpWZ1).

### Theme tuner

Togeda Settings › Theme › Custom and the lab's Theme tuner page are the quick way to try a theme
(panels/theme_tuner.rs draws the controls for both): pick a theme to start from, hold a seed's value (hue, tint, page
and float lightness, fill steps, the three text strengths, accent, selection, track lightness and chroma, label) and
move up or down, Shift finer; each track color's L, C and H too. Each move writes the custom theme,
`custom-theme.json` in the app's data folder (`TOGEDA_LIVE_THEME` for another file), reads it at once and redraws every
window; a write by hand or from another process is picked up within a second (`TOGEDA_THEME=live` starts in it). The
seeds become colors in the app (kit/theme_derive.rs: design/tokens.mjs's `themeCols`/`themeData` and oklch.mjs in Rust,
with design/tokens.json built in), so no repository or Node is needed; tests hold it to THEMES and, where Node is
there, every start to tokens.mjs. The lab adds every kept track color on a head and a clip, and the WCAG contrast of
text on each surface and of a clip's name and waveform on each track color, low pairs marked. Its Save as Theme puts
the seeds into design/tokens.json `themes` (`node design/tokens.mjs --save FILE`); the next build ships it.

## Guide pictures

`guide-shots` retakes the user guide's pictures (docs/guide/images) from the native editor with the Shooter, offscreen. Pictures are re-shot all at once before a release, not in each PR (CLAUDE.md "Docs move with the UI"):

```sh
cargo build --release -p gpui-timeline --bin guide-shots --features shots
target/release/guide-shots                    # all, into docs/guide/images
target/release/guide-shots --only comments,mixer --out /tmp/shots   # some, elsewhere
target/release/guide-shots --list             # names and what each shows
```

The pictures are drawn in Graphite · Bold (`dark-bold` in tokens.json `theme-starts`, `GUIDE_THEME`), dark like
togeda.app/docs's pages, though the app ships Paper only; `--theme KEY` (a shipped theme or a start) or `TOGEDA_THEME`
draws them in another.

It builds the Night Drive demo (the Demo Song builder's stems, its inserts, peaks made from the stems) in a temp
folder, and for each picture copies it, runs the picture's setup (comments, notes, versions, a tempo map, MIDI
tracks…) as Anna or Ben through `EditDoc`, opens the 1440x860 window, runs its steps and crops the 2x image to the
size of the picture already in `--out` (`--full` keeps the whole window). Each picture gets a fresh HOME, so per-person
settings don't leak between them. The list is in src/app/guide_shots.rs: a new picture is one `shot(...)` line there.
The Audio menu's picture is given an output's status (`audio_out`). Pictures that need the Togeda app (sharing, plug-in hosting, picture files) or a browser (listen and
review pages) stay as the old tools made them.

## Flows

`cargo test -p togeda-editor-core --test flows` runs user flows of the native editor with no window and no sound (open,
edit, fades and warp renders reaching the snapshot, the file round trip). The comparison with the old app (the Node CLI
and the page's model on one copy of a project, the native editor on the other, mixes and stems compared sample by
sample: `flows.mjs`, `flow_tool.rs`, the GPUI user flows workflow) passed before the Node CLI was deleted (2026-12-02)
and went with it.

## Measuring

Three benches print one line per measure, so a change is timed before and after on the same Mac (the nightly runs
the engine's and the editor's every night against a baseline: [nightly.md](nightly.md)):

- `crates/app/macos/launch-bench.sh --app "<Togeda Dev.app>" --label before` launches a built bundle five times and
  gives the time to the first window, engine ready and project open, the memory after 10 s idle, the size and the
  linked libraries. It uses its own data folder and port (`DAW_BRIDGE_PORT`, 47875 unless set), so the installed
  Togeda is left alone; without a window server it prints what needs no window. The shell also writes launch marks
  ("shell launch", "first window", and `mac::mark(name)` from the editor) to the log, subsystem `app.togeda.shell`,
  category `launch`, and as Points of Interest signposts for Instruments.
- `native/tools/picture-bench.sh` times the picture path through `togeda-picture` (docs/dev/agents.md).
- `player_bench` (engine build) times the mix, bounce, meters and encoders with a hash of each output;
  `native/tests/engine/bench/best.sh` takes the best of 7 runs and `tools.sh` the wall time and md5 of each offline tool.
- `round2_bench` (engine build: `snap`, `swap`, `stems`, `warp`, `stream`, `decode`, `lanes`) and
  `native-edit-bench 100 50 10 16` (bridge build: edits while playing, CPU per thread, a hash of the output).

## Chores

`cargo xtask` (`tooling/xtask`, std only, a workspace member but not a default one) lists them:

| Command | What |
|---|---|
| `cargo xtask tokens [--check]` | `node design/tokens.mjs`; `--check` fails when theme.rs or theme.css was edited by hand |
| `cargo xtask licenses` | `cargo deny check licenses bans` with `deny.toml`, for the app workspace and `services/` |
| `cargo xtask bundle [--dev]` | `crates/app/macos/bundle.sh` (macOS only) |
| `cargo xtask ci` | what CI's `editor` job runs: tests of the default members |
| `cargo xtask sweep [--days N] [--dry-run]` | deletes `target/` (and `services/target/`) in this repo's worktrees whose HEAD is in origin/main and unbuilt for a day, or unbuilt for N days (7); the main checkout goes only by the N days |
| `cargo xtask sweep --install` | macOS: a LaunchAgent (`app.togeda.sweep`) runs the sweep every Monday at 04:00 from the main checkout, log in `~/Library/Logs/togeda-sweep.log` |

Builds go through [cargo-gc](https://github.com/leostera/cargo-gc) where it is installed (`cargo install cargo-gc --locked`):
`cargo gc build`, `cargo gc test`, `cargo gc clippy`. After the command it drops what no recent Cargo.lock or toolchain
used; `.cargo/config.toml`'s `[gc]` keeps 2 generations and drops older ones once a profile folder passes 20G (the newest stays even when it alone is bigger). Measured on 13 builds of
togeda-cli + editor-core across a Cargo.lock change: 9.05 GB with plain cargo, 6.7 GB at one generation, same build
times. It never goes under one clean build, so the weekly sweep is what clears idle worktrees.

`deny.toml` allows permissive licenses only and bans Zed's GPL crates (`ui`, `theme`, `settings`, `editor`, `rope`,
`text`, ...) coming from the zed repository. Our own crates are `PolyForm-Small-Business-1.0.0` (LICENSE at the repo root) with `publish = false`.

## Toolbar, grid and navigation

The toolbar is the web's (Leo 2026-10-28): name, **Snap** (lit grey) with the grid pop-up (Auto, Bar, 1/2 to 1/32 and their
triplets) and **Nudge** (Grid, 1/16, 1/32, 1/64, 1, 10, 100 ms) on the left; Play, Stop, Record (1 px line icons,
`kit/icon.rs`), Loop with its Start and Length, the typed Position, BPM and Signature in the middle; Comments, History,
Share, Export as icons on the right (Import joins when File › Import has a command). Each display types in place on a
click (Option+G for the position). Whole items drop off as the window narrows (`editor_core::toolbar`).
Snap and the grid drive every edit that snaps (`Timeline::grid_step`: moves, trims, range, loop, sections); Shift still
drags free; Snap off snaps to a tick. `Auto` is the zoom's grid (what the editor had before). The automation lanes' and
the clip view's own snapping still follow the zoom. Keys: Option+1/2 narrower/wider grid, Option+3 triplets, Option+4
Snap; `=` `-` zoom (round the playhead), Z / X / W (Zoom to Selection, Back, Fit Project), Cmd+Shift+F Follow Playback,
`,` `.` one bar back or forward, Option+Return Go to End, Option+[ Play Selection. `editor_core::grid` and `nav` hold
the logic. The View menu has Show Clip Launcher (no toolbar button).

## What is still web or Node

- Nothing of the editor: the TypeScript model and its parity generators are deleted (2026-12-02); their answers stay
  frozen in `crates/fixtures` and `crates/snapshot/parity/out`.
- The browser's listen and review pages in `web/`.
- The engine in `native/` stays C++ and Objective-C++ (plug-in hosting, media, exports, uploads).

## Export extras: Session info.txt and quick copies

Stems exports write `Session info.txt` into their folder in Bounced Files (`editor_core::session_info`, the web's
`sessionInfo`: project, shared Notes, format, reference mix loudness, tracks with fader, pan and peak, routing, plug-ins,
sends, sections, tempo changes, open comments, warnings) through the app's `exportNote` message (`Live::export_note`).
Files that played from quick copies are named in Warnings. Export, Commit Track, Render with Plug-in and Consolidate
ask the api (`/v1/blobs/status`, `editor_core::quick`) which of the files they print are still quick copies (online
projects only); if any, `panels/quickwait.rs` asks When Ready (waits, polling every 3 s) or With Quick Copies
(`shell/originals.rs`; Timeline jobs ask the window through `OriginalsAsk`). Export Video › To Share is not built: the
engine and the app link have no picture export call yet. When Ready only waits; it does not download originals.

## Export Video › To Share

The Export sheet's Video is To Share (web ExportDialog, nativeExport.ts): a smaller .mp4 of the project's picture with
the mix as its sound, for a director or client. `editor_core::to_share` decides everything that draws nothing: the
picture (meta `video`, `videoRate`, `videoAt`; a linked video file, not an animated page or cut list), its frames for
the range (Whole Project or Selection, whole frames only), the size (1080 or 720 lines, never more than the file) and
bit rate, the file name ("Project - bars 5-13 - Picture.mp4") and the `video` object of `exportRun` (burn-in: the
first frame's timecode, bottom, medium, as the native picture draws it). `mix_render::render_share_in_app` asks the app
for the picture first (`songPicture`, `Live::song_picture`: the file in the project folder's Picture, offered as a
token), then runs the same export with `to_share::body` (the mix of the picture's stretch, no tail, 48 kHz float, one
pass). The app writes the .mp4 into Bounced Files with AVFoundation (`native/services/ShareVideo.mm`, already wired
into the app by `EngineMac.mm`); `exportDone` carries `video {name, token}` and the status sheet's Show in Finder
reveals it. The sheet offers it only when the app lists `exportVideo` (`Live::can_share_video`, the Mac); elsewhere it
says To Share is made in the Togeda app on a Mac. Not here yet: For the Editor, a cut list as the picture, and the
per-person timecode overlay's place and size (the native picture has none, so the burn-in is bottom and medium).

### Timing presses

`shots --make-bench DIR 300` writes Night Drive with 300 comments (two replies each) into DIR, a long-running
project's size. `timed:<step>` runs a step after a frame that brings the window up to date and prints its handlers'
time plus the next frame's: click to first frame. Give each run a fresh `DAW_BRIDGE_DATA` so the comments are new each time:

```sh
DAW_BRIDGE_DATA=$(mktemp -d) target/release/shots "DIR/Night Drive" settle:300 frame timed:click:1135,888 timed:click:1294,25
```

Software drawing in a container is slow (the frame part); the handlers' part is what a redraw or an event reads, and a
profile (`perf record --call-graph dwarf`, `perf report --no-inline`) shows which reads they are.

`mkproject DIR --big 100x50` makes the big project the redraw numbers use. What every redraw reads must not grow with
the project or the selection (UI speed audit, Leo 2026-12-04): settings come from memory (`prefs` re-reads the file
only when another process changed it), Clip FX's plan is kept per selection and project version (`fx_copies`), the
menus read the selected clips shared (`verb_clips_shared`), a selection is looked up with `project::clips_of` /
`first_of` (never a `contains` per clip), and the window's command checks are one capture listener per command
(`trace_hooks::hooks`). Session View is drawn once, unseen, about a second after the window is idle (`Shell::warm`),
so the first Tab finds its text shaped and glyphs made. `scenarios/ui-speed.test` checks the counts (`fx_plans`,
`overview_pictures`, `session_built` in the glance). Under shots, background tasks run on the window's thread (the
test scheduler), so a first click that starts `audio_missing`'s hashing, or a drag's save, times them too.

For 120 fps (Leo 2026-12-04, "do recs" on the 120 fps check): each clip's waveform shape and wrapped name are kept
from one frame to the next (`app/draw_keep.rs`), keyed by everything they're made of (the audio and how much of its
peaks are here, the zoom, the clip's place on screen, its height, Waveform Zoom), so a click, a selection or a
right-click draws them without making them again, while a zoom or a scroll makes them as before (`wave_builds` in the
glance). Settings are written by a thread of their own (`prefs::write`: memory has the new value at once, the
disk gets the newest map behind; `prefs::flush` at quit and in tests). Opening a project checks it with one import and
reads only the track tree for the plug-in settings it names (`read::slot_settings`), not the whole song.
Duplicate Track hands the fork it copies from the song already read (`Editor::duplicate_tracks`); `bench --dup`
times it and `read::whole_reads` counts whole reads in tests. The timeline's `Data` shares the project and the clips' offsets (`Arc`), so laying the rows out again (Option+scroll
or a dragged track edge, take lanes, hidden tracks) copies no clips: `relayout` makes only the rows.
A scroll, an overview drag or a track height drag keeps the waveform columns themselves: they're kept by what they
read (the audio, the zoom, the clip's skip and loop, `draw_keep::columns`), with a screen's worth either side, and come
from `PeakSet::columns_k`, which gives the same values for a column whatever range is asked (`wave_reads` in the glance).
The piano roll draws only what shows (Leo 2026-12-04, "do recs" on round 3): plain notes too thin for a name are merged
per row where they overlap or meet (`roll/paint.rs` `merge_plain`, the stronger ink kept, gaps kept), velocity dots
are left out when closer than 4 px (`dots_crowded`), a lane's curve keeps first, high, low and last a 2 px column
(`curve_points`), and a note drag looks its notes up in one shared set (`Picked`), so 5,000 selected notes cost a
lookup each a move.
