# Togeda for agents (headless)

Agents use Togeda with no screen (Leo 2026-11-28, "to run headless with
agents", "trully headless fast access", "no mcp"). Two ways:

- **`togeda`** (`web/scripts/headless/`): no app, no window, no web view. It
  opens a project folder's `.togeda` in Node with the page's own project code
  (`src/arrange/model.ts` on Loro), edits it, writes it back (the old file
  goes to `Backups/`, the newest 10), and bounces the mix through the native
  engine (`bridge/src/tools/togeda-render.cpp`, `NativeEngine` faster than
  real time). About 60 ms a command, 0.3 s to bounce 8 s; any number at once.
  A project it makes opens in the Togeda window as any .togeda does.
- **`togeda-agent`** (`web/scripts/agent/`, below): the real Mac app with its
  window hidden, for checks that need the screen (plug-in UIs, layout).

## togeda

Agents' own guide (notation, commands, checking a bounce): the repo's Claude
skill `.claude/skills/togeda/SKILL.md`, also printed by `togeda guide`. Keep it
current with the commands.

```sh
cmake --build build-bridge --target togeda-render       # bounce, and imports of files that aren't WAV
pnpm togeda new ~/Music/Togeda/Beat --name Beat
pnpm togeda import ~/Music/Togeda/Beat drums.wav bass.wav   # a new track per file at bar 1 (--track, --at)
pnpm togeda mix ~/Music/Togeda/Beat bass --volume -4 --pan 0.2
pnpm togeda move ~/Music/Togeda/Beat '#<clip id>' --at 5
pnpm togeda info ~/Music/Togeda/Beat                    # tracks, clips with #ids, sections
pnpm togeda bounce ~/Music/Togeda/Beat                  # Bounced Files/<name> - mix.wav, LUFS, true peak
pnpm togeda midi-track ~/Music/Togeda/Beat Bass --by Claude
pnpm togeda midi ~/Music/Togeda/Beat Bass --at 5 --bars 4 --by Claude \
  --notes '[{"pitch":"A1","at":0,"length":1},{"pitch":"E2","at":1.5,"length":0.5,"velocity":90}]'
pnpm togeda notes ~/Music/Togeda/Beat '#<clip id>'                    # the notes as JSON, with ids
pnpm togeda notes ~/Music/Togeda/Beat '#<clip id>' --clear --file new.json   # replace them
```

**Fastest: `togeda serve`** keeps projects open in memory (opened again
only when their file changed on disk) and takes each command as a JSON array
over HTTP on 127.0.0.1 (port 47870, `--port`; `~/.togeda/serve.json` says
which): about 2 ms an edit (saved to the file each time, so the window
picks it up) and 0.3 ms a read, against about 50 ms for a `togeda` process.
One command at a time, as from a shell; a batch's lines go in `stdin`:

```sh
pnpm togeda serve &
curl -s 127.0.0.1:47870 -d '["mix", "~/Music/Togeda/Beat", "Bass", "--volume", "-4", "--agent", "Claude"]'
curl -s 127.0.0.1:47870 -d '{"args": ["batch", "/Users/me/Music/Togeda/Beat", "-"], "stdin": "tempo 96\nsection 9 Hook"}'
```

**Agent helpers** (Leo 2026-11-28, "do recs, 10, 9, 8"): `--json` and
`--dry-run` on every command (`changes()` compares two looks at the project);
`togeda diff` (Loro `forkAt` before the last runs or a time); `togeda analyze`
(`togeda-render --analyze`: loudness per section, peaks, clipping, balance,
silence, mono, each track's As Heard share; `analyze-wav` for the app's
printed bounce); `togeda sounds` (Places from the app's settings.json, ~/Music,
~/Splice; tempo and key from names, `--tempo` measures with `findBeats`);
`togeda watch` (the file's new changes with who made them, `--once`); and
presence in the window (`songMerge.ts` `noteAgents`/`agentsAtWork`, an
avatar per agent in the toolbar for 2 minutes after its last run).

**A reference as music** (Leo 2026-11-28): `togeda music <file>`
(`togeda-render music`: findBeats bars, a chroma per bar against major and
minor triads with a bass chroma for the root, sections where the bars'
harmony and loudness change, lettered by likeness, tempo and key every 8
bars); `--sections-to <project>` sets the project's tempo and those sections.
`togeda brief` writes the plan into the project's Notes. `music` also gives each
section's drum groove (spectral flux in kick, snare and hat bands on the bars'
16th grid, a 16th kept where most of the section's bars hit; rough), the swing,
and the bass and top line as notes (rough); the bar line is where most chord
changes fall, and beats are extended back to the start. `--build <project>`
writes a skeleton: tempo, sections, MIDI tracks Chords (block triads), Bass,
Drums (GM 36/38/42) and Melody. `sounds --import` turns Warp on at a loop's
own tempo (its name, else measured). MIDI clips (the
piano roll's notes) bounce through the same snapshot code, so a bounce
matches the app's Export with them too.

**Speed** (Leo 2026-11-28, "do 7 too"): `web/scripts/perf-headless.mjs` in
local-tests' performance stage records togeda's times in perf.json (a
command, batch and one by one, serve, bounce dry and printed, stems, analyze,
compare, music; 12 tracks of 60 s), so perf-compare flags a slowdown.

**Picture** (Leo 2026-11-28): `togeda picture <video>` runs `togeda-picture`
(bridge/src/tools, Mac: AVFoundation, no other library): size, rate, start
timecode (the timecode track), cuts found as the window's video worker finds
them (16-bin histograms at 32x18, a cut where the change is far above the
last 8 frames', half a second apart) and a still per shot. `--to` gives each
cut's bar; `--attach` sets the project's picture (meta `video`, its cut
marks; the window shows Link Video… to play it); `--markers` adds a section
per shot. VP9 doesn't decode on a Mac: it says so.

**compare, further** (Leo 2026-11-28, "do recs and 6,7,8,9"): ten octave
bands, dynamics, tempo (`findBeats`) and key (a chroma against the
Krumhansl-Kessler profiles) come from `togeda-render`'s `toneAndTime`;
`compare` averages several references, or compares the project with itself
(`before()`: `--before`, `--runs`, `--since`) or another project or backup
(`--with`; a backup reads its project's Audio Files), adds a streaming
preview (Spotify -14 normal, raises only to -1 dBTP; Apple Music -16; YouTube
-14, down only) and suggested commands, never run.

**Plug-ins and automation** (Leo 2026-11-28, "4-5"): `togeda plugins
[<search>]` lists what's on this Mac as the app does (Audio Units from the
system through `togeda-render au`; VST3 and CLAP from the app's scan,
`vst3-cache.json`/`clap-cache.json` in its data folder). `togeda fx <project>
<track|main> add <name or id>` (AU first, "Pro-Q 3 VST3" for another
format), `remove`, `bypass <n> on|off`, `move <n> <to>`, `param <n> <id>
<0-1>`, `show <n>` (names and values once the app has loaded it). `togeda auto
<project> <track|main> vol|pan 5=-6 9=0` puts points (dB for vol, -1..1 for
pan), `--clear [--from --to]` takes them out. Checked: a bounce with
volume and pan automation matches the app's Export (6 of 768,000 samples a
24-bit step apart).

**Plug-in automation** (Leo 2026-11-28, "1": an app feature, Pro Tools'
plug-in lanes, with `togeda auto` on top): a lane's target is
`fx:<slot key>:<parameter id>` (DAWproject import's form; `/` and `%` in an
id as %2F, %25), values 0..1. The page sends each chain's lanes in Read as
[timeline frame, value] (`automation.ts fxAutomation`): in the `chain` spec's
slots (`auto`) and, when they change, an `auto` message; Bridge's chain sets
each value before every 128 frames (`Chain::kAutoStep`, `Plugin::automate`:
VST3 to the processor's queue, CLAP its event list, the plug-in helper with
the next block in shared memory), so live, Native, Export, Commit and
`togeda bounce` all play it. A parameter its lane plays isn't written back
into the project. `togeda auto <p> <track> "<plug-in>/<parameter>" 1=0.2
9=0.8` (plug-in by number, name or key; parameter by id or name), and
`togeda auto <p> <track>` lists every lane. `fx add`, and `fx show`, `fx param`
or `auto` on a plug-in with no names yet, load it once in the headless
plug-in host (`learnParams`) and save its settings and parameter names into
the project as the app does, so agents and the app's lane names have them.
Touch and Latch record plug-in lanes (`fxAutoMove` in main.tsx, the panel's
`autoMove`; the held parameter's lane is left out of what Bridge gets,
`BridgeClient.holdFx`). Checked: headless-e2e (printed
ramp), bridge-e2e (live ramp), the hidden app's Export (same values).

`pnpm togeda help` lists every command: info, json, history, import, track,
return, rename, delete, mix, move, copy, split, gain, fade, tempo, section,
bounce (the mix, `--from`/`--to` bars, `--track <t>` for one stem or
`--stems` for all, `--heard` for As Heard), midi-track, midi, notes, and `batch` (many commands in one open and save: 21 edits in 0.07 s
against 1.3 s one by one). `--agent <name>` (or `TOGEDA_AGENT`) names the
run.

**Named edits, versions and backups** (Leo 2026-11-28, "backups with agent
edits too, versioning, smart undo"): every commit of a run is named
"<agent>: <command>" (a batch: "<agent>: batch of N: …"), with its time;
`togeda history` lists them. Before each run the file is copied to
`Backups/Agents/` (the newest 20); `Backups/` stays the app's (one every 5
minutes, the newest 10, the CLI keeps to it). The open window saves a version
before each run it brings in, named after it ("Before Claude: tempo 98"), so
History › Versions goes back to just before any agent's edit. Edit's Revert
Agent Edit (the window's smart undo) reads the same names. Plug-in ids in a
command are written as the plug-in's name ("fx Bass add Omnisphere"). A project
`togeda new` made carries meta `madeBy`. Until a person's first edit (any commit
without an agent's name), all its agent runs are one edit, "made <project>"
(agentEdits.ts `foldBuild`; the Comments thread names its tracks and plug-ins).
Its Revert takes the whole build back. Runs after that are an edit each (Leo
2026-11-28, "not useful info on new tracks").
Bars are written as the page writes them (5, 5.1.1); tracks by name, number
or id; clips by `#id`.

The bounce is the same audio as the app's Export: sample for sample on a
mix without plug-ins, warped clips included (their renders made with
`daw::media::renderClip`, as the app's engine makes them).

**With plug-ins**: when any plug-in plays (not bypassed), `bounce` prints
the chains through the headless plug-in host (`daw-bridge-headless`, your
AU, VST3 and CLAP, the app's scan caches copied to `~/.togeda/plugin-host`)
in the order the audio flows, as the page's Export does (`prints.ts`): each
chain's input from `togeda-render --print-input` with the prints made before
it, the chain as a `render:` chain, then `togeda-render --prints` plays the
prints (`daw::Prints`). Tail is Export's Until Silent (`ringOut`) unless
`--tail`/`--to`. The result equals the app's Export byte for byte, tail
included; about 0.7 s where the app took 12 s. `--app` prints in the Togeda
app itself with no window instead (`togeda-agent togeda-bounce`, also used
when the host isn't built); `--dry` leaves plug-ins out.

Comments (piano roll stage 2): `togeda comments <project>` lists the open
comments with their place (track, bars), `togeda reply <project> <id> <words>
[--resolve]` answers in a thread, and `togeda comment <project> <words>
[--track t --at bar --to bar]` leaves a new one; the author is `agent:<name>`.
`togeda takes <project> <comment id> '#<clip>' --a '<notes>' --b '<notes>'
[--c …] [--words …]` answers with A/B/C versions of the comment's bars on that
MIDI clip (notes as in `notes`, beats from the clip's start); they ride on
the reply (`takes`) and change nothing until the person keeps one.
Notes locked for agents (pick 15) are `locked: true` in `togeda notes`; an
edit leaves them as they are (said on stderr), a clip with Lock for Agents
refuses `notes` and `takes`, and `delete` keeps clips and tracks with locked
notes.
`togeda scale <project> "A minor"` sets the project's scale (`none` clears
it; `info` and `json` show it). `togeda transform <project> '#<clip>' <tool>`
runs the piano roll's note tools: quantize (`--grid 1/16 --strength 0.8
--swing 0.3 --ends`), strum (`--amount` beats, below 0 down), arpeggiate
(`--grid --style up|down|updown|random`), ornament (`--kind flam|grace
--amount`), connect, velocity (`--from --to`); `--ids a,b` for some notes.
Notes take `chance` (0-1) and `range` (0-126) too, and Bitwig's operators:
`repeats` (2-16 hits inside the note), `curve` (-1 slowing down to 1 speeding
up) and `plays` (which loop passes: `all`, `first`, `later`, `1of2`, `2of2`,
`1of4`, `4of4`, `3of4`). `togeda midi … --loop <beats>` loops the clip's first
beats to its end.
`togeda bars <project> <track> 5-8` reads a MIDI track's notes in those bars
(beats from the first bar); `--add`, `--clear` and `--replace` edit just those
bars. `togeda copy-bars <project> <track> 1-4 --to 5 [--track-to t] [--tool
…]` repeats bars, optionally through a note tool. `togeda grid <project> 5-8 [--tracks Bass,Keys] [--step 1/16]` prints MIDI
tracks' notes as a step grid (a row per pitch, `X`/`x`/`o` starts by loudness,
`-` holds, `|` bar lines), easier for a model to read than JSON.
Several agents may run `togeda` on one project at once: each write takes a
lock file next to the .togeda (`.togeda.lock`, taken over after 60 s) and
merges in whatever another run saved since it read the file, so no run's
edits are lost (scripts/midi-torture-test.mjs checks 16 at once).
`togeda alias <project> <#clip> <#clip>…` links MIDI clips as aliases (they
take the first one's notes; a note edit to one is an edit to all), `--unlink`
frees them. `togeda transform <project> <#clip> spread --of velocity|chance
--width 50 --shift 10 --scatter 8` squeezes, moves and scatters values.
`togeda harmony <project>
[5-8]` lists each bar's chord, notes outside the scale, clashes between
tracks (a semitone or minor 9th at once), notes per track and a bass above C3.
`togeda midi-import <project> <file.mid> [--at bar] [--track t]` and
`togeda midi-export <project> <out.mid> [#clip…]` move .mid files in and out
(src/arrange/smf.ts, our own reader and writer).
More for agents (picks 56-62): `togeda comments --for Claude` lists the
comments that @mention the agent; `togeda role <project> <track> drums|bass|
chords|lead|pad|none` (and `midi-track --role`, else from the name) sets a
part's role; on drum tracks pitches are drum names (`kick`, `snare`, `hat`,
`open hat`, `crash`…, General MIDI) in and out; `togeda alternatives
<project> '#<clip>' [--bars 5-8 --label L --add json | --use L]` keeps other
versions of some bars on the clip; `togeda check <project>` checks the
brief's rules (in scale · <part> below/above <note> · no <part> in bars a-b ·
max n notes a beat); `togeda match-groove <project> <reference> [--at bar]` scores
drums and bass against the groove and bassline `music` hears; `togeda propose
<project> on|off` (Project Settings › Agents propose changes): with it on,
notes/bars/transform/copy-bars leave the song as it was and add a comment
with their change as take A.
`togeda music <file> --groove-to <project> [--groove-name n]` keeps the
reference's groove (per 16th: timing against the grid and accent, from
togeda-render's `grooveTemplate`); `togeda transform … quantize --groove <n>
[--feel 0-1]` quantizes to it, in the window too (Tools › Quantize › Groove).
The window shows each agent edit as a thread in the Comments panel (author
`agent:<name>`, pinned on its bars) with Revert and Keep, tints the
bars it changed, and holds a pickup while the person drags or types.

MIDI notes (piano roll stage 1, `src/arrange/midiOps.ts`): pitch as a name
(C3 is middle C, 60, as in Live; F#2, Bb1) or 0-127; `at` and `length` in
beats from the clip's start; velocity 1-127 (100). Each command is one commit
named for who made it (`--agent`, else `TOGEDA_AGENT`). The notes play the engine's test tone (no
instruments yet), in the window, exports and the bounce once togeda-render is
rebuilt from this engine.

The bounce is the same audio as the app's Export (sample for sample on a
plain mix), without plug-ins (dry) and with warped clips unwarped for now.
`togeda-render` renders as the page's Export does (`exportView`,
`daw::Exporter`, `daw::encode`: the mix and every stem sample for sample the
same as the app's, mono stems for mono tracks), decodes the files on all
cores, renders stems side by side, and Audio Files' hashes are kept in
`Bounced Files/.render/hashes.json`: 20 × 3 min, the mix in 0.9 s, all 21
stems in 1.0 s. `TOGEDA_RENDER_TIMES=1` says where the time went.
`togeda.mjs` bundles `togeda.ts` with the page's modules (esbuild from vite,
minified, cached in `.build/` until a source changes; `TOGEDA_DEV=1` keeps
it readable) and gives them stand-ins for
`location` and `localStorage`. The snapshot is the page's own
`Engine.prototype.fill` on an Engine with no audio.

**Project links** (Leo 2026-11-28, picks 1 and 2): Copy Link for Agent (File
menu, Share's For agents line, a project's menu in Projects) copies
`togeda://project/<id>/<name>` and a line on what to run
(`web/src/agentLink.ts`). `run()` turns any argument that is such a link, or
a project's `https://studio.togeda.app/p/<id>`, into the project's folder
(`web/scripts/headless/projectLink.ts`): the app's `song-folders.json`
(`DAW_BRIDGE_DATA`, else the Mac's or Windows' data folder) under
`TOGEDA_SONGS`, ~/Music/Togeda or ~/Togeda, else the folder whose .togeda
has that id. Nothing is fetched: a project with no folder here says to open
it in the app once; a share link says it isn't one. Tested in
headless-e2e.mjs.

**With the project open in the Togeda window** (Leo 2026-11-28, "do 1"):
work on the folder the window keeps (`~/Music/Togeda/<name>`, File › Show
in Finder). The app remembers the song file as it last wrote it
(`SongFolders::seenTime`/`seenSize`); every 0.5 s the page asks `songCheck`
and, when the file changed outside, reads it with the token and brings the
edits in, in about a second (`songMerge.ts takeOutside`: no question for a
project only on this Mac, a version before each run; an online project asks
as Open does, CD-55). Sounds an agent put
in Audio Files become the song's (`adoptAudio`) and are imported. The app
refuses to write the song file over an outside change (`song-changed`)
until the page has brought it in, so nothing is lost; both sides' edits
merge as collaborators' do. Tested in `bridge/tests/song-folders-e2e.mjs`.

## togeda-agent (the hidden app)

It is driven through the app's test driver (`bridge/src/mac/TestControl.mm`,
`web/scripts/app/`), so it needs a **local build** (release builds never open
the driver). Mac only. A cloud/Linux version (headless Bridge plus headless
Chromium) would need the headless Bridge to serve the page and keep local
projects; not built.

## Build once

```sh
(cd web && node scripts/engine-from-staging.mjs && npx vite build --mode staging)
cmake -S bridge -B build-bridge -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build-bridge --target DawBridge
```

`togeda-agent` uses `build-bridge/Togeda.app` and `web/dist` of this checkout
(`TOGEDA_APP`, `DAW_BRIDGE_WEB_DIR` to point elsewhere).

## The command line

```sh
pnpm agent start --name a1 --plugins au,vst3,clap   # test (default): the built-in Test Gain and Test Delay only
pnpm agent new --name a1
pnpm agent import ~/loops/drums.wav ~/loops/bass.wav --name a1
pnpm agent do "Track/New Audio Track" --name a1
pnpm agent click "Add Plug-in" --name a1 && pnpm agent type AUDelay --name a1 && pnpm agent key Enter --name a1
pnpm agent project --name a1
pnpm agent bounce ~/Desktop/a1/ --name a1            # the mix as WAV, with its LUFS and true peak
pnpm agent quit --name a1
```

`pnpm agent help` lists every op. Without `--name` an agent is `default`
(`TOGEDA_AGENT` sets it too). Each agent's folder is `~/.togeda-agents/<name>`
(`TOGEDA_AGENTS` to move them): `data` (its Bridge data), `Music/Togeda` (its
project folders, or `--songs <dir>`), `Downloads` (exports), `agent.log`.
Sound goes nowhere unless `--sound` (a silent clock, `DAW_BRIDGE_NATIVE_OUT=null`).

| Op | What it does |
|---|---|
| `status` | the page, the project's name, whether it plays, an open dialog |
| `menus [--all]` | every menu command that can run now, as `File/Export…` paths |
| `do <path>` | runs a menu command (any of the ten menus) |
| `click <label or CSS>`, `type <text>`, `key <combo>` | what a person does; `key` takes Playwright combos (`Meta+z`) |
| `play`, `stop` | the transport |
| `project` | the open project as JSON: tracks, clips, plug-ins, playhead, loop, selection |
| `text` | the words on the page, an open dialog first |
| `screen` | the window's layout as text and what the timeline draws (the trace's `layoutLines` and draw sense) |
| `state`, `events` | the feedback trace's state and its recent lines |
| `open <path>`, `new`, `import <files…>` | projects and audio |
| `bounce [out] [--kind stems]` | Export (whole project) and its loudness report |
| `shot <png>` | a picture, only when one is needed |
| `eval <js>` | JavaScript in the page |

`start` runs `togeda-agent serve` in the background: it holds the app and
answers the other commands over HTTP on 127.0.0.1, one at a time, only with the token in `agent.json` (owner-only, with its port).

## In the code

- `bridge/src/mac/TestControl.{h,mm}` `tbHeadless()`; `App.mm` (Accessory
  app, no menu bar icon); `Studio.mm` (`show` puts the window off every
  screen behind everything; `TBTestWindow` isn't pulled back on;
  `window.__togedaHeadless` for the page).
- `web/src/traced.ts` `window.togedaAgent` (screen, state, events, project),
  filled in by `arrange/main.tsx` `agentHook.project`. Only in headless runs.
- `web/scripts/agent/ops.mjs` (the ops), `togeda-agent.mjs` (CLI and its server).

**Melodies, rhythm, electronic** (Leo 2026-11-28, "do recs" 1, 2, 4, 5, 7, 8):
`togeda music` follows the top line as one voice (frames of 4096 every 1024,
harmonic salience less the second around it, a Viterbi path where leaps
cost; melody-bench: 0.87 of a test tune's 16ths, 0.52 before) and names its
motifs (a 1- or 2-bar phrase that comes back, transposed or not); each drum
hit has an accent 1-9 (7 is that drum's usual hit; `kickVel` etc. per bar,
`kickAccents` per section, velocities in `--build`); bars that differ from
their section's groove are drum changes (break, snare roll, fill, another
pattern), and `--build` plays those bars as heard; the energy map gives
loudness, brightness (over 4 kHz), width and low end (under 150 Hz) per bar
and section, with builds and drops. Kicks and snares come from each hit's
shape (a snare's noise still there 30 ms on; groove-bench: snare F1 0.83,
kick 0.76). `togeda auto … --shape duck|ramp|sine|triangle|saw|square`
draws a sidechain pump, a riser or an LFO over bars in one edit. Benches:
`web/scripts/groove-bench.mjs` (with an electronic arrangement: build, drop,
break) and `web/scripts/melody-bench.mjs`, both in local-tests.

**Busy tracks** (Leo 2026-11-28, "test on busy tracks"): `BUSY=1` on both
benches adds a saw pad, a 16th arpeggio in the lead's register, a shaker,
tom fills, a reverb and a loud master. That broke the tempo (an arpeggio on
every 16th makes 2/3, 3/4, 4/5 of it as likely), so `music` checks the
related tempos against the kick and snare onsets (under 150 Hz, 1.5-5 kHz)
at the beat, two beats and the bar, and lays even beats again when one wins
by 15%. A snare needs a body (150 Hz-1 kHz) near its top band and a kick
its low end within 15 dB of it, so a hats loop has neither. On ties of the
chord rule the bar starts at the audio's first strong sound (a loop's one).
Real loops (88 Loopcloud exports in ~/Music, their tempo from their length):
tempo right or double/half 32 of 88, from 21 (most misses are pads, vocals
and FX with no steady beat, or a 4/5 reading); a mix of 5 of them: 138 BPM
right, the drums-out bars found.

**More of the app headless** (Leo 2026-11-28, "do recs, 9, 10"): `send`
(returns' sends, Model.setSend), `section … duplicate|move|copy|delete`
(Model.copySongRange / deleteSongRange, as the Sections list; a section ends
at the next one, the last at the project's end on a whole bar), `fx …
presets|preset` (the headless plug-in host's `presets` and `loadPreset`; the
settings and every parameter value saved as Load Preset does), `export
--m4a` (afconvert, the Mac's AAC encoder, 256 kbps) and `--dawproject`
(dawproject/write.ts, audio decoded by `togeda-render decode`), and `sounds
--import` moving a loop into the project's key (Project Settings' scale;
fewest semitones, a minor loop to the relative minor of a major key) with
Warp's transpose. Tempo: each related tempo is also scored by how well a
bar's kick and snare onsets repeat bar after bar (fold over 4 beats), and
re-laid beats sit where hits are heard (0.85 of a window in, as the hits);
benches now kick 0.81 / snare 0.83 / hats 0.79 clean, 0.78 / 0.78 / 0.86
busy, 0.63 / 0.61 / 0.80 electronic (`BUSY=edm`); top line 0.98 / 0.83 /
0.79. Left: syncopated hip-hop at 96 read as 128; half time on DnB.

**Plug-in libraries** (Leo 2026-11-28, "1 map on user request", "making it
as a feature"): `togeda library map <plug-in>`, run only when the person
asks, keeps a plug-in's sounds in `~/.togeda/libraries/<plug-in>.json`:
what it lists to the headless plug-in host (factory presets and preset
files; these load by name with `fx … preset`) and, through
`LIBRARY_READERS`, library files it keeps in a readable form
(Spectrasonics' STEAM `Settings Library/**.db`: an XML file table, then each
patch with its `ATTRIB_VALUE_DATA` tags and description; Omnisphere here:
35,663 patches, 496 multis and its FX presets, 38,548 items in 4 s). `library
search` reads them all.

Spectrasonics patches and FX load (Leo 2026-11-28, "load from your Omnisphere
library", "load all patches", "by category and filters too?", "omnisphere fx as
well?"): from the person's own library files on this Mac into the insert's saved
state (the AU's ClassInfo, whose `data0` is the plug-in's own XML; edited through
plutil, kept by hash in the project when large), never fetched or sent anywhere.
- `library filters Omnisphere [--filter mood]`: each filter and its values, as the
  files hold them: library, category, subcategory, kind (patch, multi, rack,
  effect), type, genre, mood, complexity, timbre, soundsource, author, keyword,
  group, model, technique, gender, osctype. The files have no envelope tag.
- `library find Omnisphere [words] --category Strings --mood Dark,Tense --timbre
  Bowed`: filters AND together, values within one OR (equal, or contained, any
  case); words in the name rank first.
- `fx <p> <track> patch <n> "Bow Flow Strings" [--part 1-8]`, or the same filters
  and `--search "dark strings"` for the best match, `--list 20` for the first 20.
  The patch replaces that part's `<SynthEngine>` and keeps its own FX.
- `fx … fxrack <n> "Majestic Hall" [--to part | layer:a-d | aux:1-4 | master]`: one of
  the library's FX racks (`--kind rack`) into that rack's 4 slots;
  `fx … effect <n> PRO-Verb [--preset Ambience] [--slot 1-4] [--set P0=0.3] [--off]`:
  one unit from its own preset. Settings go by number (P0-P14, 0-1): the files
  don't name them (PRO-Verb's P0 is its mix: 0 brought a hit back to dry).
  Checked silently on one taiko hit: Majestic Hall made the tail 3.4 → 5.1 s long
  and the level 1-3 s after it −46.8 → −24.0 dB.

Omnisphere headless (2026-11-28): its engine starts only once its editor view
exists, so the AU host makes that view for Spectrasonics instruments and never
shows it (`AuPlugin::wakeView`, no window, nothing on screen), and the headless
host's plug-in helper keeps a real main thread (a CFRunLoop instead of
`dispatch_main`, whose pool threads made Omnisphere's view creation crash).
Before: peak 0 on every note; after: a test bounce at −18.7 LUFS. Other
vendors' library files stay names to suggest: picked in their own browser.

**Freesound** (Leo 2026-11-28, "use freesound for now": the one third-party
service allowed for sounds): `togeda library freesound <words>` searches
freesound.org's API v2 (`/apiv2/search/`, fields id, name, tags, description,
license, username, duration, url, previews, bpm, tonality, loopable; filters
bpm, tonality, loopable, license) with the person's own API key
(`library freesound --key <key>` keeps it in ~/.togeda/freesound.json, mode
600, sent only in the Authorization header). `--import <p> --pick n` brings
in the HQ MP3 preview (the original needs Freesound's OAuth sign-in: not
built), then writes the credit (name, author, license, link) to the
project's Notes and Credits.txt. Other installed plug-ins mapped on this Mac
(2026-11-28): 31 of 146 give sounds (Melda's numbered program slots and
VST3 "ProgramChan" placeholders are dropped); readers for Omnisphere's
library, Arturia's preset database (SQLite) and FabFilter's .ffp files.

**Patterns** (Leo 2026-11-28, "groove midi plus rules", "yes"):
`web/scripts/headless/patterns.ts`. Rules: drums by genre on 16-step grids
in General MIDI (fill: toms into the next bar; build: a snare roll that
doubles each bar; drop: a crash; break: no kick), basslines and chords from
a 4-bar progression in the key (minor i VI III VII, major I V vi IV).
Groove MIDI (Magenta, CC BY 4.0) is fetched to ~/.togeda/patterns only on
`patterns fetch` (3 MB zip, the system's unzip/tar) and indexed from its
info.csv (4/4 takes: 1,138); its Roland TD-11 notes are mapped to General
MIDI. `--feel` takes a take's median per-16th timing and relative velocity
and lays them on any pattern. Credits go to the project's Notes and
Credits.txt once per take.
Expanded Groove MIDI (Leo 2026-11-28, "use expanded as side connector",
"no audio just midi"): `patterns fetch --expanded` takes its MIDI set
(107 MB); of each take's 43 kit files only the distinct ones are kept
(4,473 of 45,537, about 55 MB), tagged with the kits that use them (808
Simple, 909 Simple, Acoustic Kit…), credited as E-GMD (CC BY 4.0).
Repeats (Leo 2026-11-28, "check for repetitive patterns somehow safely"):
`markRepeats` fingerprints every bar of every take (kick, snare, hats on the
16th grid, ghost notes under velocity 40 left out), finds each take's main
1- or 2-bar loop (non-overlapping repeats) and groups takes sharing one
(only loops with a kick or snare count). Nothing is deleted: the index gets
`loop` and `group`; `patterns` shows one take per group (`--all` every
one); `pattern … --loop` places the main loop, repeated. Runs after every
fetch, or `patterns repeats`.
Rhythm algorithms (Leo 2026-11-28, "which algos like euclidean", "do recs
and all other"): `pattern … algo` with a spec per drum (patterns.ts
algoRows: Euclidean with the first hit on step 0, additive groups of 2/3/4,
every n, deep rhythms, complements, elementary cellular automata, a seeded
shift-register "Turing machine", per-style probability grids and beat-cell
Markov chains learned from the fetched loops). Measured on the 493 distinct
loops (exact matches, every bar): Euclidean kick 197 / snare 270 / hats
322 (whole loop 61), additive 70 / 28 / 161, every n 86 / 191 / 125,
complements 4 / 6 / 5, deep 88 / 26 / 66, cellular automata 237 / 291 /
376 (whole 103, mostly the simple rows the others make too); every drum of
a loop made by some rule: 145 (112 without cellular automata), so 348 loops
are the drummers' own; necklaces 474; style probability grids 35; beat-cell
Markov moves seen in other loops 436.
`algo --style <style>` (Leo 2026-11-28, "yes"): styleRules counts, per
drum, which rule specs make the style's loop bars (Euclidean, every n,
additive) and how many bars no rule makes; styleSpecs draws a spec by
those shares (common ones only), else that style's Markov chain as often as
its bars aren't rule-made (funk and hip-hop kicks: nearly always). Togeda's
own electronic styles are their rule rows. The choice goes into Credits.

**The generative side as one package** (Leo 2026-11-28, "add algos and
midi patterns too, we need to add it all as generative side thing so easy
to fill or clean"): `web/generative/` (README there): a registry of sources
(rules, algos, groove-midi, e-gmd), each with its licence and credit;
`togeda patterns sources | fill <source> | clean <source> | repeats`
(`fetch` still works). Out of the page's build (Node parts: files and
downloads); its own paths are in optimize.yml's filters.
The lean source (Leo 2026-11-28, "keep lean source as we done here"):
`patterns fill lean` distills whatever drummers' sets are here into
lean.json: the distinct loops no rule makes on every drum (Euclidean, every
n, additive, deep, complement; 381 of 493) and the distinct fills (1,262),
each with its notes inside (timing and velocity of the first take playing
it) and its own credit, 1.2 MB. It works with groove-midi and e-gmd
cleaned.

**Arrange, vary, pitched, reference drums** (Leo 2026-11-28, "do recs"):
web/generative/arrange.ts (a genre's form: sections with energy low, build,
high, break, filled part by part), vary.ts (busier, sparser, ghosts,
accents, rotate, swing, one bar), pitched.ts (bass on the kick or in its
gaps, Euclidean arps on chord tones, motif melodies: again, a step up,
inverted, an answer home, beats on chord tones) and nearestLoop in index.ts
(togeda music --drums-to: the reference's main groove against every loop,
kick and snare steps counting double, placed when 12 or fewer differ, else
its own rows as an algo pattern). Commands: `arrange`, `vary`, `pattern
bass-on-kick|bass-in-gaps|arp-euclid|melody`, `music … --drums-to`.

**Free time** (Leo 2026-11-28, "make it time independent idk feels to
restricted"): patterns follow the project's signature and tempo
(common.ts Time: beats a bar, steps a bar; `--steps`). Algorithms make
their rows at any number of steps (Euclidean, additive, every n, deep and
the rest; learned grids and Markov resampled); everything written in 4/4
16ths is fitted (fitTime: a shorter bar keeps its first beats, a longer
one plays its start again, another grid moves notes to the nearest step,
16ths keep human timing). `arrange` never changes the tempo without
`--bpm`, takes `--sig`, `--bars` (form scaled, parts in 2-bar steps) and
`--form "name bars [low|build|high|break]"`; `--style a+b` mixes styles
per drum.

**Find similar** (Leo 2026-11-28, "what algos there to find similar
music", "do recs"): `togeda-render features <file>` (13 MFCCs' mean and
spread, chroma turned to the key's tonic with major/minor from
Krumhansl-Kessler, tempo and beat strength, onsets a second and their
band shares per bin, 10 octave bands, RMS, crest, spectral flatness
100 Hz-5 kHz) over up to 2 minutes from the 15% mark; web/scripts/headless/
similar.ts caches them in ~/.togeda/similar (by path, size, time; the file
name carries the fingerprint's version) and ranks by a weighted distance
(timbre 0.45, rhythm 0.35, harmony 0.2; each feature scaled by its spread
across the set; harmony only between two tonal files, flatness under 0.25;
flatness weighs into timbre). `similar <file|project>` (a project is
bounced dry first), `sounds … --like`. Checked on the Loopcloud exports:
drums find percussion loops, vocals find vocals, Rhodes find chord loops;
keys against keys is the weakest.

**compare --deep** (Leo 2026-11-28, "other recs": compare 1-4): the mix
bounced dry and the first reference read by `togeda-render music` and
`features`: sections paired in order (loudness, brightness, width, low end
against the rest of each song), the bar full energy first arrives, each
drum's most common bar and swing, the side share under 120 Hz and how far
the mids dip 20-80 ms after each beat against just before the next
(sidechain). Differences become summary lines and suggested commands
(pattern algo with their rows, vary --swing, auto --shape duck).
Harmony (compare 7, Leo "do recs"): only when both files have notes
(flatness under 0.25, as `similar`), from `music`'s chords by bar as
numerals against each file's first key: bars per chord, chords used, the
shortest loop of 1-8 bars that 80% of bars repeat, the share of bars with a
chord outside the key. Loops compare from the relative major, so one
progression read in A minor and in C major still matches.

**The taste ear** (Leo 2026-11-28, "do recs as well": recs 1-5): what an agent
should hear before it judges. `togeda-render music` gives each bar an `ear`
(earOf): in 16 steps its loudness, brightness (share over 4 kHz) and hits (mean
spectral flux against the song's median), onsets a second in three bands
(30-150 Hz, to 4 kHz, over; flux a bin over a floor 50 dB under the song's
average, smoothed over 6 frames so a saw bass's ripple isn't a hit, a peak 0.6
of its spread over the local mean, 80 ms apart) and each band's onsets by step,
band levels, noise (flatness), width. A bar-by-bar distance (chroma, hit
pattern, loudness, brightness, band balance, loudness shape) gives Foote's
novelty (a 4-bar checkerboard), `still` runs (every bar within 0.09 of every
other, 8 bars or more) and `copies` (runs of 4 bars or more within 0.035 of the
bar `lag` earlier, longest first). `togeda-render ear <file> --bars s0,…,end`
does it on a project's own bars. `web/scripts/headless/taste.ts` reads it:
`listen` (a line per 4 or 8 bars: a project's tracks in and out, a file's bands,
lifts, drops, brighter, wider, the harmony's main chord moving, something new,
nothing new for 16 bars); monotony (still runs of 16 bars or more, exact copies,
a project's tracks playing one bar or 2 or 4 note for note 8 bars or more);
transitions at each section change against the section before (a fill: 3 more
mid onsets or 5 more in all in the last half bar; a riser: brightness in dB, or
level with noise, or drum onsets, climbing quarter by quarter over the last 2
or 4 bars; a gap: the last beat 10 dB under the usual, a quiet bar before a
louder one, or the low end out; an impact: a downbeat over its bar by 4 dB, 3
more than usual and than the next bars'; a reverse: a bright swell over the
last beat that cuts at the line). A file's sections are the ear's novelty
peaks; a project's are its markers. Since rec 1 of the second round (Leo "do recs"):
Foote novelty at 2, 4 and 8 bars a side (width in the bar distance too), each scale
against its own mean and averaged, cuts at peaks over the mean plus half the spread,
moved a bar onto the 4-bar phrase grid when that bar is nearly as strong, 4 bars
apart; and `music` numbers bars from the song's start (2 or 3 beats before the first
bar line it found are a bar of their own). `web/scripts/section-bench.mjs`
(local-tests): ear-bench's song and Togeda's own house, techno, trance, garage, dnb
and dubstep arrangements, bounced, their markers the truth: cuts within a bar
recall 0.47 → 0.80, precision 0.90 → 0.78, exact 0.23 → 0.70. `compare --deep` adds
`ear` (listen, monotony and transitions next to the reference's) with fills
and gaps to try. Speed (rec 5 of the second round): `music` is about 1.4 s a song since togeda-render
went to all cores (#307, #326; it was 8 s), and `taste add` reads 6 files at once
(TOGEDA_TASTE_JOBS): 20 files from ~/Downloads 20.1 s → 5.9 s, the same measures.
`web/scripts/ear-bench.mjs` (local-tests) builds a 72-bar
song with a known form: transitions 6 of 6 (busy: 5), still and copies right.
Measured on Leo's mixes in ~/Downloads (9 songs): changes there mostly have
nothing the rules hear; dense mixes keep their changes subtle.

The song as a whole (second round rec 6, Leo "ok do 5 and 6"; taste.ts, a line each in
`listen` and compare --deep, numbers in profiles and `taste check`):
(a) contrast: the loudest section against the quietest between intro and outro
(loudness, hits a second, brightness, width); (b) the hook: the top line's range,
steps against leaps, notes a bar, off-the-8ths share, and how often a bar's phrase
comes back (pitch classes, two thirds alike: a transcribed top line is rough); (c)
tension and release: a curve of harmony (the chord root's fifths from the tonic),
loudness and density, its peaks, whether each was built up to and let go; (d)
register: a project's MIDI tracks in one octave in a section (three or more), a
file's share of energy in the mids; (e) `listen --stock`: each audio track, bounced
where it plays, against the sound library (`similar`), flagged when it all but
matches a short file there (distance 0.12 or less: a loop as it came); (f) feel: a
project's MIDI parts against the grid (ms) and their velocity spread, the mix's low
end, mids and top against the project's bars (ear `feel`, audio parts only, 5 ms of
detection lag taken off) and how much music's drum hits vary in loudness. Checked:
ear-bench's feel song (snare 25 ms late heard 24.0, hats 10 ms early heard -9.3);
`--stock` flagged a Loopcloud loop imported as it came (distance 0.02).

Taste profiles: `taste add <name> <files | folders | links…>` keeps each song's
measures (taste.ts `measure`: sections, intro, bars, full energy's bar, bars per
chord, onsets a second per band, swing, break and drop-out shares, longest still
run, copied share, transition shares, loudness, brightness and width over 8
parts of the song) in ~/.togeda/taste/<name>.json (no audio), and `ranges`
gives each one's median and 10-90%. `taste check` and `compare --taste` say
where a song is outside them ("your intro is 24 bars, longer than 9 of the 10
songs…") with commands to try, never run. Files are read through `music`
(cached in ~/.togeda/taste/music-1 by path, size, time).

The vibe read (Leo 2026-11-28, "do recs" on the vibe measures 1, 3, 5, 9, 10, 11,
12; plain DSP, local only). togeda-render's ear adds, per song:
- `space`, per band (low, mids, top):
  - dip: dB the band falls between one hit and the next
  - decay: ms to 12 dB under a hit
  - sustain: ms to 6 dB under
  - attack: ms from 10% to the peak
  - pre-delay: a rise 10-120 ms after the peak
  - early reflections: 10-50 ms after the peak against it
  - width: side against mid per band
  - wet: 1 − mids' dip / 24
  - each with how sure it is: how many hits, and how many fall within a factor of 2 of the median
- `character`: flatness (tonal 0 … noise 1), centroid, 2-5 kHz share, partial density (saturation), the voicing's height.
- `texture`: the noise floor, the top band's floor (hiss, dB), the loud frames' top flatness (grit).
- `pulse`: the onset envelope's autocorrelation peaks; `pulseCurve` holds 40-200 BPM.

`web/scripts/headless/vibe.ts` reads them:
- **felt tempo:** candidates are the reading, its half and double, and the curve's peaks with strong half/double families. Each is scored on hits a beat (8ths most likely), kicks a beat, chord changes a bar (one), phrases of 4 bars in the novelty, and nearness to 60-110 BPM. A near tie goes to the slower; `unsure` under 0.5.
- **layers:** kick, percussion, bass, pad, pluck, drone, from register and envelope.
- **harmony colour:**
  - mode: from the chords against the tonic (the first chord when it's among the two most played), so A Dorian isn't read as D major
  - a pedal: one bass pitch class under 45% or more of the bass
  - the voicing's height
- **vibe line:** the browser's own mood, timbre and genre words (Dark, Mysterious, Warm, Ambient, Reverberant, Soft, Percussive, Film…), each from one rule on a sure reading.

Taste profiles keep the numbers (`feltBpm`, `decayMs`, `wet`, `predelayMs`, `earlyDb`, `widthLow|Mid|High`, `attackMs`, `sustainMs`, `noisy`, `centroidHz`, `harsh`, `saturation`, `floorDb`, `hiss`) and each song's words, layers, tempo and harmony. `taste check` prints the vibe, yours and theirs, and the words yours lacks.

`arrange --like` takes each song's felt tempo, scaling bars, chords a bar and notes a bar by it, and says when a reading is unsure. `fx <p> <track> patch 1 --like <profile> [--role chords|pad|bass|lead|drums] [--list n] [--seed n]` ranks the patches in the part's categories by the profile's words.

Motion (Leo 2026-11-28, "add 6"), from the ear's bars:
- filter sweeps: the bar's centroid moving half an octave or more over 2-8 bars while the level holds
- swells and fades: 6 dB or more over 1-8 bars
- width and pan moves: per-bar width, and balance (`pan`)
- throws: a bar whose mids fall 6 dB less between hits than usual, alone
- tremolo and wobble: togeda-render's `mod`, the mids' level repeating at 1-12 Hz, 6 dB deep, not on the beat's grid
- how much moves at all: static under 10% of the bars, drift under 35%, else busy

It adds the words Evolving, Pulsing, Wobble, Sweep and Swell. `auto <p> <track> --like <profile>` writes moves shaped by those numbers, without copying anything:
- swells into sections at their rate
- a pan drift when they move in pan
- a tremolo at their rate

The story (Leo 2026-11-28, "do recs" on story 1 and 6; motif development held): vibe.ts `storyOf` reads the song as curves over 4-bar windows (8 for long songs), each normalized within the song: loudness, brightness, low-end weight, density, width, wetness and register. From them:
- an energy curve, and acts cut where it moves most
- the peak's place (% of the song)
- whether the end thins (quieter, darker, sparser, narrower than the peak)
- whether the opening returns (a late window like the first)
- a line such as "a slow open (full by 40%), 3 acts, peak at 70%, a long thinning end"

`arrange --like` plays the reference's arc (story 2):
- Parts enter by its energy curve, one at a time: the first section has one part (unless the reference opens with everything), then at most one more each section. The order is chords, the top line, bass, drums.
- Each section plays as loud as the reference's.
- `auto --like` moves a track's level along its energy (−8 to 0 dB).
- It thins at the end only when the reference does.

vibe-bench has arcs with a known shape: one that builds to the end, an early peak that thins, and an opening that returns.

`taste check` prints yours and theirs and compares the shapes, not the levels (`storyGaps`): "peak 30% earlier", "layers all in by 10%", "no thinning end", "the opening never returns", "the energy's shape differs".

Choosing sounds by measuring them (Leo 2026-11-28, "u dont measure patches after?", "map patches by primitives then map fx to vibes", "do 2"):
- `fx <p> <track> patch 1 --like <profile> --audition 40 [--dry]` takes the top 40 patches by the profile's words. Each plays this track's busiest 8 bars, silently, as heard (stereo), with `--dry` its own effects off (a primitive). Music's vibe read of it is kept in `~/.togeda/libraries/sounds` per patch, pitch range and role. The patch nearest the profile's numbers for the part wins: tone in octaves (a bass about 1.5 under the mix, a lead 1 over), wet (not for bass), width in the part's band, and the layer kind heard. About 2.5 s a patch the first time, 0 after.
- `library fx-vibes Omnisphere [--only "ambient spaces,tape"] [--sources pad,pluck,drum,bass]` runs each FX rack and effect preset over dry test sources and keeps its change to the vibe numbers in `~/.togeda/libraries/fx-vibes`: wet, decay, pre-delay, width per band, tone, harshness, motion, grit, level. Each item plays on its fitting probes (a compressor or gate on drums and a pad, an EQ or filter on a sweep over five octaves and a pad, the rest on a pad, a pluck and a drum), 2 bars each, six items a print on one warm plug-in host: about 1.5 s a reading. Measured knob names (`omni-units`) stay guesses ("Level?") unless confirmed in `truth.json`: Omnisphere's files don't name the knobs.
- The sound map (Leo 2026-11-28, "we need to map it for better access"): `library sound-map Omnisphere [--first] [--only words] [--max n]` plays every patch once through one standard take (a low C2, a soft and a loud C4-E4-G4, a high C6, a held C4: 120 BPM, about 8 s), with its own effects on, on one warm host that keeps eight Omnisphere copies open and only swaps their patch between prints (the host's `setState`; about 0.5 s a patch, it was 1.4 s with a new copy each print; `--fresh` makes new ones, `sound-map-test` in local-tests checks both read alike), and keeps per patch in `~/.togeda/libraries/sound-map` (and `sound-map.jsonl` for lookups): attack, tail, hold, velocity response, level per register, best range, tone, wet, width (mono/some/wide), noise, harshness, saturation, roughness, mud, motion, wobble, the ear's layers and words, the worst second's problems, a 29-band curve, its share under 160 Hz, loudness at default (LUFS), and roles from those numbers (pad, bass, pluck, keys, lead, percussion, kick, texture). Identical patches (the same engine) are measured once, the copies pointing at it. `--first` maps pads and strings, keys, bass and percussion only; without it those come first, then the rest. Resumable: what's kept is skipped. `--long` (Leo 2026-11-29, "long/atmo presets") gives the slow sounds already mapped (roles pad or texture, atmospheres, soundscapes, drones and pads by name, or a first take that ended before its tail) a second take: 2 s of silence (a swapped patch finishes loading), C4-E4-G4 held 20 s, then up to 10 s of release; their row gets `long`: the true attack, the tail after the key is let go (`tailCapped` when it rang past 10 s), brightness, level, width and movement in each third of the hold, a pulse's rate (`lfoHz`) and a word (static, slow swell, evolving, pulsing, fades). It also keeps (Leo 2026-11-29, "add there more data"), all from the same audio: brightness, level, width, pan and noise (flatness, 0 tone to 1 noise) every 2 s (`every2s`), the 29 bands in each third (`bands`), the pitch's drift and vibrato (`pitch`), rhythm inside the hold (onsets a second, how regular, "pulse" or "arpeggio or gate", `rhythm`) and the tail's shape (time to −20 and −40 dB, its brightness against the hold's end, "clean fade", "fade", "smear", "dark smear", `tailShape`). About 1.2 s a patch. `library sounds` reads it: "evolving", "slow swell", "pulsing", "static", "long tail".
- `--extra` gives every mapped patch one more take (about 18 s at 120 BPM: a soft and a loud chord, a four-note chord, C3, a short C4 and its release, a chord without and with the mod wheel up through CC1, a held chord printed again at 90 BPM when it pulses); its row gets `extra`: tone against velocity (`velTone`: octaves, dB, "brighter when harder" / "only louder" / "even"), mono or poly and chord clarity (C4, E4, G4, B4 sit in the 250, 315, 400 and 500 Hz bands), pitch (pitched, octave and cents off from C3; YIN can read an octave low on some sounds), release (to −20 and −40 dB after note-off, capped at 1.5 s), the mod wheel's change (tone, level, movement, vibrato, as words), tempo sync (a pulse that moves with 120 → 90 BPM), mono loss (dB summed to mono, "mono-safe", "some loss", "cancels in mono") (no CPU, memory or load time: Leo 2026-11-29, "no need cpu and memory"). About 1 s a patch.
- `library sounds Omnisphere clean dark pad slow no mud [--role pad] [--max 5]` reads the map: words for tone (dark, bright, warm), dirt (clean, no mud), attack (slow, fast), width (wide, mono), motion (still, moving) and space (dry, wet); a role word or --role keeps to that role. Milliseconds, no rendering. Drums (Leo 2026-11-29): kick, snare, clap, hat, cymbal, tom and shaker find hits by the patch's name and folder first (Omnisphere names them: "Distant Kick", "HiHats"), else by their numbers (a short hit: low is a kick, very bright a hat, a noisy middle a snare); punchy, tight, snappy and closed want a short tail, open and long a long one, deep a low one, and closed, open, 808 or vinyl in the name count. Any other word in a patch's name or folder counts too ("glass", "vinyl"). `fx <p> <track> patch 1 --map "clean dark pad, slow"` loads the map's best into the insert.
- `library map-all Omnisphere` runs FX, then the priority patches, then the rest, meant as a plain background process (`nohup node web/scripts/headless/togeda.mjs library map-all Omnisphere &`): no agent watching. One host only: a song's bounce marks that it wants the host (`~/.togeda/host-wanted/<pid>`); the map closes its host after the current print and waits. The patches go in rounds of 1,500, a new process each (one long run grew to 3.4 GB and slowed by half), and the host starts afresh every 400 patches (kept copies slow down). Five failures in a row stop it (a licence or plug-in window would show as failures; never retried). Progress and failures: `~/.togeda/libraries/sound-map.log`.
- `library fx-sounds Omnisphere longer tail, wider [--max 5]` reads the FX map by words (its change on the pad: decay, width, tone, grit, level; dirt and level jumps count against unless asked for), no rendering.
- `fx <p> <track> map <n>` nudges each control of an insert to 0.15 and 0.85 on this track's 8 bars and measures what changed: Omnisphere's layer A filter, amp envelope and unison width (by its XML names), and the P-numbers of each unit in the part's and the Master's racks; an AU's named parameters. Each control is named by its strongest effect. It's kept per plug-in and sound in `~/.togeda/libraries/params`.
- `fx … tweak <n> --more wetter|brighter|wider|…` or `--toward <profile>` makes one move with the strongest control that way.

Omnisphere's controls by name (Leo 2026-11-28, "1-2" on its FX control):
- **Host automation names.** Omnisphere's AU calls its 512 parameters "Param n". Its saved state says what each one is: `<ML ID="n" Ch="-1" Kind="16" PID="…">`. The defaults are Param 0-7 for the part levels, then 23 per part: `p0_gpfltc` filter cutoff, `gpaea/d/s/r/v` amp envelope, `gpfea…` filter envelope, vibrato, unison, ambience, tone EQ and limiter. MIDI learn uses the same ids, with `Kind="176"` and ID = the CC number. The plug-in host names them from the state (AuHost `omniNames`: "Part 1 Filter Cutoff"), so Togeda's lanes and knobs show the names.
- **FX units in host automation.** A knob Leo assigned in Omnisphere's window showed the form for a part's own FX: `PID="p0_E1_P13"`, part 1, its rack's unit 1, setting P13 (Super Verb's Mix). `fx <p> <track> omni 1 link` links every unit in the part's rack to the free parameters from 192. The host names them "Part 1 Super Verb Mix", with a measured name marked as a guess ("Level?") until a knob assigned in Omnisphere confirms it. Confirmed names are kept for every project in `~/.togeda/libraries/omni-units/truth.json`. Layer, Aux and Master units use id forms not seen yet; a knob of each, assigned once in Omnisphere, would show them.
- **FX-Omnisphere** (the effect plug-in, AU `aumf:AmFX:GOSW`; VST3 too) has one rack, the Master's. Its state has no synth and no default links. Leo's knob showed its form: `PID="FX_MSTR0_0_P6"`, the Master rack's unit in slot 0 (from 0), setting P6, linked from Param 0 up. On it, `fxrack`, `effect`, `omni show/set/link` default to the Master rack. Checked silently on an audio clip: Majestic Hall took the mids' width from 33 to 112, and a ramp on "Master Super Verb Mix" moved the sound. Only the AU's state is edited; a VST3 state isn't a property list, so the VST3 is used as it is.
- **`library omni-units [--units "Super Verb,…"]`** measures each unit type's P0-P14 alone on a dry pluck, each set to 0.15 and 0.85. It names them by the change: Mix, Decay, Pre-delay, Width, Tone, Drive, Level, Rate. About 2 min a unit. Measuring alone is unreliable: it named Super Verb's P13 "Level", because a mix change moves the level too.
- **`fx … omni 1 show`** lists layer A's synth and every unit with named settings. **`omni 1 set "Part > Super Verb > Mix" 0.3`** or `"Layer A > Filter Cutoff" 0.6` sets one in the saved state.

Roles, auditions and motifs (Leo 2026-11-28, "do other stuff like 2,3,5", after the story):
- **Roles beyond four parts (2).** With a story and a layer read, `arrange --like` writes the reference's roles instead of Chords, Bass, Drums and Melody (`--four` keeps those; web/generative/roles.ts). The roles come from its layers and words: Pad (the chords held), Drone (root and fifth, for drone layers or Ambient/Film words), Texture (a slow high swell every other phrase, for Ambient/Reverberant), Bass, Motif (pluck layer or a measured top line), the kit as three roles (Kick, Shaker, Rim) when drums are heard, Sub (when the bass is the strongest layer, only at the loudest phrases) and Impacts (Film words and an impact share of 10% or more, where a section 3 dB louder starts and at the peak). Each track gets its model role (`midi-track`'s roles).
- They enter one at a time, a 4-bar phrase apart, along the energy curve: a first entry is one a phrase, a break adds nobody (it holds the first three tonal roles; the drums step out), everything plays in the section holding the peak, and after it the count holds unless the reference thins. The kit enters where the pulse does. Under 95 BPM the kit is half-time: kick on the one plus the strongest kick step of the second half, rim on beat 3 (a ghost before the one at the loudest phrases), shaker 8ths, 16ths from 60% of the energy range, accents from the reference's hat chances. Fills go on the reference's share of section changes (Windhover's is 0: none). The groove is laid on afterwards with the CLI: `match-groove <p> --like <profile> --keep` keeps the reference's groove template, then `transform <p> <track> quantize --groove <profile> --feel 1` (a track's name in place of `#clip` takes all its clips). `transform <p> <track> thin --grid 1/8 [--bars a-b]` keeps only the notes on a grid (a 16ths shaker to 8ths), by rule rather than chance; `transform <p> <track> hold [--gap 0.5]` joins a run of one pitch repeated into one held note (a slow patch speaks). `transform <p> <#clip | track> strokes` plays a hand percussion part as a player moves it (a shaker goes forward and back): on `--grid` steps (1/8 or 1/16) each pair's first stroke is the push (`--push`, the beat's own push 6 louder) and the second the pull (`--pull`); `--lean 0,3,1,4` adds the same few ms to each step of the beat, every beat (on top of a groove quantized before, so the template stays under it; never random beyond ±1 ms); `--breathe 4 --rest 2` rests the last steps of every 4th bar of the song; `--ghost 0.8` gives the pulls that chance to sound; `--fill` plays four rising 32nds into the clip's next bar. Set push and pull per section clip to follow the story (softer early, fuller at the peak), keep the pull near 80% of the push (the ear stops hearing a 16th pull much softer than that), then `spread --of velocity --scatter 6` for a hand's variety. Windhover v5b's shaker: 8ths 84/70 → 90/74 → 96/80, 16ths 106/88 at the peak, the pull 4 ms late (16ths 0/3/1/4 ms), a breath every 4 bars (8 at the peak), ruffs into Main 2 and Main 4.
- **Audition vetoes and takes (3).** `fx … patch 1 --like <profile> --audition n` (or `--candidates "a|b"`) vetoes before it ranks (web/scripts/headless/spectrum.ts):
  - the part's own bars: a second 12 dB over its loudest quarter (a spike), harshness over 0.3 of the energy at 2-5 kHz (not for hits, nor a part whose tone is 1.5 kHz or over), roughness (the level's 20-90 Hz flutter, 21 ms frames) over 2.6 dB, 2.2 for a Pure profile (held parts only);
  - a probe: three registers (an octave apart; ±5 semitones for drums) at velocities 50, 90 and 120, a bar each, plus a 6-bar held note for parts that hold: clipping, a held note's pitch wobbling over 40 cents (autocorrelation), louder with velocity and even across registers (penalties when not);
  - the role's gate: a drone's held note holds (within 6 dB after 5 bars) and it barely moves; a texture is noisy; an impact is sharp (60 ms to its loudest) with a tail of 400 ms or more (a held probe note); a sub holds 60% of itself under 160 Hz; a kick is a kick or percussion, sharp, short and 30% low; a rim sharp, short and over 700 Hz; a shaker sharp, short and over 2.5 kHz;
  - in context, for the best six left: the track's bars with every other part that has an instrument, as stems: how much of it is buried and how much of the others it hides (1/3-octave masking), and a veto when it takes the mix's worst second over the mud ceiling (0.6 of the energy at 200-500 Hz, 0.48 Pure) that the others were under.
  - `--avoid <hz>` ranks away from a band (a clash's fix). `--takes [<comment id>]` keeps the top three that passed as A/B/C takes on an agent comment over the busiest clip (a new one without an id): each take carries its sound (model.ts `TakeSound`: the slot and its setting's hash, kept with the project's plug-in settings). In the window, a take's label sets that setting as Undo skips and Original puts the slot back; Keep writes it as one Undo step. Every one vetoed: the slot stays and the report says why.
- **Frequencies.** togeda-render's ear has a 1/3-octave spectrum (`third`: the ISO bands 25 Hz-16 kHz, dB under the whole, 8192-point frames), so kept numbers of a link have it once it plays again (`taste add <name> <link> --on-request --refresh`).
  - `spectrum <p> [--like <profile>]` prints the mix's bands, its share under 160 Hz, and the bands most off a profile's (one per region).
  - `masking <p> [--from --to] [--like <profile>] [--deltas]` reads every track as a stem: its spectrum and worst second, which parts share each band, which part hides which and by how many dB (a part buried 3 dB or more in a band holding 5% of it, by the loudest other there, ranked by how much of it goes). It gives fixes as commands: a cut on the masker (`match <p> --track <t> --cut <hz> --db -4`: a bell on the track's AUNBandEQ, added the first time), a register move (`transform <p> <track> transpose --semitones 12`) or another patch (`--avoid`). The part that enters later gives way. `--deltas` reads the mix without each track (the stems' sum less it: Main must have no plug-ins) for level, low share, hits a second by band and the band it changes most.
- **Motif development (5).** The Motif role states a 2-bar theme drawn from the reference's statistics (steps, leaps, range, notes a bar, off-beats; never its notes), then plays it phrase by phrase as: again, an octave up, augmented (twice as slow), diminished (twice as fast, then a third higher), on the Pad's patch in a break (timbre; the Motif rests there), and returning changed in its last phrase (down a fourth, ending on the tonic held). The phrase before the peak changes chords twice as often, with the tonic's second turn borrowed as bVI (once). Rests between the variations keep it sparse.
- `web/scripts/roles-bench.mjs` (local-tests, pure, a few seconds) checks all of it on known answers: the roles a Windhover-like reference asks for and their entries, half-time steps, thinning and at-once references, fills by share; the motif's variations and that its interval runs aren't Windhover's top line's; vetoes on synthetic seconds (flutter, wobble, spike, clipping, harshness, mud); the spectrum on sines and the masking map on parts with a known 10 dB overlap.

`web/scripts/vibe-bench.mjs` (local-tests) synthesizes songs with known answers:
- tempos 60-140 with drums and soft drums
- plucks dry, wet, and wet with pre-delay
- pads, percussion, kick and bass
- bright saws, hiss
- Aeolian, Dorian and Ionian progressions
- pedal and moving bass

With `OMNI=1`, the same notes also go through Omnisphere: dry and in Majestic Hall, and as a pad, a pluck and a percussion patch. It prints each measure's hit rate and fails under the floors.

A draft like a profile (Leo 2026-11-28, "ok", "why not drums/melody?"; named
`--like`): `arrange <p> --like <profile> [--bars n] [--bpm n] [--key …] [--seed n]`
(web/generative/like.ts) writes a whole draft whose numbers fall inside the
profile's ranges, from statistics only, never a song's notes or loop. Profiles keep
each song's shape (taste.ts `shapeOf`: section lengths and levels, each drum step's
chance, swing, feel, the chord loop as numerals, the top line's range, steps,
density and repetition). The draft takes the median form (sections, intro, the bar
of full energy, contrast, builds, fills, gaps, impacts, a break as long as the
songs' break share), a new numeral loop from the songs' chord moves (never one of
their loops, rotations included), drums from the step chances, a bass and a chord
ostinato as busy as the songs' hits a second per band (in every section, so the low
end never drops out; a break is quieter, not emptier) and a legato top line with
their range, steps and notes a bar. The fresh draft against Viatrium (17 songs):
8 measures outside before the density fix, 4 after (2 of them test tones: the top
band and width). headless-e2e checks a fresh draft against a profile of three
arranged songs: at most half outside, and density, breaks, low end and top line
near the profile. `taste check` on a project prints its instruments when a MIDI
track has one (a dry bounce would mute them).

Links (Leo 2026-11-28: "need on request", "muted players, 5 at once", "listen full
tracks", "1x, exact form", then "remove ytdlp"; web/scripts/headless/links.ts):
links are only ever played, never downloaded: no yt-dlp or other downloader, and no
download path in Togeda.

- **Only on request**: an agent plays a link only when the person asked for it;
  `taste add` refuses links without `--on-request`. Files and folders need nothing.
  A link straight to an audio file (a store's preview .mp3, .m4a, .wav…) plays in an audio element of the player's own page, under the same rules (Leo 2026-11-29: Envato previews had come back as empty songs). A track that played nothing or only silence, or under 15 s, is an error ("no audio captured"), never a ✓, and a profile nothing was measured into isn't saved. A store listing (Envato Elements' music search) is read for preview files in the page; Envato loads them only when a play button is pressed, so such a page says "nothing played": pass the preview links themselves.
- **Polite**: each track once ever (its address in
  ~/.togeda/taste/links/links.json; `--refresh` plays it again) and at most 50
  tracks a day per site (`--limit n`), then it says when it continues.
- **Muted players** (Leo 2026-11-28, "muted players, 5 at once at 2x", "listen full
  tracks", then "1x, exact form"): each track plays through the site's own page
  player, whole, always at 1x (Leo "dont keep 2": 2x lost the
  top end and half the section cuts, as measured below), in up to 5 players at once (`--players`, 5 per site at most),
  each its own app with its own muted tap on exactly its web view's WebKit
  processes (by pid: WKWebView's `_gpuProcessIdentifier` and
  `_webProcessIdentifier`, not in its public header; without them one player at a
  time). Bandcamp and SoundCloud players are out of sight (Leo "forget youtube
  its bandcamp", "why opening browser windows": transparent, behind every window,
  never focused, no Dock icon); YouTube's stay in sight, small windows tiled at the
  top right ("Togeda listening 2/5 (muted)"). An album, set or playlist is read from its page's own track list
  (`togeda-listen <url> --list`: Bandcamp's track table or its tralbum data,
  SoundCloud's set list, YouTube's playlist; nothing plays) and shared out across
  the players; each track once ever (links.json) and within the 50 a day per site.
  After 30 s of a track a provisional "sound (early)" (togeda-render features on
  the growing file); the final sound, groove and form only when it has played to
  its end ("sound ✓ form ✓"), and only finished tracks count. Closing a player's
  window stops the run (the others are stopped too) and keeps what finished;
  Ctrl+C the same.
  Checked 2026-11-28 on Viatrium's The Fallen (Bandcamp, 17 tracks), 5 players out
  of sight: all 17 finished in 449 s (7.5 min), each played whole at 2x; nothing
  heard (Leo listened to the first check) and nothing on screen. At 1x (always,
  since) it takes about twice that, about 15 min.
- **How a player plays silently**: `togeda-listen` (bridge/src/tools/togeda-listen.mm,
  Mac) opens the page in a WKWebView in a transparent window (a page plays only
  while visible), presses play (SoundCloud through its embed player and Widget API,
  which play without a sign-in and say the track's length and end; YouTube's ads
  aren't kept and Skip is pressed), declines cookie banners. Silent from the first
  sample (macOS 14.2+): the web view first plays a silent page (an AudioContext of
  zeros), so WebKit's audio process for it starts with nothing to hear; that
  process alone goes into a muted Core Audio process tap that never changes; only
  then does the link load, and if WebKit starts another audio process it stops at
  once. Other apps are never in the tap: not muted, not taken. (2026-11-28 Leo
  heard ticking from a first version that tapped "every new process" and changed
  its list as other apps made sound.) On 13-14.1 it's ScreenCaptureKit, and it
  says you will hear it. It plays at 1x. Checked on one song, the file against the
  same song played by the web view (FUKAQ-2, 247 s): tempo 140.6, key G, 143 of 144
  bars, 12 of 13 section cuts, ten bands within 0.1 dB, onsets within 0.1 a second.
  2x was tried and dropped: the mix is at the output's 48 kHz before the tap, so it
  kept only 12 kHz, brightness 11% low and 6 of 13 cuts; 3x lost all over 8 kHz.
  The tap comes in about 17 dB under the file (measures are relative).

Learning from Keep and Revert: the window keeps each Keep, Revert (Comments
panel, Edit › Revert Last Agent Edit) and Keep Take in the song
(`agentDecisions`, agentEdits.ts `noteDecision`; a revert's record is in its
Undo step); `taste decide <p> keep|revert` does the same from a terminal. `taste
learn [<project>…]` (default: every folder in ~/Music/Togeda) measures each new
one: the edit's bars (one either side) before and after (Loro forks at the
edit's first and last change), or the kept take against each other take,
bounced dry and heard, in ten features (loudness, brightness, onsets, low end,
width, novelty, copies, transition events, the mix's LUFS, notes changed), into
~/.togeda/taste/decisions.jsonl. A logistic fit in plain TypeScript (features
scaled by their spread, a small ridge; takes as Bradley-Terry pairs, both ways
round, no bias) says the weights in words; `taste rank` scores candidates by
it. Below 10 decisions it says how many it has and ranks nothing. Checked in the real
app (2026-11-28, `web/scripts/taste-app-e2e.mjs`, local-tests, the hidden app with no
sound): Keep on an agent's run, Revert on another (taken back with Edit › Undo: its
record goes too), Revert again and Keep Take B are all saved in the song, and `taste
learn` reads 3 decisions (1 kept, 1 reverted, 1 take pair). Checked: 13
decisions on an arranged house project (busier kept, sparser reverted) learned
"clearly keeps edits that make it busier".

**match and ab** (Leo 2026-11-28, "more on 5", "and 6"): `togeda match`
puts Apple's AUNBandEQ (every Mac) on Main or a track from compare's
octave-band differences: bands from 62 Hz to 8 kHz off by 2 dB or more, at
most 6, each moved half the way (shelves at the ends; its parameters are
linear: Frequency 10-23,520 Hz, Gain -96 to 24 dB, Bandwidth 0.05-5
octaves, Type n/10, Bypass 1000+n). Checked: the 1 kHz gap went from -4.6
to -0.5 dB. `togeda ab` bounces the mix (with plug-ins), takes its loudest
--seconds (or the bars given) and the reference's loudest stretch, brings
both to -16 LUFS and writes A, B, A, B with half a second between, plus A
and B apart, to Bounced Files.

**Ask Agent** (Leo 2026-11-28, "try it"): in the Togeda window on a Mac, a
comment or reply sent with Ask Agent (`web/src/arrange/agentAsk.ts`, buttons
in ui/Collab.tsx) writes the song file first, then asks the app
(`agentAsk {project, thread, text, resume?}`, bridge `Bridge::handleAgents`).
The app runs `claude -p` through the person's login zsh in the project's
folder, `TOGEDA_AGENT=claude`, `--allowedTools 'Bash(togeda:*)'`, no
WebFetch/WebSearch, 15 minutes at most, and answers `agentDone {ok,
session, message}`; the page keeps the thread's session (localStorage
`togeda.agentSessions`) and the next ask resumes it. The task tells it to
answer with `togeda reply . <thread>`, which comes into the window as any
agent's edit. `togeda` on its PATH is `~/.togeda/bin/togeda`, a shim every
run of togeda.mjs keeps pointing at this checkout and Node. Output in
`<app data>/agent-runs/<thread>.json`. Test:
`bridge/tests/agent-ask-e2e.mjs` (a stand-in claude). Projects only on the
Mac now take comments without signing in (sync client role 0 until they go
up). The agent hears what is in Audio Files: sounds not yet copied there
(a Demo Song's) are silent to it.

Labit's pin manners (Leo 2026-11-28, "borrow labit patterns behaviors", "do
recs and 6"): `togeda reply <p> <id> --progress "<what you're on>"` (thread
`progress` {by, text, at}; any answer clears it; the window shows it by the
agent's name while it works and 10 minutes after), `--done` (answers and
resolves; `--resolve` still works), `--choice <A> [--hint <why>] --choice
<B> … --recommend A|<label>` (a reply's `choices` and `recommend`, 2-6; the
window draws them as buttons and a tap is the reply "Picked B: …" and the
next ask), and `togeda comment … --suggest` (a thread's `suggest`: Do It in
the window asks "Do it: <its words>"). The agent's task (Bridge.cpp) tells
it to read the whole thread first, answer in one to three short lines, use
--progress past a minute, ask with choices, and leave at most 8 suggestions.
Args keep every flag in order (`order`) for the repeated --choice/--hint.

**Faster loops** (Leo 2026-11-28, "do recs" on headless speed 1-4):
1. A running `togeda serve` takes the launcher's commands (`client.mjs`: a
   plain socket, not node:http, to start fast): its folder, agent name and
   stdin go along, and only a serve of this same bundle (path and time in
   `~/.togeda/serve-<bundle hash>.json`) is used; `TOGEDA_NO_SERVE=1` runs
   here. `info` on a 64-bar project: 73 → 26 ms.
2. Under `serve` the plug-in host stays up between bounces (`warmHost`,
   ended with the server; a host that died is started again next time).
   A bounce after an edit: about 1.0 → 0.75 s on 5 chains of Apple AUs.
3. Print cache: a chain's print is kept in Bounced Files/.render/print-cache
   by its input samples and everything about the chain (plug-ins, settings,
   state, automation, bypass, start, tempo), newest 2 GB; only chains whose
   input or plug-ins changed print again, and the host isn't started when
   none do. A bounce with nothing changed: 0.99 → 0.45 s; output identical
   to a fresh print (`TOGEDA_FRESH_PRINTS=1`). MIDI tracks on the test tone
   print again after any MIDI edit (note chance is seeded by the song).
4. togeda-render's file reads (music, features, analyze-wav, beats, probe)
   are kept in ~/.togeda/cache/analysis by the file's path, size, time and
   togeda-render's own (newest 2,000; temp files and bounces aren't kept):
   `music` on a 3-minute song again 0.5 → 0.06 s, the same answer.

**Round 2** (Leo 2026-11-28, "do recs" on Fable's audit, measured on Leo's Mac):
- togeda-render keeps each file's decoded 48 kHz samples and each warp
  render in `~/.togeda/cache/decoded` (`TOGEDA_DECODED_DIR`, set by
  togeda.ts; key: path, size, time, and a warp's map and settings; newest
  4 GB), mapped back next run. 8 long stems, a printed 3-bar bounce: 383 →
  209 ms; full 743 → 593 ms; WAVs identical.
- `--order` reads no audio (it decoded every file before).
- The plug-in host isn't waited for when a command ends (its accept loop
  takes ~300 ms to stop; it still ends, and ends its helpers); `serve`
  waits when it stops.
- `--analyze` renders the mix on its own thread beside the tracks' passes:
  1.91 → 1.57 s with plug-ins, the same JSON.
- compare --deep: the reference's music and features start before the mix
  bounces, the mix's two run side by side, and the reads are cached
  (`renderJsonAsync`).
- Host start keeps only the newest 8 of our pairings (pairings.json had
  2,832); the `togeda` shim is written only when missing or pointing at a
  checkout that's gone (`TOGEDA_SHIM=1` forces it).
- daw-bridge-headless is dead-stripped and symbol-stripped like
  togeda-render: 3.8 → 2.7 MB.

**togeda tui** (Leo 2026-11-28, "build it" on the TUI mockup): `togeda tui
<project>` (`web/scripts/headless/tui.ts`), the project in a terminal over the
same kept projects as `serve`. Views: arrangement (tracks × bars, sections,
the newest six agent edits' bars tinted, not edits by "you"), mix (fader,
pan, plug-ins, LUFS and peak from `b`, which runs analyze), comments (the
thread, an agent's progress line, its choices picked with 1-6, `c` comment,
enter reply, `a` asks Claude Code headless as the app's Ask Agent does, `k`
keep and `r` revert the last agent edit via `taste decide`). MIDI tracks show notes per bar against their busiest bar (▁ ▃ ▅ █), and a
Notes view (4, or Enter on a MIDI track) draws `togeda grid` for the bars in
view: kit lanes or pitches, velocity as shade. Edits made in
it are named "you: …". The file is watched every 500 ms, so the window's or
an agent's edits redraw. Plain ANSI, raw keys, alternate screen. Not yet:
playback.
