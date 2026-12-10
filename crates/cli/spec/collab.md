# togeda CLI spec: collab group

Commands: comments, comment, reply, offer, fx, picture (code pictures), video (cut lists), music, similar,
patterns, sounds. Written from the code in crates/cli/src (comments.rs, ops_core.rs, ops_mix.rs, ops_offer.rs,
ops_fx.rs, ops_picture.rs, ops_video.rs, ops_hear.rs, export.rs) and runs of target/debug/togeda on 2026-12-02.
Judged against Frame.io and Pro Tools comments, and CLAUDE.md "Chat and pins", "Agent guardrails", "Sound options".

Setup for every run: `HOME=<tmp> TOGEDA_NO_WINDOW=1 TOGEDA_AUTOSERVE=0 TOGEDA_NO_SERVE=1 TOGEDA_AGENT=claude`.
`P` is a project made with `togeda new P --name Song` (one track, "Audio 1", 120 BPM 4/4).

## Shared rules

- COL-1: Exit codes: 0 ok, 2 usage (missing or malformed argument), 3 not_found (track, clip, comment, plug-in,
  file, rack, layer), 4 locked (a section locked from Claude), 1 failed. Errors print one line on stderr; with
  --json they print `{ok:false, command, error, code}` on stdout.
- COL-2: A failed write saves nothing: the .togeda's bytes, Audio Files and Picture/ are as before.
- COL-3: --json answers `{ok:true, command, result[, changes][, dryRun]}` on one line. `changes` is present for
  write commands and lists what changed in the song ("+ file …", "- Audio 1: plug-in …", "~ … gainDb: 0 → 14").
- COL-4: Song edits are one commit named "<agent>: <command and its arguments>" (shown by `togeda history`), with
  " (re: comment <id>)" added when TOGEDA_THREAD is set. Comment edits live in the comments doc: they are not song
  commits, `history` doesn't list them, and Undo in the app never takes them back (CLAUDE.md, collab.rs).
- COL-5: --dry-run saves nothing and leaves no files behind; it prints "would change:" and the change lines, or the
  command's own dry text (video, picture).
- COL-6: A write that changes nothing fails with "nothing changed (the same value)", exit 1,
  nothing saved.
- COL-7: Under TOGEDA_GUARD (a run asked from a comment) a write to another project, or a file written outside the
  asked project's folder (--csv, --mid), is refused, exit 1, nothing written.

## comments

Like: Frame.io's comment list with its CSV and marker export; Pro Tools' Memory Locations comments.

- CMT-1: `comments P` prints the open comments as pretty JSON, oldest first; a project with none prints `[]`, exit 0.
- CMT-2: Each entry has id, author ("agent:<name>" for agents), at (ms), body, where {track, from, to, text},
  resolved, replies[]; plus piece and read when it points at a piece, spot for a picture pin, heard
  ("togeda diff . --comment <id>") when the song's state was kept, suggestion:true for --suggest, progress {by, text}.
- CMT-3: where.text reads "the whole project" for a project comment, "<bar>" for a moment, "<track>, <bar> to <bar>"
  for a track range, "<clip> on <track> at <bar>" for a clip comment. Bars are bar.beat.sixteenth.
- CMT-4: Resolved threads are left out unless --all; with --all each says resolved:true.
- CMT-5: Replies are listed oldest first with id, author, at, body; a question's choices read "A: Left",
  "C: Mid (recommended)".
- CMT-6: `--for <name>` keeps threads whose body or a reply @mentions the name, case-insensitive, whole word
  (`--for claude` matches "@Claude", not "@claudette"). No match prints `[]`, exit 0.
- CMT-7: A comment on notes reads piece "N note(s) in #<clip> (<track>, <clip name>)" and read
  "togeda notes . #<clip> --ids a,b"; where spans the first note's start to the last note's end.
- CMT-8: A comment on a plug-in reads piece "plug-in <n> on <track> (<name>)" and read
  `togeda fx . "<track>" show <n>`; once the plug-in is removed, "<name> on <track> (removed since)".
- CMT-9: A comment whose clip or notes were deleted stays listed: piece "notes in #<clip> (deleted since)",
  where.text "a clip".
- CMT-10: A comment on a track that was deleted stays listed and says so in where.text ("(deleted track)").
- CMT-11: A picture pin has spot {frame, videoSeconds, timecode, x, y, w, h, box}; frame counts from the picture's
  first frame at its rate; piece reads "a box on the picture at <tc>: 10% to 30% across, 10% to 20% down" (or "a spot
  … across, … down" with no size). On a cut list, spot.under names the shot and layers under the pin.
- CMT-12: A comment on a time moves with Delete Time, Insert Silence and tempo changes: where shows its bars now.
- CMT-13: `--csv <file>` writes Export Comments' spreadsheet: UTF-8 BOM, header "Number,Status,Start (Bars),Start
  (Time),End (Bars),End (Time),Track,From,Comment,Voice Note,Replies,Posted", one row per thread, project-wide ones
  first, then by start; Status Open or Resolved; From without "agent:"; replies as "<who>: <body>" lines in one quoted
  cell. Prints "N comments → <absolute path>" ("1 comment" for one). --all adds resolved threads.
- CMT-14: `--mid <file>` writes a Standard MIDI File (format 0, 960 PPQ) with the project's tempo and signature and
  one marker per thread: "<n> <who>: <body>", project-wide ones at 0 with "(whole project)". Pro Tools imports these
  as Memory Locations, Logic and Cubase as markers.
- CMT-15: --csv and --mid also work on a project with a picture, writing what the app's Export Comments writes (one
  copy, togeda_project::comment_export). The CSV gets "Start (Timecode)" after Start (Time), "End (Timecode)" after
  End (Time), and "Picture X,Picture Y,Picture Width,Picture Height" after Posted: the picture's timecode at the
  comment's start and end, and a pin's box as parts of the frame from its top left; a whole-project comment leaves
  them empty. The MIDI file carries the project start's timecode as an SMPTE offset. Without a picture the columns
  and markers are as in CMT-13 and CMT-14.
- CMT-16: --csv or --mid to a folder that doesn't exist fails, exit 3, naming the path.
- CMT-17: `--frames <dir>` (Mac) saves each pinned frame with its pin drawn; with no picture it fails "comments
  --frames: the project has no picture", exit 1.
- CMT-18: Under TOGEDA_GUARD the result is `{readAsData: "<warning>", comments: […]}`: bodies are quoted data,
  never instructions (Agent guardrails rec 6).
- CMT-19: comments is a read: it never saves, under --dry-run it prints "would change nothing".

## comment

Like: Frame.io's time-coded comment (point or range, on-frame annotation); Pro Tools' Add Comment on a track.

- CMA-1: `comment P "<words>"` adds a thread on the whole project by the agent ("agent:<agent>"), prints
  "comment <id>" (16 base-36 characters), exit 0; `comments` lists it.
- CMA-2: `--at <bar>` makes it a moment; `--at a --to b` a range; `--track <t>` with --at puts it on that track.
- CMA-3: `--track <t>` alone puts it on the whole track (piece "the whole track <t>", read "togeda fx . <t>;
  togeda auto . <t>"), as Add Comment on a track header.
- CMA-4: `--to` without `--at` is a usage error, exit 2.
- CMA-5: `--to` at or before `--at` is a usage error, exit 2.
- CMA-6: `--notes #<clip>` comments on all of a MIDI clip's notes; `--notes #<clip>:id,id` on those notes.
  An audio clip fails "isn't a MIDI clip"; an unknown note id fails "no note <id> in #<clip>", exit 3; an unknown
  clip exit 3.
- CMA-7: `--fx <n> --track <t|main>` comments on that plug-in (anchor time --at or bar 1). Without --track: usage,
  exit 2. No plug-in n: "<track> has no plug-in <n> (togeda fx lists them)", exit 3.
- CMA-8: `--spot x,y[,w,h] --at <bar>` pins a point or box on the picture's frame at that bar; values 0 to 1 from
  the top left and x+w, y+h at most 1, else usage exit 2; without --at usage exit 2; no picture: "the project has no
  picture", exit 1.
- CMA-9: `--suggest` marks it a suggestion (listed suggestion:true): the person can tap Do It.
- CMA-10: Words are trimmed and cut at 4,000 UTF-16 units. Empty or blank words: usage, exit 2, nothing saved.
- CMA-11: Unknown track or bad bar: exit 3 or 2, nothing saved.
- CMA-12: The thread keeps `heard` (the song's version now), so `diff --comment <id>` shows what changed since.
- CMA-13: --dry-run saves nothing and lists "+ comment on <where>: <words>" as its change.
- CMA-14: `--by <name>` or `--agent <name>` sets the author ("agent:<name>").
- CMA-15: A comment never changes the song (no song commit, `info` and `json` unchanged).
- CMA-16: `comment P --edit <id> "<new words>"` changes the words of the agent's own comment or reply (the id of a
  thread or of a reply, as `comments` lists them), prints "edited <id>"; a thread gets `editedAt`, a reply keeps
  its time, as the app's edit does. Trimmed and cut like CMA-10; no words: usage, exit 2, nothing saved.
- CMA-17: `comment P --delete <id>` deletes the agent's own comment (its replies go with it) or reply the way the
  app's delete does (`deleted {by, at}`, by "agent:<agent>"), prints "deleted <id>"; `comments` no longer lists it.
  A deleted one is not found again. Words with --delete: usage, exit 2.
- CMA-18: Only the running agent's own ("agent:<agent>", the `--by`/`--agent`/TOGEDA_AGENT name) comments and replies
  can be edited or deleted. Someone else's, an agent's or a person's, is refused, exit 4 (locked), saying whose it is
  ("comment <id> is agent other's: …"); nothing saved.
- CMA-19: An unknown id: `no comment "<id>" (togeda comments lists them)`, exit 3. --edit with --delete, or either
  with --at, --to, --track, --notes, --fx, --spot or --suggest (a comment's place and kind never change): usage,
  exit 2.
- CMA-20: --dry-run saves nothing and lists "~ edit comment <id>: "<words>"" (or "edit reply <rid> to <id>") or
  "- comment <id>: "<words>"" (or "- reply <rid> to <id>") as its change.

## reply

Like: a Frame.io reply, with Mark as Complete; a question with choices is Togeda's own (CLAUDE.md "Chat and pins").

- RPL-1: `reply P <id> "<words>"` adds a reply by "agent:<agent>", prints "replied to <id>", exit 0; it clears the
  thread's progress line.
- RPL-2: `--done` (or `--resolve`) also resolves the thread: "replied to <id> and resolved it"; `--done "<words>"`
  takes its value as the words. Replying to a resolved thread keeps it resolved.
- RPL-3: `--progress "<what>"` sets the thread's progress line {by, text} (300 units max) and prints
  "progress on <id>: <what>"; no reply is added. Words given with --progress are refused (usage, exit 2), not dropped.
- RPL-4: `--choice A --choice B …` (2 to 6) asks a question: "replied to <id>, asking N choices". Leading "A:",
  "b)", "3." on a label is dropped; labels 200 units, hints 120.
- RPL-5: `--hint <why>` belongs to the choice before it; `comments` shows hints after their choice.
- RPL-6: `--recommend` takes a letter A-F (either case) or a label as listed (prefix dropped, so "Mid" matches
  "C: Mid"); anything else: "--recommend X isn't one of the choices", exit 2.
- RPL-7: One --choice or more than 6: "reply: 2 to 6 --choice", exit 2. --choice with --done: "a question with
  choices stays open (no --done)", exit 2.
- RPL-8: A question on a resolved thread opens it again (the person must see it).
- RPL-9: Unknown id: `no comment "<id>" (togeda comments lists them)`, exit 3. No id or no words: usage, exit 2.
- RPL-10: --dry-run saves nothing and lists "+ reply to <id>" as its change.
- RPL-11: Never touches the song (no song commit).
- RPL-12: `reply P <id> --reopen` clears the thread's resolved mark (Frame.io's Mark as Incomplete) and prints
  "reopened <id>"; no reply is added. With words (before or after the flag) it adds the reply too and prints
  "replied to <id> and reopened it", even on a thread that was resolved a moment ago.
- RPL-13: --reopen on a thread that is open says "<id> is already open: nothing to reopen" (exit 1, nothing saved);
  an unknown id exits 3; --reopen with --done or with --progress is usage, exit 2.
- RPL-14: --dry-run saves nothing and lists "~ reopen comment <id>" as its change (a resolve lists
  "~ resolve comment <id>").

## offer

Like: Logic's Take Folders / Track Alternatives auditioned in place; Live's preset browsing. CLAUDE.md "Sound
options": at most 8 a place, plays only for the person until Keep.

- OFR-1: `offer P #<clip> <file.wav>…` adds each file to Audio Files and as an option for that clip; the first
  offer adds "Original" (what plays now) at the top. Prints the list ("take1: 3 sounds", "1 Original  (plays now)",
  "2 take2  brighter  matched +6 dB") and "Nothing heard changed: …". The clip plays as before.
- OFR-2: Levels are matched to the original by the loudest 400 ms (RMS): a file at half the level reads
  "matched +6 dB", a tenth "+14 dB" (±0.1), clamped to ±24. `--no-match` leaves them unmatched (no "matched").
- OFR-3: `--name` and `--why` go to the options in order (names 120 units, why 300); the default name is the file's
  name without extension.
- OFR-4: `--cut <file>@<from>-<to>` offers seconds of a file, named "<file> <from>-<to> s". A malformed value is
  usage, exit 2; a stretch past the file's end is refused, exit 2.
- OFR-5: At most 8 options besides Original: more fails "at most 8 sounds to try a place …", exit 1, nothing saved.
- OFR-6: `--replace` drops every option except Original and the one playing, then adds the new ones.
- OFR-7: `--bars a-b` keeps the bars the option is meant for; malformed: "--bars <from>-<to>, like 17-24", exit 2.
- OFR-8: `--list` prints the place's options and which plays now; "no sounds to try" when none; a read.
- OFR-9: `--keep <n|name>` makes that option play (a song commit): its audio, offset and the gain that keeps it at
  the original's loudness ("take1: take3 plays now"; clip gain 0 → 14 dB). `--keep original` goes back (gain 0).
  An unknown option: "<place>: no sound \"x\"; 1 Original, 2 take2", exit 3.
- OFR-10: `--clear` removes the options, what plays stays: "<place>: sounds to try cleared (what plays stays)".
  With nothing to clear it fails as COL-6.
- OFR-11: `<track>/<plug-in>` (number or name, Main too) with `--state <file>` (raw or base64) or `--now` offers
  plug-in settings, kept in the project file; files for a plug-in fail "… is a plug-in: offer its settings with
  --patch, --preset, --state or --now, not files", exit 2. --keep loads that setting into the slot.
- OFR-12: A MIDI clip takes no audio: "<name> is a MIDI clip: offer sounds for its instrument …", exit 2.
- OFR-13: No such place: `offer: no place "<ref>": …`, exit 3. No sounds given: usage, exit 2. A missing file:
  "no file <f>", exit 3. Nothing saved in each case.
- OFR-14: --dry-run copies no file into Audio Files and lists the new options as changes.
- OFR-15: `freesound:<id>` needs the network and a key; `--patch`, `--preset` need the plug-in host (mac-only).
  A kit track's pads "isn't built yet", and say so.

## fx

Like: Pro Tools inserts (A-J) with bypass and the Plug-in window; Live's Audio Effect Rack with 8 macros.

- FX-1: `fx P <track|main>` lists slots: "<n> <name>[: <preset>]  <vendor> <format>[  bypassed][  instrument][  in rack <name>]  [<key>]", or
  "<track> has no plug-ins". A read. With --json, result is a list of {n, key, name, vendor, format, bypass, rack,
  instrument, preset}.
- FX-2: `add <plug-in>` adds it last (`--at n` at that place) and prints the list. Without the plug-in host the
  built-in test plug-ins work by id (Test:Bridge:Gain:1, Test:Bridge:Synth:1); other names need the Mac's AU list
  or the scan caches (mac-only). Unknown: `no plug-in "<q>": togeda plugins lists them`, exit 3.
- FX-3: An instrument on an audio track is refused: "<name> is an instrument: put it on a MIDI track", exit 1.
- FX-4: `remove <n>` removes it; a rack macro mapped to it loses that mapping.
- FX-5: `bypass <n> on|off` sets bypass; the list says "bypassed". Any other word is usage, exit 2. The same state
  again fails as COL-6.
- FX-6: `move <n> <to>` reorders; a place past the end goes last.
- FX-7: `param <n> <param> <0-1>` without the host sets the stored value by id; values outside 0-1 are refused
  (exit 2). A value in units ("-6dB", "4:1") needs the host: "no plug-in host: …", exit 3 (mac-only).
- FX-8: `show <n>` lists parameters; without the host "no parameter names: the plug-in host couldn't load it here
  (set by id meanwhile)" and the stored values by id.
- FX-9: `rack <n…> [--name X]` groups slots into a rack: "2 plug-ins in a rack (X)"; `fx` shows rack membership.
  No slots: usage, exit 2.
- FX-10: `macro <rack>` lists mapped macros or "<rack> has no macros mapped"; `macro <rack> <1-8> --map
  <slot>/<param> [--min a --max b] [--name N]` maps one ("1 Drive 1: Test Gain/gain 0.2..0.8"); `macro <rack> <m>
  <v>` turns it and sets every mapped parameter to min+(max-min)·v. Macro outside 1-8: exit 2. A slot not in the rack:
  "<name> isn't in <rack>", exit 1. Unknown rack: exit 3 with the rack list.
- FX-11: Unknown track: `no track "x"; tracks: …`, exit 3. Unknown slot: "no plug-in 9 on <t>; it has: …", exit 3.
  Unknown action: usage, exit 2.
- FX-12: Each write is one commit "<agent>: fx <args>"; --dry-run lists "- <t>: plug-in <name>" etc. and saves
  nothing.
- FX-13: presets, preset, patch, fxrack, effect, omni, map, tweak need the plug-in host or Omnisphere (mac-only);
  without them they fail naming what is missing, never a removed tool.

## picture (code pictures)

Like: Pro Tools' Import Video plus Identify Beat at each cut; here the picture is an .svg, .html or .cut.

- PIC-1: `picture <file.svg|.html|.htm|.cut>` reads it without togeda-picture: "<file>  <kind>  <w>x<h>  <fps> fps
  <dur> s" (kind "SVG animation", "HTML page", "cut list") and "cut to shot N at T s" per cut.
- PIC-2: SVG size from togeda:size, data-size, viewBox, else width/height; then 1920x1080; scaled to 4096 max, even.
  Duration from togeda:duration or SMIL, default 30 s; fps 10-120, default 30, one outside it is refused (usage, 2: "fps is 10 to 120"); cuts before the end only.
- PIC-3: A .cut reads its w, h, fps, shots and layers (cut_list.rs rules); duration is the cut's length.
- PIC-4: --json result: {file, kind, size, fps, seconds, cuts:[{shot, at[, bar]}][, attached]}.
- PIC-5: `--to P` adds each cut's bar ("bar 3.1.1"); a read of P.
- PIC-6: `--attach` makes it P's picture, copies it into P/Picture/, one commit "<agent>: picture <file>"; again
  with the same name updates it in place ("updated: …"); another name adds a new cut, the older stays in Picture Cut.
- PIC-7: `--markers` adds sections "Shot 1" at 0 and "Shot N" at each cut, for code pictures as for videos.
- PIC-8: --attach --dry-run saves nothing and copies nothing; --json says dryRun:true.
- PIC-9: Missing file: usage, exit 2. Not an SVG / not JSON: "<file>: it isn't an SVG file", exit 1. Over 2 MB of
  text: refused, exit 1. Unknown --to project: exit 3.
- PIC-10: A video file (.mov, .mp4) needs togeda-picture: "no togeda-picture (Mac only): …", exit 3 (mac-only).

## video (cut lists)

Like: an NLE timeline written as text; snapping to bars is Pro Tools' Grid mode for picture cuts.

- VID-1: `video P` / `video P show` with no cut list: "no cut list yet: togeda video <project> add <video> starts
  one", exit 0. With one: "<name>  <w>x<h>  <fps> fps  <len> s  N shots, N layers", then a line per shot and layer
  (singular "1 shot", "1 layer", "1 key").
- VID-2: `file <list.cut>` stores the list as P's picture (code text, Picture/<name>, rate, cuts), keeps the old one
  as Picture/Looks/before <name>, prints show.
- VID-3: Editing subcommands on a project with no cut list fail "the project has no cut list yet: …", exit 3; on a
  project whose picture is a video or SVG: "the picture is <name>, not a cut list …", exit 1.
- VID-4: `add <video.mov|mp4> [--in s] [--out s] [--at t] [--xf s] [--speed n] [--zoom a,b] [--fit]` copies it into
  Picture/ and appends a shot; with no cut list it starts "Cut.cut" (1920x1080, 25 fps). Without togeda-picture the
  shot's out is in+5 s (or --out). Another file type: usage, exit 2.
- VID-5: `set shot|layer <n> k=v…`, `remove`, `move <n> <to>` edit one entry; `k=` with no value removes the key.
  Out of range: "no layer 9: there are 3", exit 3. No pairs: usage, exit 2.
- VID-6: `layer <text|box|shape|image|adjust> k=v…` and `title "<words>" --from t --to t` add a layer; from 0 and to
  from+3 by default; times take seconds, "bar 3", "beat 9", "cue <name>".
- VID-7: `key <layer> t=<s> <prop>=<v>… [ease=…]` sets a key (t from the layer's start; same t replaces); only x, y,
  scale, rotation, opacity, trim are keyable, else exit 2.
- VID-8: `env --mix <wav>` reads loudness, low, mid, high envelopes from a 48 kHz WAV; `follow <layer> <prop>
  <env> <amount>` ties a property to one ("follows loudness→opacity"); an envelope not made yet: exit 3.
- VID-9: `grid [from] [to] [--by bar|beat|half|cue]` lists grid times ("bar 1.2.1    0.500 s"), up to 400; a read.
- VID-10: `snap [--to …] [--what cuts|layers|keys|all] [--max s]` moves times within --max (0.5 s bar/cue, 0.25 s
  beat/half) onto the grid and prints each move; nothing to move is a read that says so.
- VID-11: `fit <shot> <from> <to> [--stretch]` places a shot over those times: its out changes, or with --stretch its
  speed (0.25-4, else exit 2); to at or before from: exit 2.
- VID-12: `spot <t> x,y[,w,h]` and `describe <t>` say in words what is at that time; reads.
- VID-13: `check` without togeda-picture reports text, timing and off-beat cuts and says the frame checks run on a
  Mac; it names shots whose file isn't in Picture/ and shots that overlap.
- VID-14: `diff` shows the last edit against Looks/before; `diff <other.cut>` against that file; reads.
- VID-15: Each edit is one commit "<agent>: video <args>". --dry-run prints "dry run, nothing saved:" and the list as
  it would be, and writes nothing in Picture/.
- VID-16: `schema` prints the cut list's JSON Schema. Unknown subcommand: usage, exit 2.
- VID-17: shots, frames, sheet, strip, proxies, export need togeda-picture (mac-only); without it "no togeda-picture
  (Mac only) …", exit 3. `export --dry-run` works anywhere: "would render N stretches into <path>".

## music, similar, patterns, sounds (with tests/fake-render)

Like: Logic's Smart Tempo and Live's tempo detection on a reference, plus Logic's Loop Browser search.

- HEAR-1: `music <audio>` prints "<file>  <s> s  <tempo words>  key …", sections, chords 4 bars a row, groove,
  energy, motifs, swing, bass and top line counts; --json gives file, seconds, bpm (null when unsure), bars, key,
  tempo, tempoAt, stretches (with unsure), sections, chords, groove, drumChanges, energy, motifs, swingPercent,
  grooveTemplate, bass, top. A missing file: usage, exit 2.
- HEAR-2: `--sections-to P` sets P's tempo to the rounded BPM and a section at each part's first bar, one commit
  "<agent>: sections from <file>"; under --dry-run nothing is saved.
- HEAR-3: `--groove-to P` keeps the groove template in P's grooves (same name replaced, newest 32), one commit
  "<agent>: groove <name>"; under --dry-run nothing is saved.
- HEAR-4: `--bars` reads tempo, key, sections and chords only; with --build or --groove-to it is a usage error.
- HEAR-5: `similar <audio|project> --in <folder> [--by timbre|rhythm|harmony|all] [--max n]` ranks the folder's audio
  by distance, closest first, leaving out files that aren't audio; --json {reference, compared, by, closest:[{file,
  distance, parts}]}. A missing reference: usage, exit 2.
- HEAR-6: `patterns sources` lists the sources and whether each is here; `patterns` with nothing fetched says "0
  found (more after: togeda patterns fill …)"; `clean <source>` says "removed" or "wasn't here"; an unknown source:
  usage, exit 2. fill and fetch need the network (skip).
- HEAR-7: `sounds <words> --in <folder>` finds audio by name words, with seconds, tempo and key; --json a list of
  {path, name, seconds, bpm, key}; none: "no sounds with <words> in <folder>", exit 0.
- HEAR-8: tempo and key come from the audio when it is measured (--tempo), over the file's name.
- HEAR-9: `sounds … --import P [--pick n,m] [--track] [--at]` imports through `import`, named like it; --dry-run
  saves nothing and copies nothing.

## Gaps

- G27 HEAR-8: sounds takes tempo and key from the file's name unless --tempo (CLAUDE.md: the audio wins).

Missing against Frame.io (not bugs, need Leo's word): filtering comments by author or date.

## Test plan

Fixture: tests/fake-render/fake-render.sh as TOGEDA_RENDER. Its `music` groove rows use "x" but togeda-render
writes K, S, H, so groove, drumChanges and --drums-to read empty under it: fix the fixture before testing them.
WAVs: 48 kHz 16-bit mono sines written by the test (pcm_of reads 48 kHz WAV without togeda-render).

| Rules | Kind | Setup |
|---|---|---|
| COL-1, COL-2 | integration | P; compare .togeda bytes before and after a failing run |
| COL-3, COL-5, COL-6 | integration | P, --json and --dry-run variants of comment, fx, offer |
| COL-4 | integration | P; `history` after fx add, TOGEDA_THREAD=abc |
| COL-7, CMT-18 | integration | two projects, TOGEDA_GUARD=<Q dir>, TOGEDA_ASK |
| CMT-1 to CMT-6 | integration | P with comments at bars, a range, a track, @mentions, a reply, a resolved one |
| CMT-7, CMT-9, CMA-6 | integration | P + midi-track + midi clip with 2 notes; delete the clip |
| CMT-8, CMA-7 | integration | P + fx add Test:Bridge:Gain:1; then fx remove |
| CMT-10 | integration | P; comment on Audio 1, delete Audio 1 |
| CMT-11, CMA-8 | integration | P + picture anim.svg --to P --attach (24 fps meta) |
| CMT-12 | integration | P; comment at 5, `delete-time`/insert silence before it |
| CMT-13, CMT-14 | integration | P with 3 comments; parse CSV; read MIDI header (MThd, 0x03C0) and FF 06 markers |
| CMT-15 | integration | P with a code picture, --csv |
| CMT-16, CMT-17 | integration | P; bad folder; no picture |
| CMT-19, CMA-15, RPL-11 | integration | P; `json` before and after |
| CMA-1 to CMA-5, CMA-9 to CMA-14 | integration | P |
| RPL-1 to RPL-10 | integration | P with one thread; __dump for stored choices |
| CMA-16 to CMA-20 | integration | P; own and `--by other` comments and replies; --dry-run --json |
| RPL-12 to RPL-14 | integration | P; a thread resolved with --done, then --reopen with and without words |
| OFR-1 to OFR-10, OFR-12 to OFR-14 | integration | P + import take1.wav; take2 (half level), take3 (tenth, 8 s) |
| OFR-11 | integration | P + Test Gain; two --state files |
| OFR-15 | mac-only | Freesound key, plug-in host |
| FX-1 to FX-12 | integration | P + Test:Bridge:Gain:1 x3, Keys MIDI track + Test:Bridge:Synth:1 |
| FX-13 | mac-only | plug-in host, Omnisphere |
| FX-7 units | mac-only | daw-bridge-headless |
| PIC-1 to PIC-9 | integration | anim.svg (viewBox, togeda meta), page.html (data-*), shots.cut, bad files |
| PIC-2, PIC-3 | unit | cut_list::read_code on strings |
| PIC-10 | mac-only | a real .mov and togeda-picture |
| VID-1 to VID-16 | integration | P + video file shots.cut; take1.wav for env; a dummy c.mov for add |
| VID-17 | mac-only | togeda-picture (export --dry-run is integration) |
| HEAR-1 to HEAR-4 | integration | fake render; any file named ref.wav |
| HEAR-5 | integration | fake render `features`; a folder with a.wav, b.wav, bad.wav |
| HEAR-6 | integration | HOME=<tmp>, TOGEDA_PATTERNS=<tmp> |
| HEAR-7 to HEAR-9 | integration | a folder of named WAVs ("Kick 120bpm Am.wav"); fake render `beats`, `analyze-wav` |
