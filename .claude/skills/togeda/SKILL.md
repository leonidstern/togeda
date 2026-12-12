---
name: togeda
description: Make or change music in a Togeda project with no screen, through the `togeda` command line (headless). Use when asked to make, arrange, mix, edit, bounce or check a Togeda project or a .togeda file as an agent: import audio, tracks, clips, plug-ins, automation, warp, tempo, sections, stems, loudness.
---

# Togeda for agents

`togeda` edits a Togeda project's file directly, with the same project code
the app uses, and saves at once. No app or window is needed; the person's
open Togeda window brings your edits in by itself within about a second
(each run is one named step they can undo with Revert Last Agent Edit).

**Never copy a project to try something.** No new project, no copied folder,
no "Song v2": offer a variant as a group inside the project (its tracks in
`togeda group <p> "Darker cut" <tracks>`, the idea not heard Inactive with
`togeda mix <p> "Darker cut" --active off`) or as variant scenes, and save a version first when you're about to change a
lot (`togeda version <p> "Before drums"`). `new` refuses a name that looks
like an existing project's copy.

**Keep the project folder lean.** It holds only the person's things: the
`.togeda`, Audio Files, Bounced Files, Backups, Picture. Bring
audio in only with `togeda import` (it keeps a sound once, and a one-shot in a
long silent WAV only as its sound); never copy files into Audio Files or into
folders of your own there. Prints for listening, analysis and A/B go to
Togeda's cache (`analyze`, `listen`, `compare` do that themselves); write a
WAV of your own only outside the project (`$TMPDIR`), and bounce into Bounced
Files only what the person asked to keep. `togeda clean <p>` lists what can go;
`togeda collect <p> --dry` lists what the project uses from outside its folder (collect only when asked).

**Look before you listen.** Printing plug-ins is the slow part. Checks of notes,
chords, structure and the plan (`check` without `--mix`, `notes`, `plan`,
`diff`, `info`) print nothing: use them first. When you listen, give the bars you
changed (`--from`/`--to`); after a whole bounce, any range is cut from its
prints, so measure several things then, before your next edit. `--dry` on
`analyze`, `masking` and `spectrum` measures without plug-ins (levels and
balance of the arrangement). Each print run says on stderr what it printed and
what came from the cache.

Run `togeda <command> …`: the Togeda app sets the command up when it starts
(`~/.togeda/bin/togeda`; add that folder to your PATH or call it by its path),
and `npm install -g @leonidstern/togeda` gives it on Linux and on Macs without
the app. In the repo: `cargo run --release -p togeda-cli -- <command> …`.
`togeda help` lists every command; `togeda guide` prints this page.

**A project link** the person pastes (`togeda://project/<id>/<name>`, from
Copy Link for Agent, or the project's `https://studio.togeda.app/p/<id>`)
works wherever a project folder does: `togeda info togeda://project/…`. It is
the folder the Togeda app keeps for that project on this computer. If it
says the project has no folder here, ask the person to open it in the
Togeda app once; a share link (`/p/<name>/<code>`) isn't a project link.

## Asked from a comment (Ask Agent, togeda tui)

When the person asks you from a comment in the app (or `togeda tui`), you run
headless on their Mac with one tool, this command line, and no web tools.
- **They may be listening while you work.** `togeda tui` plays the project
  live and each save is heard from the next bar: change the piece the comment
  is on (its track, notes or plug-in) in small saved steps, not one big run.
- **Tools first.** Every question about the song has a command that measures
  it: `listen`, `analyze`, `music`, `compare --deep`, `taste check`,
  `fx <p> <track> show <n>` (a plug-in's settings: reverb size, delay time,
  mix), `library search` / `library find Omnisphere …` (its own filters).
  Omnisphere's sound and effects: `fx <p> <track> patch|fxrack|effect <n> …`. Run it and quote its numbers; never answer from a
  guess, and never say togeda can't do something before `togeda help` and
  trying the command.
- **The plan first.** `plan .` is the person's intent: each section's bars and
  their note for you (what they typed after @ in its name, "Verse @dark,
  sparse"), what their words mean (Notes › Words),
  and sections locked from you (a run that changes them is refused). Keep to
  each section's note; write notes only when asked (`section . Verse note …`).
  (`check . --mix <wav>` isn't built yet.) `words .`
  measures bars kept as what a word means and holds sections with that word to
  them; `taste words` says what Keep and Revert taught per word asked.
- **References:** a link the person gave or asked about: `taste add "<name>"
  <link> --on-request` fetches and measures it (their ask counts). A file:
  `music <file>`, `compare . <file> --deep`.
- **The piece:** a comment made from a right-click points at a piece: some
  notes, a whole track, a plug-in, an automation lane, a slot or scene.
  `comments` lists it as `piece` with `read`, the command that reads exactly
  that (`notes . #<clip> --ids …`, `fx . <track> show <n>`, `auto . <track>
  …`). Change that piece and leave the rest; `diff . --comment <id>` says
  what changed since the person wrote it (`heard`). `comment … --notes
  #<clip>[:id,id]` or `--fx <n> --track <t>` points your own note at one.
- **Your own comments:** `comment . --edit <id> "<new words>"` and
  `comment . --delete <id>` change or remove only your own comments and
  replies (someone else's: exit 4); `reply . <id> --reopen ["<words>"]`
  opens a resolved thread again.
- **Choices:** `reply . <id> "<question>" --choice "<what>" --hint "<why>"
  … --recommend A`, each choice one short line without a letter or number
  (the app letters them).
- **Only togeda:** never suggest installing, allowing or running another
  program (yt-dlp, ffmpeg, a downloader): links are played in the browser by
  `taste add … --on-request`, never downloaded.
- **A command failed:** read its error, check the usage in `togeda help`, try
  again; tell the person only what still doesn't work.
- `togeda agent-brief` prints the system prompt such an agent gets: these
  rules, how things are written and every command's usage. `togeda help
  <command>` says what one does and its flags; `togeda guide <section>` reads
  one part of this guide (`--sections` lists them).

## Before you start

- **Name yourself:** add `--agent <name>` (or set `TOGEDA_AGENT`) to every
  write. Your edits are then named "<name>: <command>" in History, in
  `togeda history`, and in Edit › Revert Agent Edit.
- **Your picture:** `--icon <file>` (or `TOGEDA_AGENT_ICON`): a small SVG, PNG,
  JPEG or WebP (up to 16 KB) the person's toolbar shows for you while you
  work; your initial otherwise. Only use a picture you may use.
- **Which project:** a project folder or its `.togeda`. The person's projects
  are in `~/Music/Togeda/<project name>/` (the folder the window keeps; File ›
  Show in Finder). A new one: `togeda new <folder> --name "<name>"`; from
  a template (its tracks, plug-ins and mix, no audio): `--from <project>`
  (`--sections` for its sections too); from an Ableton Live Set:
  `--from <set.als>` (tracks, clips, MIDI, plug-ins; read the report's
  left-out line).
- **Look first:** `togeda info <project>` lists tracks (numbered), clips with
  their `#id`, sections. `togeda json <project>` gives the same as JSON.
- **With the person in the window** (the project open in the Togeda app):
  `togeda selection <project>` says what they have selected (tracks, a time
  range, clips, notes, the playhead), so "make this busier" means those bars.
  `togeda show <project> 17-25 [--track Bass] [--play]` selects bars in their
  window, scrolls there and plays them: say "listen here" with it. `togeda
  watch <project> --window` streams their edits, comments, play and stop and
  selection as they happen. Your edits mark where you are in their window in
  your color.

## How things are written

- **Bars** as the app writes them: `5` or `5.1.1` (bar.beat.sixteenth), from
  bar 1. `--to 17` means up to the start of bar 17.
- **Track names are unique** (a taken name gets the next free number: `Kick`, `Kick 2`; renaming onto one is refused; returns are `Return A` to `Return D`). **Tracks** by name (`Bass`; exact first, else any case when only one matches), number from `info` (`2`) or id; `main` for
  Main where it's allowed (mix, fx, auto).
- **Clips** by `#id` from `info` (quote it in a shell: `'#k1s27hKA'`).
- Volume in dB, pan -1 (left) to 1 (right), plug-in parameters 0 to 1.

## Commands

| What | Command |
|---|---|
| Audio in | `import <p> drums.wav bass.wav` (a track each, bar 1) · `--track Bass --at 9` |
| Tracks | `track <p> "Lead Vox"` · `return <p>` · `rename <p> Bass "Sub Bass"` · `delete <p> Bass` |
| Mix | `mix <p> Bass --volume -4 --pan 0.2 --mute off` · `mix <p> Kick --active on` (Make Inactive / Active) · `mix <p> main --volume -1` · sends: `return <p>`, then `send <p> Vocals A -12` (`--pre`, `off`; `send <p> Vocals` lists them) |
| Clips | `move <p> '#id' --at 9 --track Keys` · `copy <p> '#id' --at 17` · `split <p> '#id' --at 5,9,13` · `split <p> Drums --hits` (at every hit; `--every 1/16` on the grid; `--from 9 --to 17`) · `hits <p> Drums` (where they are, to `--add`/`--remove` some) · `trim <p> '#id' --start 5 --end 9` (in or out) · `trim <p> '#id' --slip 12` (ms) · `heal <p> Drums` · `cut <p> Vox --from 9 --to 11 --close` · `normalize <p> '#id' --peak -1` · `reverse <p> '#id'` · `consolidate <p> Vox --from 9 --to 17` · `kit <p> Drums --hits` (a drum kit in AUSampler on a new MIDI track: hits named Kick/Snare/Hat… on GM keys, alike hits one pad at their own velocities, `--alike 1` a pad a hit; on a Mac it checks the kit against the audio: timing, level, null; `--every 1/16` chops in order; no flag: a named pad a clip) · `tomidi <p> Vox --melody --bend` (audio heard as notes on a new MIDI track after its track, the audio kept: `--drums` GM keys, `--beatbox` Kick/Snare/Hat, `--chords` a chord a beat; `--snap 1/16|off`, `--amount 50`, `--no-key`; says the key and which notes it was unsure of, check those by ear) · `gain <p> '#id' -3` · `fade <p> '#id' --in 0.01 --out 2` · `delete <p> '#id'` |
| Warp | `warp <p> '#id' on --bpm 92` (the clip follows the project's tempo) · `--mode repitch` · `--transpose -2` |
| Plug-ins | `plugins eq` (what's on this Mac) · `fx <p> Vocals add "Pro-Q 3"` (reads its parameters) · `fx <p> Vocals show 1` (names and values) · `fx <p> Vocals presets 1 hall` · `fx <p> Vocals preset 1 "Large Hall"` (its own presets) · `fx <p> Vocals` (list) · `bypass 1 on` · `move 2 1` · `param 1 threshold -16dB` (its units: dB, 4:1, ms, a word; or 0-1; prints what the plug-in shows) · `remove 1` |
| Automation | `auto <p> Bass vol 1=0 9=-6 17=0` · `auto <p> Keys pan 1=-1 5=1` · `auto <p> Bass vol --clear --from 9 --to 17` · any plug-in parameter (0 to 1): `auto <p> Vocals "Pro-Q 3/Gain" 1=0.2 9=0.8` or `"1/gain"` · `auto <p> Bass` (every lane it has) · shapes over bars: `--shape duck --from 9 --to 17` (sidechain pump each beat, `--every 1/8`, `--depth 6`), `--shape ramp --start 0.1 --end 0.9` (a riser, a filter opening), `--shape sine --every 1/2 --low 0.2 --high 0.8` (also triangle, saw, square) |
| Song | `tempo <p> 96` · `tempo <p> 9=128 17=~90 --sig 13=7/8` (steps, a ramp into bar 17, a signature change; `tempo <p>` lists the map, `--clear`) · `time <p> insert --at 9 --bars 2` (or `--seconds 2.5`) · `time <p> delete --from 9 --to 11` (every track, comments too) · `comments <p> --mid notes.mid` (markers for Pro Tools' memory locations; `--csv` a spreadsheet; with a picture both carry its timecode) · `section <p> 9 Chorus` (`"Chorus @bright, full"`: after @ is its note for agents) · `section <p> list` (with notes and locks) · `section <p> Chorus duplicate` · `section <p> 2 move --to end` (or `--to Verse`, a bar) · `section <p> Bridge copy --to 33` · `section <p> Intro delete` (every track's clips and automation go with it) · `section <p> 2 rename Drop` · `section <p> Tail remove` · `section <p> Logo at 5` (the marker only, the music stays) · `history <p>` |
| Versions and ideas | `version <p> "Before drums"` (a named version, kept in the .togeda) · `versions <p>` · an idea is a group: `group <p> "Darker cut" <tracks>`, `mix <p> "Darker cut" --active off` (Inactive, not heard) · `fold <p> "../Song v2" --dry` (a copy folded in as an Inactive group: run `--dry` first and show the person; then without it, the copy's folder goes to the Trash) · a project with old alternatives gets them as groups on its first command (said on stderr) |
| Routing | `route <p> Bass --output Drums` (a group, a return or `main`; no flag says where it plays) · `group <p> Drums Kick,Snare` (a summing group; `--ungroup Drums`) · `vca <p> Band Drums,Bass` · `mix-group <p> Rhythm Kick,Bass` (linked volume, mute, solo; `--delete Rhythm`) · `tidy <p> [--dry]` (many similar tracks: one-shots into one AUSampler kit, the rest into closed groups by name, Whoosh A-D → Whooshes) · `kit <p> --tracks "UI Tap,UI Row" --name "UI Kit"` (MIDI tracks printed and cut at their notes into pads, sources kept inactive; `kit <p> "UI Kit" --pad Tap=-3`, `--mute Tap`, `--solo Row`, `--update`) · `commit <p> Vocals` (Commit Track: printed through its plug-ins onto "Vocals Committed", the original muted) · `fx <p> Drums rack 2 3 --name Glue`, then `fx <p> Drums macro Glue 1 0.4 --map 2/threshold --min 0.2 --max 0.8 --name Squash` (a rack's macro mapped and turned) |
| Clip edits | `strip <p> Dialog --db -45` (Strip Silence; `--separate` cuts only) · `quantize-audio <p> Kick Snare --lead Kick --grid 1/16 --strength 80` (Beat Detective; `--warp` for warp markers; `--add 5.2.3 --remove 6.1.1` fixes hits, as `hits` lists them) · `fade <p> '#id' --in 0.01 --out 0.5 --shape slow` · `fade <p> Dialog --xf 10 --place center` (crossfades where clips meet) · `process <p> '#id' --like Vocals/2` (Render with Plug-in: a track's plug-in with its settings, as a Clip FX step) |
| Mix help | `level <p> --target -20` (faders to a loudness per track) · `phase <p> [Kick In, Kick Out…]` (tracks of one source, like kit mics or DI and amp: polarity, the offset that lines them up, what they lose summed; `--align` lines them up) · `compare <p> ref.wav [ref2.wav…]` (next to references, averaged) · `compare <p> ref.wav --deep` (section by section, where full energy arrives, the drum pattern and swing, bass mono-ness and sidechain pumping, chord rhythm and progression, with commands to try) · `match <p> ref.wav` (an EQ on Main from the band differences: half of each gap, ±6 dB; Mac) · `ab <p> ref.wav [--from 9 --to 17]` (A/B clips at equal loudness for the person to hear) · `compare <p> --before` (did my last run help?) · `--with <backup or project>` |
| Bounce | `bounce <p>` (mix to `Bounced Files/`) · `--from 9 --to 17` · `--track Bass` · `--stems` · `--dry` (without plug-ins) · `export <p> --m4a` (AAC 256 kbps, Mac) · `export <p> --dawproject` (for other DAWs) |
| Many at once | `batch <p> -` with one command per line on stdin (no project in the lines): one save, one name, one Revert |
| A reference as music | `music ref.wav` (tempo, key, chords by bar, sections A/B/A, each section's drum groove on a 16th grid with accents 1-9, drum fills, snare rolls and breaks by bar, swing, the energy map: loudness, brightness, width and low end per section with its builds and drops, bass and top line as notes, the top line's motifs and where they come back, and the timbre: vibe words, layers, tone (centre, tilt, attack, sustain, noise, saturation, mud, sub) and space (wet, decay, predelay, early reflections, width low · mid · high)) · `--bars` (only tempo, bars, chords, sections and key: quicker on a first read) · `--sections-to <p>` (its tempo and sections into the project) · `--build <p>` (a skeleton: tempo, sections, MIDI tracks Chords, Bass, Drums, Melody, to edit from) |
| The plan | `brief <p> "Like ref.wav: 124 BPM, Am F C G, 3 min"` · `brief <p> --add "Mood: dark"` · `brief <p>` (read it): the project's Notes, shared with the person |
| Picture (Mac) | `picture film.mov --frames <dir>` (rate, start timecode, cuts, a still per shot: look at them) · `--to <p>` (each cut's bar) · `--attach` (the project's picture with its cut marks) · `--markers` (a section per shot) · `conform <p> new-cut.mov` (compares the cuts frame by frame and moves clips, automation, sections and comments per shot; `--dry-run` only says what would move) |
| Plug-in sounds | `library map Omnisphere` (only when the person asks: maps its sounds, presets and readable library files, kept on this computer) · `library search dark pad` (names, folders, tags, descriptions) · `library` (what's mapped). Sounds marked "loads by name" load with `fx … preset`; the rest the person picks in the plug-in's own browser: suggest them by name. Spectrasonics (Omnisphere, Keyscape, Trilian) load directly: `library filters Omnisphere` (library, category, type, genre, mood, timbre, soundsource, author…) · `library find Omnisphere dark --category Strings --mood Dark,Tense` · `fx <p> Chords patch 1 "Bow Flow Strings"` or `patch 1 --category Strings --mood Dark [--list 20]` (`--part 1-8`) · `fx … fxrack 1 "Majestic Hall" --to master` (part, layer:a-d, aux:1-4, master) · `fx … effect 1 PRO-Verb --preset Ambience --slot 2 --set P0=0.3` (settings by number) · `fx <p> Chords patch 1 --like Viatrium [--role pad] [--list 10]` (by the profile's vibe words; `taste check` prints the vibe) · `library sounds Omnisphere clean dark pad slow` or `punchy kick` (the sound map: `library sound-map`, `--long`, `--extra`; milliseconds, no rendering) |
| Material | `patterns sources` · `patterns fill groove-midi` once, then `patterns funk --fill` (real drummers' takes and fills, CC BY; `patterns fill e-gmd` adds kit variants; `patterns fill lean` keeps every distinct loop and fill after the full sets are cleaned) · `pattern <p> gmd-… --loop --bars 8 --at 9` (a take's main loop; onto the project's own Kick/Snare/Hat tracks when it has them) · `--feel hiphop --amount 0.6` (a drummer's timing and accents) · `groove <p> save "my keys" --tracks Rhodes --bars 12-15`, then `pattern <p2> "my keys"` (follows the plan's chords) or `--feel "my keys"` · credits go to the Notes and Credits.txt |
| Compose | You write the music: Togeda has no generators. `score <p> --file score.json` renders parts with bar patterns (`root`, `fifth`, `chord` voiced by name), notes on the film's cue names or seconds, swing and velocity per part, `group: "Rain"` per part (a closed group; at 8+ tracks it groups by name by itself, `--no-tidy` doesn't), rests, and helpers inside (`vary` ghosts so bars never repeat exactly, `feel`, `generate` a drummer's fill or a saved part): example docs/dev/examples/labit-score.json · `vary <p> '#clip' --ghosts 0.5 --bar 8` on any clip · `check <p> --against <reference project>` (density per part and section, swing, register, repeats, changes at the plan's bars) |
| Video (Mac draws) | The picture as a cut list you edit like code: `video <p> add film.mov --in 2 --out 6 [--xf 0.5]` · `video <p> title "Words" --from "bar 5" --to 8 size=0.07 box='"#000a"' anim='{"by":"word","in":"rise"}'` · `video <p> layer shape|box|image|adjust key=value…` · `video <p> key <layer> t=0 opacity=0` · `video <p> env --mix bounce.wav` then `follow <layer> scale low 0.2` · look, don't render: `frames --at 2,bar 9`, `sheet`, `strip 3 5`, `describe 4.2` · `check` (black, flash, text off frame or unreadable, cuts off the beat) · `diff` · `export` (once, keeps each stretch) · raw footage: `video <p> shots` (each shot's in/out, a still, brightness, still or moving) · to the music: `grid --by beat`, `snap --to beat|bar|cue`, `fit <shot> "bar 5" "bar 9" [--stretch]`, times like `cue hit` · a person's pin on the frame: `comments` lists what's `under` it, `video <p> spot <t> x,y` · `togeda schema video` for every field |
| Score plan | Decide first, then write: `score <p> --chords "1=Fmaj9 3=Bbmaj9 4=Am7 5=Gsus4" --energy "1=2 3=4 7-8=build 9=8 12=9 22=2" --cues 4.25s=land,16.25s=wide` (or `--cues picture`; `--cue-track` shows them; a score file fills it too) · `check <p>` (chords, a hit within 30 ms of each cue, each section's energy and its direction at the changes, notes a bar per part, repeats) |
| Scenes | `scene <p> from-sections` (a scene per section, as Make Scenes from Sections) · `scene <p> add "Drop B"` · `scene <p> "Drop B" --track Bass --clip '#id'` (a copy in the slot; `--clear`) · `scene <p> list` · `scene <p> "Drop B" --to-arrangement --at 9` (commit the variant the person picked) · MIDI clips on MIDI tracks, audio on audio |
| Sound options | When a sound is a matter of taste, offer a few instead of picking one or making copies: `offer <p> '#Hat Loop' a.wav b.wav freesound:412233 --why "drier" --why "more air"` (other audio for a clip: same place, length, fades; played as loud as the original) · `offer <p> "Drums Kit/Snare" s1.wav s2.wav` (a kit's pad) · `offer <p> Keys/Omnisphere --patch "Warm Rhodes" --patch "Felt Keys"` (a plug-in: `--preset`, `--state <file>`, `--now`) · `--cut take.wav@12.5-14.5` · `--bars 17-24` (where to listen) · `--list` · `--keep 2` (only when the person asked) · `--replace` · `--clear`. Up to 8 a place. Nothing heard changes: the person steps through them with ‹ › while playing and keeps one. Say what you offered in one line |
| Song from scratch | `brief` the plan, `score <p> --chords … --energy … --cues …`, then write `score.json` part by part and `score <p> --file score.json`; `listen`, `check --against` a reference project, fix, render again · `music ref.wav --drums-to <p>` (drums like the reference: the nearest real drummer loop, else its own rows) |
| Freesound | `library freesound warm pad --key Am --bpm 124 --loop` (Creative Commons sounds online: each with its license; `--cc0` for no-credit ones) · `--import <p> --pick 2` (into the project at its tempo and key; the credit goes into the Notes and Credits.txt). Tell the person when a sound is NC (not for commercial use) |
| Listen first | `listen <p>` (`--stock` too: audio that all but matches a library sound) (the song as a listener hears it, a line per 8 bars, `--every 4`: what comes in and goes out, lifts and drops, something new, nothing new for 16 bars; then monotony (still runs, exact copies, parts repeated note for note) and what happens at each section change: a fill, a riser, a gap, an impact, a reverse, or nothing) · `listen ref.wav` (a file the same way). Read it before judging a song or an edit |
| Taste | `taste add "<label or album>" ~/Music/Album/ ref.wav` (links like `https://youtu.be/…` or a Bandcamp album only when the person asked for them: add `--on-request`; they play through the sites' own players, hidden and muted, whole tracks, 5 at once) (a profile: each song's form, energy, groove, monotony and transitions, with their ranges; links are played by hidden muted players, whole tracks at 1x, each once, 50 a day per site) · `taste list` · `taste show <name>` · `taste check <p> <name>` or `compare <p> --taste <name>` (where yours falls outside their range, in words, with commands to try) · `taste learn` (what the person keeps and reverts, in words; from 10 decisions) · `taste rank <p> <comment id>` (rank your takes by it before they hear them; or `'#clip' --a … --b …`, or other versions of the project) · `taste decide <p> keep|revert` (the person's call from a terminal) |
| Find similar | `similar ref.wav` (the closest files in your sound places, ~/Music and Freesound downloads by timbre, rhythm and harmony; `--in <folder>`, `--by timbre|rhythm|harmony`) · `similar <p>` (references closest to your mix) · `sounds kick --like ref.wav` (search results, closest first). First run reads every file (about 2,000 in 16 s), then it's cached |
| Find sounds | `sounds kick 808` (your Places, ~/Music, ~/Splice) · `--bpm 124 --key Am --max 8` · `--tempo` (as heard: the name's tempo only when the audio doesn't say) · `--import <p> --pick 1,3 --at 9` (loops follow the project's tempo and key as heard, not as named, and say when the name was wrong; the key when Project Settings has a scale (`scale <p> "E minor"`); `--no-warp`, `--no-key` keep them as they are) |
| Loops from recordings | `loop jam.wav` (a long recording's 1-16 bar loops, best seam first: beat 1 by where chords and kicks change, bar lines moved onto the hits, seams lined up; tail cut or carried in, level, tone, chord, click, drift, repeats; `--beats 3` for 3/4) · `loop --in recs --save Loops` (every take's best loops as seamless WAVs named with bars, BPM and key, then `sounds --in Loops`) · `loop jam.wav --import <p> --pick 2` · `loop <p> '#id'` and `loop <p> '#id' --pick 1 [--times 4 \| --to 33] [--xf 15] [--track …] [--at …]` (the loop as a clip on its own track, warped to exactly its bars with a marker on each bar line, repeats crossfaded from the audio before it; `--wrap` lets a ringing tail play on over each seam). Use this, not split and copy by hand, for any loop cut from a take |
| Look back | `diff <p>` (what the last run changed) · `--runs 3` · `--since 10m` · `history <p>` |
| Follow the person | `watch <p>` (their edits and other agents' as they happen) · `watch <p> --once --timeout 600` (wait for their next edit) |

Every command takes `--dry-run` (says what it would change, saves nothing)
and `--json` (one answer: `{ok, command, result, changes}`, or
`{ok: false, error, code, hint}`). Branch on the code, never the words: `usage` (exit
2), `not_found` (3), `locked` (4: a section locked from Claude, nothing saved;
work around them), `busy` (5: try again shortly), `failed` (1); `hint` says
what to do next. `togeda schema
plan` and `togeda schema error` give the JSON Schema of those answers, and
`togeda schema commands [<command>]` every command's arguments and flags as JSON.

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

**One plug-in's effect:** `togeda analyze <p> --at Vocals/2` (a track and a
plug-in by number or name, `main/1` for Main's) prints the track's audio
through its chain up to that plug-in, then with it (the ones after it left
out), and says in words what it did here: loudness, peak, crest, low/mid/
high, the bands it lifts or cuts against the rest, width.
**What your run changed:** `togeda analyze <p> --vs` compares the mix now
with the mix before your last run (`--vs 3` runs, `--vs 10m`, or a backup
`.togeda`), in the same words, per section and track, with the edits.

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
4. Per track: `--track <name>` or `--stems` (For Mixing: pre-fader and
   centered; `--heard` for As Heard, with faders and pan) and read each one's
   loudness.
5. `missing` in the result lists files the project uses that aren't in its
   Audio Files.

With plug-ins on, `bounce` prints them through Togeda's plug-in host (your
AU, VST3 and CLAP), exactly as the app's Export, Tail Until Silent included:
well under a second for a few chains. `--dry` leaves them out.

## Making something like a reference

1. `togeda music ref.wav` and `togeda compare <p> ref.wav` to read it; `togeda brief <p> "…"` the plan.
   Its timbre lines choose the sounds: Omnisphere patches near its centre, attack and layers (`library sounds
   Omnisphere …`, `patch --map`), and a reverb as wet and long as its space says; `taste check` against it after.
2. `togeda music ref.wav --build <p>`: a starting skeleton. Chords and sections are
   reliable; the drum groove is right on clear beats (kick, snare, hats; check
   the tempo it found first), with its accents as velocities and its fills and
   breaks in their bars; the top line follows the tune (check it); the bass is
   a rough guess: edit it. "drums: none heard" means the reference has no drums:
   don't add any (its pulse is a pad's or a bass's movement, not a beat).
   Copy the energy too: where the reference builds (`auto … --shape ramp` on a
   filter or the volume), drops and pumps (`--shape duck`).
3. `togeda sounds … --import <p>` for loops and one-shots that fit (tempo, key).
4. Edit, `level`, bounce, `compare --before` / `compare <p> ref.wav`, repeat.

## Many commands, fast

- **A piece is a few calls, not dozens.** Notes and sounds are just MIDI and presets: write the
  whole thing first (one `score.json` with every part, plus one `batch` file for the tracks, patches,
  levels and automation), apply it with `score <p> --file` and one `batch`, then bounce the mix once.
  Don't build it command by command with thinking in between: a short spot should take about a
  minute, a few versions a few minutes (Leo 2026-12-02, "should be lighting fast").
- `togeda batch <p> -` reads lines of commands and saves once: use it for any
  run of more than a few edits.
- `togeda serve` keeps projects open; send each command as a JSON array:
  `curl -s 127.0.0.1:47870 -H "X-Togeda-Key: $(python3 -c 'import json,os;print(json.load(open(os.path.expanduser("~/.togeda/serve.json")))["key"])')" -d '["mix","<p>","Bass","--volume","-4","--agent","Claude"]'`
  (about 2 ms an edit). Your first `togeda` command starts one by itself in the
  background, so plain `togeda …` commands go through it after that, and it loads a
  project's plug-ins as soon as it first opens the project (`togeda warm <p>` does it now).
- With Omnisphere (or another Spectrasonics plug-in), only one plug-in host runs
  on this computer at a time: a bounce may say "waiting for the plug-in host". Let it wait.

## Omnisphere

- **Always the AU.** `fx <p> <track> add Omnisphere` adds the AU (patch, fxrack, effect and omni change an
  AU's saved settings; on a VST3 they fail). Never add it as "Omnisphere VST3".
- **Read the map, don't audition.** Its patches are already measured on this Mac (~/.togeda/libraries):
  pick with `library sounds Omnisphere <words>` (the sound map: low end, brightness, attack, length in
  numbers), `fx … patch 1 --map "<words>"`, `--like <profile>` or `library find` filters, and read the
  numbers before you load one. Don't render patches or settings to compare them; render once, the mix,
  when the parts are written.
- **Its own controls.** Shape the sound inside Omnisphere: `fx … omni 1 show`, `omni 1 set "Layer A >
  Filter Cutoff" 0.4`, its effects (`fx … effect`, `fxrack`, `library fx-vibes`) and, for a move over time,
  `fx … omni 1 link` then `auto` on the linked lane. Don't add another plug-in to do what Omnisphere does.
- Drums too, when the person asks for Omnisphere: its percussion patches, a track per sound.

## Devices you build (user devices)

When the person asks for an effect or a sound no plug-in they have does ("a delay that ducks under the kick",
"a thin square lead that opens with velocity"), write a device: a `.togeda-device` file (TOML) of Togeda's own
blocks plus one-sample math. It runs as the plug-in `Togeda:Device` and lives inside the project, so
collaborators hear it with nothing to install. Effects, instruments and MIDI devices. Togeda
ships no devices of its own: build what the person describes, never a stock one they didn't ask for.

```toml
name = "Ducking Delay"
by = "Claude"
[params]                       # the knobs, in this order
time   = { range = [10, 1000], unit = "ms", default = 375, curve = "log" }
duck   = { range = [0, 24], unit = "dB", default = 9 }
mode   = { choices = ["Clean", "Tape"], default = "Clean" }
[blocks]                       # any order; `out` is what it plays
dly = { kind = "delay", max_ms = 2000, time = "time", feedback = 0.4 }
env = { kind = "follower", input = "in", attack = 5, release = 200 }
sat = { kind = "saturate", input = "dly", drive = "mode == 1 ? 6 : 0" }
out = { kind = "mix", dry = "in", wet = "sat * db(-duck * env * 4)" }
```

- `togeda device blocks` lists the blocks, their inputs and the expr functions. Every input (a unison's
  voices and detune, an lfo's beats too) is a number or an expr in quotes reading params, blocks, `in`,
  `sidechain`, `sr`, `beat`, `bpm` (the tempo: a synced delay is `time = "60000 / bpm / 2"`), `cc(n)`. A
  choice knob reads as its index from 0 (`mode == 1` is "Tape"); it has 2 to 64 choices (every note value fits:
  `["1/4", "1/8", "1/16 T"]`), a menu on the card. A momentary button is `fire = { button = true }`: 1 while
  the person holds it on the card (or automation holds it), else 0 (a looper's Capture, a stutter's Hold). `history` and `counter` blocks build your own
  filters and step sequencers; `record` loops what it took. To cut lows hard, chain two `hp` filters (an `lp`
  taken away from the signal leaves most of them). To test a switch that should flip mid-signal, try a copy
  reading `beat` instead (a sample's `loop = "beat > 2 ? 1 : 0"`).
- **Named parts.** `[defs] spread = "detune * (1 + velocity)"` names a part any expr reads by name (in blocks,
  mods, displays, rules, the seq, other defs): it is put in where it is read, so a long formula is written once
  and several rules or blocks share it. Each use still counts toward that expr's 256 parts.
- **Sidechain.** A device that reads `sidechain` hears another track's clips, before its plug-ins, fader and
  mute (as a key input in Live or Pro Tools: a muted "ghost" kick still ducks, its fader doesn't change how much): `togeda device <p> <track> sidechain <n> Kick` (`none` turns it off). Its card has a Sidechain
  button for the person. Use `compress` with `key = "sidechain"` or a `follower` on `sidechain` for ducking.
- **Samples and tables.** `[samples] hit = "hit.wav"` (WAV beside the device file, kept inside the project)
  plays through `sample`, `grain` and `wavetable`; `[tables] steps = [0, 3, 7, 12]` through `table`.
- **Live granular.** `grain` with `source = "<a record block>"` instead of a sample plays what that record takes,
  live: `pos` is how far behind its write head (0..1 of its seconds), grains (up to 16 overlapping) keep clear of
  the head, and the record goes round keeping its last seconds. `rec = 1` is a granular delay, `rec = 0` freezes:
  `buf = { kind = "record", seconds = 4, input = "in", rec = "freeze == 0" }`, `g = { kind = "grain", source =
  "buf", pos = 0.05, size = 90, density = 60 }`. Many grains with little spray sound smooth; few or sprayed, grainy.
- **Modulation.** `[mods] wobble = "lfo1"` (-1..1, every 128 samples) moves other plug-ins' knobs: `device
  <p> <track> map <n> wobble "Pro-Q 3/Gain" --depth 0.5`, `unmap`. A `kind = "modulator"` device passes its
  sound through and only has `[mods]` (no `out`); it hears the track's notes (`note`, `velocity`, `gate`,
  `pressure`, `slide`, `cc(n)`) wherever it sits.
- **Displays.** `[display] gr = { kind = "meter", value = "env", range = [0, 1] }`, `scope` the same, `xy =
  { kind = "xy", x = "cutoff", y = "res" }` (a pad moving two knobs). Effects and modulators only.
- Only a `delay` may feed back into the blocks before it; any other loop is refused.
- `togeda device check <file>` names the line of a mistake and any knob or block nothing reads (a block neither
  `out` nor a mod or display hears: it costs CPU for nothing; a MIDI device's rules, arp and seq are never flagged). `togeda device test
  <file>` says what it played (an effect: a sweep, then noise bursts, or `--in <audio>`; an instrument or MIDI
  device: a fixed phrase, C3 = 60) and gives level, DC, how long it rings (to -60 dBFS; it listens past its longest delay or record, so a 20 s tap is heard), CPU, and what to check
  against the ask: the dip under the sidechain (a kick on every beat, or `--side <audio>`), each `[mods]`
  output's range and cycle in beats (it hears a device with mods for 80 beats; "moves but doesn't repeat" for a step or random), each display's range, a MIDI device's notes (start, pitch, velocity,
  length). `--set depth=12 --set mode=Tape` tries other knob settings, `--bpm` another tempo, `--out x.wav`
  writes what it played (32-bit float, at the `--in` file's rate, else 48 kHz; `--sr 96000` plays it at another; a MIDI device's notes as
  `.mid` or JSON). Run test after every change and fix every `!` line before you add it. Neither check nor test opens a project or starts a background serve.
- Stereo: every block runs once per channel with `in` that channel's input. `left` and `right` read the
  input's two sides from either channel, `channel` is 0 on the left and 1 on the right: mid/side is `mid =
  (left + right) / 2`, `side = (left - right) / 2`, back out `mid + side * (1 - 2 * channel)`; a widener can
  give a delay `time = "channel * 12"`.
- An `lfo`'s shape is fixed in the file; for a Shape knob mix two lfos with `?:`. `table` steps on the song's
  grid (`at = "beat * 4"`), not from the key press.
- `togeda device <p> <track> add <file>` adds it (one commit); `edit <n> <file>` replaces it with the next
  version (knobs of the same name keep their settings); `show <n>` prints its file. `togeda device save
  <file>` puts it in the person's My Devices (only when asked); `device list` lists them.
- Keep it light: at most 64 blocks and 32 knobs, and a CPU budget of 5 % of a core (20 % for an
  instrument, all voices together). A `delay` holds up to 20000 ms (`max_ms`), a `record` up to 120 s; all of a
  device's buffers (every voice's) stay under 64 MB at 48 kHz, taken when it loads; `check` says how much. Maths on knobs,
  numbers, `sr` and `bpm` only (and a `gain` or `mix` of such) is worked out once a block, not each sample: write
  `time = "60000 / bpm * mtof(note_knob) / 440"` freely; what reads `in`, a block or a note runs each sample (and once
  for each channel when it reads `in`, `sidechain`, `channel` or a block). `check`'s CPU is that estimate (an osc, lfo or fm costs about
  what a filter does: ten partials a voice times six voices is most of an instrument's 20 %); `test`'s is
  measured (an instrument's also with all its voices sounding, which is what the estimate counts) and says `!` when
  that is over the budget the estimate let through.
- An instrument has `kind = "instrument"` and `voices` (1-16, default 8); it goes first on a MIDI track and
  plays the track's notes. Each voice runs the blocks for one note and reads `note`, `freq`, `velocity` and
  `gate` (1 while held, the sustain pedal too), and from an MPE controller `pressure` and `slide` (0..1),
  `voice` and `voices`; end the sound with an `env` on `gate` (a voice is free again once gate is 0 and it is
  quiet, so a bell may ring on without one, as long as it dies away). Voices add up: the test's 10-note chord
  peaks about 10 dB over one note, so scale `out` for chords. The `osc` block is the
  oscillator (sine, tri, saw, square). `device test` plays it a phrase and flags a note that never stops.
- **Post stage.** A reverb, delay, compressor or saturator on the whole instrument goes in `[post]`: blocks that run
  once on the voices' sum (`in`, or `voices_out`), after them, and whose `out` is what the instrument plays. Its
  tail rings on after every voice is free (in `[blocks]` it runs per voice and stops with the voice), and its CPU
  counts once, not once a voice. It reads params and its own blocks, not a voice's names or blocks.

```toml
name = "Soft Square"
kind = "instrument"
voices = 6
[params]
bright = { range = [200, 8000], unit = "Hz", default = 1800, curve = "log" }
[blocks]
osc = { kind = "osc", shape = "square", freq = "freq", pw = 0.4 }
amp = { kind = "env", gate = "gate", attack = 8, release = 300 }
flt = { kind = "filter", input = "osc", cutoff = "bright * (0.4 + velocity)" }
dc  = { kind = "filter", type = "hp", input = "flt", cutoff = 20 }   # a pulse that isn't 0.5 carries DC
out = { kind = "gain", input = "dc * amp * 0.08" }                  # voices add up: room for a chord
[post]                                                               # once, on all the voices
glue = { kind = "compress", input = "in", threshold = -20, ratio = 3 }
echo = { kind = "delay", max_ms = 1000, input = "glue", time = "60000 / bpm * 0.75", feedback = 0.35 }
out  = { kind = "mix", dry = "glue", wet = "echo * 0.3" }
```

- A MIDI device (`kind = "midi"`) changes the notes before the instrument: chords, echoes, transposing,
  humanizing, chance, arpeggios. It has no blocks: each `[[notes]]` rule turns every played note into notes
  (`pitch`, `velocity` 0..1, `delay` in beats, `length` in beats, `repeat` 1-64 with `k` = 0.., `when` a
  condition; all rules' repeats add up to at most 256 notes of one played note; `hold = true`: its notes not
  started yet when the key is let go never start, so repeats stop on release; `on = "release"`: it plays when the
  key is let go, each note as long as the key was held unless it has a `length`), reading `note`, `velocity`, `k`, `rand` (0..1, new each time), `beat`, `bpm` and the knobs; a made note
  lasts its `length`, or with none (0) ends as long after its start as the played note did. `[arp]` (alone, or after rules) plays held notes one at a time (`order` up, down, updown, played,
  random; `rate` in beats, `octaves`, `gate` 0..1 of a step). It goes on a MIDI track, before the instrument.
  Rules read `[tables]` by index: `chords = [0, 4, 7, 11]` then `pitch = "note + chords[k]"` (the index wraps).
  **Memory between notes**: `[state] last = 60` (up to 16, each a number) is read by name in every rule and the
  seq; a rule's `set = { last = "pitch", n = "n + 1" }` writes them after each note it makes (`pitch` there is that
  note; all of a rule's sets read the states as they were before it). They start at their values when the device
  loads and on a reset (the song jumping), and keep theirs across `edit`. Voice leading: `pitch = "note + (abs(note +
  4 - last) < abs(note - 8 - last) ? 4 : -8)"`, then `set = { last = "pitch" }`.
  A `[seq]` is a step sequencer on the song's time that needs no notes in (it plays on an empty MIDI track while the
  song plays): `rate` in beats a step, `steps` before it starts over (default 16), and per step `pitch`,
  `velocity` 0..1, `length` in beats (0: half a step) and `when` (a rest or a Run knob: `when = "run == 1 &&
  gates[step] > 0"`), reading `step` (0..steps-1), `note` and `velocity` of the last key played (C3 and 100 until
  one is: keys only transpose it, they don't sound), `rand`, the knobs and tables. Each step goes through the
  `[[notes]]` rules as an arp step does (ratchets: a rule with `repeat`); a rule reads the seq's `step` too (an
  arp's: how many steps it played), so a second line can play on other steps: `when = "step % 4 == 2"`.
  `device test` plays a seq on an empty track (`--phrase` adds the test phrase).
  `device test` reports what its test phrase became and any note that never ends: the first 40 notes and how many
  more (`--all` lists every one; `--out notes.mid` or `--out notes.json` writes them all). Made notes on one pitch that
  overlap: a later one starts it again and only the last end stops it; two within 20 ms of each other (a chord's
  note on the played key, bounces landing together) join into one note lasting to the later end.

```toml
name = "Strum Up"
kind = "midi"
[params]
spread = { range = [0, 0.1], unit = "beats", default = 0.03 }
[[notes]]                        # the note itself
[[notes]]                        # a fifth and an octave above, a little later each, softer
pitch = "note + (k == 0 ? 7 : 12)"
velocity = "velocity * 0.8"
delay = "(k + 1) * spread"
length = 1                       # rings a beat, however short the key press
repeat = 2
when = "rand < 0.9"
```

```toml
name = "Eight Steps"
kind = "midi"
[params]
run = { choices = ["Stop", "Run"], default = "Run" }
[tables]
notes = [0, 3, 7, 10, 12, 10, 7, 3]
gates = [1, 1, 0, 1, 1, 0, 1, 1]
[seq]                            # plays while the song does, no keys needed
rate = 0.25                      # a sixteenth a step
steps = 8
pitch = "36 + notes[step]"
velocity = 0.8
when = "run == 1 && gates[step] > 0"
[[notes]]                        # every step a short ratchet of two
delay = "k * 0.125"
length = 0.1
repeat = 2
```

## Be careful

- Every write saves at once (the file before your run goes to
  `Backups/Agents/`). Read `info` before deleting.
- A protected track refuses edits ("nothing changed"): don't work around it.
- Don't edit a project someone shared online without asking: its window asks
  the person before taking edits it can't send as theirs.

## Report a problem

A bug, a wrong result or a command you needed and didn't have: open an issue
(search for one first). The Togeda app: https://github.com/leonidstern/togeda/issues. The `togeda`
command line: https://github.com/leonidstern/togeda-cli/issues. Say the command, what you
expected and what came back (`--json` output helps); never attach the
person's audio or project without asking.
