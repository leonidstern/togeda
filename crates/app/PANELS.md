# GPUI panels and the kit

The panels around the timeline in the native editor, ported from the web editor's `web/src/arrange/ui/`. The
timeline, editing, transport and the root view belong to the timeline work; the mixer and Session View to the mixer
work. This folder's parts:

| Module | What it is | Web source |
| --- | --- | --- |
| `src/kit/` | Togeda's own controls: `theme` (theme.css tokens), `Push`, `Tool`, `Seg`, `Select`, `Checkbox`, `ListRow`, `GroupRow`, `Menu`, `TextField` (IME, selection, copy and paste), `sheet` | `web/src/ui/kit.tsx`, `theme.css` |
| `src/panels/state.rs` | `Doc` (the open project: its `EditDoc`, `Song`, selected track, hidden tracks, last step's name) and `Library` (Mac projects, the app's plug-ins and Places) | `arrange/ui/ctx.ts` |
| `src/panels/browser.rs` | Browser: search, sections (Projects, Project Audio, Tracks, Sections, Plug-ins, Places), list | `Browser.tsx` |
| `src/panels/side.rs` | Comments (Chat · Notes) and History (Versions · Undo) | `Collab.tsx`, History |
| `src/panels/devices.rs` | The selected track's device chain (read only for now) | `TrackView.tsx` |
| `src/panels/tabs.rs` | Project tab row | `web/src/tabBar.ts` |
| `src/panels/export.rs` | Export sheet (Stems, Mix, DAWproject, AAF) | `ExportDialog.tsx` |
| `src/panels/settings.rs`, `timecode.rs` | Project Settings (Start Timecode, Frame Rate) | `ProjectSettings.tsx`, `timecode.ts` |

Ownership in `kit/`: `knob.rs`, `meter.rs` and `toggle.rs` (M/S boxes) are the mixer work's; the rest is this one's.
Add a module with one appended line in `kit/mod.rs`.

Rules every panel keeps (Leo): docs/dev/design-system.md. In short: 1 px and 2 px corners, Regular and Medium
weights only, full-text labels (nothing only on hover, long names wrap), no native controls, blue only for on and
selected, US spelling. Numbers come from `kit::theme` (colors, `T_*`, `H_*`, `W_*`, `R1`/`R2`, shadows) and spacing
from `theme::sp(steps)`; raw `px(…)` only inside `kit/`. `node .github/ds-check.mjs` checks it.

## The shared doc

The window (`src/app/`, started by `src/main.rs`) owns one `Entity<Doc>`; the timeline and every panel read and write the same one, so there
is one undo history and one selected track. `Doc` holds the timeline's `EditDoc` (`doc.edit`: the `Editor`, the file it
saves to, versions) and the `Song` read after the last change (`doc.song`).

- Write: `doc.update(cx, |d, cx| d.write("Step Name", cx, |editor| ...))` for an `Editor` write, or
  `d.with_edit(cx, |edit_doc| edit_doc.move_clips(...))` for an `EditDoc` edit (set `d.last_step` first for the status
  line). Undo and Redo: `d.undo(cx)`, `d.redo(cx)`. Each ends in `DocEvent::Changed` when something changed.
- React: `cx.subscribe(&doc, |this, _, ev: &DocEvent, cx| ...)`. On `Changed` the timeline (`Timeline::refresh`)
  redraws at once and leaves the save and the engine's snapshot to another thread (`run_behind`: the newest of each
  only; `EditDoc::save_job`, and `flush` before the window closes); nobody else needs to save or resend. Panels that
  only draw use `cx.observe(&doc, ...)`.
- The shell keeps the browser, Chat and device chain as cached views (`kept()` in src/app/shell.rs): they are drawn again only
  when they or something they read notifies, so a panel must `cx.observe` every entity it draws from.
- Selected clips are `doc.selected_clips` (`edit::Selection`: the ids in order plus a shared set); the timeline writes
  it, `DocEvent::ClipsSelected` says it changed.
- Keys and menus come from one table, `src/commands.rs`: a new command is one `actions!` name, one row there and one
  `.on_action` in its view. Don't match command keys in `on_key_down`; text fields keep every key.
- Kit controls carry VoiceOver roles, labels and values; a control built outside the kit needs `.id()`, `.role()` and
  `.aria_label()` itself. View tests that click and type with no screen are in `src/view_tests.rs`.
- `DocEvent::Selected(track)` when the selected track changes (a clip click selects its track),
  `DocEvent::Show { tick }` when a panel asks the timeline to show a place.

## Mounting

`Shell` in `src/app/shell.rs` lays out a real project: the browser (280 px) on the left, the timeline with the device chain
under it in the middle, Comments and History (300 px; Chat, Notes, Versions, Undo in one row) on the right. A made-up
project (`synthetic:`, `--bench`) shows the timeline alone. The timeline paints into whatever box it gets and reads
its canvas's place for the mouse (`Timeline::area`), so panels can move around it. Each panel is built from the doc:
`BrowserPanel::new(doc, lib, cx)`, `SidePanel::new(doc, Kind::Comments, cx)`, `DevicePanel::new(doc, cx)`,
`TabRow::new(tabs)`, `ExportSheet::new(doc, has_loop, has_selection, can_video, cx)`, `SettingsSheet::new(doc, can_edit, cx)`.
Call `kit::init(cx)` once at start (text field keys). Panels answer with events the root handles:
`DocEvent::Show { tick }`, `BrowserEvent` (open a project, add a file or plug-in, open a Place), `TabEvent` (select,
close, new), `ExportEvent::Run(opts)` (ask the app to render) and `SettingsEvent::Close`. Not wired in the window yet:
`BrowserEvent`, the tab row (one project per window for now), the Export and Settings sheets (no menu to open them).

## Trying it

`cargo run --bin gpui-timeline -- <project folder> [--no-app]` opens the real window with the panels.
`cargo run --bin panels` opens every panel around a stand-in for the timeline on a made-up project (the plug-ins,
Places, versions and the device chain's plug-ins are made up there; comments, files, sections and undo are real
writes). `--section Projects|"Project Audio"|Tracks|Sections|Plug-ins|Places`, `--side chat|notes|versions|undo`,
`--sheet export|settings`, `--seconds N` to quit. On Linux it needs `libxkbcommon-dev`; screenshots in `shots/` were
taken under Xvfb with `import -window root`.

## Not yet

Recordings, My Library and Collections in the browser; drags from the browser onto the timeline; the preview bar;
voice notes, Ask Agent and agent edits in Chat; pins' cards on the timeline; plug-in cards' parameters, bypass and
reorder (with the mixer's insert edits); Video and To Share in Export; the export's progress; the Togeda guide's
screenshots move to these panels when the Mac window switches to GPUI.
