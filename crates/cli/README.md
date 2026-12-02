# togeda (Rust CLI)

The headless `togeda` command line on the project crate (`../project`, `togeda_project::edit::Editor`), the first
slice of the CLI port in the GPUI migration plan. It opens a project folder or `.togeda`, edits it and saves it the way
`web/scripts/headless/togeda.ts` does, with the same words, flags and `--json` shapes. No Node, no Wasm: `info` on the
100-track, 5,000-clip fixture is about 90 ms against about 600 ms for the Node CLI (without its serve).

    cargo build --release          # target/release/togeda
    cargo test --release
    node parity/run.mjs            # the Node CLI against this one (needs `pnpm install` at the repo root)

## What works

`help [<command>]`, `new <folder> [--name]`, `info`, `json`, `import` (WAV files: this is clip add), `track [--after]`,
`rename` (track, `#clip`, `--project`), `delete` (track or clips), `mix` (track and Main: volume, pan, mute), `move`,
`copy`, `split --at <bar>`, `trim --start --end --slip`, `tempo` (set, steps, ramps, `--sig`, `--clear`, list),
`section <bar> <name>`, `section list` and `section <name|n> duplicate|delete|move|copy [--to ...]`, `comments [--all] [--for] [--csv|--mid <file>|--frames <dir>]`, `fade` (shapes, `--xf`), `scene` (list, from-sections, add, rename, delete, slots, `--to-arrangement`), `batch` (many lines, one open and one save), `split` (`--at` lists, `--every`, `--hits`, `--from/--to`), `auto` holds (`5=-6!`), `new --from <project>` (template), `diff [--runs | --since | --comment]`, `history
[--all]`, `version`, `versions`. `alt` (list, new, rename; `--alt "<name>"` on any command), `fold [--dry]`, project links (`togeda://project/<id>/<name>` or the studio address wherever a project goes: found through the app's song-folders.json, else by the id in each project folder; `TOGEDA_SONGS`, `DAW_BRIDGE_SONGS`, `DAW_BRIDGE_DATA`), `new`'s look-alike check with `--force` and the app's song-folders check (`TOGEDA_APP_DATA`), and `--icon` / `TOGEDA_AGENT_ICON`; their file-level code is `togeda_project::alt` and `::link`. Also `color <project> <track> <0-11>`, which only this CLI has.

Project commands (`src/ops_project.rs`): `selection` and `show` ask the open Togeda window through its inbox
(`.togeda-inbox/`, the `.togeda-window` heartbeat; every command first asks the window to write the song when it has
unsaved edits, as `togeda.ts` `freshen` does); `schema plan|error|video`, `guide [<section> | --sections]` (the repo's
togeda skill, built in) and `agent-brief [--full]`. Every write command and every line of `batch` is refused with the
`locked` error (exit 4, nothing saved) when its changes reach bars locked from Claude in the Plan row (meta
`scorePlan`.locks; `crates/project/src/locks.rs`). `schema` and `agent-brief` read the Node CLI's own text from
`src/data/` (its `schema`, `help` and brief heads); `cargo test` checks that every line of this CLI's help is one of
the Node help's. Refresh those files when the Node CLI's help or a schema changes.

Global flags as in the Node CLI: `--json` (`{ok, command, result, changes}`, errors `{ok: false, command, error, code}`
with exit codes 2 usage, 3 not_found, 4 locked, 5 busy, 1 failed), `--dry-run`, `--agent <name>` (or `TOGEDA_AGENT`),
`TOGEDA_THREAD`.

Writes behave as in `togeda.ts`:

- while Togeda has the project open (fresh `.togeda-window` heartbeat taking asks) `save` hands the edit to the window instead of writing
  the file: the new file's bytes go to `.togeda-inbox/<id>.togeda` (`togeda_project::inbox`), the run waits up to 60 s for
  `<id>.done` ("ok" means the window brought the edits in and wrote the file; anything else, or no answer, is an error and
  nothing was saved); `TOGEDA_NO_WINDOW=1` writes the file anyway;
- every commit is named `<agent>: <what>` (the command line as typed), with its time, so History, `diff --runs` and
  Revert Last Agent Edit read it;
- a run lock (`<file>.run.lock`) from open to save and a write lock (`<file>.lock`, O_EXCL, 60 s stale) around the
  save; a file that changed since it was read (another agent) is merged in before writing, so concurrent runs keep
  all their edits;
- before each save the file goes to `Backups/Agents/<name> <stamp> before <agent> <what>.togeda` (newest 20) and, at
  most every 5 minutes, to `Backups/` (newest 10); the new file is written beside it and moved in one step;
- "nothing changed (a protected track, or the same value)" when a write changed nothing.

## Mac ports

- `split --hits [--sensitivity] [--lead] [--add] [--remove]` (src/hits.rs): the hits come from `togeda-render onsets`
  (`TOGEDA_RENDER`, else beside `togeda`, else the repo's build-bridge/ or build/), each attack's level from the file's
  first 10 ms after it (48 kHz WAVs read here, anything else through `togeda-render decode`), then the same `cuts`,
  `editHits` and 2 ms `PRE_HIT` as the window. Not kept in ~/.togeda/cache/analysis as the Node CLI keeps its reads.
- `comments --frames <dir>` (src/frames.rs, macOS): each pinned frame from AVFoundation (crates/video `AvSource`),
  scaled to at most 1280 px, the pin drawn in Rust (`togeda_video::pin`, the marks togeda-picture `--pin` draws) and
  written as a JPEG by ImageIO. `comments` also lists each pin's `spot` (frame, videoSeconds, timecode, x, y, w, h,
  box) and names its timecode in `piece`; on a cut list's picture the layers and shot under a pin come as `under` (as `video spot` says them). Rotated phone
  video comes out unrotated (the source ignores `preferredTransform`).
- tests/mac_ports.rs: `split --hits` with a stand-in togeda-render (`TOGEDA_RENDER_REAL=<path>` also runs a real one),
  `comments --frames` on a movie ffmpeg makes (macOS with ffmpeg; skipped otherwise).

## Commands that hear (src/ops_ear.rs)

- `match-groove <project> <reference audio> [--at <bar>]` and `match-groove <project> --like <profile> [--keep]`:
  the reference is read by `togeda-render music <file>` (same lookup as `split --hits`), then `matchReference` (drums
  and bass against the reference's groove and bassline, step chances, timing against its template, the bars most
  different) runs in Rust. `--like` reads the taste folder's profile (`TOGEDA_TASTE_DIR`, else ~/.togeda/taste), a
  played link's kept numbers (sha1 of its `played:` key) or `music` of a file; `--keep` saves the groove template
  into the project (meta `grooves`, newest 32). Nothing is kept in ~/.togeda/cache/analysis.
- `words <project>`: the examples, the sections' vibe words and the taste folder's words.json are read here; a new example or a
  section whose vibe word has examples bounces the project dry, runs `togeda-render ear` on its bars and measures the
  regions (`ops_taste::hear_project`, `taste_profile::region_features`), as Node does.
- Tests: parity steps `match-groove` and `words` use `parity/fake-render.sh` (a stand-in togeda-render, since
  togeda-render needs a CMake build that fetches libraries); tests/ear.rs runs the same stand-in (or a real one
  named by `TOGEDA_RENDER_REAL`).

## Global commands that hear (src/ops_hear.rs)

- `music <audio file> [--bars] [--sections-to <project>] [--build <project>] [--groove-to <project> [--groove-name n]]
  [--drums-to <project> [--bars n] [--at bar]]`: the reference is read by `togeda-render music` (the Node CLI keeps
  that read in ~/.togeda/cache/analysis, this one doesn't), then the grooves, fills, energy map, motifs, the
  skeleton and the drums are made here, the same words and `--json`. `--drums-to` finds the nearest drummer loop
  (`patterns::nearest_loop`) and runs `pattern` or `score --file` as Node does.
- `patterns [words] [--kind --fill --bpm --source --all --max --json]`, `patterns sources`, `patterns clean <source>`.
  `patterns fill <groove-midi|e-gmd|lean>`, `patterns fetch` (Groove MIDI; `--expanded` gives E-GMD) and `patterns repeats` download
  with the system `curl` and `unzip` (src/patterns_fetch.rs), same files as Node.
- `similar <audio file> [--in <folder>]… [--by timbre|rhythm|harmony] [--max n] [--json]`: fingerprints from
  `togeda-render features` (cached in ~/.togeda/similar/features-5.json, shared with the Node CLI), ranked as
  similar.ts does. A project as the reference is bounced dry first, as Node does.
- `sounds <words…> [--in dir] [--bpm n] [--key Am] [--min s] [--max s] [--limit n] [--tempo] [--like <file> [--by …]]`:
  names read for tempo and key, lengths from the WAV header or `togeda-render probe`, `--tempo` by `music` and `beats`.
  The list is sorted by name length first (so `--limit` keeps the shortest names), then with an ICU-like name order (punctuation,
  digits, letters), close to but not the same as JavaScript's `localeCompare`. `--import <project>` imports, then Warps at the loop's tempo and in the project's key.

## Audio cutting (src/ops_audio.rs)

`hits`, `strip` and `quantize-audio` read each clip's samples here (48 kHz WAVs; anything else through `togeda-render decode`) and the hits from `togeda-render onsets` (same lookup as `split --hits`), then cut with the project crate's `cutting`, `strip` and `quantize` (slices, or warp markers with `--warp`). Parity steps use `TOGEDA_PARITY_RENDER` (default `parity/fake-render.sh`, which now also answers `onsets` with fixed hits) and a `gap.wav` the fixture imports for Strip Silence.

## Parity

`parity/run.mjs` makes a fixture with the Node CLI (tracks, audio clips, a tempo map with ramps and a 3/4 bar,
sections, a MIDI clip, comments with replies and choices, a version), copies it twice, runs one script of about 375 steps
through the Node CLI on one copy and this CLI on the other, and checks per step: exit code, stdout, stderr (or the
`--json` envelope) with ids, paths and times normalized; after each write the project as `json` gives it, read by
both readers from both files (so the Node reader reads this CLI's files and the other way round); `diff --runs 1`
(same changes, same named commit); the Loro documents themselves through the hidden `__dump` command (ids masked, siblings sorted, empty containers dropped), so the two CLIs must write the same document, not just the same `json`; the backup count; no lock files left. It prints a table per command and exits 1
on any failure. Steps marked as known gaps (below) are listed, not counted.

Here the native tools are stand-ins (`parity/fake-render.sh`): steps reach togeda-render, togeda-picture and the
plug-in host only through `RENDER`, `PICTURE` and `HOST` in run.mjs. The manual workflow **CLI parity on a Mac**
(`.github/workflows/cli-parity-mac.yml`, on the Mac Studio runner) builds the real tools and runs the same steps with
`TOGEDA_PARITY_RENDER`, `TOGEDA_PARITY_PICTURE` and `TOGEDA_PARITY_HOST` set to them.

## Picture and video

- `picture` (src/ops_picture.rs): code pictures (.svg, .html, .cut: numbers read from the text, kept in `pictureCode`)
  and video files (the info comes from `togeda-picture <video>`, `--frames`, `--to`, `--attach`, `--markers`).
  `video` (src/ops_video.rs, src/cut_list.rs: cutList.ts and codeInfo.ts): every subcommand of cut.ts. Drawing and
  measuring go to `togeda-picture` (`TOGEDA_PICTURE`, else build-bridge/, build/): a Mac tool, so parity runs against
  `parity/fake-picture.sh`, whose "videos" are small JSON files. Known gap: V8's wording of a `JSON.parse` error
  (an invalid .cut file says serde's words here).
- `conform` (src/ops_conform.rs: conform.ts compareCuts and applyConform, togeda.ts conformTo): the two cuts' fingerprints
  come from `togeda-picture --prints` (the stand-in writes them from each fake video's `bright` list); the moves go through
  `Editor::copy_song_range`, `delete_time`, `insert_time`, `place_comments` and `set_marker`.

## Not yet ported

Still Node only: the parts listed under each command below (kit pads in `offer`, `new --from` with plug-ins on a template's
tracks, serve keeping warmed chains loaded, and `fx patch --like --audition`). `bounce --app` is ported but only runs with the Mac app.

Render commands ported (they run `togeda-render` as a subprocess, `TOGEDA_RENDER` names it): `bounce`, `heal`, `cut`,
`normalize`, `reverse`, `consolidate`, `export --m4a`. The snapshot handed to the tool is built by `togeda-snapshot` from the
full reader and matches the Node CLI byte for byte (parity compares it through a fake render tool). A chain with plug-ins
that play is printed through the plug-in host (src/print.rs: routing levels side by side, the print cache at
`Bounced Files/.render/print-cache` keyed like Node's), so `bounce`, `consolidate` and `commit` work with plug-ins; parity runs
them against a stand-in host (parity/fake-host.mjs). Printing with the Togeda app (`bounce --app`) isn't ported. `export --dawproject` is ported (dawproject.rs; the 10 ** (db / 20) gains use V8's own pow, `togeda_snapshot::pow::js_pow`, bit for bit; plug-in settings files are not covered by parity here, as the fixture has no plug-ins). `conform` (the picture tool) is not ported.

them against a stand-in host (parity/fake-host.mjs). `bounce --app` drives the Togeda app through web/scripts/agent/togeda-agent.mjs (node, as Node does); parity covers its refusals (no app here), not a real export. `export --dawproject` and `conform` (the picture tool) are not ported.

`loop` is ported, `--in <folder> --save <folder>` (the loop library of WAVs) too. `spectrum`, `level`, `masking`, `ab`,
`analyze` (plain, `--vs` and `--at`, the last through the plug-in host: parity against the stand-in host), `compare` and `match` are ported (`ops_measure.rs`, `ops_freq.rs`, `ops_compare.rs`,
`spectrum.rs`); each asks togeda-render through the one function `readbounce::bounce` (the same snapshot path as `bounce`).
`compare --deep` is ported (`ops_compare_deep.rs`: sections, arrangement, groove, low end, harmony and the ear, against the first
reference). `compare --taste` is ported too (a `taste check` inside the compare). `match` is Mac only (AUNBandEQ; `--cut` needs the plug-in list,
untested here), and any of these on a project whose plug-ins play (the plug-in host prints them; `--dry` leaves them out).
`masking` ends with "guessRole is not defined" on a project with a role-less track, as the Node CLI does today (it calls a
helper that was removed); the Rust CLI says the same until Node's is fixed.

MIDI tools ported: `cc`, `scale`, `transform` (all tools, `feel` too: drummers' takes, lean or saved parts), `bars`, `grid`,
`harmony`, `copy-bars`, `midi-import`, `midi-export`, `role`, `alias` (notes are written through
`Editor::edit_notes_full`, model.ts editNotes: note ids, locks, chance, range and operators kept, every alias written).

Plans ported: `plan` (all of it), `score` (the plan, cues, `--cue-track` and `--file`: score files rendered into clips,
groups by a part's `group` or by name family at 8+ loose tracks; not `--cues picture`),
`brief`, `time`. `score --json` lists a stored map's keys in the Rust Loro binding's order, which differs from the JS
binding's (same keys and values; the harness compares them sorted). `check` without `--mix` (the brief's rules, the
score plan's chords, cues and energy, the parts, the notes together); `--mix` hears a bounce and isn't ported.
`vary` (generative/vary.ts with its seeded random numbers, the same notes for the same seed), `groove save|list|remove`
(saved parts in `$TOGEDA_PATTERNS` or ~/.togeda/patterns/saved, the same bytes; the harness compares the folders),
`pattern` (a drummer's take from groove-midi, e-gmd or lean, or a saved part, into a clip, onto the project's own drum
tracks; credits in the Notes and Credits.txt), `tidy` (`--dry`, the groups, and the kit: each one-shot printed
through the plug-in host and togeda-render, as `kit --tracks`). A score file's keys are read
in JSON.parse's order (`json::JsKeys`), not serde_json's sorted one: parts, cues and bar overrides keep the file's order.

`offer` (src/ops_offer.rs): `--list`, `--keep` and `--clear` for a clip and for a plug-in's list, and new audio options for a
clip from files or `--cut <file>@<from>-<to>` with `--no-match` (the same options, `orig` entry and document). Level matching, warped clips, mp3 (through
`togeda-render probe`/`decode`), Freesound ids (src/freesound.rs, the person's key; credits to Credits.txt) and Main's plug-ins
work. Refused with "isn't ported to the Rust CLI yet": kit pads.

clip from files or `--cut <file>@<from>-<to>`, with each option's level matched to the clip's (`loudDb`) and a warped clip's
option tempo measured (`togeda-render beats`), or `--no-match`. Refused with "isn't ported to the Rust CLI yet": Freesound
ids, a plug-in's `--patch`, kit pads and Main's plug-ins.

Plug-ins (src/ops_fx.rs, src/host.rs): `plugins [<search>]` (AU from `togeda-render au`, VST3 and CLAP from the app's scan
caches in `TOGEDA_APP_DATA`) and `fx` with list, `add` (by name or id, `--at`, instruments only on MIDI tracks), `rack`,
`macro` (list, name, map/unmap with `--min/--max`, value), `remove`, `bypass`, `move`, `param`, `show`, `presets` and
`preset`. What asks the plug-in host (`daw-bridge-headless`: `TOGEDA_PLUGIN_HOST`, else beside this program or in
build-bridge/ or build/) speaks Node's loopback WebSocket protocol from `host.rs` (a std-only client, zero mask, pairing,
chain/params/set/state/presets/loadPreset, the one-Omnisphere-at-a-time turn of hostQueue.ts): learning a new plug-in's
parameter names, `param` in the plug-in's units (-16dB, 4:1, a word), `show` with the plug-in's own text and its
`~/.togeda/cache/fx-texts` cache, `presets`/`preset`. The live host can't run in the Linux container: those paths are
ported and their pure parts unit-tested (frames, base64, unit parsing, preset names), the parity steps that need it run
only with `TOGEDA_PARITY_HOST`. Not ported (refused with "isn't ported to the Rust CLI yet"): `fx map|tweak` (they measure every control through the
host), a drum kit slot's settings (`togeda-audio:` sounds put in), `warm`, `process`,
(the kit prints go through the same host, tested against the stand-in).
`offer` for a plug-in: `--now`, `--state <file>`, `--preset <name>` (through the host), `--patch <name>` (a Spectrasonics library file, on a copy of the project) and
`--keep`; not kit pads.

Libraries (src/library.rs, src/omni.rs): `library` with map (host presets only with the host, then the readers for
Spectrasonics and FabFilter files; Arturia's SQLite index isn't read), search, find, filters, sounds, fx-sounds, export,
import, forget and `freesound --key`, and `fx … patch|fxrack|effect|omni` (Spectrasonics library files read from their
`.db` tables, put into the plug-in's saved state with `plutil`, large states by hash through `set_fx_state_hash`), and
`fx preset` against a mapped library. Not ported: `library fx-vibes|sound-map|map-all|omni-units` (they play every sound
through the host and measure it; they say "togeda library map <plug-in> first" as Node does, else refuse), Freesound
search, `patch --like --audition`. Parity: library steps run against made-up `.db` files under a fixture HOME; the steps that load a
patch into a live plug-in run with `TOGEDA_PARITY_HOST`.

only with `TOGEDA_PARITY_HOST`. Not ported (refused with "isn't ported to the Rust CLI yet"): `fx patch|fxrack|effect|omni|map|tweak`
(Omnisphere's library files and parameter map), a drum kit slot's settings (`togeda-audio:` sounds put in)
(a kit's own state is written by `kit`, which is ported).
`process` (src/process.rs: Render with Plug-in, the print cache keyed like Node's, a 32-bit float WAV with a bext chunk) and `warm` are ported;
parity runs them against the stand-in host, with `parity/freeze-date.cjs` and `TOGEDA_PARITY_NOW` fixing the WAV's time stamp on both sides.
`offer` for a plug-in: `--now`, `--state <file>`, `--preset <name>` (through the host) and `--keep`; not `--patch`, kit pads, Freesound.

`watch` (src/live.rs): `watch <project> [--once] [--timeout s] [--json]` (the file's changes with who made them) and `--window`
(the window's .togeda-events.jsonl, one line per event, local times). `serve` (src/serve.rs): the same local server as
the Node one, with its guardrails kept exactly (a 0600 note with the key, X-Togeda-Key, 403 for an Origin or Referer or
another Host, 503 while stopping, `x-togeda-exit` on a 400, one command at a time, `--auto --idle <min>` ends by itself when
idle, rebuilt or replaced). Every other command first hands itself to a live serve of this same binary (path and time in
`~/.togeda/serve-<hash>.json`, same settings: `TOGEDA_*`/`DAW_*` except the passed ones) and, finding none, starts one in the
background (`TOGEDA_AUTOSERVE=0` and `TOGEDA_NO_SERVE=1` stop that), as client.mjs does for Node. Not ported of serve:
projects kept open between requests (a Rust open is a few ms, so each request opens its project). `serve` and `tui` refuse a run with TOGEDA_GUARD set (see the guard below). Tests: tests/serve_watch.rs

chains (needs `warm`). `serve` and `tui` refuse a run with TOGEDA_GUARD set. Tests: tests/serve_watch.rs

background (`TOGEDA_AUTOSERVE=0` and `TOGEDA_NO_SERVE=1` stop that), as client.mjs does for Node. Projects stay open
between requests as in Node (src/kept.rs: a project's single-project commands reuse the opened documents while its file's
time and size are as the last command left them; a failed run, `--dry-run` or unsaved edits drop it; at most 8). Not ported of
serve: chains kept loaded between bounces (an idle serve does warm a project it saw into the print cache, `TOGEDA_NO_WARM=1` leaves it out; prints take turns in one process). `serve` and `tui` refuse a run with TOGEDA_GUARD set. Tests: tests/serve_watch.rs
starts the Node CLI beside the Rust one (TOGEDA_NODE names its togeda.mjs) and compares watch's lines and serve's answers.

`tui` (src/tui.rs): all five views (Arrangement, Mix, Comments, Notes through `grid`, Plug-ins through `plugins` and `fx`),
help, play and pause (Space bounces the mix through `bounce`, then plays it from the first bar in view with afplay, as Node
does; ←→ jump 4 bars, s stops), mute/fader/pan keys, comment/reply/ask Claude, Keep/Revert (`taste decide`, src/ops_taste.rs), the purple tint on the bars an open agent edit changed (src/edit_places.rs, agentEdits.ts
`editPlaces`), redraw when the file changes; plain ANSI over libc termios (no UI library, so deny.toml and
`cargo xtask licenses` are untouched). tests/tui_pty.rs runs it and the Node one in a pseudo-terminal and compares the last
frame byte for byte, for each view, plug-in parameters (a slot written into the file, there being no plug-in host), play (the
parity run's stand-in render tool and an afplay that waits), Keep/Revert and the tint. `b` (bounce and measure) calls
`analyze`.

`listen` and `taste` (src/ops_taste.rs, ops_taste_cmd.rs, taste.rs, taste_profile.rs): `listen <project | file> [--every n] [--stock] [--json]`
and `taste add | list | show | remove | check | decide | learn | words | rank`, the profiles, `decisions.jsonl` and `words.json` in
`TOGEDA_TASTE_DIR` (else ~/.togeda/taste), and the links' kept numbers and daily cap (`links/links.json`). A file is read by
`togeda-render music` (cached in `music-5/` by path, size and time), a project is bounced dry, read by `togeda-render ear` on its own
bar lines and by `music` for chords and swing (`hearProject`). Links are only ever played and only with `--on-request`; the
rules around playing are ported (the gate, a kept track measured again from its kept numbers, the per-site cap, the failure
lines when `TOGEDA_LISTEN_OFF` is set or togeda-listen isn't there). The vibe read (src/vibe.rs, vibe.ts: space, character, felt
tempo, layers, harmony colour, motion, story, the browser's words) is ported: `taste add` and played links store it in each song,
`taste check` says the story and vibe lines, and `fx … patch --like`, `auto --like` and `compare --taste` read it. `auto --shape`
(duck, ramp, sine, triangle, saw, square) is ported with it (`Editor::edit_auto_range` writes the written range and settles the
lane's older ones, as `editAuto` does). `fx patch --like … --audition` plays candidates through the plug-in host and is not
ported; `--like` without it and `--list` are. Not ported, each stops with a plain message:
- playing a link (togeda-listen's hidden muted player) and reading an album's or playlist's track list;
- (`taste learn` measures a decision's bars before and after it, and `taste rank <project> #clip --a … --b …` ranks takes on a MIDI
  clip: both ported; the features come from the dry bounce's ear, which needs no vibe read);

- (links are played now: togeda-listen runs as a subprocess as in Node, up to 5 players, an album's or playlist's track list through `--list`, Ctrl+C stops them; it is only tried against the stand-in `parity/fake-listen.sh`, never the real Mac tool);
- `taste learn` measuring a decision (the edit's places and the project before and after it; decisions already measured and
  the "nothing new" answer work), and `taste rank <project> #clip --a … --b …` (takes on a MIDI clip; other `.togeda` files rank);
- a project with a playing instrument in `listen` / `taste check` (printing needs the plug-in host: `bounce` says so).
Tests: parity steps `listen`, `taste` and `words` use `parity/fake-render-ear.mjs` (a made-up `ear` and, with `FAKE_EAR=1`, `music`
with an ear of 6 to 35 bars).

Next in line: `words` hearing the project (needs `bounce` and the ear analysis), `offer`'s level matching.

Inside the ported commands:

- `new --from` copies plug-ins on returns and Main (settings, bypass, state) but refuses a source with plug-ins on its tracks
  or take lanes, which it doesn't copy yet (tempo, signature, returns, tracks, groups, mixer,
  routing, sends and the automation lanes' start values do);
- `import` of mp3 and other non-WAV files goes through `togeda-render probe` (length only);
- `scene from-sections` on tracks with take lanes; `section ... duplicate|delete|move|copy` and `scene` need no
  written automation ranges (`autoWr`, made by the window), which the page settles first and this CLI refuses to guess;
- `info --json` plug-ins: the patch name (`preset`) read from a plug-in's saved state and `settings` of inline state;
  a comment's picture spot (frame, timecode); `trim` reads audio lengths from WAV headers only;
- `diff --since` takes UTC times;
- `midi --loop`: Node leaves one unnamed commit inside the run, this CLI makes one named commit (the harness drops unnamed `(edit)` lines from `history --all`);
- the Rust-only pieces added to the project crate for these (new files `edit/cut.rs`, `edit/scene2.rs`, `edit/range.rs`, `edit/template.rs`): `cut_into`, Session MIDI slots and `to_arrangement`, Insert Silence / Delete Time / Copy Section with the `dt:` counters, and the template copier.

## The guard (runs asked from a comment)

`src/guard.rs` is `web/scripts/headless/guard.ts`: with TOGEDA_GUARD (the asked project's folder) and TOGEDA_ASK (the
person's words) set, every command of the run (also each line of `batch`, and a run a serve takes over: the launcher hands
both settings on) keeps to that project. It writes only inside the folder or a project whose `togeda://project/<id>` link is
in the ask (checked on every save, `project::save`), reads only the project, the projects folder, the sound Places, ~/Music,
~/Splice and ~/.togeda, opens a web link only when the ask has it, waits for the person's tap ("Picked B: ...") before a
step Undo can't take back (library forget, taste remove, patterns clean, groove remove), searches Freesound only when the ask
names it, refuses `serve`, `tui` and `new`, and `comments` answers as quoted data. Parity: `--only guard`.
