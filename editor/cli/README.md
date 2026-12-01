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
`section <bar> <name>` and `section list`, `comments [--all] [--for]`, `diff [--runs | --since | --comment]`, `history
[--all]`, `version`, `versions`. Also `color <project> <track> <0-11>`, which only this CLI has.

Global flags as in the Node CLI: `--json` (`{ok, command, result, changes}`, errors `{ok: false, command, error, code}`
with exit codes 2 usage, 3 not_found, 4 locked, 5 busy, 1 failed), `--dry-run`, `--agent <name>` (or `TOGEDA_AGENT`),
`TOGEDA_THREAD`.

Writes behave as in `togeda.ts`:

- every commit is named `<agent>: <what>` (the command line as typed), with its time, so History, `diff --runs` and
  Revert Last Agent Edit read it;
- a run lock (`<file>.run.lock`) from open to save and a write lock (`<file>.lock`, O_EXCL, 60 s stale) around the
  save; a file that changed since it was read (another agent) is merged in before writing, so concurrent runs keep
  all their edits;
- before each save the file goes to `Backups/Agents/<name> <stamp> before <agent> <what>.togeda` (newest 20) and, at
  most every 5 minutes, to `Backups/` (newest 10); the new file is written beside it and moved in one step;
- "nothing changed (a protected track, or the same value)" when a write changed nothing.

## Parity

`parity/run.mjs` makes a fixture with the Node CLI (tracks, audio clips, a tempo map with ramps and a 3/4 bar,
sections, a MIDI clip, comments with replies and choices, a version), copies it twice, runs one script of about 140 steps
through the Node CLI on one copy and this CLI on the other, and checks per step: exit code, stdout, stderr (or the
`--json` envelope) with ids, paths and times normalized; after each write the project as `json` gives it, read by
both readers from both files (so the Node reader reads this CLI's files and the other way round); `diff --runs 1`
(same changes, same named commit); the Loro documents themselves through the hidden `__dump` command (ids masked, siblings sorted, empty containers dropped), so the two CLIs must write the same document, not just the same `json`; the backup count; no lock files left. It prints a table per command and exits 1
on any failure. Steps marked as known gaps (below) are listed, not counted.

## Not yet ported

Needs the plug-in host or a render (out of scope here): `bounce`, `fx`, `process`, `warm`, `listen`, `music`,
`compare`, `match`, `ab`, `analyze`, `spectrum`, `masking`, `level`, `brief`, `strip`, `quantize-audio`, `loop`,
`kit`, `consolidate`, `commit`, `export`, `heal`, `cut`, `normalize`, `reverse`, `hits`, `picture`, `similar`,
`sounds`, `taste`, `library`, `patterns`, `plugins`, `conform`.

Model work only, next in line: `fade`, `cc`, `scale`, `transform`, `bars`,
`grid`, `harmony`, `copy-bars`, `midi-import`, `midi-export`, `groove`, `match-groove`, `role`, `alias`, `scene` (make, fill, commit),
`score`, `plan`, `words`, `check`, `vary`, `pattern`, `tidy`, `time`, `offer`, `selection`, `show`, `watch`, `tui`, `serve`, `batch` (needs `run()` to hold several ops on one open project), `guide`,
`agent-brief`, `schema`, `alt`, `fold`.

Inside the ported commands:

- the window: when Togeda has the project open, `togeda.ts` asks it to write first (`.togeda-inbox/*.flush`) and hands
  it the edit; here `save` refuses with a message instead of writing under it (TODO in `src/project.rs`;
  `TOGEDA_NO_WINDOW=1` writes anyway);
- `new --from <project>` (template), the look-alike name check and `--force`, the song-folders check;
- `split` with several bars, `--from/--to`, `--hits`, `--every`; `section ... duplicate|delete|move|copy`;
  `comments --csv|--mid|--frames`; `auto ... <t>=<v>!` holds; `import` of anything but WAV (needs `togeda-render`);
- `--alt`, `--icon`, project links (`togeda://project/...`), the Plan row's locked bars check, the guard for runs asked
  from a comment, `--agent` icons;
- `info --json` plug-ins: the patch name (`preset`) read from a plug-in's saved state and `settings` of inline state;
  a comment's picture spot (frame, timecode); `trim` reads audio lengths from WAV headers only;
- `diff --since` takes UTC times;
- `midi --loop`: Node leaves one unnamed commit inside the run, this CLI makes one named commit (the harness drops unnamed `(edit)` lines from `history --all`);
- not ported yet: `fade`, `scene`, `batch`, `split` with several bars or `--every`, `section` duplicate|delete|move|copy, `comments --csv`.
