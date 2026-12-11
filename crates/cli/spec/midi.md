# MIDI commands: how they must behave

Group "midi" of the `togeda` CLI (crates/cli): midi-track, midi, notes, cc, scale, transform, bars, grid, alias,
copy-bars, harmony, midi-import, midi-export, role, score, plan, check, groove, vary, pattern, kit --tracks, tomidi.
Code: src/ops_mix.rs (midi-track, midi, notes), src/ops_midi.rs and src/midi.rs (the rest of the note work),
src/ops_music.rs and src/score_file.rs (score, plan, check, vary, groove, pattern), src/ops_kit.rs (kit --tracks),
src/ops_tomidi.rs (tomidi, on crates/project edit/tomidi.rs and transcribe.rs).
Judged as a long-time Pro Tools, Logic and Live user would; CLAUDE.md "MIDI tracks and the piano roll" and
"MIDI and audio stay apart" are the decisions behind it.

Words used below: a beat is a quarter note (960 ticks); "at" is beats from the clip's start (or from the first bar
of a `bars` range); pitch is a name with C3 = 60 (middle C), a GM drum name ("kick", "snare", "hat"…) or 0-127.
A run is `togeda <command> <project> …` with `TOGEDA_NO_WINDOW=1`, `TOGEDA_AGENT=<agent>`.

## Common to every command here

- GEN-1: a write that succeeds saves the project once and names the commit `<agent>: <command line as typed>`;
  `history` lists it newest first.
- GEN-2: on any error nothing is saved: the .togeda is byte-identical and no backup is written in Backups/Agents.
  This holds when some notes were already written in the same run (e.g. `bars --replace` with a bad second note).
- GEN-3: exit codes: 2 usage (a missing or malformed argument, an unknown tool, lane, role or value out of range),
  3 not_found (no such track, clip, section, file, saved part or pattern), 4 locked (the edit reaches a section
  locked from Claude), 1 failed (anything else). `--json` errors are `{ok: false, command, error, code, hint}`.
- GEN-4: `--dry-run` saves nothing and prints "would change:" with one line per change, or "would change nothing";
  `--json --dry-run` adds `"dryRun": true`. A note edit that moves, transposes or re-voices notes without changing
  their count must still be listed (e.g. `~ Keys: clip MIDI #id notes moved: 4`).
- GEN-5: `--json` on a write answers `{ok: true, command, result, changes}`; `changes` lists every change made,
  including note moves (see GEN-4).
- GEN-6: MIDI and audio stay apart. Notes, cc lanes, aliases and MIDI clips only on MIDI tracks; audio only on
  audio tracks. Each refusal names the clip or track and its kind, and nothing is saved.
- GEN-7: notes locked for agents (note value `lk`, or the clip's `nl`) are never changed, moved or deleted by any
  command here. A run that touched some prints on stderr "<n> locked note(s) left as it is / they are (locked for
  agents)" and still succeeds for the rest. A clip with `nl` refuses the whole note edit ("… is locked for agents:
  its notes stay as they are"), exit 1.
- GEN-9: a write reaching bars of a section locked from Claude fails with `locked` (exit 4) and the words
  "locked from Claude … nothing saved".
- GEN-10: note edits keep each note's id unless the note is deleted. Tools that rewrite a note (transpose, hold,
  strokes, feel, vary) keep the ids of the notes they keep, so comments on notes (`comment --notes #clip:id`) and
  two people's merges still find them.

## midi-track

Like: Pro Tools New Track › MIDI Track / Logic New Software Instrument Track / Live Insert MIDI Track.

- MTRK-1: `midi-track <p> <name>` adds a MIDI track at the end and prints `MIDI track <name> (<role>)  <id>`;
  `info` shows it with "MIDI". No name gives "MIDI".
- MTRK-2: `--after <track>` puts it right after that track; an unknown track is not_found (3), nothing saved.
- MTRK-3: the role comes from `--role`, else from the name: drum, beat, perc, kit → drums; bass, sub → bass; chord,
  keys, piano, rhodes, organ, comp → chords; lead, melod, top, hook, vocal → lead; pad, string, atmo → pad; else none.
- MTRK-4: `--role none` sets no role even when the name suggests one.
- MTRK-5: an unknown `--role` value is a usage error (2), nothing saved.
- MTRK-6: GM drum part names Kick, Snare, Hat, Clap, Ride, Tom, Crash, Shaker, Perc give the role drums.

## midi

Like: Pro Tools Create MIDI Clip / Logic Create MIDI Region / Live Insert MIDI Clip (Cmd+Shift+M).

- MIDI-1: `midi <p> <track> --at <bar> [--bars n]` adds one MIDI clip named "MIDI" (or `--name`) from that bar, n
  bars long (default 1), prints `MIDI clip on <track> at <bar>, <k> notes  #<id>`.
- MIDI-2: `--bars n` counts bars of the signature in force at each bar: two bars from a 3/4 bar are 6 beats.
- MIDI-3: `--notes '[{"pitch":"C3","at":0,"length":1,"velocity":90}]'` (or `--file notes.json`) puts those notes
  in; velocity defaults to 100; `notes` reads them back with the same pitch, at, length and velocity.
- MIDI-4: note fields are checked before anything is written: pitch (name, drum name or 0-127), at ≥ 0, length > 0,
  velocity 1-127, chance 0-1, range 0-126, repeats 1-16, curve −1..1, plays one of all, first, later, 1of2, 2of2,
  1of4, 3of4, 4of4. A bad one names the note ("note 2: velocity 200 (1-127)") and is a usage error (2).
- MIDI-5: `--loop <beats>` sets the clip's loop to its first that many beats, repeated to its end; `grid` shows the
  repeats and a note past the loop is not heard. `--loop 0` or less is usage (2).
- MIDI-6: on an audio track: "<track> is an audio track: MIDI clips go on MIDI tracks (togeda midi-track)", 1.
- MIDI-7: `--bars 0` or less is usage (2). An unknown track is not_found (3). A missing `--file` is not_found (3).
- MIDI-8: a new clip where a MIDI clip already starts or overlaps on that track's lane is refused (1, nothing saved),
  naming the clip: `Bass already has a MIDI clip there: #c12 "Bass 1" (bars 5-9): add notes to it with togeda notes
  <project> #c12 --add …`. Touching clips (one starts where the other ends) are fine; no clip is ever stacked.
- MIDI-9: a note starting at or after its clip's end would never play, so the clip is lengthened to the bar line after
  the last written note's end (`<clip> lengthened to bar N for notes past its end` on stderr). A loop (`ml`) that
  covered the whole clip grows with it; a shorter loop stays. Every clip of an alias group is lengthened the same
  way. If a clip would run into the next clip on its lane the run is refused (1, nothing saved), naming that clip and
  its bar. Applies to every command that writes notes into a clip (`midi --notes`, `notes --add`, `bars --add`, score
  writes). A note that starts inside the clip and rings past its end does not lengthen it.
- MIDI-10: `--dry-run` prints `+ <track>: clip <name> at <bar> #<id>` and saves nothing.

## notes

Like: Live's piano roll / Logic Event List / Pro Tools MIDI Event List.

- NOTES-1: `notes <p> <#clip>` (no edit flag) prints the clip's notes as a JSON list, read-only: `id, pitch,
  note, at, length, velocity`, plus `locked` (true), `chance` (<1), `range`, `repeats`, `curve`, `plays` when set.
  `--json` wraps the same list in `result`.
- NOTES-2: on a drums-role track `pitch` is the GM name ("kick", "snare", "hat"); elsewhere the note name.
- NOTES-3: `--ids a,b` reads only those notes.
- NOTES-4: `--add json` (or `--file`) adds notes as MIDI-3/MIDI-4 check them; prints `<clip>: <total> notes
  (<k> added)`.
- NOTES-5: `--remove id,id` deletes those notes; an id the clip doesn't have is not_found (3) naming the id.
- NOTES-6: `--clear` deletes every note (locked ones stay, GEN-7); `--clear --add` replaces the notes.
- NOTES-7: an audio clip: "clip <id> isn't a MIDI clip", 1. An unknown clip: `no clip "<id>"`, 3.
- NOTES-8: `--add` with JSON that isn't a list is usage (2).
- NOTES-9: at most 20,000 notes a clip; extra notes are dropped, and the output says how many went in.

## cc

Like: Live's MIDI envelopes / Logic MIDI Draw / Pro Tools controller lanes.

- CC-1: `cc <p> <#clip>` prints the clip's lanes as JSON by name ("Pitch Bend", "Mod Wheel", "Sustain", "CC 20"),
  each a list of [beat, value]; pitch bend −1..1, others 0-127. Read-only.
- CC-2: `cc <p> <#clip> <lane> --points '[[0,0],[4,127]]'` replaces that lane's points; prints
  `<clip>: <lane>, <n> points`. Lanes: pitch bend (bend, pb), pressure (aftertouch, at), mod (1), expression (11),
  sustain (sus, pedal, 64), volume (7), pan (10), brightness/cutoff (74), breath (2), or `cc N` / N for 0-119.
- CC-3: `cc … <lane> --clear` removes the lane.
- CC-4: values outside the range are clamped (pitch bend to −1..1, others to 0..127); a beat before 0 goes to 0.
- CC-5: lane 120-127 or an unknown word is usage (2) and lists the lanes. `--points` not a list of pairs is usage
  (2). A lane with neither `--points` nor `--clear` is usage (2), or reads that one lane.
- CC-6: an audio clip, a clip on an audio track, or a clip with `nl` is refused, nothing saved.

## scale

Like: Live 12 Scale Mode (clip and project scale) / Logic project key / Pro Tools Key Signature.

- SCALE-1: `scale <p> "A minor"` sets the project scale (meta `scale`: root 0-11, mode) and prints "A Minor";
  `info`'s header shows it.
- SCALE-2: short forms work: "Am" (A minor), "Eb" (E♭ major), "f# lydian"; names: Major, Minor, Dorian, Phrygian,
  Lydian, Mixolydian, Locrian, Harmonic Minor, Melodic Minor, Major Pentatonic, Minor Pentatonic, Blues; aeolian
  and ionian are minor and major. Roots print with ♯ and ♭.
- SCALE-3: `none`, `off` or `chromatic` removes it and prints "no scale".
- SCALE-4: anything else is usage (2) listing the names.
- SCALE-5: `scale <p>` with no word prints the current scale (read-only), "no scale" when none.

## transform

Like: Live 12 MIDI Tools (Quantize, Velocity Shaper, Spread) / Logic MIDI Transform (Humanize, Reverse Position,
Reverse Pitch, Double Speed, Fixed Note Length) / Pro Tools Event Operations (Quantize, Change Velocity, Change
Duration, Transpose).

- XF-1: `transform <p> <#clip | track> <tool> [flags]` runs the tool on one clip or on every MIDI clip of a track;
  `--ids a,b` limits it to those notes. Prints `<tool>: <n> notes written[ on <k> clips]`.
- XF-2: quantize: starts to `--grid` (default 1/16; 1/8t triplets; a number is beats) at `--strength` 0-1
  (default 1), measured from the clip's first bar line; `--swing 0-1` delays every second grid step by up to a
  third of a step; `--ends` also quantizes note ends; lengths stay otherwise.
- XF-3: quantize `--groove <name> --feel 0-1` moves notes to the kept groove's 16 offsets and pulls velocities
  toward its accents; an unknown groove is not_found (3) and lists the kept ones.
- XF-19: quantize (grid or groove) lands exactly where the piano roll's Quantize does (one shared
  `project::music`): a note half a step from a grid line goes away from the bar line it counts from, and `--ends`
  with a groove moves each end to its own 16th's place in the groove.
- XF-4: velocity: a ramp from `--from` (40) to `--to` (120) across the notes' starts (Logic Crescendo).
- XF-5: spread: velocities around their middle by `--width` % (100 keeps them), `--shift`, `--scatter`
  (seeded per note id); `--of chance` does the same to chance in % (100 % clears it).
- XF-6: fit: each note out of the project scale moves to the nearest scale note (down first on a tie); with no
  scale nothing moves.
- XF-7: humanize: starts by up to `--amount` beats (default 1/32 beat) and velocities by up to ±8, seeded by note
  id, so the same run gives the same result.
- XF-8: reverse: the notes mirrored in time within their own span (first start to last end); pitches stay.
- XF-9: invert: pitches mirrored between the lowest and highest; times stay.
- XF-10: stretch: starts and lengths times `--factor` (default 2, 1/64-64) from the first note.
- XF-11: length: every note `--length` beats long (default 1/16).
- XF-12: transpose: `--semitones n` (default 12) moves every note by plain semitones, scale or not. `--in-scale
  [--steps n]` (default an octave of the scale's notes) moves each note by notes of the project's scale; a note off
  the scale first goes to the nearest scale note below, then steps. `--in-scale` with no project scale is a usage
  error saying to set one with `togeda scale`; `--steps` without `--in-scale` and `--in-scale` with `--semitones` are
  usage errors too. A note that would leave 0-127 makes the run refuse (usage), never squash notes onto 0 or 127.
- XF-13: thin: removes notes more than 1/8 of a grid step off `--grid` (default 1/8), in `--bars a-b` (default all).
- XF-14: hold: joins a repeated pitch into the note before it when the gap is at most `--gap` beats (default 0.5);
  prints how many joined.
- XF-15: strokes: push and pull velocities (`--push 100 --pull 62`), per-step lean in ms, `--breathe n --rest k`
  rests the last k steps of every n-th bar, `--ghost` chance on pulls, `--fill` adds a 4-note fill before the clip's
  last bar line. Seeded: same input, same output.
- XF-16: feel: `--take <drummer take | saved part | style> [--amount 0-1] [--as kick|snare|hat|all]` lays the take's
  timing and accents on the notes; `--as` defaults from the track name; a credit for a CC BY take goes into Notes.
  It takes a track as well as a #clip, like the other tools.
- XF-17: an unknown tool is usage (2) and lists the tools; a bad `--grid` is usage (2); a track with no MIDI clips
  is not_found (3); an audio clip is refused (GEN-6).
- XF-18: tools keep each note's id, chance, range, repeats and lock (GEN-10).

## bars

Like: Pro Tools MIDI Editor with a timeline selection / Logic piano roll on a marquee.

- BARS-1: `bars <p> <track> <5-8>` (or `5`) prints the track's notes starting in those bars as JSON: `id, clip,
  pitch, note, at, length, velocity` (+ `locked`, `chance`), `at` in beats from the first bar, sorted by at then
  pitch. Read-only.
- BARS-2: `--add json` puts notes at beats from the first bar into the clip under each note; with no clip there
  it makes a MIDI clip over exactly those bars.
- BARS-3: a note landing past the end of the clip it goes into extends that clip (MIDI-9); it is never written where
  it can't play.
- BARS-4: `--clear` deletes the notes that start in those bars; notes that start earlier and ring in stay.
- BARS-5: `--replace json` is `--clear` then `--add`, one commit. Prints `bars <r> on <track>: <k> taken out, <m> put in`.
- BARS-6: a bar range like 0-2, 3-2 or "abc" is usage (2). An audio track is refused (GEN-6).

## grid

Like: Logic Step Sequencer / Live's drum roll / a drum machine's step view.

- GRID-1: `grid <p> <5-8>` (default 1-4) prints every MIDI track's notes as rows by pitch (high to low), a column
  every 16th (`--step 1/8` etc.), bar lines with bar numbers: X velocity ≥ 100, x 60-99, o < 60, - held, . rest.
- GRID-2: what it shows is what plays: loops repeated, notes past a loop or clip end left out, muted notes left out.
- GRID-3: on a drums-role track rows are named by GM drum name.
- GRID-4: `--tracks Bass,Keys` limits it; an unknown track is not_found (3). A track with nothing in those bars
  says "(no notes in these bars)". Read-only.

## alias

Like: Logic MIDI region aliases / Bitwig Clip Aliases. Pro Tools and Live have none.

- ALIAS-1: `alias <p> <#a> <#b>…` links MIDI clips: all take the first-named clip's notes and loop; prints
  `linked <n>: <ids>`.
- ALIAS-2: the group's lead is its smallest clip id; a note edit on any member (`notes`, `bars`, `transform`) goes
  through the lead and every member shows the same notes with the same ids.
- ALIAS-3: `copy` of an aliased clip stays linked.
- ALIAS-4: `alias <p> <#a> --unlink` cuts that clip loose with the notes it played; the rest stay linked and later
  edits no longer reach it.
- ALIAS-5: fewer than two clips is usage (2). An audio clip in the list is refused naming it ("<clip> is an audio
  clip: aliases link MIDI clips"), never "nothing changed".
- ALIAS-6: a member with `nl` keeps its notes: an agent edit through the group is refused (GEN-7).

## copy-bars

Like: Pro Tools Duplicate / Repeat on a selection / Live Duplicate Time (Cmd+D).

- COPYB-1: `copy-bars <p> <track> <1-4> --to <bar>` copies the notes starting in those bars to start at that bar,
  same track (or `--track-to`), keeping relative time, pitch, velocity, chance, range, repeats and plays.
- COPYB-2: `--tool <tool>` with its flags runs any transform tool (transpose included) on the copy only; the velocity
  tool's ramp end is `--velocity-to` there, since `--to` is the bar.
- COPYB-3: prints `copied bars <a-b> to <c-d> on <track>: <k> taken out, <m> put in`.
- COPYB-4: a missing `--to`, or `--to` with no bar, is usage (2); an audio target track is refused (GEN-6); an unknown track is 3.

## harmony

Like: Logic 11 Chord Track detection / Live's chord-aware Fit to Scale display.

- HARM-1: `harmony <p> [<5-8>]` prints `scale: <name | none>` then a line per bar: bar, chord (C, Am, Bb7, Fmaj7,
  dim, aug, sus2, sus4; N for none), notes per track, out-of-scale notes, minor-second clashes between tracks,
  roughness and periodicity, close low voicings. Read-only.
- HARM-2: drums-role tracks, muted clips and take lanes are left out.
- HARM-3: "bass above C3: …" lists the bass part's notes above 60 (the bass is the role-bass track, else a track
  named bass, else the lowest track).
- HARM-4: `--json` gives structured rows (bar, chord, outOfScale, clashes, notes, rough, worst, periodicity, low,
  bassHigh), not the text in a string.

## midi-import

Like: Logic File › Import › MIDI File / Live drag a .mid / Pro Tools Import MIDI to Track.

- MIMP-1: `midi-import <p> <file.mid> [--at <bar>]` makes a MIDI track per part (named by the part, else the file
  and its number) with one clip from `--at` (default bar 1), whole bars long; prints `<track>: <n> notes  #<id>`.
- MIMP-2: a new track's role comes from its name as MTRK-3.
- MIMP-3: `--track <t>` puts every part onto that MIDI track; an audio track is refused (GEN-6).
- MIMP-4: not a MIDI file (no MThd): failed (1); an SMPTE file: failed (1) naming it; a file with no notes:
  failed (1); a missing file: not_found (3).

## midi-export

Like: Logic Export Selection as MIDI File / Live Export MIDI Clip / Pro Tools Export MIDI.

- MEXP-1: `midi-export <p> <out.mid> [#clip…]` writes a Type 1 file at the project's first tempo and signature, a
  part per track (clips of one track merged), times from the bar of the first exported clip; prints
  `<path> (<bytes> bytes)`. Read-only for the project. The help says "a part per track".
- MEXP-2: loops are written out as heard; muted clips and notes, and take lanes, are left out.
- MEXP-3: round trip: `midi-export` of one clip, then `midi-import` into a new project at bar 1, gives the same
  pitches, starts, lengths and velocities (to 1/1000 beat).
- MEXP-4: no MIDI clips (or only audio clips named) is not_found (3); the open project's own file as the output is
  refused (1) and it stays intact.

## role

Like: no direct DAW equivalent (Logic's Drummer/Session Player track types come closest).

- ROLE-1: `role <p> <track> <drums|bass|chords|lead|pad>` sets the track's role; prints `<track>: <role>`; `info`
  shows it. `none` removes it.
- ROLE-2: any other word is usage (2). `role <p> <track>` alone prints the current role (read-only).

## score

Like: no DAW equivalent: the composer's plan and a score file rendered to MIDI.

- SCORE-1: `score <p> --chords "1=Am 3=F" --energy "1=2 5-8=build 9=8" --cues 1.75s,4.25s=land` writes the plan
  (meta `scorePlan`) and prints `chords:`, `energy:`, `cues:` lines (each cue with its bar.beat). `--json` gives
  `{chords:[{chord,bar}], energy:[{from,to?,level}], cues:[…]}`. Chords without bars ("F Bb Am") go one a bar.
- SCORE-2: `score <p>` alone prints the plan, read-only. `--clear` removes it. `--add-cues` adds to the cues
  (duplicates within 1 ms dropped).
- SCORE-3: a bad chord, energy level (0-10, build, or a word) or cue is usage (2) naming it.
- SCORE-4: `--cue-track` writes the cues as C3 notes on a muted MIDI track "Cues" (replacing its clips); refused
  when that track has locked notes; with no cues it is usage (2).
- SCORE-5: `--cues picture` without a picture fails naming the fix.
- SCORE-6: `--file score.json` renders each part into one MIDI clip over the song on the part's track (made when
  missing, role from MTRK-3/MTRK-6, `track` renames the target), replacing that track's clips; prints
  `<bars> bars, <n> tracks:` and `<track>: <k> notes  #<id>`, then `new MIDI track <t>` lines. The file's chords,
  sections and cues become the plan and the sections.
- SCORE-7: `--keep` leaves the tracks' clips and adds beside them.
- SCORE-8: a part's `pitch: "root"` and `"chord"` follow the file's chords (voicings by name when given);
  `rest: ["4.3-5.1"]` removes notes in that span; `group` puts the track in a closed group; with no groups asked and
  8 or more tracks, tracks that share a name family are grouped unless `--no-tidy`.
- SCORE-9: a drum part with no pitch (Kick, Snare, Hat…) gets its GM note (36, 38, 42…) and the drums role, so
  harmony leaves it out.
- SCORE-10: JSON without `parts` fails (1) naming the guide; a missing file is not_found (3); a part whose track
  holds locked notes is refused unless `--keep`.

## plan

Like: no DAW equivalent: the person's notes for agents (section `@notes`) and locks.

- PLAN-1: `plan <p>` prints `plan: <key and> <bpm> BPM`, each section `Name (bars a-b): <note> · LOCKED from
  Claude`, the Words list and the locked bars. Read-only. `--json` follows `togeda schema plan`.
- PLAN-2: `--note "Verse=dark, dry"` writes that section's note (what `section <bar> "Verse @dark, dry"` writes);
  an unknown section is usage (2) listing them.
- PLAN-3: `--lock Chorus` or `--lock 9-16` locks the section(s) from Claude (marker `noAgent`); bars before the
  first section, or with no section, are refused. Later writes there are locked (GEN-9). The CLI never unlocks.
- PLAN-4: `--mark` and `--phrase` are refused naming what to do instead.
- PLAN-5: tension is gone from the plan (Leo 2026-12-02): `plan` prints no tension, `--tension` and `--line` are
  refused like `--mark`, and older plans' tension is read but not shown.

## check

Like: no DAW equivalent: a rule check of the MIDI against the brief and the score plan.

- CHECK-1: `check <p>` reads rules from the project's Notes (`--rules <text>` instead): "in scale",
  "<part> below/above <note>", "no <part> in bars a-b", "max n notes a beat", "no low voicings"; prints
  `rules: …`, then "all kept" or `broken (<n>):` with one line each (`"lead below C3": A4 on Lead in bar 5`).
- CHECK-2: with a score plan it adds `score plan:` lines (chords by bar, a hit within 30 ms of each cue, energy by
  section, notes a bar per part, register, changes) and `off the plan (<n>):`. Muted tracks (the Cues track) count
  for nothing.
- CHECK-3: `--against <project>` compares parts and sections with that project; `--repeats n` sets the repeat
  check. It never writes the project.
- CHECK-4: no rules and no plan: one line saying what to add. `--json`: `{rules, broken, plan?: {lines, broken},
  together}`.
- CHECK-5: `--mix <wav>` (hearing a bounce) isn't built yet: in every case, with or without rules or a score plan, it
  fails "check --mix (hearing a bounce) isn't built yet" (exit 1) and saves nothing.

## groove

Like: Logic's Make Groove Template / Pro Tools Groove Quantize templates / Live's Extract Groove.

- GROOVE-1: `groove <p> save <name> --tracks Kick,Snare [--bars 9-12]` keeps those tracks' notes in those bars
  (default the whole song) in `$TOGEDA_PATTERNS/saved/<name>.json` (else ~/.togeda/patterns): kind drums (GM notes),
  bass or chords, bars, notes, per-16th feel, roots by bar. The project is not changed. Prints `<name>: <n> notes over
  <b> bars from <tracks> kept …`.
- GROOVE-2: `groove <p> list` prints one line per saved part, or "no saved parts yet".
- GROOVE-3: `groove <p> remove <name>` deletes the file; a missing name is not_found (3). `--dry-run` deletes nothing.
- GROOVE-4: no name or verb is usage (2); no `--tracks` is usage (2); an unknown track is 3; no notes there is 3.

## vary

Like: Live 12 Generators/Transformations (Recombine, Span) on one clip / Logic Drummer's variations.

- VARY-1: `vary <p> <#clip> [--busier] [--sparser] [--ghosts] [--accents beats|offbeats|shift] [--rotate n]
  [--swing 0.5-0.67] [--bar n] [--seed n]` rewrites the clip's notes; prints `<clip>: <n> notes → <m>`.
- VARY-2: the same flags and seed give the same notes; `--bar n` changes only that bar.
- VARY-3: locked notes stay as they are and are not also written again as copies.
- VARY-4: an unknown `--accents` value or a value out of range (`--busier`, `--sparser`, `--ghosts` 0-1, `--swing`
  0.5-0.67) is usage (2), never clamped; an audio clip is refused.

## bounce

- BOUNCE-1: `bounce` hands togeda-render the snapshot the app builds for the same project
  (`togeda_snapshot::song::input`), byte for byte: notes as played (chance, repeats), a kit's muted pads, the mix.
- BOUNCE-2: `--stems` writes no stem for a muted or Inactive track, nor for a track inside a muted or Inactive
  group, as Export (`project::silence::no_stem`); `--track` still bounces a muted track asked for by name.

## pattern

Like: Logic Drummer / Live's Groove Pool and drum-rack clips from a pack.

- PAT-1: `pattern <p> <name> [--at <bar>] [--bars n] [--track <t>]` puts a saved part (or a fetched drummer's
  take) into a new MIDI clip; prints `<name> on <track> at <bar>, <n> bars, <k> notes  #<id>`. Names match
  case-insensitively.
- PAT-2: a pitched saved part follows the plan's chords, or `--chords` from its bar; it says "follows the plan's
  chords" only when the plan's are used.
- PAT-3: drums go onto the project's own one-sound drum tracks (Kick, Snare, Hat…) when it has them and say what
  moved or was left out; else onto `--track`, else a track named by kind (Drums, Bass, Chords).
- PAT-4: a take's CC BY credit goes once into Notes and Credits.txt.
- PAT-5: an unknown name is not_found (3), with "togeda patterns fill …" for gmd-/egmd-/lean- names.

## kit --tracks

Like: Live Drum Rack from slices / Logic Quick Sampler; Togeda's Combine N Tracks into Kit.

- KITT-1: `kit <p> --tracks "UI Tap,UI Row" [--name <kit>]` prints each MIDI track pre-fader through its plug-ins
  (togeda-render), cuts the prints at the notes into pads of one AUSampler kit on a new MIDI track, and keeps the
  sources in a closed, inactive "<kit> Sources" group; one commit. Prints the kit line, one line per pad
  (key, name, hits, dB) and where the sources are.
- KITT-2: pads are named after their tracks, from key 36 up; the kit's clip plays each hit at its time.
- KITT-3: `kit <p> "<kit>"` lists the same pads (count and names as made); `--pad Tap=-3` sets a pad's level;
  `--mute/--solo` by pad name; `--update` prints the sources again into the same pads.
- KITT-4: an audio, group or VCA track in `--tracks` is refused (1); unknown is 3.
- KITT-5: no togeda-render: not_found (3) naming how to build it; nothing saved.
- KITT-6: `--dry-run` says what it would make and prints nothing to disk.

## tomidi

Like: Live's Convert Melody/Harmony/Drums to New MIDI Track, Logic's Flex Pitch to MIDI; Togeda's Convert to MIDI.

- TOMIDI-1: `tomidi <p> <#clip|track…> --melody|--drums|--beatbox|--chords` makes one new MIDI track right after each
  source track ("Vox Melody", "Loop Drums", "Mouth Beat", "Keys Chords"), its role set, one clip on whole bars; the
  audio is untouched; one commit. Exactly one kind flag; none or two is a usage error (2).
- TOMIDI-2: `--melody` notes come from one voice: tuning taken off (said in cents when 10 or more), velocities from
  the level, a held note with vibrato or a trill is one note, a slide belongs to the note it reaches; `--bend` writes
  the clip's pitch bend lane (±2 semitones); notes within 3/4 of a semitone of the project's scale (else a detected key
  with correlation ≥ 0.6) move onto it unless `--no-key`.
- TOMIDI-3: `--drums` puts hits on GM keys (Kick 36, Snare 38, Hat 42, Open Hat 46, Cymbal 49, Perc 39, toms by pitch
  on 41/45/48/50); `--beatbox` on Kick, Snare, Hat, Open Hat; `--chords` a major or minor triad a beat (bass 40-51,
  triad 55-67), the names in the line.
- TOMIDI-4: `--snap` (default 1/16, `off`) and `--amount` (0-100, default 50) move starts only; melody notes never
  overlap the next. `--sensitivity` 0-100 and `--shortest` 20-1000 ms; out of range is a usage error naming the range.
- TOMIDI-5: `--from/--to` bars take only that part of the clips; nothing inside is refused (1).
- TOMIDI-6: prints a line per new track (role, what was heard, note count, clip id, pitch bend points), the melody's
  unsure notes (sure < 0.5) with their bars, and the first 16 notes.

## Gaps

- COPYB-2: `--tool hold`, `thin` and `strokes` are still refused as "no tool" (transpose works).
- KITT-3: on Linux with the stand-in render, `kit <p> "One Kit"` says "0 pads", names pads "Kit Bass 2" three times
  and `--pad Kick=-3` finds no pad "Kick" though the kit was made with a pad Kick (check on a Mac).

## Test plan

Integration runs target/debug/togeda on a project made by `new` in a temp dir with HOME and TOGEDA_PATTERNS in it.
"locked notes" setup: a unit fixture (crates/project Editor, `edit_notes_full(…, agent=false)` with `lk: Some(true)`,
or the clip's `nl`), saved, then the binary run on it. "fake-render": TOGEDA_RENDER=tests/fake-render/fake-render.sh.

| Rule | Kind | Setup |
|---|---|---|
| GEN-1 | integration | any write, then `history` |
| GEN-2 | integration | `bars --replace` with a bad 2nd note; compare file bytes and Backups/Agents count |
| GEN-3 | integration | one bad value per command, read exit code and `--json` code |
| GEN-4, GEN-5 | integration | `transform quantize --dry-run --json` on off-grid notes |
| GEN-6 | integration | project with an audio clip (tiny WAV import) and a MIDI clip; cross every way |
| GEN-7 | integration | locked notes fixture; notes --clear, transform, vary, bars --clear |
| GEN-9 | integration | `section`, `plan --lock`, then `midi` into it: exit 4 |
| GEN-10 | integration | ids before and after each tool |
| MTRK-1..6 | integration | new project |
| MIDI-1, MIDI-3..7, MIDI-10 | integration | MIDI track |
| MIDI-2 | integration | `tempo --sig 2=3/4`, then `midi --at 2 --bars 2` |
| MIDI-8, MIDI-9 | integration | two `midi` at one bar; a note at beat 5 of a 1-bar clip |
| NOTES-1..8 | integration | MIDI clip with notes, a drums track |
| NOTES-9 | unit | 20,001 notes through edit_notes_full |
| CC-1..6 | integration | MIDI clip; an audio clip |
| SCALE-1..5 | integration | new project |
| XF-1..15, XF-17, XF-18 | integration | 1-bar clip with known off-grid notes; scale set for XF-6, XF-12 |
| XF-2..15, XF-19 values | unit | `midi::transform` on fixed notes (pure, no project) |
| XF-3 | integration | meta `grooves` written by unit fixture (or `music --groove-to`, mac-only) |
| XF-16 | integration | `groove save` first (TOGEDA_PATTERNS in temp) |
| BARS-1..6 | integration | MIDI track, a 2-bar clip |
| GRID-1..4 | integration | looped clip (`midi --loop 1`), drums track |
| ALIAS-1..6 | integration | two MIDI clips, an audio clip; locked fixture for ALIAS-6 |
| COPYB-1..4 | integration | notes with chance and repeats in bar 1 |
| HARM-1..4 | integration | `score --file` with chords, a bass and a drums track |
| MIMP-1..4 | integration | a .mid from `midi-export`; a WAV as a bad file |
| MEXP-1..4 | integration | round trip into a second project |
| ROLE-1..2 | integration | new project |
| SCORE-1..5 | integration | sections at 1, 5, 9 |
| SCORE-6..10 | integration | score.json like docs/dev/examples/labit-score.json, cut to 4 bars |
| PLAN-1..5 | integration | sections with an `@` note |
| CHECK-1..4 | integration | Notes with rule lines (`brief --add`), a score plan |
| CHECK-5 | mac-only | a bounce WAV (togeda-render) |
| GROOVE-1..4 | integration | TOGEDA_PATTERNS in temp |
| VARY-1..2, VARY-4 | integration | drum clip, fixed --seed |
| VARY-3 | integration | locked notes fixture |
| BOUNCE-1 | integration | a MIDI clip with a chance note; the stand-in togeda-render keeps the snapshot (FAKE_RENDER_DUMP) |
| BOUNCE-2 | unit | editor_core export tests `muted_and_inactive_tracks_get_no_stem_and_no_print` |
| PAT-1..3 | integration | a saved part from GROOVE-1; a project with Kick/Snare/Hat tracks |
| PAT-4, PAT-5 | integration | a fake take file in TOGEDA_PATTERNS (gmd-… JSON) |
| KITT-1, KITT-2, KITT-4..6 | integration | fake-render; two MIDI tracks of one-shots |
| KITT-3 | mac-only | real togeda-render and AUSampler (pad names and levels from the kit's state) |
