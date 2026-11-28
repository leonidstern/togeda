---
name: togeda
description: Make or change music in a Togeda project with no screen, through the `togeda` command line (headless). Use when asked to make, arrange, mix, edit, bounce or check a Togeda project or a .togeda file as an agent: import audio, tracks, clips, plug-ins, automation, warp, tempo, sections, stems, loudness, a delivery spec as project conventions.
---

# Togeda for agents

`togeda` edits a Togeda project's file directly, with the same project code
the app uses, and saves at once. No app or window is needed; the person's
open Togeda window brings your edits in by itself within about a second
(a version is saved before each of your runs, so they can go back).

Run it from the repo: `pnpm togeda <command> …` (or
`node web/scripts/headless/togeda.mjs …`). `pnpm togeda help` lists every
command; `pnpm togeda guide` prints this page.

## Before you start

- **Name yourself:** add `--agent <name>` (or set `TOGEDA_AGENT`) to every
  write. Your edits are then named "<name>: <command>" in History, in
  `togeda history`, and in Edit › Revert Agent Edit.
- **Your picture:** `--icon <file>` (or `TOGEDA_AGENT_ICON`): a small SVG, PNG,
  JPEG or WebP (up to 16 KB) the person's toolbar shows for you while you
  work; your initial otherwise. Only use a picture you may use.
- **Which project:** a project folder or its `.togeda`. The person's projects
  are in `~/Music/Togeda/<project name>/` (the folder the window keeps; File ›
  Show in Finder). A new one: `pnpm togeda new <folder> --name "<name>"`; from
  a template (its tracks, plug-ins and mix, no audio): `--from <project>`
  (`--sections` for its sections too).
- **Look first:** `togeda info <project>` lists tracks (numbered), clips with
  their `#id`, sections. `togeda json <project>` gives the same as JSON.
- **Read this page for the project:** `togeda guide <project>` prints this
  guide, then that project's conventions (track colors, Outputs and
  timebase by name; stem names; loudness target; in words and as JSON) and
  its shared Notes. Follow them, and check your work against them when
  you're done (`togeda conventions <project> --check`). See [Project
  Conventions](#project-conventions).

## How things are written

- **Bars** as the app writes them: `5` or `5.1.1` (bar.beat.sixteenth), from
  bar 1. `--to 17` means up to the start of bar 17.
- **Tracks** by name (`Bass`), number from `info` (`2`) or id; `main` for
  Main where it's allowed (mix, fx, auto).
- **Clips** by `#id` from `info` (quote it in a shell: `'#k1s27hKA'`).
- Volume in dB, pan -1 (left) to 1 (right), plug-in parameters 0 to 1.

## Commands

| What | Command |
|---|---|
| Audio in | `import <p> drums.wav bass.wav` (a track each, bar 1) · `--track Bass --at 9` |
| Tracks | `track <p> "Lead Vox"` · `return <p>` · `rename <p> Bass "Sub Bass"` · `delete <p> Bass` |
| Mix | `mix <p> Bass --volume -4 --pan 0.2 --mute off` · `mix <p> main --volume -1` · sends: `return <p>`, then `send <p> Vocals A -12` (`--pre`, `off`; `send <p> Vocals` lists them) |
| Clips | `move <p> '#id' --at 9 --track Keys` · `copy <p> '#id' --at 17` · `split <p> '#id' --at 5` · `gain <p> '#id' -3` · `fade <p> '#id' --in 0.01 --out 2` · `delete <p> '#id'` |
| Warp | `warp <p> '#id' on --bpm 92` (the clip follows the project's tempo) · `--mode repitch` · `--transpose -2` |
| Plug-ins | `plugins eq` (what's on this Mac) · `fx <p> Vocals add "Pro-Q 3"` (reads its parameters) · `fx <p> Vocals show 1` (names and values) · `fx <p> Vocals presets 1 hall` · `fx <p> Vocals preset 1 "Large Hall"` (its own presets) · `fx <p> Vocals` (list) · `bypass 1 on` · `move 2 1` · `param 1 <id> 0.5` · `remove 1` |
| Automation | `auto <p> Bass vol 1=0 9=-6 17=0` · `auto <p> Keys pan 1=-1 5=1` · `auto <p> Bass vol --clear --from 9 --to 17` · any plug-in parameter (0 to 1): `auto <p> Vocals "Pro-Q 3/Gain" 1=0.2 9=0.8` or `"1/gain"` · `auto <p> Bass` (every lane it has) · shapes over bars: `--shape duck --from 9 --to 17` (sidechain pump each beat, `--every 1/8`, `--depth 6`), `--shape ramp --start 0.1 --end 0.9` (a riser, a filter opening), `--shape sine --every 1/2 --low 0.2 --high 0.8` (also triangle, saw, square) |
| Song | `tempo <p> 96` · `section <p> 9 Chorus` · `section <p> list` · `section <p> Chorus duplicate` · `section <p> 2 move --to end` (or `--to Verse`, a bar) · `section <p> Bridge copy --to 33` · `section <p> Intro delete` (every track's clips and automation go with it) · `history <p>` |
| Mix help | `level <p> --target -20` (faders to a loudness per track) · `compare <p> ref.wav [ref2.wav…]` (next to references, averaged) · `compare <p> ref.wav --deep` (section by section, where full energy arrives, the drum pattern and swing, bass mono-ness and sidechain pumping, chord rhythm and progression, with commands to try) · `match <p> ref.wav` (an EQ on Main from the band differences: half of each gap, ±6 dB; Mac) · `ab <p> ref.wav [--from 9 --to 17]` (A/B clips at equal loudness for the person to hear) · `compare <p> --before` (did my last run help?) · `--with <backup or project>` |
| Bounce | `bounce <p>` (mix to `Bounced Files/`) · `--from 9 --to 17` · `--track Bass` · `--stems` · `--dry` (without plug-ins) · `export <p> --m4a` (AAC 256 kbps, Mac) · `export <p> --dawproject` (for other DAWs) |
| Conventions | `conventions <p>` (the project's rules, `--json`) · `--check` (what doesn't follow them) · `add`, `new-tracks`, `remove`, `stems`, `loudness`, `save-version`, `apply` ([Project Conventions](#project-conventions)) |
| Many at once | `batch <p> -` with one command per line on stdin (no project in the lines): one save, one name, one Revert |
| A reference as music | `music ref.wav` (tempo, key, chords by bar, sections A/B/A, each section's drum groove on a 16th grid with accents 1-9, drum fills, snare rolls and breaks by bar, swing, the energy map: loudness, brightness, width and low end per section with its builds and drops, bass and top line as notes, the top line's motifs and where they come back) · `--sections-to <p>` (its tempo and sections into the project) · `--build <p>` (a skeleton: tempo, sections, MIDI tracks Chords, Bass, Drums, Melody, to edit from) |
| The plan | `brief <p> "Like ref.wav: 124 BPM, Am F C G, 3 min"` · `brief <p> --add "Mood: dark"` · `brief <p>` (read it): the project's Notes, shared with the person |
| Picture (Mac) | `picture film.mov --frames <dir>` (rate, start timecode, cuts, a still per shot: look at them) · `--to <p>` (each cut's bar) · `--attach` (the project's picture with its cut marks) · `--markers` (a section per shot) |
| Plug-in sounds | `library map Omnisphere` (only when the person asks: maps its sounds, presets and readable library files, kept on this computer) · `library search dark pad` (names, folders, tags, descriptions) · `library` (what's mapped). Sounds marked "loads by name" load with `fx … preset`; the rest the person picks in the plug-in's own browser: suggest them by name |
| Patterns | `patterns techno` (Togeda's electronic rules: house, techno, trance, garage, breakbeat, dnb, dubstep, trap, electro, each with -fill -build -drop -break; bass-offbeat/rolling/acid/sub/reese; pads, stabs, arp-up, arp-updown, gate) · `patterns sources` (what's here), `patterns fill groove-midi` once, then `patterns funk --fill` (Groove MIDI: 1,138 real drummers' takes, CC BY; `patterns fill e-gmd` adds E-GMD's kit variants; `patterns clean <source>` removes one; `patterns fill lean` keeps the distilled core (loops no rule makes, distinct fills) even after the full sets are cleaned, `patterns 909`) · `pattern <p> techno --bars 8 --at 9` (in the project's key; `--key Am`) · `pattern <p> techno --feel hiphop --amount 0.6` (a drummer's timing and accents on it) · `pattern <p> gmd-… --loop --bars 8` (a take's main loop, repeated; `patterns` shows one take per group of takes sharing a loop, `--all` every one) · `pattern <p> algo --style rock` (each drum's rule drawn as the style plays it, learned from the drummers' loops; electronic styles are Togeda's own rows) · `pattern <p> algo --kick e5+2 --snare e2+4 --hats a332` (rhythm algorithms per drum: Euclidean `e5`, additive `a332`, every-n `n3+1`, deep `d5`, `comp:kick`, cellular automata `ca30`, `turing:0.2`, a style's probability grid `grid:funk`, `markov` from the drummers' loops, or 16 steps `x...x...`; `--seed`) · credits go to the Notes and Credits.txt |
| Song from scratch | `arrange <p> techno --key "F minor" [--melody]` (keeps the project's tempo and signature: `--bpm` for the genre's, `--sig 7/8`; `--bars 64` fits the form, `--form "intro 8, drop 16, break 4"` writes your own; `--steps 12` for a triplet grid; `--style techno+funk` mixes styles) (the genre's form as sections: drums with fills, builds, drops, breaks; a bass locked to the kick; chords; arps; house, techno, trance, garage, breakbeat, dnb, dubstep, trap, electro) · `vary <p> '#clip' --busier 0.3 --ghosts 0.5 --swing 0.58 --bar 8` (one bar different, ghost notes, accents, rotate) · `pattern <p> bass-on-kick` / `bass-in-gaps` (follows the Drums track) · `arp-euclid --hits 7` · `melody --seed 3` · `music ref.wav --drums-to <p>` (drums like the reference: the nearest real drummer loop) |
| Freesound | `library freesound warm pad --key Am --bpm 124 --loop` (Creative Commons sounds online: each with its license; `--cc0` for no-credit ones) · `--import <p> --pick 2` (into the project at its tempo and key; the credit goes into the Notes and Credits.txt). Tell the person when a sound is NC (not for commercial use) |
| Find similar | `similar ref.wav` (the closest files in your sound places, ~/Music and Freesound downloads by timbre, rhythm and harmony; `--in <folder>`, `--by timbre|rhythm|harmony`) · `similar <p>` (references closest to your mix) · `sounds kick --like ref.wav` (search results, closest first). First run reads every file (about 2,000 in 16 s), then it's cached |
| Find sounds | `sounds kick 808` (your Places, ~/Music, ~/Splice) · `--bpm 124 --key Am --max 8` · `--tempo` (measure it) · `--import <p> --pick 1,3 --at 9` (loops follow the project's tempo, and its key when Project Settings has a scale (`scale <p> "E minor"`); `--no-warp`, `--no-key` keep them as they are) |
| Look back | `diff <p>` (what the last run changed) · `--runs 3` · `--since 10m` · `history <p>` |
| Follow the person | `watch <p>` (their edits and other agents' as they happen) · `watch <p> --once --timeout 600` (wait for their next edit) |

Every command takes `--dry-run` (says what it would change, saves nothing)
and `--json` (one answer: `{ok, command, result, changes}`, or
`{ok: false, error}`).

MIDI tracks, notes and comments come with the piano roll (`togeda help`
lists them once they're in).

## Check your work (you can't hear it)

`togeda analyze <p>` (or `--from 9 --to 17`) gives the numbers in one go:
integrated loudness and loudness range, true and sample peak, clipped
samples, the low/mid/high balance (percent of energy under 250 Hz, 250 Hz to
4 kHz, above 4 kHz), silent stretches, mono compatibility (correlation and
how many LU quieter in mono), each section's loudness and each track's share
of the mix. With plug-ins on, the mix's numbers are from the printed bounce.
Read it before and after a change. `analyze` also gives ten octave bands
(dB against the whole), dynamics (peak-to-loudness, crest, punch, transients
a second), and the tempo and key it hears.

`togeda compare` puts all of that next to references (or the project before
your last run, `--before`), says what differs in words, how Spotify, Apple
Music and YouTube would play it, and suggests commands. The suggestions are
not run: try one with `--dry-run`, then run it, then `compare --before` to
see if it helped.

Or bounce and read the numbers:

1. `togeda bounce <p>` (or a section: `--from 9 --to 17`). It prints `lufs`
   (integrated loudness), `truePeak` (dBTP) and `samplePeak`.
2. A mix for streaming sits around -14 LUFS, a loud master -9 to -7; a true
   peak above -1 dBTP may clip on encoding. Togeda puts no limiter on Main.
3. Compare before and after: a change you meant to be heard should move the
   numbers (a muted track, a fader, a plug-in). Same numbers: check
   automation, which wins over the fader while it has points.
4. Per track: `--track <name>` or `--stems` (For Mixing; `--heard` for As
   Heard) and read each one's loudness.
5. `missing` in the result lists files the project uses that aren't in its
   Audio Files.

With plug-ins on, `bounce` prints them through Togeda's plug-in host (your
AU, VST3 and CLAP), exactly as the app's Export, Tail Until Silent included:
well under a second for a few chains. `--dry` leaves them out; `--app` has
the Togeda app print them instead (slower).

## Making something like a reference

1. `togeda music ref.wav` and `togeda compare <p> ref.wav` to read it; `togeda brief <p> "…"` the plan.
2. `togeda music ref.wav --build <p>`: a starting skeleton. Chords and sections are
   reliable; the drum groove is right on clear beats (kick, snare, hats; check
   the tempo it found first), with its accents as velocities and its fills and
   breaks in their bars; the top line follows the tune (check it); the bass is
   a rough guess: edit it.
   Copy the energy too: where the reference builds (`auto … --shape ramp` on a
   filter or the volume), drops and pumps (`--shape duck`).
3. `togeda sounds … --import <p>` for loops and one-shots that fit (tempo, key).
4. Edit, `level`, bounce, `compare --before` / `compare <p> ref.wav`, repeat.

## Project Conventions

A project's own rules, written by the people on it (Project Settings ›
Conventions in the window): tracks named `DX…` get a color, an Output and a
timebase; stems are named by a pattern; the mix has a loudness target.
`togeda track`, `import` and `rename` fill new and renamed tracks by them, as
the window does (only values not set by hand; a filled track isn't filled
again), and say so. `togeda bounce --stems` names stems by them (with
`stems-only on`, only the stem tracks the rules route to, as heard;
`--tracks A,B` or `--all-tracks` to choose otherwise), and `bounce` notes when
the mix misses the target. Nothing changes the audio.

- **Before:** `togeda guide <p>` (or just `togeda conventions <p> --json`).
- **After:** `togeda conventions <p> --check` lists what doesn't follow them:
  tracks with another color, Output or timebase than their rule; stems in the
  newest `Bounced Files/… stems` folder not named by the pattern, missing,
  or not a stem track with `stems-only on` (`--stems <dir>`); the newest mix's loudness (`--mix <wav>`). `ok: true`
  when all follow. Fix what it lists, or tell the person why not.
- **Write them** only when the person asks: `conventions <p> add "DX, Dialog"
  --color Sky --output "DX Stem" --timebase time`, `new-tracks --color Gray`,
  `remove <n|prefix>`, `stems "EP104_<stem>_v<version>.wav" --version 3`, `stems-only on`,
  `loudness -24 --true-peak -2` (or `off`), `save-version on`, and `apply`
  (fills existing tracks, the window's Apply to Existing Tracks).

**From a delivery spec (a PDF or an email):** read it for the names of the
stems and their routing (DX, MX, FX, BG…), the file naming, the loudness
(integrated LUFS and true peak, such as −24 LKFS / −2 dBTP for ATSC A/85 or
−23 LUFS / −1 dBTP for EBU R128), and what to deliver. Then:

1. Make the stem tracks the spec names if they're missing (`togeda track <p>
   "DX Stem"`, a group or a return).
2. One `conventions add` per stem: the prefixes its tracks use, its Output
   and, for picture work, `--timebase time`. Colors as the person likes, or
   leave them out.
3. `conventions stems` with the spec's file naming (`<stem>` is the track's
   name, `<project>`, `<version>`, `<n>`), `conventions stems-only on` so
   only the stem tracks are delivered, `conventions loudness`, and
   `save-version on` when the spec wants versions kept.
4. `conventions apply`, then `--check`, and tell the person what you set and
   what the spec asks that Togeda can't (a limiter, a specific dither).

## Many commands, fast

- `togeda batch <p> -` reads lines of commands and saves once: use it for any
  run of more than a few edits.
- `togeda serve` keeps projects open; send each command as a JSON array:
  `curl -s 127.0.0.1:47870 -d '["mix","<p>","Bass","--volume","-4","--agent","Claude"]'`
  (about 2 ms an edit).

## Be careful

- Every write saves at once (the file before your run goes to
  `Backups/Agents/`). Read `info` before deleting.
- A protected track refuses edits ("nothing changed"): don't work around it.
- Don't edit a project someone shared online without asking: its window asks
  the person before taking edits it can't send as theirs.
