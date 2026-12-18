# Code map

Where each part of Togeda lives, for agents and people new to the code. The same parts as the visual code map
(Leo's page); this file is the one agents read. Every path here must exist: `node .github/map-check.mjs` fails a
missing one (CI's `changes` job). When you add, move or delete a folder or a part's main file, change its line here in
the same PR. More on a group: [native.md](native.md) (crates, editor), [bridge.md](bridge.md) (native/),
[agents.md](agents.md) (`togeda`), [architecture.md](architecture.md) (online and pages), [nightly.md](nightly.md) (tests and benches).

A path ending in `/` is a folder, one with no extension stands for every file whose name starts with it
(`crates/cli/src/ops_hear` is `ops_hear.rs`, `ops_hear_*.rs`), and a part named Other holds what its group's other
parts don't name.

## Mac editor

crates/app: the GPUI app. The window and its tabs, the timeline and its edits, the painter, menus, commands; the Swift shell and picture decoding.

- **Window and tabs**: Start, arguments, one project per tab, the shell of panels round the timeline, the loader. `crates/app/src/app/mod.rs`, `crates/app/src/app/run.rs`, `crates/app/src/app/shell.rs`, `crates/app/src/app/proj_shell.rs`, `crates/app/src/app/tabs.rs`, `crates/app/src/app/loader.rs`, `crates/app/src/app/open.rs`, `crates/app/src/app/zoom.rs`, `crates/app/src/app/toolbar_view.rs`, `crates/app/src/main.rs`, `crates/app/src/lib.rs`, `crates/app/src/housekeeping.rs`
- **Timeline**: The timeline view: tracks, clips, ruler, the keys and mouse that edit them, selection, loop, sections, tempo, navigation. `crates/app/src/app/timeline`
- **Painting**: The arrangement painter: headers, ruler, clips, waveforms, notes, playhead; what it keeps between frames. `crates/app/src/app/draw`
- **Picture**: The picture track, filmstrip, picture window, cut marks, 2-pop, pins on frames. `crates/app/src/app/timeline_picture`, `crates/app/src/app/draw_picture.rs`, `crates/app/src/app/picture_view.rs`, `crates/app/src/picture.rs`, `crates/app/src/picture_mount.rs`, `crates/app/src/filmstrip.rs`, `crates/app/src/picture-frame.js`, `crates/video/`
- **Commands and menus**: Every command in one table (name, menu, keys, can it run now), the Mac menu bar, Linux's menu bar and window buttons in the window, right-click menus. `crates/app/src/commands.rs`, `crates/app/src/app/linux_bar.rs`, `crates/app/src/drags.rs`, `crates/app/src/midimap_link.rs`, `crates/app/src/app/native_menus.rs`, `crates/app/src/app/timeline_menu.rs`, `crates/app/src/app/timeline_menubar.rs`, `crates/app/src/app/timeline_keys.rs`
- **Engine in the app**: The one-process app: starts the engine and the Swift shell, renders mixes, keeps the online copy current. `crates/app/src/app/native.rs`, `crates/app/src/mix_render.rs`, `crates/app/src/push.rs`, `crates/app/src/online.rs`, `crates/app/src/agents.rs`, `crates/app/src/info.rs`
- **Swift shell**: crates/macshell: the Quit question, recent projects, login launch, links, files and Sparkle updates; off a Mac the same calls in Rust (desktop.rs, answered by `crates/app/src/app/desktop_shell.rs`; the engine's side `native/capi/EngineLinux.cpp`, the keyring `crates/engine/src/keyring.rs`). `crates/macshell/`, `crates/app/macos/`
- **Linux package and updates**: the AppImage (desktop entry, icon, file types, togeda-bridge:// opener) and Togeda's own updater where Sparkle doesn't run (linux.json, Sparkle's key, swap in place). `crates/app/linux/`, `crates/updates/`
- **Shots, monkey, targets**: Screens with no window: guide shots, a seeded monkey with shrinking, parts by name for tests and agents. `crates/app/src/app/shots.rs`, `crates/app/src/app/shots_monkey.rs`, `crates/app/src/app/guide_shots.rs`, `crates/app/src/app/trace_hooks.rs`, `crates/app/src/targets.rs`, `crates/app/src/bin/`
- **Other editor code**: the rest of `crates/app/`.

## Panels and views

What sits around the timeline: browser, Detail View (clip, devices, piano roll), Session View, mixer, Chat, History, sheets.

- **Device chain**: Track View under the tracks: plug-in cards and their looks, racks, macros, presets, hardware, kits, sound surfing. `crates/app/src/panels/devices`, `crates/app/src/panels/presets.rs`, `crates/app/src/panels/kit.rs`, `crates/app/src/panels/surf.rs`
- **Clip View**: An audio clip’s start, end, gain, fades and its waveform with warp markers. `crates/app/src/panels/clip.rs`, `crates/app/src/panels/clip_wave.rs`, `crates/app/src/panels/detail.rs`, `crates/app/src/panels/point_props.rs`
- **Piano roll**: MIDI notes in the Detail View. `crates/app/src/roll/`
- **Session View**: The clip grid with scenes, also the mixer. `crates/app/src/session_view/`, `crates/app/src/mixer/`, `crates/app/src/lanes/`
- **Browser**: Plug-ins, samples, projects and collections, left of the arrangement. `crates/app/src/panels/browser.rs`, `crates/app/src/panels/trackcopy.rs`
- **Chat, Notes, History**: Comments and Chat, agents’ cards, Notes, Versions, reviewers’ replies, pin cards. `crates/app/src/panels/side.rs`, `crates/app/src/panels/chat_text.rs`, `crates/app/src/panels/notes.rs`, `crates/app/src/panels/versions.rs`, `crates/app/src/panels/agent_`, `crates/app/src/panels/review_back.rs`, `crates/app/src/panels/pin_card.rs`, `crates/project/src/chat_images.rs` (pictures on messages)
- **Sheets and settings**: Share, Send for Review, Export, Audio menu, Settings, Feedback, shortcuts and small questions. `crates/app/src/panels/share.rs`, `crates/app/src/panels/review.rs`, `crates/app/src/panels/export.rs`, `crates/app/src/panels/audio.rs`, `crates/app/src/panels/app_settings.rs`, `crates/app/src/panels/settings.rs`, `crates/app/src/panels/feedback.rs`, `crates/app/src/panels/shortcuts.rs`, `crates/app/src/panels/quickwait.rs`, `crates/app/src/panels/conform.rs`, `crates/app/src/panels/picture_ask.rs`, `crates/app/src/panels/tabs.rs`, `crates/app/src/panels/ask.rs`
- **Panel state**: What the panels and the timeline read and change: the open Doc and its editor. `crates/app/src/panels/state.rs`, `crates/app/src/panels/mod.rs`, `crates/app/src/panels/`

## Design

One place for every value (design/tokens.json) written into web/src/theme.css and kit/theme.rs, and the app’s kit of parts.

- **Colors**: Greys, words, accent and status colors, track colors: tokens.json written into theme.css and theme.rs. `design/tokens.json`, `design/oklch.mjs`, `web/src/theme.css`, `crates/app/src/kit/theme.rs`
- **Type, corners, sizes**: Four text sizes, 1 and 2 px corners, spacing on the 4 px grid, control sizes, shadows, opacity steps. `design/tokens.json`, `design/tokens.mjs`, `crates/app/src/kit/theme.rs`
- **Motion**: Fast, base, slow and pulse times. `design/tokens.json`, `crates/app/src/kit/theme.rs`
- **App kit**: crates/app/src/kit: each part (button, fader, knob, menu, sheet…) and the tokens it reads. `crates/app/src/kit/`, `design/`
- **Other CSS**: CSS rules of the web pages no drawn part claims. `web/src/style.css`

## Editor core

crates/editor_core: the editor without GPUI (builds and tests on Linux): edits, sessions, import and export, sharing, agents, picture.

- **Edits**: Clip edits and verbs, ranges, grid, fades, gain, takes, warping plans, sections, tempo. `crates/editor_core/src/edit.rs`, `crates/editor_core/src/clip_edit.rs`, `crates/editor_core/src/clipverbs.rs`, `crates/editor_core/src/clipprops.rs`, `crates/editor_core/src/ranges.rs`, `crates/editor_core/src/grid.rs`, `crates/editor_core/src/fade_dialog.rs`, `crates/editor_core/src/gain_env.rs`, `crates/editor_core/src/warp_plan.rs`, `crates/editor_core/src/warp_view.rs`, `crates/editor_core/src/sections.rs`, `crates/editor_core/src/tempo_track.rs`, `crates/editor_core/src/looping.rs`, `crates/editor_core/src/process.rs`, `crates/editor_core/src/record.rs`, `crates/editor_core/src/menu_verbs.rs`, `crates/editor_core/src/value_drag.rs`, `crates/editor_core/src/drag_modes.rs`, `crates/editor_core/src/canrun.rs`, `crates/editor_core/src/lock.rs`, `crates/editor_core/src/selhist.rs`
- **Session and geometry**: Opening a project for the engine, save jobs, lanes, rows, headers, ruler, piano roll and Session View geometry. `crates/editor_core/src/session.rs`, `crates/editor_core/src/session_info.rs`, `crates/editor_core/src/autosave.rs`, `crates/editor_core/src/loader.rs`, `crates/editor_core/src/rows.rs`, `crates/editor_core/src/header.rs`, `crates/editor_core/src/ruler.rs`, `crates/editor_core/src/track_layout.rs`, `crates/editor_core/src/overview.rs`, `crates/editor_core/src/hit.rs`, `crates/editor_core/src/nav.rs`, `crates/editor_core/src/navgrab.rs`, `crates/editor_core/src/keynav.rs`, `crates/editor_core/src/follow.rs`, `crates/editor_core/src/samples.rs`, `crates/editor_core/src/timefmt.rs`, `crates/editor_core/src/lanes/`, `crates/editor_core/src/roll/`, `crates/editor_core/src/session_view/`, `crates/editor_core/src/mixer/`, `crates/editor_core/src/panels/`, `crates/editor_core/src/lib.rs`
- **Import and export**: Audio import, AAF, DAWproject, Ableton Live Sets, export and stems, templates, project import, missing files, Save As, Collect All and Save. `crates/editor_core/src/import.rs`, `crates/editor_core/src/save_as.rs`, `crates/editor_core/src/collect.rs`, `crates/editor_core/src/aaf/`, `crates/editor_core/src/dawproject/`, `crates/editor_core/src/als/`, `crates/editor_core/src/export.rs`, `crates/editor_core/src/templates.rs`, `crates/editor_core/src/project_import.rs`, `crates/editor_core/src/bringin.rs`, `crates/editor_core/src/missing.rs`, `crates/editor_core/src/find_audio.rs`, `crates/editor_core/src/originals.rs`, `crates/editor_core/src/repair.rs`, `crates/editor_core/src/migrate/`, `crates/editor_core/src/comment_export.rs`, `crates/editor_core/src/movwrite.rs`, `crates/editor_core/src/trackcopy.rs`, `crates/editor_core/src/version_mix.rs`
- **Sharing and review**: Share, stop sharing, review links and replies, versions, old alternatives made groups, the account, quick copies. `crates/editor_core/src/share`, `crates/editor_core/src/stop_sharing.rs`, `crates/editor_core/src/to_share.rs`, `crates/editor_core/src/review`, `crates/editor_core/src/versions.rs`, `crates/editor_core/src/alt_groups.rs`, `crates/editor_core/src/spot.rs`, `crates/editor_core/src/account.rs`, `crates/editor_core/src/open_online.rs`, `crates/editor_core/src/quick.rs`, `crates/editor_core/src/media_sync.rs`, `crates/editor_core/src/chat.rs`, `crates/editor_core/src/pins.rs`, `crates/editor_core/src/notes.rs`, `crates/editor_core/src/window_inbox.rs`, `crates/editor_core/src/projects.rs`, `crates/editor_core/src/tab_policy.rs`
- **Agents**: Ask Agent, what agents may change and where, what they say back, the feedback trace. `crates/editor_core/src/agent`, `crates/editor_core/src/cli_shim.rs`, `crates/editor_core/src/trace.rs`, `crates/editor_core/src/crash.rs`, `crates/editor_core/src/safe.rs`
- **Devices and controllers**: Chains, inserts, plug-in looks and filters, presets, kits, MIDI, MIDI Map, surfaces, hardware. `crates/editor_core/src/chains.rs`, `crates/editor_core/src/inserts.rs`, `crates/editor_core/src/fx_copy.rs`, `crates/editor_core/src/devices.rs`, `crates/editor_core/src/inside_taps.rs`, `crates/editor_core/src/look.rs`, `crates/editor_core/src/plugin_filters.rs`, `crates/editor_core/src/plugparams.rs`, `crates/editor_core/src/presets.rs`, `crates/editor_core/src/kit`, `crates/editor_core/src/midi`, `crates/editor_core/src/surface/`, `crates/editor_core/src/hardware.rs`, `crates/editor_core/src/surf.rs`, `crates/editor_core/src/offers.rs`, `crates/editor_core/src/rack_view.rs`, `crates/editor_core/src/qwerty.rs`, `crates/editor_core/src/collections.rs`, `crates/editor_core/src/browse.rs`, `crates/editor_core/src/audio.rs`
- **Picture logic**: The picture row, cuts, conform, picture edits and code pictures. `crates/editor_core/src/picture`, `crates/editor_core/src/code_picture.rs`
- **Other core code**: Preferences, focus, shortcuts, the demo, fixtures and the rest of editor_core. the rest of crates/editor_core/

## Project and sync

The .togeda file (Loro) in plain Rust, the engine snapshot, the api client and the link to the engine.

- **Project file**: crates/project: reads and edits a .togeda (Loro) with the same rules as model.ts; backups, cache, checks. `crates/project/`
- **Project edits**: Every edit to the document: clips, tracks, clipboard, automation, sends, racks. `crates/project/src/edit/`
- **Audio to MIDI**: Convert to MIDI (melody with pitch bend, drums, beatbox, chords) for the app and `togeda tomidi`: the hearing, the notes placed, the panel. `crates/project/src/transcribe.rs`, `crates/project/src/edit/tomidi.rs`, `crates/app/src/app/timeline_tomidi.rs`, `crates/project/tests/tomidi.rs`
- **Engine snapshot**: crates/snapshot: writes the engine’s ESN1 snapshot from a project. `crates/snapshot/`
- **api client**: crates/sync: a project’s docs over plain calls, versions, uploads, the outbox. `crates/sync/`
- **Engine link**: crates/applink: direct connections to the engine in this process, or its loopback WebSocket. `crates/applink/`
- **Device looks**: crates/device: expressions, looks and samples for plug-in cards. `crates/device/`

## Playback Engine

native/: the C++20 engine in the same process: real-time player and mixer, audio and MIDI I/O, media, the Bridge that serves the editor.

- **Real-time player**: native/rt: the player, mixer, metronome, export and streams that run on the audio thread. `native/rt/`, `native/include/`
- **Bridge and native engine**: The Bridge that serves the editor, the native engine, export, media store, uploads, song folders, sign-in. `native/services/`, `native/capi/`, `native/wire/`
- **Cut render**: Cut lists (the picture made of code) played and rendered in the engine. `native/services/CutRender`, `native/services/ShareVideo`, `native/services/ReadPicture`, `native/services/PictureRead`
- **Audio and MIDI I/O**: Core Audio, PipeWire, JACK and ALSA output, devices, MIDI (CoreMIDI, PipeWire, the ALSA sequencer), keeping the Mac awake. `native/io/`
- **Media**: Decode, SHA-256, peaks, Opus proxies, FLAC takes, beats, stretch, latency calibration. `native/media/`
- **Build and glue**: CMake, the Rust crates that build and link the engine, base helpers, command-line tools. `native/CMakeLists.txt`, `native/base/`, `native/tools/`, `native/site/`, `crates/engine/`, `crates/play/`; the rest of native/ too

## Plug-in host

AU, VST3 and CLAP hosting, chains and racks, hardware inserts, scans and one helper process per plug-in.

- **AU, VST3, CLAP hosts**: Loading and running each format, their editors and vendor presets. `native/plugin_host/AuHost`, `native/plugin_host/Vst3`, `native/plugin_host/Clap`, `native/plugin_host/VendorPresets`, `native/plugin_host/Host.`, `native/plugin_host/TestHost`
- **Chains and devices**: Plug-in chains and racks, the device host, remote hosting in helpers, spectrum, MIDI clock. `native/plugin_host/Chain`, `native/plugin_host/DeviceHost`, `native/plugin_host/RemoteHost`, `native/plugin_host/Spectrum`, `native/plugin_host/MidiClock`, `native/plugin_host/Workgroup`, `native/plugin_host/Keys`, `native/plugin_host/Front`, `native/plugin_host/CachePath`, `native/plugin_host/RunLoopLinux`, `native/plugin_host/WindowX11`, `native/plugin_host/KeysX11`
- **Hardware inserts**: Outboard gear as inserts: sends, returns and latency. `native/plugin_host/Hardware`
- **Scans and helpers**: Plug-in scans in Togeda Helper, one Togeda Plug-ins process per plug-in. `native/plugin_host/Scan`, `native/helpers/`, `native/plugin_host/`

## togeda command line

crates/cli: the Rust `togeda` command agents use: read, edit, render, listen, measure, loops, kits, picture, a TUI.

- **Commands**: Arguments, the command table, checks, JSON out, serve, the TUI. `crates/cli/src/main.rs`, `crates/cli/src/args.rs`, `crates/cli/src/check.rs`, `crates/cli/src/json`, `crates/cli/src/serve.rs`, `crates/cli/src/tui.rs`, `crates/cli/src/view.rs`, `crates/cli/src/print.rs`, `crates/cli/src/util.rs`, `crates/cli/src/guard.rs`, `crates/cli/src/schema_cmd.rs`, `crates/cli/src/plan.rs`, `crates/cli/src/host.rs`, `crates/cli/src/live.rs`, `crates/cli/src/player.rs`, `crates/cli/`
- **Edits**: Project, tracks, clips, MIDI, devices, effects, mixing and folding copies in from the command line. `crates/cli/src/ops_core`, `crates/cli/src/ops_edit`, `crates/cli/src/ops_project`, `crates/cli/src/ops_midi`, `crates/cli/src/ops_device`, `crates/cli/src/ops_fx`, `crates/cli/src/ops_mix`, `crates/cli/src/ops_alt`, `crates/cli/src/ops_kit`, `crates/cli/src/ops_tomidi.rs`, `crates/cli/src/ops_look`, `crates/cli/src/ops_offer`, `crates/cli/src/project.rs`, `crates/cli/src/midi.rs`, `crates/cli/src/kit_`, `crates/cli/src/edit_places.rs`, `crates/cli/src/comments.rs`, `crates/cli/src/hist.rs`, `crates/cli/src/kept.rs`, `crates/cli/src/dawproject.rs`
- **Listening and measuring**: Render, hear, measure loudness, spectrum, phase, compare mixes, taste profiles. `crates/cli/src/ops_hear`, `crates/cli/src/ops_ear`, `crates/cli/src/ops_measure`, `crates/cli/src/ops_spectrum`, `crates/cli/src/ops_phase`, `crates/cli/src/ops_freq`, `crates/cli/src/ops_compare`, `crates/cli/src/ops_taste`, `crates/cli/src/ops_render`, `crates/cli/src/ops_audio`, `crates/cli/src/ops_music`, `crates/cli/src/spectrum.rs`, `crates/cli/src/taste`, `crates/cli/src/render.rs`, `crates/cli/src/readbounce.rs`, `crates/cli/src/process.rs`, `crates/cli/src/vibe.rs`, `crates/cli/src/hits.rs`
- **Loops, patterns, library**: Loops, patterns and kits from your library and Freesound, generated parts. `crates/cli/src/ops_loop`, `crates/cli/src/loops.rs`, `crates/cli/src/patterns`, `crates/cli/src/library.rs`, `crates/cli/src/freesound.rs`, `crates/cli/src/gen.rs`, `crates/cli/src/omni.rs`, `crates/cli/src/score_file.rs`
- **Picture and cut lists**: Cut lists, frames, video and conform from the command line. `crates/cli/src/ops_video`, `crates/cli/src/ops_picture`, `crates/cli/src/ops_conform`, `crates/cli/src/cut_list.rs`, `crates/cli/src/frames.rs`

## Online

services/ (Rust, on Railway): the api and media jobs; edge/ (Cloudflare): the only door to R2 and link previews; db/ migrations.

- **api**: services/api: projects, docs over plain calls, blobs, reviews, albums, links, presets, waitlist; runs the migrations at start. `services/api/`, `services/`
- **Shared service code**: Sign-in, comment rules, packed history, the store, tokens. `services/common/`
- **Media jobs**: Upload checks, peaks, Opus proxies, daily storage cleanup. `services/media-jobs/`
- **Media edge**: Cloudflare Worker: the only door to R2, token-checked downloads and uploads. `edge/media/`, `edge/`
- **Link previews**: Cloudflare Pages Functions: preview tags for pasted /p/ and /r/ links. `edge/pages/`
- **Database schema**: db/migrations: Postgres schema daw, and seeds. `db/`
- **Deploy**: Staging setup and Railway service configs. `deploy/`

## Pages in a browser

web/: listen, review, album and waitlist pages (React, React Aria, Tailwind 4), and the shared model they read.

- **Listen page**: A project link: the mix stream, comments, versions (Loro over api calls). `web/src/listen/`, `web/src/media/`, `web/arrange.html`
- **Review and album**: Review links for a mix or a whole album, on a phone too. `web/src/review/`, `web/review.html`
- **Shared model**: model.ts (the shared document), collab.ts (comments), voice notes, tempo and timecode. `web/src/arrange/`
- **Page kit and pages**: The pages’ kit on React Aria, sign-in, home, waitlist, connect, the share dialog. `web/src/ui/`, `web/src/home/`, `web/src/waitlist/`, `web/src/connect/`, `web/src/`, `web/`
- **Feedback trace**: What a feedback report carries: commands, senses, the trace. `web/src/trace/`

## Checks and tooling

Rust and C++ tests, scenario scripts, the component lab, browser e2e, CI workflows, nightly runs.

- **Scenarios**: Scripts a test or an agent runs in the editor: open, do, drag, click, key, expect. `crates/app/scenarios/`
- **Rust tests**: Each crate’s tests: the app in GPUI’s test window, core, project, cli, sync. `crates/app/tests/`, `crates/editor_core/tests/`, `crates/project/tests/`, `crates/cli/tests/`, `crates/sync/tests/`, `crates/snapshot/tests/`, `crates/applink/tests/`, `crates/video/tests/`, `crates/engine/tests/`, `crates/app/src/app/click_tests.rs`, `crates/app/src/app/canrun_tests.rs`, `crates/app/src/app/hit_tests.rs`, `crates/app/src/view_tests.rs`
- **Engine tests**: C++ tests and e2e for the engine, plug-in hosts and the bridge. `native/tests/`
- **Component lab**: The app’s parts one by one, themes and their states, for review. `crates/app/src/lab/`, `crates/app/src/app/lab_parts.rs`
- **Browser e2e**: web/scripts: share, review, album, update e2e, perf and local-tests.sh. `web/scripts/`
- **CI and nightly**: GitHub workflows, the optimize check, the Mac runner, nightly runs, xtask, workspace config. `.github/`, `tooling/`, `Cargo.toml`, `deny.toml`, `pnpm-workspace.yaml`, `rust-toolchain.toml`
- **Fixtures and fuzz**: Projects the tests open (format, parity), the cargo-fuzz targets the nightly runs. `crates/fixtures/`, `fuzz/`
- **Lab pages**: Pages kept for the lab (themes demo). `lab-pages/`

## Docs

The user guide (togeda.app/docs), developer docs, specs, other DAWs’ manuals, CLAUDE.md and the skills.

- **User guide**: docs/guide, published at togeda.app/docs by docs/site. `docs/guide/`, `docs/site/`
- **Developer docs**: Setup, architecture, the native app, bridge, design system, deploy. `docs/dev/`, `README.md`
- **Specs**: Requirement IDs (CD-54, ENG-87…) the code comments point to. `docs/specs/`
- **CLAUDE.md and skills**: Leo’s rules and decisions, and the skills agents use (persona, break-it, design-judge…). `CLAUDE.md`, `.claude/`

## Where tests and benches are

- Rust: unit tests sit beside the code (`#[cfg(test)]`, `*_tests.rs`), a crate's own runs in `crates/<crate>/tests/`;
  `cargo test -p <package>` (package names in [native.md](native.md)). The app's need `--features shots` for scenario
  checks.
- The app's workflows: `crates/app/scenarios/*.test`, run with `crates/app/scenarios/run.sh [file…]`
  (`shots --test`, steps by name: [native.md](native.md) "Steps by name"); the monkey: `shots --monkey` ([native.md](native.md) "The monkey").
- The engine and plug-in host (C++): `native/tests/`, through ctest labels `engine`, `bridge`, `nightly` in a native
  build ([bridge.md](bridge.md)).
- Services and pages: `cargo test` in `services/` (its own workspace), `web/scripts/*-test.mjs` from `web/scripts/local-tests.sh`.
- Benches and what they time: `crates/project/src/bin/bench.rs` (opening, saving and editing a project, long
  histories, the agents' walk, memory growth with `--leak`: Project file, Project edits, Agents),
  `crates/editor_core/src/bin/io_bench.rs` (AAF and DAWproject: Import and export), `crates/snapshot/examples/bench.rs` (Engine snapshot),
  `native/tests/engine/*_bench.cpp` (Real-time player, Media), `native/tests/native-edit-bench.cpp` and
  `native-load-bench.cpp` (Bridge and native engine), `native/tests/bridge-bench.mjs` (Chains and devices),
  `native/tools/picture-bench.sh` (Cut render), `crates/app/macos/launch-bench.sh` (Window and tabs; the nightly runs it on Togeda Edge), `crates/app/macos/present-bench.mjs` (the real window's frames on a screen, by hand), and `shots
  --bench` / `frame` steps (Painting, Session View, Piano roll, Browser, Chat, Device chain with `mkproject --cards`, Timeline drags with `timed:`, motions with `run:`; `frame.allocs` counts a frame's allocations). The nightly records them through
  `web/scripts/perf-native.mjs`, `perf-engine.mjs` and `perf-cli.mjs` (`togeda`) into perf.json; where a new one goes
  is in [nightly.md](nightly.md).
