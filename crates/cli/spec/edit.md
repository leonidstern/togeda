# togeda edit commands: spec

How the editing commands of `togeda` (crates/cli) must behave: clips, audio, time, tempo, sections, scenes, warp,
mix, sends, automation and DAWproject export. Checked against the code on 2026-12-02 with a debug build on Linux.
Rules state the intended behavior; where the code differs, the rule id is under Gaps.

Commands here: import, move, copy, split, trim, gain, fade, heal, cut, reverse, consolidate, normalize, strip,
hits, quantize-audio, time, tempo, section, scene, warp, mix, send, auto, export --dawproject.

## Common rules

- COM-1: A bar position is `bar[.beat[.sixteenth]]`, counted from 1: `1` is the project's start, `5` is bar 5's
  downbeat, `5.2` its second beat, `5.2.3` that beat's third sixteenth. `:` and a space also separate. `0`,
  negatives, `1.0` and words are refused with `"<x>" isn't a bar position`.
- COM-2: A beat past the bar's beats (`1.5` in 4/4) or a sixteenth past 4 is refused, not carried into the next
  bar.
- COM-3: Positions are printed as `bar.beat.sixteenth` (`3.1.1`), rounded down to the sixteenth.
- COM-4: A track is named by its id, its exact name, or its 1-based number among the tracks (returns by name only).
  An unknown one fails `no track "<x>"; tracks: 1 Audio 1, …`, exit 3.
- COM-5: A clip is named by `#<id>`, `<id>`, or its name (the first clip with it). Unknown: `no clip "<x>"`, exit 3.
- COM-6: Every write is one commit named `<agent>: <command and its arguments, without the project>`; `history`
  lists it (`spec: mix 1 --volume -3`). Before the save the old file goes to `Backups/Agents/`.
- COM-7: On any error nothing is saved: the .togeda's bytes are unchanged, even when earlier items of a list
  already succeeded in memory (`move #good #bad --at 3`).
- COM-8: Exit codes: 2 usage (a missing or malformed argument or flag value), 3 not_found, 4 locked, 1 failed (a
  well-formed request the project can't take: an edge past the file's end).
- COM-9: A write that changes nothing exits 1 and saves nothing. The message gives the command's own reason when
  it has one (`nothing to heal: …`, `tone2 in Verse was empty`), else `nothing changed (the same
  value)`.
- COM-10: `--dry-run` prints `would change:` and one line per change (`+ …`, `- …`, `~ what: a → b`), or `would
  change nothing`, and writes nothing: not the .togeda, not Backups, not Audio Files.
- COM-11: `--json` prints `{"ok":true,"command":…,"result":…,"changes":[…]}` (`"dryRun":true` with --dry-run);
  failures print `{"ok":false,"command","error","code","hint"}` on stdout with the same exit code. For these commands
  `result` is the plain text as a string, except `scene list` (an array).
- COM-12: A write whose changes reach bars of a section locked from Claude fails with `bars … are locked from
  Claude …; nothing saved`, exit 4.
- COM-13: Every change `--dry-run` or `changes` would show includes everything the command changed: track
  active/inactive, sends, Main's automation, Session View scenes and slots.

## import

Like: Pro Tools Import Audio to Track / Live drag from the browser.

- IMP-1: `import <p> a.wav` copies the file to `Audio Files/`, adds a new audio track named after the file's stem
  and a clip at bar 1; prints `a → a at 1.1.1  #<id>`.
- IMP-2: `--track <track>` puts the clip on that track; `--track new` makes a new one. `--at <bar>` places it.
- IMP-3: Several files: one line each, each on its own new track (or all on `--track`), all saved or none.
- IMP-4: The same bytes are stored once: a second import reuses the file entry and its name. Other bytes with the
  same file name are stored as `<name> 2.wav`.
- IMP-5: A WAV at any rate gets its length in 48 kHz frames: a 2 s 44.1 kHz WAV is a 2 s clip (`info` shows `2s`).
- IMP-6: A non-WAV file is read by `togeda-render probe` (mac-only); without the tool it fails `<name>: not audio`.
- IMP-7: A missing file fails `ENOENT: no such file or directory, open '<path>'`, exit 3; nothing saved.
- IMP-8: `--track` naming a MIDI track fails `<track> is a MIDI track: audio goes on audio tracks (--track new)`.
- IMP-9: A clip imported onto a track where clips already play replaces what lies under it (the covered parts of
  those clips go), as Pro Tools and Live do.
- IMP-10: With `--dry-run` or on any error, no file is copied into Audio Files.
- IMP-11: Without `--at`, a WAV with a BWF time stamp lands at its recorded time from the project's Start Timecode
  and keeps the stamp, as the app's import does; the last line says so ("Placed the file at its time stamp, from
  00:00:02."). `--at` wins over the stamp.
- IMP-12: A file is copied whole or not at all (a hidden part file first, then its name), and a one-shot trimmed
  out of a long silent WAV keeps the original's name ("Click.wav", track and clip "Click").

## move, copy

Like: Pro Tools Grid/Slip drag and Duplicate/Paste at a position; Live drag in Arrangement View.

- MOVE-1: `move <p> #c --at <bar>` moves the clip's start to that bar; its length, offset and sound stay; prints
  `<name> → <track> at <bar>`.
- MOVE-2: `--track <track>` moves it to that track at the same time (or `--at`'s). An audio clip onto a MIDI
  track, or into a group or VCA, fails with `… is an audio clip: it goes only onto audio tracks …`.
- MOVE-3: Several clips with `--at`: the earliest goes to the bar and the others keep their distance from it.
- MOVE-4: Neither `--at` nor `--track` is a usage error, exit 2.
- MOVE-5: Moving to where it already is changes nothing (COM-9).
- MOVE-6: A clip moved onto others replaces what it covers (IMP-9).
- MOVE-7: A clip with Lock Clip doesn't move: exit 1, nothing saved.
- COPY-1: `copy <p> #c --at <bar> [--track <t>]` adds a copy with the same file, offset, length, gain, fades and
  warp; the original stays; prints `<name> copied to <track> at <bar>  #<new id>`.
- COPY-2: A missing `--at` is a usage error, exit 2.
- COPY-3: Kind as MOVE-2. Overlaps as MOVE-6.

## split

Like: Pro Tools Separate Clip at Selection / On Grid / At Transients (Cmd+E); Live Split.

- SPLIT-1: `split <p> #c --at <bar>` cuts the clip there: the left part keeps the id and ends at the bar, the right
  part starts there with the source offset moved on; together they play the same audio. Prints `new clips: #<id>`.
- SPLIT-2: `--at` at or outside a clip's edges cuts nothing (COM-9). A cut that rounds to an edge is skipped.
- SPLIT-3: `--at 3,4` (a list) prints `separated 1 clip into 3 at 3.1.1, 4.1.1: #a #b #c`; the first piece keeps
  the clip's id.
- SPLIT-4: A track instead of clips means all its audio clips on the main lane (takes left out), for `--at` with
  one bar as with a list.
- SPLIT-5: `--every bar|beat|1/4|1/8|1/16|1/32|1/16t` cuts on that grid counted from each bar; `--from`/`--to` keep
  the cuts inside those bars; cuts within 10 ms of an edge are left out. With none left: `split: nothing to cut on
  the <grid> grid (…)`, exit 1. A grid it can't read is a usage error.
- SPLIT-6: Exactly one of `--at`, `--hits`, `--every`; none or two is a usage error, exit 2.
- SPLIT-7: `--hits` cuts 2 ms before each hit `togeda-render onsets` finds in each track's own audio;
  `--sensitivity 0-100` (default 50, clamped); `--lead <track>` uses that track's hits on every track and must be
  one of them; `--add`/`--remove <bar,…>` fix hits by hand (30 ms tolerance). Nothing moves.
- SPLIT-8: MIDI clips are refused: `<name>: split is for audio clips`.

## trim

Like: Pro Tools Trim tool, Trim Clip to Selection, slip with Control+Command drag.

- TRIM-1: `--start <bar>` moves the left edge there, in or out; the audio stays where it plays (the offset
  changes). Out it stops at the file's start.
- TRIM-2: `--end <bar>` moves the right edge; out it stops at the file's end. Both is Trim to Selection.
- TRIM-3: Prints `<name>  <start> to <end>` per clip.
- TRIM-4: `--start` at or after the clip's end fails `--start <x> is at or after <name>'s end (<bar>)`; `--end` at
  or before its start fails likewise. Exit 1.
- TRIM-5: `--slip <ms>` moves the audio inside the clip, later for +, earlier for -; edges and fades stay. It stops
  at the file's start or end and says so: `, audio later by 100.0 ms (the file starts there)`.
- TRIM-6: A slip that can't move at all fails naming the file's edge, not `nothing changed`.
- TRIM-7: None of `--start`, `--end`, `--slip` is a usage error. A Lock Clip clip fails `<name> is locked (Lock
  Clip): unlock it first`.

## gain, fade

Like: Pro Tools Clip Gain and the Fades dialog (Cmd+F, Batch Fades).

- GAIN-1: `gain <p> #a #b -6` sets (not adds) each clip's gain to -6 dB; prints `2 clip(s) at -6 dB`; `info`
  shows `-6 dB` on the clip line, `--json` `"gainDb":-6`.
- GAIN-2: The last word must be a number (`dB: a number, not "x"`, exit 2); no clips is a usage error.
- GAIN-3: Gain outside -60..+36 dB is refused (normalize keeps to the same range).
- FADE-1: `--in`/`--out <seconds>` set fade lengths (at the clip's playing speed when warped); `--shape
  lin|eqp|fast|slow` (also `linear`, `power`) sets both shapes, `--in-shape`/`--out-shape` one side.
- FADE-2: Fades longer than the clip together are scaled down to fit, keeping their ratio.
- FADE-3: A track means its audio clips on the main lane. Prints `faded N clip(s)`.
- FADE-4: `--xf <ms>` crossfades each edit where two clips of the track meet end to end (within a tick):
  `--place before` (default) lays it before the cut, `center`, `after`; `--link auto|eqp|lin` (auto: gain for
  pieces of one recording). With one clip given, both its edits; with several, only edits between them.
- FADE-5: A crossfade is no longer than the audio past the cut on each side (the handles) and the clips themselves.
  Prints `crossfaded N edit(s)`, joined with `and faded …` when both happen.
- FADE-6: Clips that meet but have no audio past the cut fail `not enough audio past the cut for a crossfade`, not
  `no clips meet here`.
- FADE-7: No length, shape or `--xf` is a usage error. `--json`/`json` shows `"fades":[in,out]` in seconds,
  `"crossfade"`, and `"crossfadeAfter"` for `--place after`.

## heal, cut

- HEAL-1: `heal <p> <#clip|track…>` joins pieces of one recording lying end to end: same file, channel, gain and
  warp, the next starting within a tick of the last's end and a frame of its source end. The first piece keeps its
  id; prints `healed into N clip(s): #…`. Like: Pro Tools Heal Separation (Cmd+H).
- HEAL-2: A piece with another gain, or moved away, stays apart. Gain lines and fades are merged.
- HEAL-3: Nothing to join fails `nothing to heal: no pieces of one clip end to end with the same gain`, exit 1.
- CUT-1: `cut <p> <track…> --from <a> --to <b>` clears [a, b) on those tracks: clips cut at the edges, other
  tracks, automation and sections untouched; prints `cleared 2.1.1 to 3.1.1 on Audio 1`. Like: Pro Tools Clear.
- CUT-2: `--close` also moves those tracks' later clips earlier by the length (Pro Tools' Shuffle delete);
  automation stays (Automation Follows Edit is off by default); prints `deleted and closed the gap …`.
- CUT-3: Missing `--from`/`--to`, or `--to` not after `--from`, is a usage error. An empty range changes nothing (COM-9).

## reverse, consolidate, normalize

- REV-1: `reverse <p> #c…` writes `<name> Reversed.wav` (32-bit float, 48 kHz) into Audio Files, holding the clip's
  part of its file reversed plus up to 2 s each side, and the clip plays it at the same place and length. Fades
  swap ends, the gain line and warp markers mirror. Like: Pro Tools AudioSuite Reverse.
- REV-2: Pieces of one file share one reversed file. Prints `reversed N clip(s): <name> #<id>, …`.
- REV-3: Reverse twice plays the original audio again (same samples).
- REV-4: With `--dry-run` no file is written (COM-10).
- CONS-1: `consolidate <p> <track…> [--from --to]` bounces the track's unmuted audio clips in the range (default:
  first clip's start to last clip's end) without its fader, pan, automation and plug-ins into `<first clip>
  Consolidated.wav`, and one clip named after the first clip replaces them. Needs togeda-render. Like: Pro Tools
  Consolidate Clip (Option+Shift+3), Live Consolidate (Cmd+J).
- CONS-2: Clips across the range edges keep their outside parts. Prints `<track>: N clips from <a> to <b> → #<id>
  (Audio Files/<file>)`.
- CONS-3: MIDI, group and VCA tracks, tracks with takes and tracks with no audio clips fail
  with a sentence naming the track.
- NORM-1: `normalize <p> <#clip|track…>` sets each clip's gain so its peak (over the part it plays, with its gain
  line) reaches `--peak` (default -1 dBFS); prints `<name>  clip gain +11.0 dB (peaks at -1 dBFS)`. Like: Pro Tools
  Normalize, done with clip gain so nothing is rewritten.
- NORM-2: `--loudest` changes every clip by the same dB so the loudest reaches the target; the balance stays.
- NORM-3: `--peak` outside -60..0 fails `--peak: -60 to 0 dBFS`, exit 2. Gains are kept to -60..+36, to 0.1 dB.
- NORM-4: All clips silent fails `those clips are silent: nothing to normalize`. A 48 kHz WAV is read directly;
  other files go through `togeda-render decode` (mac-only).

## strip, hits, quantize-audio

- STRIP-1: `strip <p> <#clip|track…>` keeps the stretches louder than `--db` (default -48, after clip gain),
  joins quiet gaps under `--silence` ms (250), drops loud bits under `--min` ms (50), keeps `--pre` 10 ms and
  `--post` 80 ms round each; pieces stay where they played. Like: Pro Tools Strip Silence (Cmd+U).
- STRIP-2: Prints `stripped 4.8 s of silence (under -48 dB): 2 clips left: #a #b`; the first piece keeps the id.
- STRIP-3: `--separate` cuts at those edges and keeps everything: `separated N clip(s) into M: …`.
- STRIP-4: `--from`/`--to` work only inside those bars. Nothing under the threshold fails `nothing under -48 dB to
  strip` (COM-9).
- HITS-1: `hits <p> <#clip|track…>` is read-only: `<track>: N hits (sensitivity 50%)`, then per hit `  <bar>
  <seconds> s  <dB> dB`. A hit on a clip's first frame counts. `--lead` lists only that track.
- HITS-2: Without togeda-render it fails `no togeda-render: …`, exit 3. `--json` gives
  `{"hits":[{"track","bar","seconds","db"}]}`.
- QA-1: `quantize-audio <p> <track…>` finds hits (the `--lead` track's, else all tracks') and moves them toward
  the `--grid` (default 1/16) by `--strength` (100) with `--swing` (0); every track is cut in the same places, 2 ms
  before each hit. Like: Pro Tools Beat Detective (Clip Separation, Conform, Smoothing Fill and Crossfade).
- QA-2: Slices fill the gaps with `--xfade` ms (5) crossfades; `--no-fill` leaves gaps. The range's outer edges
  don't move: the first piece starts and the last ends where the audio did.
- QA-3: `--warp` places warp markers instead; a clip without Warp gets it on in Beats mode at the project's tempo
  there. Like: Live's warp markers, Logic Flex Time.
- QA-4: Prints `quantized N hits of M found on <tracks> (<a> to <b>), cut in the same places on each` or `…, with
  warp markers`.
- QA-5: `--grid` other than 1/N or 1/Nt is a usage error; `--lead` must be one of the tracks; a MIDI track fails
  pointing to `transform … quantize`; no hits fails `no hits found there (raise --sensitivity, …)`.

## time

Like: Pro Tools Insert Time / Cut Time (Event › Time Operations); Live Insert Time / Delete Time.

- TIME-1: `time <p> insert --at <bar> --bars n` inserts n whole bars at that bar in the whole project: clips from
  there move later, a clip across it is split and its right part moves, automation points, sections and time
  comments from there move. Prints `inserted 2 bars at 3.1.1`.
- TIME-2: `--seconds s` inserts that much time (rounded up to a tick); prints `inserted 1 s at 2.3.1`.
- TIME-3: `time <p> delete --from a --to b` takes [a, b) out: audio in it goes from every track and take lane,
  automation points in it go, later clips, points, sections and comments move earlier. A section starting inside
  moves to a, unless one starts at a already. Prints `deleted 3.1.1 to 5.1.1`.
- TIME-4: Tempo and signature changes after the point move with the time, so the music after it keeps its tempo. Inside a ramp, the tempo at every kept beat stays as it was (a ramp across a cut gets a point at the cut and a step to the tempo at its end, one tick later). A meter change after a range that isn't whole bars lands on the nearest bar line, as meter changes live on bar lines (a half bar out leaves it where it is, a half bar in moves it a bar later).
- TIME-5: Missing `--bars`/`--seconds`, `--to` not after `--from`, or another verb is a usage error, exit 2.
- TIME-6: Bars locked from Claude refuse it, exit 4.

## tempo

Like: Pro Tools Tempo ruler (Bars|Beats events), Logic tempo track.

- TEMPO-1: `tempo <p> 100` sets bar 1's tempo; decimals stay as typed (`99.5`); prints `100 BPM`. The tempo it has
  already is `the tempo is already 120 BPM: nothing changed`, exit 1 (COM-9).
- TEMPO-2: A tempo outside 20..999 is refused with that range, exit 2 (not clamped).
- TEMPO-3: `tempo <p>` lists: `bar 1: 120 BPM, 4/4`, each change `<bar>: 140 BPM` or `<bar>: ramps to 90 BPM`,
  then each signature `bar 9: 3/4`. Read-only, no commit.
- TEMPO-4: `<bar>=<bpm>` is a step there; `<bar>=~<bpm>` a ramp from the point before; a change at a bar that has
  one replaces it; `1=<bpm>` sets bar 1. Several in one run.
- TEMPO-5: `--sig 5=7/8,9=4/4` sets signatures on whole bars (d is 1, 2, 4, 8, 16 or 32); `1=` changes the
  project's signature. In one run signatures go in before tempo points.
- TEMPO-6: A tempo change set at a bar stays on that bar line when a signature change makes the bars before it
  shorter or longer.
- TEMPO-7: `--clear` removes every change, keeping bar 1's tempo and signature; new values in the same run follow.
- TEMPO-8: Unwarped audio keeps its seconds (its bars change), warped audio keeps its bars (WARP-6).
- TEMPO-9: A malformed point (`"5=abc": <bar>=<bpm> …`) or signature is a usage error, exit 2.

## section

Like: Logic's Arrangement track (move, copy, duplicate, delete sections); Pro Tools markers.

- SEC-1: `section <p> <bar> <name>` adds a section there; `"Verse @dark, sparse"` names it Verse with the note
  "dark, sparse"; no name is `Section`. Prints `section <name> at <bar>`.
- SEC-2: `section <p>` or `section <p> list`: `1 Intro  bars 1.1.1-3.1.1`, then `  @<note>` and `  (locked from
  Claude)` when set; a section ends where the next starts, the last at the end of the last bar with audio. No
  sections: `no sections`. Read-only.
- SEC-3: Sections are named by name (case-blind) or 1-based number; unknown fails `no section <x>; there are: 1
  Intro, …`, exit 3.
- SEC-4: `<s> note <text>` sets the note (`Verse @brighter`); no text clears it (`Verse: no note`).
- SEC-5: `<s> lock` locks it from Claude (`Verse is locked from Claude`); `unlock` fails exit 4 (only the person
  unlocks).
- SEC-6: `<s> duplicate` puts a copy right after it: every track's clips and automation in it, and the section
  with its name, note, color and lock; later material moves later by its length.
- SEC-7: `<s> delete` takes its time out of the whole project (TIME-3) and removes its marker.
- SEC-8: `<s> move|copy --to <section|n|bar|end>`: before that section, at that bar, or after the last section or
  bar of audio; copy leaves the original, move takes it out. A target inside it fails `--to is inside <s>`. No
  `--to` is a usage error.
- SEC-9: In `--to`, a number up to the count of sections is a section, a larger one a bar (`--to 2` with 5
  sections is section 2). Moving a section to where it is already changes nothing (COM-9).
- SEC-10: Duplicate, copy, move and delete keep automation's shape: the copied part plays the same curve as the
  original (points at its edges), and the material on either side keeps its own.
- SEC-11: These print the action and the new list: `duplicated Verse` then `n Name  bar <bar>` per section.

## scene

Like: Live Session View scenes; Logic Live Loops.

- SCENE-1: `scene <p>` or `list`: `no scenes`, or `1 Verse  Audio 1: tone8 #<id> · tone2: tone2 #<id>` (`(empty)`
  for none). `--json` result: `[{"id","name","slots":[{"track","clip","name"}]}]`. Read-only.
- SCENE-2: `from-sections` adds a scene per section after the existing ones; each track's clip that overlaps the
  section most goes in its slot cut to the section (MIDI with the notes heard there). Prints `made N scene(s) …`
  and the list.
- SCENE-3: `add <name> [--at n]` inserts at position n (`scene Drop added (1)`); `rename <s> <name>`, `delete <s>`
  by name (case-blind) or number.
- SCENE-4: `<s> --track <t> --clip #c [--loop on|off]` puts a copy of an arrangement or Session clip in the slot,
  replacing what was there; MIDI only on MIDI tracks, audio on audio (`<t> can't take that clip in <s> …`).
- SCENE-5: `<s> --track <t> --clear` empties the slot; an empty slot fails `<t> in <s> was empty` (COM-9).
- SCENE-6: `<s> --to-arrangement --at <bar>` puts the scene's clips on the timeline there, on their tracks, and
  clears what lay under them, as Paste does; prints `<s> at <bar>: N clips on the timeline …`.
- SCENE-7: Unknown scene fails `no scene "<x>": 1 …`, exit 3. Changes show in `--dry-run` (COM-13).

## warp

Like: Live's Warp switch, Seg. BPM and Warp Modes; Pro Tools Elastic Audio.

- WARP-1: `warp <p> #c on --bpm 120` turns Warp on with the clip's own tempo; prints `<name>: Warp on (complex, its
  tempo 120)`.
- WARP-2: `on` without `--bpm` uses the tempo the clip keeps; with none it fails `say its tempo with --bpm`.
- WARP-3: `off` plays it at its own speed again (`<name>: Warp off`); its kept tempo stays for the next `on`.
- WARP-4: `--mode complex|repitch|beats`, `--transpose <st>` and `--formants` change only what is given; the rest
  keeps the clip's current values (a new Warp starts as complex, 0, off).
- WARP-5: `--transpose` outside -48..+48 is refused (Live's range); a bad mode is a usage error.
- WARP-6: A warped clip keeps its bars when the tempo changes (120 → 60: bars 2-6 stay 2-6); an unwarped one keeps
  its seconds (bars 2-6 becomes 2-4).
- WARP-7: The last word must be `on` or `off` (`warp: end with on or off`, exit 2).

## mix

Like: a Pro Tools Mix window strip; Live's mixer.

- MIX-1: `mix <p> <track> --volume -6 --pan -0.5 --mute on` sets those; prints `Audio 1  -6 dB  pan -0.5  muted`
  (and `  inactive`); `info` shows `-6.0 dB  pan -0.5  muted`.
- MIX-2: `--active off|on` is Make Inactive / Active; `info` shows `inactive`, `--json` `"inactive":true`.
- MIX-3: `mix <p> main --volume -3` sets Main (`Main -3 dB`); `--active` on Main fails.
- MIX-4: Volume past the fader's range (-144..+12 dB) and pan outside -1..1 are refused, exit 2, naming the range
  ("volume is -144 to +12 dB"); nothing is clamped or stored as given.
- MIX-5: `--mute` with no value is on; a value other than on/off/true/false is refused (never unmutes).
- MIX-6: No flags prints the strip as it is, exit 0, nothing saved.
- MIX-7: Bad numbers fail `volume: a number, not "x"`, exit 2.

## send

Like: Pro Tools sends A-J (here A-D); Live's sends to Return tracks A-D.

- SEND-1: `send <p> <track>` lists `A Return A: off`, `B Return B: -3 dB pre`; no returns: `no returns (togeda return
  <project>)`. Read-only.
- SEND-2: `send <p> <track> <A-D|1-4|name> <dB>` sets that send; `off` turns it off; prints the list.
- SEND-3: `--pre` makes it pre-fader; a level change without it keeps the send's pre/post.
- SEND-4: A level above +12 dB is refused; a return can't send to itself.
- SEND-5: Unknown return fails `no return <x>; there are: A Return A, …`, exit 3; no level is a usage error.

## auto

Like: Pro Tools automation breakpoints and Hold; Live clip-free arrangement envelopes.

- AUTO-1: `auto <p> <track|main>` lists lanes `vol: 1.1.1=0 5.1.1=-6` (`(off)` when not read), or `<name> has no
  automation`. `auto <p> <t> vol` lists one lane or `no points`. Read-only.
- AUTO-2: `auto <p> <t> vol 1=0 5=-6 9=0` adds points (volume in dB, pan -1..1); prints the lane. Values past the
  lane's range are clamped and printed as stored (`+20` → `6`, `-500` → `-60`).
- AUTO-3: A point at a position that has one replaces it; it never adds a second point there.
- AUTO-4: `5=-6!` holds -6 from bar 5 until the next point, which jumps (stored as a pair of points at the next
  point's time). On the last point it has nothing to hold and is kept as a plain point.
- AUTO-5: `--clear` removes the lane's points; with `--from`/`--to` only those inside (both ends included), and
  the values just outside stay as they were (points at the edges).
- AUTO-6: `--shape duck|ramp|sine|triangle|saw|square --from --to` replaces the range's points with that shape
  (`--every`, `--low/--high` or `--depth`, `--start/--end` for ramps); no range fails `--shape needs --from <bar>
  --to <bar>`.
- AUTO-7: `<plug-in>/<parameter>` (plug-in by number, key or name on that track; parameter by id or name as `fx …
  show` lists them, else as typed when the host named none) writes the lane `fx:<slot key>:<param id>`, the same as
  the `fx:<slot>:<param>` form; both take 0..1, other values fail. No such plug-in: exit 3 naming the track's
  plug-ins; no such parameter (when the plug-in's parameters are known): exit 3.
- AUTO-8: A point without `=` is a usage error, exit 2. Main's automation shows in `changes`.

## export --dawproject

Like: Bitwig and Studio One's DAWproject export (Pro Tools users go through AAF instead).

- DAWP-1: `export <p> --dawproject [<out>]` writes a zip (`project.xml`, `metadata.xml`, `audio/<file>.wav`) to
  `<out>`, else `Bounced Files/<project>.dawproject`, and prints `{file, audioFiles, plugins, automationLanes,
  report}`.
- DAWP-2: The path may follow the flag: `--dawproject out.dawproject` writes there.
- DAWP-3: A DAWproject is the whole project: `--from`/`--to` with `--dawproject` is a usage error (exit 2) saying so,
  and are not in its usage; they stay for `--m4a`.
- DAWP-4: Read back by `editor_core::dawproject::import_new`, the project has the same tracks, clips (place,
  length, gain), Output routing, groups, returns, sends, faders and pans, and tempo map (steps, ramps,
  signatures); volume automation comes back on the same line as points every 2 beats.
- DAWP-5: Export is read-only: no commit, the .togeda unchanged. Audio is decoded by togeda-render (without it:
  exit 3).
- DAWP-6: Neither `--m4a` nor `--dawproject` is a usage error; an unwritable path fails with its errno words.
- DAWP-7: With `--json`, `result` is the object, not a string of it.

## bounce and export under a name

Like: a bounce's file name in Pro Tools' and Logic's Bounce dialogs (issue #950).

- NAME-1: `bounce <p> [<name>]`, `export <p> --m4a [<name>]` and `export <p> --dawproject [<name>]` take the name as
  the word after the project, `--out <name>`, or the word after one of their flags that take none (`--m4a "Final
  Mix"`); a bare name goes into `Bounced Files/` with `.wav`, `.m4a` or `.dawproject` added when missing; a name
  with a folder is a path, kept as given. Two names are a usage error. The result's `file` is the file written.
- NAME-2: With `--stems`, the name is the stems folder's, in `Bounced Files/`.
- NAME-3: A name already taken is a usage error (exit 2) naming it as `Bounced Files/<name>` and `--replace`;
  with `--replace` the file is written over. Default names are written over as before.
- NAME-4: A run asked from a comment (TOGEDA_GUARD) bounces under a bare name; a path outside the project is
  refused, the message saying exports go to Bounced Files under just a name.

## phase

- PH-1: `phase <p> [<track>…] [--from --to] [--within <ms>] [--align]` reads the tracks given (else every unmuted audio track)
  as heard stems. One track given is usage; a MIDI track is refused; fewer than two that play there fails with
  "nothing to read". `--within` is 0.1 to 50 ms (10 by default), else usage.
- PH-2: each pair: correlation at 0, the best lag within ±within (frames and ms; + is the second track late) and the
  correlation there; 0.3 or more in size at its best (either sign: a flipped one counts) is the same source. Same-source pairs say lined up (under 2 frames) or
  who is how many ms behind, polarity flipped when the best is negative, and the dB they lose summed when 1 dB or
  more, with `togeda phase <p> <a> <b> --align`; then the matrix at 0. Without `--align` it writes nothing.
- PH-4: `--align`: each group of one source (the first track left and every track it reads as the same source) lines
  up to the one heard first in one pass: the others slide their audio earlier inside their clips by how much later
  they are (2 frames or more; offset + lag; the clips keep their place and lose that at their end only where the file
  runs out), one step; no track moves later. Locked clips stay. Nothing to line up writes nothing and says so.
  `--json` adds `aligned`. The suggested fix line keeps a `--within` other than 10.
- PH-3: `--json`: `{tracks, withinMs, matrix, pairs: [{a, b, correlation, best, lagFrames, lagMs, sameSource,
  polarityFlipped, sumLossDb, verdict, fix}]}`.

## Gaps

- SEC-10: duplicate/copy/move add no edge points: the copy's curve and the curve round it change.
## Test plan

Integration tests run the built binary (`env!("CARGO_BIN_EXE_togeda")`) with `TOGEDA_NO_WINDOW=1
TOGEDA_AUTOSERVE=0 TOGEDA_NO_SERVE=1 TOGEDA_AGENT=test`, a temp HOME and a project from `togeda new`; WAVs are made
in the test (16-bit mono 48 kHz sine, 8 s = 4 bars at 120 BPM; a 44.1 kHz one; clicks every 0.5 s; a gated tone
loud only at 1-3 s and 5-6 s). "fake" means `TOGEDA_RENDER=tests/fake-render/fake-render.sh` (onsets, decode,
bounce). Unit tests call `crate::run` or the Editor in `src/` tests. Read results with `json` or `__dump`.

| Rule | Kind | Setup |
|---|---|---|
| COM-1, COM-2, COM-3 | integration | new project; `section` at `1`, `5.2.3`, `0`, `-1`, `1.0`, `x`, `1.5`, `1.1.5`; `section list` |
| COM-4, COM-5 | integration | two tracks; refs by id, name, number; a missing track and clip |
| COM-6 | integration | any write; `history` first line, `Backups/Agents` has one file |
| COM-7 | integration | `move #good #bad --at 3`; file bytes before and after |
| COM-8 | integration | each command's missing flag; check exit code 2 |
| COM-9 | integration | heal with nothing, scene --clear empty, strip on a loud tone |
| COM-10 | integration | `import`, `reverse` with --dry-run; Audio Files listing and file bytes unchanged |
| COM-11 | integration | `--json` on a write, a failure and `scene list` |
| COM-12 | integration | section locked; `time insert` inside it exits 4 and the file is unchanged |
| COM-13 | integration | `mix --active off`, `send`, `auto main`, `scene add` with --dry-run |
| IMP-1..IMP-5, IMP-7, IMP-8 | integration | WAVs above; a MIDI track via `midi-track` |
| IMP-6 | integration, mac-only | an .m4a with real togeda-render |
| IMP-11, IMP-12 | integration | a WAV with a bext chunk (stamp 2 s); a click in 20 s of silence |
| IMP-9, MOVE-6, COPY-3 | integration | clip at 1-5; import/move/copy a 1-bar clip to 3; check the first clip is cut |
| IMP-10 | integration | `import --dry-run`; Audio Files unchanged |
| MOVE-1..MOVE-5, COPY-1, COPY-2 | integration | two clips at 1 and 7; a second track |
| MOVE-7 | unit | clip locked through Editor `set_clip_look(lock)` |
| SPLIT-1..SPLIT-6, SPLIT-8 | integration | 8 s clip; `--at`, lists, track refs, `--every bar|beat|1/16t`, `--from/--to` |
| SPLIT-7 | integration (fake) | clicks WAV; `--hits`, `--lead`, `--add`, `--remove`, `--sensitivity 0` |
| TRIM-1..TRIM-7 | integration | 8 s clip at bar 3; start/end in and out, slips both ways, past the file |
| GAIN-1..GAIN-3 | integration | two clips; `info` and `json` gainDb |
| FADE-1..FADE-3, FADE-7 | integration | clip split at 3; read `json` fades |
| FADE-4, FADE-5 | integration | clip split at 3 (handles); `--xf 20` with each `--place` and `--link`; `__dump` xf/xs |
| FADE-6 | integration | two different files touching at bar 5 |
| HEAL-1..HEAL-3 | integration | split at 2,3,4; one piece with other gain; one moved away |
| CUT-1..CUT-3 | integration | two tracks, automation and a section; check they stay |
| REV-1..REV-4 | integration | 48 kHz WAV (read directly); compare samples of the reversed file; reverse twice |
| CONS-1..CONS-3 | integration (fake) | track split into pieces; `--from/--to` across a clip; a MIDI track |
| NORM-1..NORM-4 | integration | gated WAV (peak known); a silent WAV; `--peak 3` |
| STRIP-1..STRIP-4 | integration | gated WAV; check piece edges against 1 s, 3 s, 5 s, 6 s with pre/post |
| HITS-1, HITS-2 | integration (fake) | clicks WAV; also without TOGEDA_RENDER (exit 3) |
| QA-1..QA-5 | integration (fake) | clicks WAV on two tracks; `--grid 1/8`, `--warp`, `--no-fill`, `--lead`; outer edges |
| TIME-1..TIME-3, TIME-5 | integration | clips across and after the point, automation, sections, a comment |
| TIME-4 | integration, unit | tempo change at 7, insert 2 bars at 3; `tempo` lists it at 9; ramps and half-bar meter moves in crates/project/tests/range_tempo.rs |
| TEMPO-1..TEMPO-5, TEMPO-7, TEMPO-9 | integration | `tempo` set, list, steps, ramps, sigs, clear, bad values |
| TEMPO-6 | integration | `9=140`, then `--sig 5=7/8`; list shows bar 9 |
| TEMPO-8, WARP-6 | integration | unwarped and warped clip at bar 2; tempo 60; `info` bars |
| SEC-1..SEC-9, SEC-11 | integration | clips 1-5 and 5-9, sections 1, 3, 5; each verb |
| SEC-10 | integration | vol ramp 2=-3 6=-9; duplicate the section at 3; compare values at the same offsets |
| SCENE-1..SCENE-5, SCENE-7 | integration | two tracks, sections 1 and 3, a MIDI track |
| SCENE-6 | integration | clip 1-5, scene from section at 1, `--to-arrangement --at 3`; first clip ends at 3 |
| WARP-1..WARP-5, WARP-7 | integration | 8 s clip; `json` warp object after each step |
| MIX-1..MIX-7 | integration | two tracks; `info` and `json` |
| SEND-1..SEND-5 | integration | two returns via `return` |
| AUTO-1..AUTO-8 | integration | one track; plug-in lanes need `fx add` (mac-only for real plug-ins; fx: keys in a unit test) |
| DAWP-1, DAWP-2, DAWP-3, DAWP-6, DAWP-7 | integration (fake) | clip, automation; out path before and after the flag |
| DAWP-4 | unit | as `dawproject::tests::a_project_goes_out_as_dawproject_and_comes_back_the_same` (write_dawproject, import_new) |
| DAWP-5 | integration (fake) | file bytes and `history` unchanged after export |
| PH-1 | integration | one track, a MIDI track, a bad --within: usage |
| PH-2, PH-3, PH-4 | unit | `ops_phase::tests` (a late copy, an early one, upside down, different sources, past the window, the slide of a whole-file clip) |
