# togeda: project-level behavior and project commands

How the `togeda` CLI must behave for every command (global rules), then for the project commands: help, new, info,
json, version, versions, history, diff, alt, fold, schema, guide, agent-brief, brief, batch, selection, show, color,
rename, delete, track, return, route, group, vca, mix-group, tidy.

Tests run with `HOME=<tmp> TOGEDA_NO_WINDOW=1 TOGEDA_AUTOSERVE=0 TOGEDA_NO_SERVE=1 TOGEDA_AGENT=you` unless a rule
says otherwise. "Write command" means an op with `write: true`. "Saved" means the project's .togeda changed on disk.
Read the code as of 2026-12-02 (crates/cli/src/main.rs, project.rs, ops_core.rs, ops_mix.rs, ops_project.rs,
ops_alt.rs, ops_music.rs; crates/project alt.rs, link.rs, inbox.rs, locks.rs).

## Global

Output and errors

- G-1: Plain output of a command goes to stdout, exit 0. A failure prints the error's words to stderr and exits with
  its code: 2 usage, 3 not_found, 4 locked, 5 busy, 1 failed.
- G-2: `--json` (anywhere in the line) answers on stdout with one line `{"ok":true,"command":<word>,"result":<r>}`.
  A write command adds `"changes":[<line>…]` (G-9). A read adds no `changes`.
- G-3: A failure under `--json` answers on stdout `{"ok":false,"command":<word>,"error":<words>,"code":<code>}` and
  exits with the code's number. `togeda schema error` describes exactly this shape.
- G-4: A panic answers "togeda: internal error" (in the envelope under `--json`, code failed), exit 1.
- G-5: Usage errors (exit 2): an unknown command (`no command "x": togeda help`), a command without its project
  (`usage: togeda <usage>`), a missing required word, a bad flag value whose message starts with `--flag:`.
- G-6: not_found (exit 3): a project, track, clip, section, comment, file or alternative the line names isn't there.
  The message lists what is there ("no track \"kick\"; tracks: 1 Audio 1, 2 Kick").
- G-7: Nothing is saved when a command fails: the .togeda is byte-identical afterwards, no backup is added.

Dry run

- G-8: `--dry-run` on a write command changes nothing on disk (no .togeda change, no backup, no new folder or file)
  and prints `would change:` and one line per change, or `would change nothing`.
- G-9: Change lines: `+ track Hat`, `- track Bass`, `~ Kick: name: "Kick" → "Kick In"`, `~ bpm: 120 → 98`. Under
  `--json --dry-run` the envelope has `changes` and `"dryRun":true`, and `result` is what the command would print.
- G-10: `--dry-run` on a read command prints `would change nothing` (as the Node CLI), not its answer.
- G-11: Every command that writes files outside the .togeda (new, alt new/rename, fold, find-audio) honors
  `--dry-run` too: it writes nothing and says what it would do. (Gap: new, alt, fold.)

Agent names and history

- G-12: Each write run is one commit named `<agent>: <command> <args>` (the project path left out, words with spaces
  quoted), shown by `history` and in the window's Undo History. `batch` names its commit `batch of N: a; b; c`.
- G-13: The agent is `--agent <name>`, else `TOGEDA_AGENT`, else `agent`. Colons and newlines in it become spaces;
  an empty or blank name is `agent`. `--agent "Claude:x"` commits as `Claude x: …`.
- G-14: `TOGEDA_THREAD=<id>` (letters, digits, `_`, `-`, up to 64) adds ` (re: comment <id>)` to the commit name;
  any other value is ignored.
- G-15: A commit name is cut to 1,250 characters (NAME_MAX 1,200 plus room for the thread suffix).
- G-16: `--icon <svg|png|jpg|webp>` (or `TOGEDA_AGENT_ICON`) stores the agent's icon in the project (meta
  `agentIcon:<agent>`) as a data URL, only when new or changed. Another extension is usage (exit 2); over 16 KB fails;
  a missing file is not_found.

Save, backups, "nothing changed"

- G-17: A write run that changes nothing fails with `nothing changed (a protected track, or the same value)`, exit 1,
  and saves nothing (no backup either).
- G-18: Before a save the old file is copied to `Backups/Agents/<stem> <stamp> before <agent> <what>.togeda`
  (label cut to 60 characters, `/\:*?"<>|` made spaces); only the newest 20 stay.
- G-19: `Backups/<stem> <stamp>.togeda` gets a copy at most once every 5 minutes; the newest 10 stay. A damaged or
  format copy (`(damaged …)`, `(before format N)`) is never pruned.
- G-20: The new file is written to `<file>.<pid>.part` and moved over the old one in one rename: a reader never sees
  half a file and no `.part` is left behind.
- G-21: A backup opened as the project (Backups/ or Backups/Agents/) reads its project's Audio Files and is written
  in place, never handed to the window.

Locks and two runs

- G-22: A write run holds `<file>.run.lock` (its pid inside) from open to save. Another write run waits for it,
  checking every 30 ms, up to 60 s, then fails busy (exit 5). (Gap: today the words give exit 1.)
- G-23: A run lock whose pid is dead, or that is older than 10 minutes, is stale: it is removed and the run goes on.
- G-24: A save also holds `<file>.lock` (shared with the window); held by another, the run fails busy (exit 5) with
  "try again".
- G-25: Four write runs started at once all succeed and all four edits are in the file afterwards.
- G-26: When the file changed on disk after this run read it (another program, the window), the save merges that
  file's edits into its own first (CRDT import): both edits survive. Plug-in settings and versions merge too.
- G-27: When the file now holds another project (different project id), the save refuses: "now holds another
  project … Nothing merged", exit 1, file untouched.

Sections locked from Claude

- G-28: A write run that changes anything in bars of a section locked from Claude (Lock from Claude, `section <s>
  lock`, or locks in the score plan) fails with code locked, exit 4: "bars 1-2 are locked from Claude … nothing
  saved". Nothing is saved.
- G-29: What counts: any clip reaching into locked bars (all its fields), automation points inside them, and the
  locks themselves (a section moved, shortened or deleted can't shrink a lock).
- G-30: Deleting a track whose clips reach into locked bars is a change in those bars and is refused. (Gap: the
  track's clips stay in the doc with `deleted` on the track, so the print doesn't change and the delete passes.)
- G-31: Writes outside locked bars go through (a new track, a clip at bar 5 when bars 1-2 are locked).
- G-32: `section <s> unlock` always fails locked (exit 4): only the person unlocks, in the window.
- G-33: Inside `batch`, each line is checked the same way; a refused line fails the whole batch, nothing saved.

Project paths and links

- G-34: `<project>` is a project folder (its `<folder name>.togeda`, else the first .togeda by name), a .togeda file,
  or a project link. A path with neither is not_found: `no project at <path> (a project folder or a .togeda file)`.
- G-35: `togeda://project/<id>/<name>` and `https://studio.togeda.app/p/<id>` (also localhost / 127.0.0.1 with a
  port) resolve to the folder the app keeps for that id: first its index `song-folders.json` in the app's data folder
  (`DAW_BRIDGE_DATA`), then a scan of the song roots (`TOGEDA_SONGS`, `DAW_BRIDGE_SONGS`, ~/Music/Togeda, ~/Togeda)
  by the id inside each .togeda. The `<name>` part is ignored.
- G-36: A link to an id with no folder here fails not_found (exit 3), saying to open it in the app once. (Gap: the
  words "try again" make it exit 5.)
- G-37: A share link (`/p/<name>/<code>`) is refused as usage (exit 2): "a share link for people, not a project
  link". (Gap: exits 1.) A malformed link (`togeda://project/short`) is not_found.
- G-38: `--alt "<name>"` works in that alternative's file (Alternatives/<name>/<name>.togeda); an unknown name is
  not_found and lists the alternatives.

The open window (inbox handoff)

- G-39: The window has the project open when `<folder>/.togeda-window` holds JSON with `at` (seconds) no older than
  4 s and, when it has a `pid`, that process is alive. `inbox: false` means an older page; `TOGEDA_NO_WINDOW=1` means
  no window at all.
- G-40: Before reading, a run asks an open window (inbox true, `dirty` not false) to write its unsaved edits: it puts
  `<id>.flush` in `.togeda-inbox/` (written as `.part`, then renamed) and waits up to 3 s for `<id>.done`.
- G-41: An open window is the file's only writer: a write run puts the new file's bytes as `<id>.togeda` in the inbox
  and waits up to 60 s for `<id>.done`. "ok" is success (exit 0, the run did not write the .togeda itself).
- G-42: Any other answer fails, exit 1: "Togeda has this project open and didn't take the edit: <answer>".
- G-43: No answer in 60 s fails exit 1 and takes the ask back: "didn't answer (waited 60 s)… check the project".
- G-44: An older page (`inbox: false`) prints a one-time WARNING on stderr and the run writes the file itself.
- G-45: A heartbeat older than 4 s, or with a dead pid, is ignored: the run writes the file itself.

Serve

- G-46: Through `togeda serve` (`TOGEDA_AUTOSERVE` unset) every command answers the same text, envelope and exit
  code as a direct run.

## help

Like: Pro Tools' and Logic's Key Commands lists; here the command list.

- HELP-1: `togeda` and `togeda help` print every command, one per line `togeda <usage>   <help>`, then the notes on
  `<project>`, `--alt`, `--agent`, `--dry-run`, `--json`, the exit codes and `--icon`. Exit 0.
- HELP-2: `togeda help <command>` prints `togeda <usage>` and its help on the next line, indented two spaces.
- HELP-3: `togeda help <unknown>` prints `no command "<w>": togeda help lists them all` and exits 2. (Gap: exits 0.)
- HELP-4: Every line `help` prints is in src/data/help.txt (the brief's copy), except `togeda color`.

## new

Like: Pro Tools' Create New Session / Logic's New Project; `--from` is Pro Tools' session template.

- NEW-1: `new <folder> [--name <n>]` makes the folder with `Audio Files`, `Bounced Files`, `Backups` and
  `<folder name>.togeda`: 120 BPM, 4/4, one audio track "Audio 1", no returns. Its name is `--name`, else the
  folder's name. It prints `info` (NEW-3). Exit 0.
- NEW-2: The project gets a new id, meta `madeBy` = the agent, and one commit `<agent>: new <name>`.
- NEW-3: Plain output is `info` of the new project. With `--json` it is the envelope with the project's `json` as
  result. (Gap: prints plain text under --json.)
- NEW-4: A folder that already holds a .togeda fails: "<folder> already has a project", exit 1, nothing written.
- NEW-5: `new` without a folder is usage (exit 2). (Gap: makes a project in the current folder.)
- NEW-6: A folder name that looks like a variant of a sibling project ("p 2" beside "p", "Song (Claude cut)" beside
  "Song") is refused, exit 1, naming `togeda alt "<that project>" new "<suffix>"` and `togeda version`. Nothing is
  written. `--force` makes it anyway.
- NEW-7: A folder the Togeda app keeps for one of its projects (in its song-folders.json) is refused.
- NEW-8: `--from <project>` copies the template part: tracks, groups, returns, VCAs, their order, plug-ins and
  settings, sends, Output, faders, pans, Main, tempo and signature; no clips, audio files or automation past the
  start. `--sections` brings the sections. The new project has its own id and a fresh history (one commit).
  (Gap: track order changes, a group moves above "Audio 1", and VCAs are dropped.)
- NEW-9: `--from` a missing project is not_found and leaves nothing behind. (Gap: the empty folder stays.)
- NEW-10: `new --dry-run` creates nothing and prints what it would make. (Gap: makes the project.)

## info

Like: Pro Tools' Edit window track list / Logic's track list, as text.

- INFO-1: Line 1: `<name>  <bpm> BPM <n>/<d>[  <scale>]  ends <bar>  <file>`. Then `sections: <bar> <name> · …`
  when there are sections, one line per track `<n> <name>[  MIDI][  group[ (folded)]][  in <group>][  inactive]
  <vol> dB  pan <p>[  muted][  [plug-ins]]`, its clips indented (`<from>-<to>  <name>  <len>s|<n> notes  #<id>`),
  then `return <name>  <vol> dB` lines.
- INFO-2: `--json` gives the envelope with the same object as `json` as result.
- INFO-3: VCAs and their members, and mix groups, are shown (`<n> Drum VCA  VCA`, `in VCA Drum VCA`, `mix group
  Vox`). (Gap: not shown.)
- INFO-4: Read only: no lock, no backup, file unchanged; works on a read-only folder and on a backup file.

## json

- JSON-1: `json <project>` prints the project as pretty JSON: project, name, file, bpm, sig, scale, end, sections,
  tracks (id, name, kind, volumeDb, pan, mute, out, in, plugins, clips, automation), returns, main, files.
- JSON-2: `--json` wraps the same object as result (compact).
- JSON-3: A track's VCA (`vca: true`, members' `vcaOf`) and mix group (`mixGroup`) are in it. (Gap: missing.)

## version, versions

Like: Pro Tools' Save As copy is what agents must not do; this is Logic's project alternatives' sibling, a named
point in Version History (name and time only).

- VER-1: `version <project> "<name>"` adds a named version (kind named, by `agent:<agent>`, the doc's version vector)
  to the .togeda's versions; prints `saved version "<name>"`. Names are cut to 200 characters.
- VER-2: No name is usage (exit 2).
- VER-3: The same name twice makes two versions (the window shows both, by time).
- VER-4: `--dry-run` says it would save the version and saves nothing. (Gap: says "would change nothing".)
- VERS-1: `versions` lists versions newest first: `YYYY-MM-DD HH:MM  named|auto|restore  <name>  (<by>)`, the
  `agent:` prefix dropped. Deleted ones are left out.
- VERS-2: None: `no versions yet: togeda version <project> "<name>" saves one`, exit 0.
- VERS-3: `--json`: result is `[{id, kind, name, at, by}]`, newest first.

## history

Like: Pro Tools' Undo History window / Logic's Undo History.

- HIST-1: Lists named commits newest first, up to 50: `YYYY-MM-DD HH:MM:SS  <agent>: <what>`; a commit with no time
  shows `(no time)` (the `new` commit). Each run appears once.
- HIST-2: `--all` adds unnamed edits as `(edit)` (the window's own).
- HIST-3: No named edits: `no named edits`.
- HIST-4: `--json` gives `result` as `[{at, name}]` newest first. (Gap: result is one string.)

## diff

Like: Pro Tools' Compare (in Undo History) / Logic's alternatives compared.

- DIFF-1: `diff` with no flag shows what changed since before the newest named run (G-9 change lines), or `no
  changes`.
- DIFF-2: `--runs n` goes back n named runs (distinct names). A non-number is usage (exit 2). (Gap: exit 1.)
- DIFF-3: `--since 10m|2h|30s|<ISO time>`: every change after that time. Anything else is usage (exit 2).
- DIFF-4: `--comment <id>` compares with what the person heard when writing that comment; an unknown id is
  not_found; a comment with no `heard` fails and says to use `--since`.
- DIFF-5: A project with no named runs fails "no named runs in this project yet: use --since".
- DIFF-6: Changes to mix groups, VCAs, Notes and versions show up. (Gap: "no changes".)
- DIFF-7: Read only.

## alt

Like: Logic's Project Alternatives (File › Alternatives).

- ALT-1: `alt <project>` (or `list`) prints `Main  <file>` and `<name>  <file>` per alternative, sorted by name, then
  `(--alt "<name>" on any command works in one)`; with none, `no alternatives yet: togeda alt "<project>" new
  "<name>"`. `--json`: `[{name, file, project}]`.
- ALT-2: `alt <project> new "<name>"` copies the Main (its history, plug-ins, versions) into
  `Alternatives/<name>/<name>.togeda` with `Backups/` and a `.togeda-alt.json` note (own project id, `altOf` the
  Main's id). Audio stays in the Main's Audio Files. A taken name becomes `<name> 2` and the answer says so.
- ALT-3: Edits with `--alt <name>` change only that alternative; `info` of the Main is unchanged.
- ALT-4: `alt <project> rename "<name>" "<new>"` renames the folder, the file and the note; refused while the window
  has the alternative open.
- ALT-5: No name for new, or fewer than two for rename: usage (exit 2). An unknown op (`delete`) is usage too (Gap:
  exit 1).
- ALT-6: `--dry-run` writes nothing. (Gap: `alt new --dry-run` makes it and prints "would change nothing".)

## fold

Like: Logic's "Import Alternatives"; Togeda's Combine into One Project.

- FOLD-1: `fold <main> <other>…` moves each other project in as an alternative named by what follows the Main's name
  ("Beat v2" → "v2"): its .togeda and Backups into Alternatives/<name>/, sounds not already in the Main's Audio Files
  (by SHA-256) moved there, bounces into Bounced Files/<name>/, picture files into Picture/, its own alternatives
  along; the rest of its folder goes to the Trash (macOS ~/.Trash, else `.Trash` beside the projects). Never deleted.
- FOLD-2: Output: `Folded into <Main>:` and per project `<folder> → alternative "<name>" (<n> sounds moved, <n>
  already there, …); the rest of its folder is in the Trash`. `--json`: `[{from, name, project, audio:{moved,
  same}, bounced, picture, alts, trash}]`.
- FOLD-3: `--dry` and the global `--dry-run` both only say `Would fold into …`, `… to move`, and `Nothing moved.`
  (Gap: `--dry-run` folds for real and answers `dryRun: true`.)
- FOLD-4: Fewer than two projects: usage (exit 2). The Main itself as an other, an alternative as an other, a project
  the window has open, or an other with no project id: refused, nothing moved.

## schema

- SCH-1: `schema plan|error|video` prints that JSON Schema. No word is usage (exit 2); an unknown word is not_found
  (exit 3) and names the known ones.
- SCH-2: The error schema's `code` enum is usage, not_found, locked, busy, failed with their exit numbers, and its
  words match this product: locked is "bars the person locked from Claude on their sections". (Gap: it says "in the
  Plan row", which was removed.)

## guide

- GUIDE-1: `guide` prints .claude/skills/togeda/SKILL.md without its front matter.
- GUIDE-2: `guide --sections` lists the `## ` headings, one a line.
- GUIDE-3: `guide <words>` prints every section whose heading contains the words (any case). None: `no section with
  "<w>"; togeda guide --sections lists them`, exit 2. (Gap: exit 0.)

## agent-brief

- ABRIEF-1: `agent-brief` prints the slim brief: data/brief_slim_head.txt, the guide's "Asked from a comment" and
  "How things are written" sections, the list of sections, and every command's usage.
- ABRIEF-2: `--full` or `TOGEDA_BRIEF=full` prints the full head, the whole guide and every help line.
- ABRIEF-3: Needs no project and touches no files.

## brief

Like: Logic's Project Notes / Pro Tools' Comments window for the session.

- BRIEF-1: `brief <project>` prints the project's Notes, or `no notes yet`.
- BRIEF-2: `brief <project> <text>` replaces Notes with the text; `--file <f>` with a file's text (missing file
  not_found); `--add <line>` appends a line (a newline added first when needed). Each prints the new Notes.
- BRIEF-3: The same text again is "nothing changed", exit 1.
- BRIEF-4: `--dry-run` lists the Notes change (`~ notes: …`). (Gap: "would change nothing"; Notes are missing from
  the change lines.)

## batch

Like: a macro of commands, one Undo step.

- BATCH-1: `batch <project> [<file> | - | --lines 'a\nb']` runs each line (`<command> <args>`, no project) on one
  open project and saves once. Blank lines and `#` lines are skipped. Lines split like a shell (quotes, backslashes).
  Default source is stdin.
- BATCH-2: Plain output: each line's output, in order. `--json`: result is an array of those strings, plus
  `changes`.
- BATCH-3: One commit `<agent>: batch of N: a; b; c` (one line: just that line); cut with `; …` at the name limit.
- BATCH-4: A failing line fails the whole batch: `line <n> (<line>): <error> (nothing saved)`, the error's own code,
  nothing saved. An unknown command or a nested `batch` or `new` line is usage (exit 2).
- BATCH-5: Reads in a batch don't save; a batch of reads takes the run lock but leaves the file as it was.
- BATCH-6: A batch whose writes change nothing fails "nothing changed" like a single command. (Gap: exits 0.)
- BATCH-7: `--dry-run` runs every line and saves nothing.

## selection

Like: reading Pro Tools' Edit selection / Logic's marquee.

- SEL-1: Asks the open window (`.ask` `{"op":"selection"}`, 10 s) and prints `playhead <bar>[ (playing)]`, then
  `tracks: …`, `range: <from> to <to> on …`, `clip <name> on <track>, <from>-<to>  #<id>`, `<n> notes selected in
  #<clip>[: <pitch>@<at> …]`; nothing: `nothing selected` on line 2.
- SEL-2: `--json` gives the window's answer as result, keys in its order.
- SEL-3: No window: "the project isn't open in the Togeda app here: open it there first", exit 1. An older page:
  "click Restart …", exit 1 (Gap: exit 5). No answer in 10 s: "didn't answer (10 s)".
- SEL-4: Read only.

## show

Like: Pro Tools' Memory Location recall / Logic's Go to Position.

- SHOW-1: `show <project> <bar>[-<bar>] [--track <t>] [--play]` asks the window to select those bars (on one track),
  scroll there and move the playhead (play with `--play`), and prints `shown <from> to <to>[ on <track>][, playing]`.
- SHOW-2: No bars is usage (exit 2). (Gap: exit 1.)
- SHOW-3: Read only; same window errors as SEL-3.

## track

Like: Pro Tools' Track › New (mono/stereo audio) / Logic's New Audio Track.

- TRK-1: `track <project> <name> [--after <track>]` adds an audio track at the end (after `--after`), prints
  `track <name>  <id>`. No name gives "Audio".
- TRK-2: A name already taken gets a number ("Kick 2"), as Pro Tools keeps names unique, so later commands can name
  it. (Gap: duplicates are made; `find_track` then picks the first.)
- TRK-3: `--after` an unknown track is not_found.

## rename

Like: Pro Tools' double-click on a track name / Logic's Rename Track.

- REN-1: `rename <project> <track|#clip> <new name>` renames a track (`track <new>`) or clip (`clip <new>`).
- REN-2: `rename <project> <new name> --project` sets the project's name (meta name, `project <new>`); the folder
  and file keep their names.
- REN-3: Without a new name: usage (exit 2). (Gap: renames to "".)
- REN-4: Same name: "nothing changed", exit 1. A taken track name gets a number (TRK-2).
- REN-5: Tracks are found by id, exact name, then 1-based number among tracks; then by a name that matches in
  any case when only one does. (Gap: names are case-sensitive; sections aren't.)

## delete

Like: Pro Tools' Delete Track / Logic's Delete Track; `#clip` is Clear.

- DEL-1: `delete <project> <track>` removes the track (soft: kept in the doc as deleted, so Undo brings it back),
  prints `track <name> deleted`. Its clips no longer play or show.
- DEL-2: `delete <project> #id …` removes those clips: `<n> clip(s) deleted`.
- DEL-3: A clip (or a track with a clip) holding notes locked for agents is refused, nothing deleted.
- DEL-4: No target: usage (exit 2). (Gap: `find_track("")` can match a track named "" and delete it.)
- DEL-5: See G-30 for locked bars.

## color

- COL-1: `color <project> <track> <0-11>` sets the track's color slot, prints `<track>  color <n>`.
- COL-2: A value outside 0-11 or not a number: usage (exit 2). Unknown track: not_found. Same color: nothing changed.

## return

Like: Live's Return tracks (A-D); Pro Tools' Aux Input fed by a bus.

- RET-1: `return <project>` adds a return track, prints `return added`. At most 4.
- RET-2: A 5th fails with "4 returns already (the most)", exit 1. (Gap: "nothing changed (a protected track…)".)
- RET-3: Each return gets its own name ("Return A" … "Return D", or the first free letter), so `send` and `route`
  can name one. (Gap: all are "Return".)

## route

Like: Pro Tools' track Output selector; Togeda says Output (Pro Tools' word).

- ROUTE-1: `route <project> <track>` prints `<track> → <where it plays>`: Main, a track, a return or its group. A
  group's member says its group. (Gap: says Main for a member of a group.)
- ROUTE-2: `--output <track|group|return|main>` sets it and prints the new line. Returns also by letter A-D, as
  `send` takes them. (Gap: letters not taken.)
- ROUTE-3: Into itself: refused. A return or a VCA has no Output to set: refused, exit 1. (Gap: a VCA's Output is
  set.)
- ROUTE-4: A loop (Kick → Snare while Snare → Kick, or into its own group's member) is refused, nothing saved. (Gap:
  accepted.)
- ROUTE-5: Unknown target: not_found. Same Output again: nothing changed (exit 1).

## group

Like: Logic's Track Stack (summing) / Pro Tools' folder track with routing; Cmd+G.

- GRP-1: `group <project> <name> <t1,t2…>` makes a group track at the first track's place; the tracks go inside it
  (nested, playing into it); prints `group <name>: <tracks>`. Groups nest.
- GRP-2: `group <project> --ungroup <group>` puts its tracks back where it was and removes it: `<group> ungrouped`.
  Not a group: refused, exit 1.
- GRP-3: Missing name or list: usage (exit 2). (Gap: exit 1, no "usage:" prefix.) Unknown track in the list:
  not_found, nothing grouped.
- GRP-4: Returns and VCAs can't be grouped: refused, exit 1, nothing saved.

## vca

Like: Pro Tools' VCA Master; Logic's VCA.

- VCA-1: `vca <project> <name> <t1,t2…>` adds a VCA track (fader only) over those tracks: `VCA <name> over <tracks>`.
  `mix <project> <vca> --volume -6` moves the members' level by -6 dB in the engine; their own faders stay.
- VCA-2: Over a return or another VCA: refused, exit 1. Missing words: usage (exit 2). (Gap: exit 1.)
- VCA-3: Deleting the VCA leaves its members at their own faders and no `vcaOf` pointing at it.
- VCA-4: info, json and diff show the VCA and its members (INFO-3, JSON-3, DIFF-6).

## mix-group

Like: Pro Tools' Mix Groups (volume relative, mute, solo, selection; not pan or Output).

- MG-1: `mix-group <project> <name> <t1,t2…>` makes a mix group: `mix group <name>: <tracks>`.
- MG-2: `mix-group <project> --delete <name>`: `mix group <name> deleted (its tracks stay)`. Unknown name:
  not_found, listing the groups.
- MG-3: A name already used is refused (or the tracks are added to it), never a second group of the same name. (Gap:
  a second "Vox" is made.)
- MG-4: Missing words: usage (exit 2). (Gap: exit 1.)
- MG-5: A track is in at most one mix group; adding it to another moves it.

## tidy

Like: Logic's "Create Track Stack" on many tracks at once, plus Togeda's Combine into Kit.

- TIDY-1: `tidy <project> --dry` prints the plan, writes nothing: `<Kit> (kit): …`, `<Family> (group): …`, `kept:
  …`. Nothing to do: `nothing to tidy: no one-shots for a kit and no tracks that share a name`, exit 0.
- TIDY-2: Tracks that share a family ("Whoosh A-C" → "Whooshes", "UI Tap"/"UI Row" → "UI"), two or more, top-level,
  active, not groups or VCAs, go into a closed group track of that name (an existing group of that name is used).
  Prints `tidy: <n> tracks → <m>`, the groups and `kept: …`. One commit.
- TIDY-3: Without `--no-kit`, three or more one-shot MIDI tracks (instrument first and nothing after it, notes of 2
  beats or less, at most 2 a beat, not bass, chords or pads) become one AUSampler kit first (`kit --tracks`).
- TIDY-4: A second `tidy` finds nothing and says so, exit 0, nothing saved.
- TIDY-5: `--dry-run` lists the new group tracks as changes and saves nothing.

## Gaps

- NEW-3: `new --json` prints plain text, not the envelope.
- NEW-5: `new` without a folder makes a project in the current folder.
- NEW-8: `new --from` reorders tracks (a group moves above Audio 1) and drops VCAs.
- NEW-9: `new --from <missing>` fails but leaves the new empty folder.
- NEW-10 / G-11: `new --dry-run` makes the project.
- ALT-6 / G-11: `alt new --dry-run` makes the alternative and prints "would change nothing".
- ALT-5: `alt <p> delete` (unknown op) exits 1, not 2.
- FOLD-3 / G-11: `fold … --dry-run` folds for real (moves files, trashes folders) and answers `dryRun: true`.
- REN-3: `rename <p> <track>` with no new name renames the track to "".
- DEL-4: `delete <p>` with no target deletes a track whose name is "".
- TRK-2, REN-4: duplicate track names are made; by-name commands then hit the first.
- REN-5: track names are case-sensitive ("kick" not found) while section names aren't.
- G-30: deleting a track whose clips sit in bars locked from Claude is not refused.
- RET-2: a 5th return fails with "nothing changed (a protected track, or the same value)".
- RET-3: every return is named "Return", so names can't tell them apart.
- ROUTE-1: a group member's route says "→ Main" though it plays into its group.
- ROUTE-2: `route --output` doesn't take return letters A-D as `send` does.
- ROUTE-3: a VCA's Output can be set (`route <p> <vca> --output Bass`), though a VCA carries no audio.
- ROUTE-4: feedback loops (Kick → Snare → Kick) are accepted.
- GRP-3, VCA-2, MG-4: usage errors of group, vca, mix-group exit 1 (messages lack "usage:").
- MG-3: `mix-group` with a taken name makes a second group of that name.
- INFO-3, JSON-3, DIFF-6: VCAs, VCA membership and mix groups are missing from info, json and diff (diff says "no
  changes"; --dry-run says "would change nothing").
- BRIEF-4, DIFF-6: Notes changes are missing from --dry-run change lines and diff.
- VER-4: `version --dry-run` says "would change nothing".
- HIST-4: `history --json` result is one string, not a list.
- DIFF-2: `diff --runs x` exits 1, not 2.
- SHOW-2: `show` without bars exits 1, not 2.
- HELP-3, GUIDE-3: `help <unknown>` and `guide <unknown>` exit 0.
- G-36: a project link with no folder here exits 5 (busy) because its words say "try again".
- G-37: a share link exits 1, not 2.
- SEL-3: "window runs an older page" exits 5 (busy) though retrying won't help until Restart.
- G-22: the run-lock timeout ("waited 60 s") exits 1, not 5 busy.
- BATCH-6: a batch whose writes change nothing exits 0.
- SCH-2: the error schema still says locks are "in the Plan row" (removed 2026-12-02).

## Test plan

All integration tests run the built binary (`env!("CARGO_BIN_EXE_togeda")`) in a temp HOME with the env above.
"WAV" means a short WAV written by the test (crates/cli tests already do this). "fake window" means the test writes
`.togeda-window` (`at` = now, `pid` = its own pid, `inbox: true`, `dirty: true`) every second from a thread and
answers files in `.togeda-inbox/` with `<id>.done`.

| Rule | Kind | Setup |
|---|---|---|
| G-1, G-2, G-3 | integration | new project; `track`, `info`, unknown track, each with and without --json |
| G-4 | unit | `execute` with a command that panics (test-only hook) |
| G-5, G-6 | integration | bogus command, `info` without project, `color` bad value, unknown track |
| G-7 | integration | copy .togeda bytes, run a failing write, compare bytes and Backups/Agents count |
| G-8, G-9, G-10 | integration | `track X --dry-run` plain and --json; `info --dry-run` |
| G-11 | integration | `new`, `alt new`, `fold` with --dry-run; nothing on disk |
| G-12, G-13, G-14, G-15 | integration | runs with --agent, TOGEDA_AGENT, blank agent, TOGEDA_THREAD good and bad, a 2,000-char name; read `history` |
| G-16 | integration | small .svg and a .txt; `__dump` meta `agentIcon:you` |
| G-17 | integration | `rename p Kick Kick` |
| G-18, G-19 | integration | 22 writes; count Backups/Agents (20) and Backups (1); label text |
| G-20 | integration | after writes no `*.part` in the folder |
| G-21 | integration | `track` on a file in Backups/Agents with a fake window up; window gets no ask |
| G-22 | integration, slow (60 s) | write `.run.lock` with the test's own pid; run `track`; expect exit 5 |
| G-23 | integration | lock with pid 999999 and with mtime 11 min old; run proceeds |
| G-24 | unit | hold `with_lock` in-process, call `save`, expect busy |
| G-25 | integration | 4 `track` runs spawned at once; all 4 tracks present |
| G-26, G-27 | unit | `open`, then write the file from a second `Open` (same id, then another project), then `save` |
| G-28, G-29, G-31, G-32, G-33 | integration | WAV at bar 1, section Verse at 1 and Chorus at 3, `section Verse lock`; import into bar 1 (exit 4), track add (ok), `section Verse delete` (4), `unlock` (4), batch with one locked line |
| G-30 | integration | as above, then `delete <track with the clip>`; expect exit 4 |
| G-34 | integration | folder, .togeda file, missing path |
| G-35 | integration | project in HOME/Music/Togeda (scan) and via DAW_BRIDGE_DATA/song-folders.json (index); `togeda://project/<id>/x` and `https://studio.togeda.app/p/<id>` |
| G-36, G-37 | integration | unknown id link; share link; `togeda://project/short` |
| G-38 | integration | `alt new`, then `--alt` known and unknown |
| G-39, G-45 | integration | heartbeat with `at` 10 s old; with a dead pid; run writes the file itself |
| G-40, G-41 | integration | fake window answering "ok" and copying the bytes in; log shows `.flush` then `.togeda` |
| G-42 | integration | fake window answering "the person is recording"; exit 1, file unchanged |
| G-43 | integration, slow (60 s) | fake window that never answers |
| G-44 | integration | heartbeat `inbox: false`; stderr has WARNING once; file written |
| G-46 | integration | same commands with TOGEDA_AUTOSERVE unset vs 0; same stdout and exit |
| HELP-1..4 | integration + unit | `togeda`, `help`, `help track`, `help nope`; unit test `help_snapshot_covers_the_ported_commands` |
| NEW-1, NEW-2, NEW-3 | integration | `new` plain and --json; `history`, `__dump` meta madeBy |
| NEW-4, NEW-5, NEW-6, NEW-7 | integration | existing folder; no folder; "p 2" beside "p", then --force; song-folders.json in TOGEDA_APP_DATA naming the folder |
| NEW-8, NEW-9, NEW-10 | integration | source with group, VCA, returns, tempo, section, clip; compare track order and fields; missing --from; --dry-run |
| INFO-1..4 | integration | project with group, MIDI track, clip, return; read-only folder (chmod) |
| JSON-1..3 | integration | parse output; VCA and mix group fields |
| VER-1..4, VERS-1..3 | integration | version twice, no name, --dry-run; versions plain and --json |
| HIST-1..4 | integration | a few runs; --all; fresh project; --json |
| DIFF-1..7 | integration | runs then diff, --runs 2, --runs x, --since 1h, --since banana, --comment unknown; mix-group then diff |
| DIFF-4 (heard) | integration | comment with `heard` written by `comment` from a window-made fixture (crates/fixtures) |
| ALT-1..6 | integration | list empty, new, new same name, --alt edit, rename, unknown op, --dry-run |
| FOLD-1..4 | integration | "Beat" and "Beat v2" (--force) with the same WAV and one more; --dry, --dry-run, real fold; check .Trash, Alternatives, Audio Files |
| SCH-1, SCH-2 | integration | schema error/plan/none/info; grep "Plan row" absent |
| GUIDE-1..3 | integration | guide, --sections, a known heading word, an unknown word |
| ABRIEF-1..3 | integration | agent-brief, --full, TOGEDA_BRIEF=full; HOME untouched |
| BRIEF-1..4 | integration | empty, text, --add, --file, missing file, same text, --dry-run |
| BATCH-1..7 | integration | --lines, file, stdin, comment lines, bad line, nested batch, --json, --dry-run, rename to same name |
| SEL-1..4 | integration | fake window answering a selection JSON; none; inbox false |
| SHOW-1..3 | integration | fake window echoing the ask; no bars |
| TRK-1..3, REN-1..5, DEL-1..5, COL-1..2 | integration | tracks Kick, Snare; clip by WAV; MIDI clip with a locked note (`notes --add` with `lk`) |
| RET-1..3 | integration | five `return` runs; names |
| ROUTE-1..5 | integration | tracks, group, return; loop attempt |
| GRP-1..4 | integration | group, nested group, --ungroup, bad args, a return in the list |
| VCA-1..4 | integration | vca, mix --volume on it, delete it, `__dump` vcaOf |
| MG-1..5 | integration | mix-group twice same name, --delete, missing words |
| TIDY-1, TIDY-2, TIDY-4, TIDY-5 | integration | tracks Whoosh A-C, UI Tap, UI Row, Bass; `tidy --no-kit` |
| TIDY-3 | integration, mac-only | MIDI tracks with an instrument and short notes; needs togeda-render and the plug-in host to print the kit |
