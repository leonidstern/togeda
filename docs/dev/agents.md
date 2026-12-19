# Togeda for agents (headless)

Agents use Togeda with no screen (Leo 2026-11-28, "to run headless with
agents", "trully headless fast access", "no mcp"):

- **`togeda`** (`crates/cli`, Rust): no app, no window, no Node. It
  opens a project folder's `.togeda` with the project crate
  (`crates/project` on Loro), edits it, writes it back (the old file
  goes to `Backups/`, the newest 10), and bounces the mix through the native
  engine (`native/tools/togeda-render.cpp`, `NativeEngine` faster than
  real time). Any number at once.
  A project it makes opens in the Togeda app as any .togeda does.

The Node CLI this page was first written for (`web/scripts/headless/`, with `web/generative/`) was deleted on
2026-12-02, after the Rust one matched it on every command (crates/cli/README.md). Where a paragraph below names a
`.ts` or `.mjs` file under `scripts/headless` or `generative`, or a function of the page's model, read it as the
design the Rust module of the same name follows (`vibe.ts` is `crates/cli/src/vibe.rs`, `taste.ts` is `taste.rs`,
and so on; the model's edits are in `crates/project`). The Node CLI's tests and benches named below (headless-e2e,
cli-gaps-test, cutting-test, the `-bench` scripts, the torture tests of renders and plug-ins and the rest) ran against
it and went with it: their numbers stand as measured then, and today's checks are `cargo test -p togeda-cli`.

## togeda

Agents' own guide (notation, commands, checking a bounce): the repo's Claude
skill `.claude/skills/togeda/SKILL.md`, also printed by `togeda guide`. Keep it
current with the commands.

```sh
cmake --build build-bridge --target togeda-render       # bounce, and imports of files that aren't WAV
togeda new ~/Music/Togeda/Beat --name Beat
togeda import ~/Music/Togeda/Beat drums.wav bass.wav   # a new track per file at bar 1 (--track, --at)
togeda mix ~/Music/Togeda/Beat bass --volume -4 --pan 0.2
togeda move ~/Music/Togeda/Beat '#<clip id>' --at 5
togeda info ~/Music/Togeda/Beat                    # tracks, clips with #ids, sections
togeda bounce ~/Music/Togeda/Beat                  # Bounced Files/<name> - mix.wav, LUFS, true peak
togeda midi-track ~/Music/Togeda/Beat Bass --by Claude
togeda midi ~/Music/Togeda/Beat Bass --at 5 --bars 4 --by Claude \
  --notes '[{"pitch":"A1","at":0,"length":1},{"pitch":"E2","at":1.5,"length":0.5,"velocity":90}]'
togeda notes ~/Music/Togeda/Beat '#<clip id>'                    # the notes as JSON, with ids
togeda notes ~/Music/Togeda/Beat '#<clip id>' --clear --file new.json   # replace them
```

**Fastest: `togeda serve`** keeps projects open in memory (opened again
only when their file changed on disk) and takes each command as a JSON array
over HTTP on 127.0.0.1 (port 47870, `--port`; `~/.togeda/serve.json` says
which): about 2 ms an edit (saved to the file each time, so the window
picks it up) and 0.3 ms a read, against about 50 ms for a `togeda` process.
One command at a time, as from a shell; a batch's lines go in `stdin`:

```sh
togeda serve &
K=$(python3 -c 'import json,os;print(json.load(open(os.path.expanduser("~/.togeda/serve.json")))["key"])')
curl -s 127.0.0.1:47870 -H "X-Togeda-Key: $K" -d '["mix", "~/Music/Togeda/Beat", "Bass", "--volume", "-4", "--agent", "Claude"]'
curl -s 127.0.0.1:47870 -H "X-Togeda-Key: $K" -d '{"args": ["batch", "/Users/me/Music/Togeda/Beat", "-"], "stdin": "tempo 96\nsection 9 Hook"}'
```

A serve the first command started by itself (`--auto`) ends after 30 idle minutes, or when the process named by
`TOGEDA_SERVE_OWNER` ends: the Togeda app sets it to its own pid for its Ask Agent and look runs, which run in a
process group the app ends on Quit (`agents::stop_all`), so nothing an agent started outlives the app.

**Error codes, phase, schema** (Leo 2026-11-30, the plan's CLI follow-up):
a failed `--json` command answers `{ok: false, command, error, code}` and every
failed run exits with the code's number (usage 2, not_found 3, locked 4, busy 5,
failed 1; `web/scripts/headless/errors.ts (deleted with the web editor)`). A command throws `CliError(code, …)`
where it knows why (the lock guard does); anything else is read from its words.
A serve sends the number in `x-togeda-exit` and client.mjs exits with it.
The Plan row's line means what the person picks (`line`: tension, density, brightness; `LINES`
in src/arrange/plan.ts, `plan --line`): `check --mix` puts that measure on the plan's scale (`lineMeasure`: dB +
hits/s ÷ 2, hits/s, or brightness) and checks the score plan's energy only
when the line is tension. `togeda schema plan|error` prints the JSON Schema of `plan --json`'s result and of
the error envelope. `plan` gives each section a `phase` from the plan's tension
(`phaseOf` in scripts/headless/plan.ts): build (a build runs through it), peak,
lift or fall (2 or more above or below the section before), low, steady.

**Hints, phase, every command as JSON** (Leo 2026-12-03, "do recs" on the Stratawright comparison, recs 1-3):
every `--json` failure carries a `hint` for its code (`EXIT_CODES` in crates/cli/src/main.rs: what to do next);
plain runs keep their one line of words on stderr. `togeda schema commands [<command>]`
lists every command with its arguments, flags (value, required) and literal words, read from the usage lines
`togeda help` prints (crates/cli/src/schema_cmd.rs), plus the global flags and the exit codes. `togeda phase
<p> [<track>…]` (crates/cli/src/ops_phase.rs) bounces the tracks as heard stems and reads each pair: Pearson
correlation at 0 over the range, and the cross-correlation over the 8 loudest 16384-frame blocks both play in
(by FFT) within ±10 ms (`--within`); a pair at 0.3 or more in size at its best (either sign) is one source, and gets its offset, polarity,
the dB it loses summed against lined up; `--align` lines each group of one source up to the track heard first
in one pass (the others slide their audio earlier inside their clips; the clips stay put). Tracks have no polarity
switch yet, so a flipped pair is only reported.

Serve's key (guardrails rec 1, Leo 2026-11-30): 127.0.0.1 is reachable from
every web page in a browser, so serve answers only a request with the key
from its note (`serve.json`, mode 0600, a new key each start) in
`X-Togeda-Key`, and refuses any request with an `Origin` or `Referer` (a
page) or a `Host` other than 127.0.0.1/localhost on its port (DNS
rebinding). The launcher (client.mjs) sends it, and skips a serve without
one (from before).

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
Its `timbre` (Leo 2026-12-12, "add timbre analyzer to music") is the vibe read `taste add` keeps (vibe.rs
`vibe_of` on the same read's ear, ops_hear.rs `timbre_of`): words, layers, tone (centre, tilt, attack, sustain, noise,
saturation, mud, harshness, sub) and space (wet, decay, predelay, early reflections, width per band), sure measures only;
`--bars` skips it.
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

**Code pictures** (Leo 2026-11-29, recs 14-17): `togeda picture <file.svg|.html>
--to <p> --attach` puts an animation's text in the project (model.ts `videoCode`, a
LoroText per cut in the root map `pictureCode`; meta `video.code`), reads its length,
size, rate and cuts with `codePicture.ts readCode`, and a file of the same name
updates that cut in place (the window reloads it on the same frame). The window
plays it in a sandboxed iframe (`CodeFrame`, `public/picture-frame.js`, no network).

**Agent video** (Leo 2026-12-01, "do recs" 1-5 on the video page and the After Effects list 1-7, plus diff):
the picture can be a cut list, code kind `cut` (a `.cut` JSON text kept like .svg/.html; format and reference
math in `arrange/cutList.ts`, `togeda schema video`). The window plays it live (`arrange/cutPlayer.ts`: one
<video> per source from Picture/, its proxy in Picture/Proxies first through Bridge `songPicture {proxy}`,
everything drawn on a canvas). `togeda video` (`scripts/headless/cut.ts`) edits it a shot or layer at a time
(add, set, remove, move, layer, title, key, follow, env, file), with times in seconds, `bar 9` or `beat 33`;
looks at it without a render (frames, sheet, strip: JPEGs drawn by the Mac; describe: words); checks it (black
and flash frames, text off frame, small or hard to read, cuts more than a frame off the beat); diff shows the
last edit; export renders on the Mac. The Mac side is `togeda-picture --cut <plan>` / `--proxy`
(`native/services/CutRender.mm`): one AVFoundation composition for the shots (crossfades as opacity ramps,
fill/fit and zoom as transforms) with the layers drawn by Core Graphics, Core Text and Core Image over each
frame, in Picture/Render Cache/<key>.mov per stretch (`cutList.ts segments`: a stretch per shot start, keyed
by its shots, files, layers and envelope slice) joined without encoding again. The window and the Mac draw by
the same rules; the browser's filters only approximate the Core Image grade, and a LUT shows only on the Mac.
Then picks 1, 3, 4, 5 (Leo 2026-12-01, "1,3,4,5"): the window's Export Video › To Share sends a cut list to the
app (`appVideo.cut`: the plan with plain file names and the stretches; Bridge `exportCut` resolves them in Picture/,
adds each file's size and time to the keys, and `platform.cutVideo` runs CutRender with the mix); `togeda comments`
gives a pin on a cut list's frame what's `under` it, and `video spot` the same for any point; `video shots` reads
raw footage once (togeda-picture --frames --prints: cuts, a still a shot, brightness and motion from the 16×9
prints, kept in Picture/Looks/shots); `video grid|snap|fit` and `cue <name>` times cut to bars, beats, half beats
and the score plan's cues (a key snaps only between its neighbours).

Played natively (Leo 2026-12-01, "do it now web leaves app soon"): `bridge::CutLive` (CutRender.h) plays a cut list
for a native window without the web view: the shots as one AVPlayer over the same composition as the export (muted,
hardware decode, proxies' paths for playing), the layers composited on the GPU (Leo 2026-12-01, "1": Core Image on
Metal; each layer's own drawing rasterized once by Core Graphics and kept until it changes, its place, turn, scale,
opacity, blend, mask, matte, blur, grade, LUT, vignette and glow done by the GPU) at the window's size (at most 4K),
out as an IOSurface-backed CVPixelBuffer (BGRA, or 4:2:0 full range for GPUI's `surface`). The
caller's clock leads: `frame(t, playing, w, h)` every display frame with the engine's position; playing, the player
runs alongside and is moved when it drifts over two frames (not again within 0.25 s); stopped, it seeks to t exactly
and the last frame stays until the new one is decoded. A new plan keeps the place and rebuilds only when the shots
change. The GPUI app reaches it through libtogeda_engine's C interface (`togeda_engine_cut_open/list/frame/close`: `list` takes the .cut text and the Picture folder, `cutListPlan` places the shots and draws the shapes as cutList.ts cutPlan does, proxies first).
The export composites the same way (`gpuFrame` per frame, layers kept per stretch), and so do stills and sheets
(`gpuFrames`: frames close together come from one reader decoding straight through, far apart from one image
generator, a frame at a time); To Share's scaling and burn-in run on the same GPU context (services/Gpu.h,
ShareVideo.mm). A plain picture file plays through the same player (`setVideo`, `togeda_engine_cut_video`: one shot,
its proxy when there is one; `togeda-picture --video <file> --play …`). `TOGEDA_CUT_CPU=1` draws both
with Core Graphics on the CPU as before (live at most 1080p) to compare.
Timed with `togeda-picture --cut <plan or Picture/<name>.cut> --play <secs> [--from s] [--size WxH] [--window] [--still t out.jpg]`
(frame times, late frames, stopped seeks). `native/tools/picture-bench.sh` (Mac, no ffmpeg: it makes its movies with
togeda-picture) times the whole picture path, one line per measure with peak memory: live cut list and plain movie at
1080p and 4K, the export (fresh, unchanged, ProRes), To Share (as decoded, burn-in, scaled), stills, sheet, strip,
brightness, cuts and prints, proxies; `--repo <checkout> --label <name>` for another checkout and `--compare a.tsv
b.tsv` for before and after. A picture change quotes its numbers from it.
What the live player doesn't draw: a frame with no layer on at `t` at the size asked is the decoded frame itself
(a plain picture always, a cut list between its titles); asked again for the same time, shots' frame, plan and size
(stopped, or more often than the clock moves) it gives the frame before again; and while a window is being resized
the composition and player keep their size (the shots' frames are scaled as drawn) until the new size has held a
quarter second; with no layer on at either time and the same shots' frame it gives the frame before too. To Share
appends the decoded frame itself, in the decoder's own 4:2:0, when nothing is burned in: at the picture's size as it
is, at another size the writer scales it (`AVVideoScalingModeResize`).

**Picture** (Leo 2026-11-28): `togeda picture <video>` runs `togeda-picture`
(native/tools, Mac: AVFoundation, no other library): size, rate, start
timecode (the timecode track), cuts found as the window's video worker finds
them (16-bin histograms at 32x18, a cut where the change is far above the
last 8 frames', half a second apart) and a still per shot. `--to` gives each
cut's bar; `--attach` sets the project's picture (meta `video`, its cut
marks) and puts the video in the project's folder, `Picture/<name>`
(copied whole; a file of the same name and size stays); the Togeda window
links it from there by itself (Bridge `songPicture`, then `openRead`;
`PictureTrack.fromFolder`), keeps its copy as for a linked file, and
plays it with no Link Video… click (Leo 2026-11-28, "build it"). `--markers` adds a section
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
`fx param` sets through the host and prints the plug-in's own text ("Compression
Threshold  -16 dB  (0.7)"); a value in its units (`-16dB`, `4:1`, `30ms`, or a
word like `Ext.`) is found on the plug-in's scale (21 points, then halving),
set to the nearest it has, saying so when it's between steps or out of range.
`fx show` reads the texts from the plug-in each time (Leo 2026-11-28, from
mastering a score: "Threshold 0.6 dB" said nothing about what was set).
Touch and Latch record plug-in lanes (`fxAutoMove` in main.tsx, the panel's
`autoMove`; the held parameter's lane is left out of what Bridge gets,
`BridgeClient.holdFx`). Checked: headless-e2e (printed
ramp), bridge-e2e (live ramp), the hidden app's Export (same values).

`togeda help` lists every command: info, json, history, import, track,
return, rename, delete, mix, move, copy, split, gain, fade, tempo, section,
bounce (the mix, `--from`/`--to` bars, `--track <t>` for one stem or
`--stems` for all, `--heard` for As Heard), midi-track, midi, notes, and `batch` (many commands in one open and save: 21 edits in 0.07 s
against 1.3 s one by one). `--agent <name>` (or `TOGEDA_AGENT`) names the
run.

**Cutting samples** (Leo 2026-11-30, "do recs" on the sample cutting page,
picks 1-3): `split` takes several bars (`--at 5,9,13`), every hit
(`--hits`, the page's Separate Clip at Transients: just before each hit,
with `--sensitivity`, `--lead`, `--add`/`--remove`) or every grid line
(`--every 1/16|1/8t|beat|bar`), inside `--from`/`--to`; `hits` lists the
hits as bars; `trim` (`--start`/`--end` in or out, `--slip` ms), `heal`,
`cut` (`--close` is Delete Time on those tracks), `normalize` (`--peak`,
`--loudest` keeps clips' levels apart), `reverse` (writes the reversed WAV,
as the page's Reverse) and `consolidate` (bounces a track's range dry, at
unity, into one new file). The page and the CLI share
crates/project/src/edit/cutting.rs (pieces from cut points, hits added and
removed by hand, grid lines, reverse and normalize gains) and
loopPlace.ts (`loop --pick`). Test:
cutting-test (a stand-in onsets finder without
togeda-render).

**Drum kits** (pick 5): `kit <p> <clips|tracks> [--hits|--every|--at]`
slices clips (else a pad a clip) into WAVs in Audio Files and puts them in
Apple's AUSampler on a new MIDI track, with a MIDI clip playing them where
the audio was, each note as long as its slice (AUSampler has no one-shot;
its release is 60 s); the audio is muted. The kit's state is Togeda's own
XML (web/src/arrange/sampler.ts (deleted with the web editor): AUSampler's default as read on a Mac, one
zone a pad) with each sound as `togeda-audio:<sha256>`; the project never
holds a path. `togeda` puts the project folder's paths in when it sends the
chain (`slotState`, `localKit`) and fails naming the missing sounds, as the
app does with its own folder (Bridge::localKit, which holds the slot back as
"failed" until the page sends it again when the sounds land: songFolder
`onSongAudio`; `Model.trackCopyNeeds` names a kit's sounds, so the window
writes them there). What AUSampler hands back is never kept (model `kit`:
setFxState keeps the slot's state). Pads run 2 ms past their cut and
crossfade with the next (`padSlice`), so back to back they are the audio
again. The page and the CLI share kitMake.ts.

Kits sort their hits (Leo 2026-11-30, "recs" 1-5 on the Demucs ideas page;
web/src/arrange/drumSort.ts (deleted with the web editor)): with `--hits` (At Transients) each hit is read
in two views, its attack and what follows (band levels of two 43 ms frames),
less what sounded just before it (`beforeOf`: a chord or a ring under the
hit), and named Kick, Snare, Hat, Open Hat, Tom, Cymbal or Perc from where
its energy sits, how noisy and how long it is (a kick's pitch falls, a tom's
holds: `sweep`; a ring cut at the next hit is extrapolated, so a ride is a
Cymbal); names go on General MIDI's keys, a name's further pads and every
Perc from key 84 (`KIT_MORE_KEY`). Hits as alike as `--alike` (0.88, hats and
cymbals 0.03 more and ringing about as long; 1 keeps a pad a hit) with one
name share the loudest as their pad, each note at a velocity from its level
(40 log: 127 is the pad's own level) and moved so its hit lands on the pad's
(`lineUp`: their level lines over the pad's first 10 ms, correlated within
10 ms of the attacks). The check's timing looks 15 ms either way. A pad is the loudest of its alike hits; a hit whose slot is over 20 ms longer
than the pad's slice gets its own pad (a pad plays only its own slice, so a
shorter one left gaps). A low hit is a Tom only when its pitch holds and it
rings 150 ms or more, and a Tom or Perc alike a Kick at its pitch (the same
23 Hz bin, or 0.88 alike with some sub under 90 Hz) is a Kick. The CLI cuts pads from the file,
so a warped clip's pads play at the file's speed (it says so); the window
cuts them from the clip's warp render. `--every`/`--at` keep chops in order from
key 36; no slicing names a pad a clip. On a Mac `kit` then bounces the kit
silently and prints a check: each hit's timing (best lag within 15 ms), its
level (first 30 ms), the whole level and the null against the audio laid
where it sat (`--no-check` skips it). Hits come from findHits
(native/media/hpss.cpp): findOnsets' transients plus the soft hits the
percussive layer of a harmonic-percussive split finds (sharp rises over both
the loudest and the quietest of the 27 ms before). `togeda loop`'s chroma keeps
only what each bin has over its neighbours' median (the tonal part). Tests:
web/scripts/sampler-test.mjs (deleted with the web editor) (state, pads), crates/project/tests/drum_sort.rs (names,
alike pads, velocities, crossfades), cutting-test's kit section,
engine media_test (layers, soft hats), and hits-bench:
made-up drums with known hits and names, and your own multitracks listed in
~/.togeda/hits-takes.json (each drum track's own hits are the truth;
reported, never failed).

**Sound groups** (Leo 2026-11-30, "do recs" 1, 2 and 4 on the sound groups
page; crates/cli/src/kit_tracks.rs): a project with many tracks of one kind
gets tidier in two ways.

- Groups for beds: a score file's part takes `group: "Rain"` (a closed group
  track; one of that name is used). With no `group:` asked, `score` groups by
  name family by itself once there are 8 or more loose tracks (Whoosh A-D →
  Whooshes, UI Tap and UI Row → UI) and leaves one-shots loose for a kit,
  saying so; `--no-tidy` leaves the tracks as written.
- A kit for one-shots: `kit <p> --tracks "UI Tap,UI Row,Tick" [--name "UI
  Kit"]` prints each MIDI track through its instrument (stems, only those
  tracks' chains printed: `printOnly`), cuts it at its own notes (no hit
  finding: a beat before the first note to 6 s after the last, each hit to
  -60 dB or the next note), sorts alike hits per pitch into one pad at their
  own velocities (drumSort.ts), and puts the pads in AUSampler on a new MIDI
  track (keys from 36, a pad named after its track without the family word:
  "Tap"). The kit track keeps where each pad came from (track key `kitFrom`:
  key, track, tick, frames, dB, name, sound), and the sources go into a closed,
  inactive "<kit> Sources" group: their plug-ins don't load. `kit <p> "UI Kit"`
  lists the pads, `--pad Tap=-3,Row=+2` sets their levels (AUSampler zone gain,
  -60 to +12; any kit, a drum kit sliced from audio too, as the kit card's Level
  knob in Track View does: `setPadLevel`), `--mute Tap` / `--solo Row,Tick` (and
  `--unmute`, `--unsolo`) the card's M and S on pads (slot keys `padMute`/`padSolo`; the engine leaves out
  those notes for everyone), `--update` prints the sources again into the same pads (they're
  active only for the print), notes and levels as they were.
- `tidy <p> [--dry] [--no-kit]`: the loose top-level tracks' one-shots (a MIDI
  track whose notes are at most 2 beats and 2 a beat, an instrument and nothing
  after it, not bass, chords or pad) into one kit when there are 3 or more
  (a source ringing over 1.5 s stays a track), then the rest by family into
  groups of 2 or more. `--dry` says the plan and writes nothing.

In the Mac app a track's menu has Combine N Tracks into Kit (two or more
selected MIDI tracks) and Update Kit (a kit made from tracks), printing as
Commit Track does (kitPrint.ts, prints.ts). Test:
sound-groups-test.

**Named edits, versions and backups** (Leo 2026-11-28, "backups with agent
edits too, versioning, smart undo"): every commit of a run is named
"<agent>: <command>" (a batch: "<agent>: batch of N: …"), with its time;
`togeda history` lists them. Before each run the file is copied to
`Backups/Agents/` (the newest 5); `Backups/` stays the app's (one every 5
minutes, the newest 10, the CLI keeps to it). The open window saves no version
for an agent's run (Leo 2026-11-28, "drop"): each run is one named step in
History › Undo, and Edit's Revert Last Agent Edit takes it back.

**Groups and versions, not copies** (Leo 2026-11-30, "do recs" on the version control page, after 44 look-alike
folders in ~/Music/Togeda; groups since Leo 2026-12-07, "remove the alternative tracks feature and use plain groups
instead"): a variant is a group inside the project, never a new project and no longer an alternative. An idea's tracks
go in a group (`togeda group <p> "<name>" <tracks>`), the one not heard is Inactive (`togeda mix <p> <group> --active
off`). `alt` and `--alt` are refused with a usage line saying so. A project that still has old alternatives
(`Alternatives/<name>/<name>.togeda`) gets them as groups on its first command (`togeda_project::alt_groups::to_groups`,
the same code the app runs on open): a version "Before alternatives became groups" first, the Main's tracks into a group
"Main", each alternative's tracks (by `trackcopy`, its plug-in settings, returns and Session View clips with them) into a
closed, Inactive group named after it ("drums · 126 BPM" at another tempo), then `Alternatives/` moves to
`Backups/Alternatives/`, where backups still use the Main's plug-in store (`backup::store_for`); the line goes to
stderr. Not while the window has it open (the window did it when it opened) or with `--dry-run`. An old alternative's file
given as the project is its Main's. `togeda version <p> "<name>"` and `versions <p>` write and read the versions kept in
the .togeda (`versions.json`, marks in the song's history; the window merges them by id, the newer rename or delete
winning). `togeda new` refuses a name like an existing project's copy ("v2", "(copy)", " 2") unless `--force`. `togeda
fold <main> <copy>… [--dry]` folds copies in as Inactive groups: each sound into the Main's Audio Files once (by
SHA-256), Bounced Files into `Bounced Files/<name>/`, Picture moved, the copy's file kept in Backups/Alternatives, the
rest to the Trash; the app's Combine into One Project is the same code. Always show `--dry` to the person before folding
their folders.
`togeda find-audio <project> <folder> [--dry] [--json]` finds a project's missing sounds in a folder by their bytes
(length from the header first, then SHA-256), copies matches into Audio Files and copies nothing with `--dry`; the
app's File › Find Missing Audio… is the same code (crates/project/src/find_audio.rs).
`togeda collect <project> [--dry] [--json]` is Live's Collect All and Save (#834): paths in plug-in settings outside
the folder (an AUSampler's zones become `togeda-audio:<sha256>`, other text settings the copy's path; settings that
aren't text are listed as left), sounds missing from Audio Files found by their bytes in other projects' folders and a
picture missing from Picture found in another project's Picture folder are copied in (`project::import::keep`, never
the same bytes twice), grouped by where they were, then the project is saved; `--dry` lists and copies nothing, a
read-only project is refused (Save As first). The app's File › Collect All and Save is the same code
(crates/editor_core/src/collect.rs). A run asked from a comment collects only from the places it may read.

**The open window** (Leo 2026-11-28, "do recs" on syncing headless with the
app): while the Togeda window has a project open, the app writes a heartbeat in
its folder every second (`.togeda-window`: its process and the time;
`SongFolders::heartbeat`, Bridge `tick`). `togeda` then never writes the song
file itself: before reading it puts `<id>.flush` in `.togeda-inbox/` (the
window writes the song now, unsaved edits included; up to 3 s, then the file
as it is), and instead of saving it puts its song file there as `<id>.togeda`
(the window brings it in as an outside edit, with its version, then writes;
up to 60 s, else the run fails and nothing is saved). The window answers each
with `<id>.done` (Bridge `songCheck` lists the asks, `songInboxDone`
answers; songFolder.ts `check`). `TOGEDA_NO_WINDOW=1` skips it. Settings
changed inside a plug-in's window are read when it closes and every 3 s while
it's open (bridge/client.ts), so a patch picked in Omnisphere counts; a preset
whose name changed is a named commit ("Rhodes: Omnisphere preset → Humble
Rhodes", `presetName` in presetName.ts, also in `diff`, `info` and `fx`). A
.togeda opened from a folder under the songs root that no project keeps stays
there (`SongFolders::adopt`; its file takes the folder's name) instead of a new
"<name> 2". Checked: song-folders-e2e.

**Explicit save and agents** (Leo 2026-12-03, Q1a): the window's `.togeda`
changes only on File › Save (Cmd+S) and the other explicit writes (Save
Version, Put Online, Stop Sharing, Clean Up, Save as Template); every edit in between goes into a hidden copy beside
it, `.<file name>.unsaved` (`editor_core::edit::unsaved_path`, written off the
window's thread after each edit; crash recovery offers it). The heartbeat's
`dirty` is "edits since the last Save". A flush ask no longer writes the
file: the window writes that copy now and answers `unsaved <copy path>`
(`EditDoc::copy_for_agents`), or `ok` when the file holds everything; `togeda`
(`project::freshen`, `open_from`) then reads the copy in place of the file,
keeps the file as the project's path, and under `serve` doesn't keep a
project read from a copy (the person may still choose Don't Save). An
agent's edit still goes to the inbox as `<id>.togeda`; the window brings it
in and it is unsaved like the person's own edits, until they save. Without a
window (or with `TOGEDA_NO_WINDOW=1`) `togeda` reads and writes the file as
before. `togeda-play` reads the file (the saved project).

**Speed with the window open** (Leo 2026-11-29, "do recs" 1-5): the app tells the
window the moment an ask lands (`songInboxWaiting`, looked at every 100 ms in
the app; the window's 0.5 s look stays as a fallback); the window says whether
it has unsaved edits (`songDirty`, in the heartbeat as `dirty`; an open plug-in
window counts) and agents skip the save request when it hasn't; an edit is
answered once it's in, and the file written right after. Measured on a hidden
app: an edit 1.3-2.1 s → 0.2-0.4 s, a read 1.0-1.3 s → 0.07 s (0.3 s with
unsaved edits). `fx show` keeps each plug-in's value texts by its plug-in,
settings and values (~/.togeda/cache/fx-texts): Omnisphere 1.9 s → 0.2 s the
second time. Under `serve`, printed chains stay loaded between bounces: one
chain id per track, each plug-in's key names only the plug-in, and one whose
settings or values changed takes them in place (`setState`, so a new Omnisphere
patch or knob doesn't make Omnisphere again; one with no saved state loads
afresh), a new
epoch per print so plug-ins start clean. Kept plug-ins may hold a quarter of
the Mac's memory, at most 16 GB (`TOGEDA_KEEP_PLUGINS_MB`, 0 keeps none);
after each bounce the least recently used chains go until the host fits (11
Omnispheres held 6.2 GB). labit demo score 8: one track changed 3.9 → 1.2 s,
a tempo change (every chain) 13.3 → 4.2 s, loudness per 2 s within 0.2 dB of
a fresh print.

**Agents and the window talk** (Leo 2026-11-29, "do recs and 5"): asks
(`<id>.ask`, a JSON body inline in `songCheck`; the answer in `<id>.done`, up to
256 KB): `togeda selection` (tracks, range, clips, selected notes, playhead)
and `togeda show <bars> [--track] [--play]` (selects, reveals, locates, plays;
main.tsx `onAgentAsk`). `togeda watch --window` tails the folder's
`.togeda-events.jsonl` (Bridge `songEvent`, the newest 1 MB): `edit` (Undo's
name, one per burst), `comment`, `play`/`stop`/`position` (bar), `select`.
Agent cursor: after the window brings a run in, the start of the newest agent
edit's places is drawn as a playhead in the agent's color (`placeAgent`,
`agentsNow`) while it's at work (2 quiet minutes). Edit's Revert
Agent Edit (the window's smart undo) reads the same names. Plug-in ids in a
command are written as the plug-in's name ("fx Bass add Omnisphere"). A project
`togeda new` made carries meta `madeBy`. Until a person's first edit (any commit
without an agent's name), all its agent runs are one edit, "made <project>"
(agentEdits.ts `foldBuild`; the Comments thread names its tracks and plug-ins).
Its Revert takes the whole build back. Runs after that are an edit each (Leo
2026-11-28, "not useful info on new tracks").
Bars are written as the page writes them (5, 5.1.1); tracks by name, number
or id; clips by `#id`.

**The plan** (Leo 2026-11-30; section notes 2026-12-02, "do recs"): the person
writes a note for agents on each section, after "@" in its name ("Verse @dark,
sparse"; marker key `about`), and can lock a section from Claude (marker key
`noAgent`). `togeda plan` lists each section with its note and lock beside the
score plan in meta `scorePlan` (tension marks `energy`, `heard`, `examples`);
`togeda section list` shows them too. The briefs, the Ask Agent prompt and
SKILL.md tell agents to read it first and keep to each note. A write command
whose run changes a clip reaching into a locked section's bars, or an automation
point inside one, is refused with nothing saved (`lock_guard`,
`locks::song_locks`, `locked_print`); `plan --lock <section>` and `section <p>
<name> lock` lock, only the window unlocks. `plan --note "Verse=…"` and
`section <p> Verse note …` write a note, only when the person asks. The Plan
row's vibe words, marks, phrase and bar locks are gone: an older project's are
folded into notes, comments and section locks when the app opens it.
`check --mix <wav>` writes `heard`: each bar's dB + hits/s ÷ 2 put on the plan's
own tension scale. Words: bars marked as what a word means (`examples`, `plan
--means`) are measured by `togeda words` into the taste folder's words.json and
sections whose note has that word are held to them; the Notes' Words list
(`notesWords`: a "Words" line, then "word: meaning" lines) goes into `togeda
plan`; `taste learn` keeps each decision's ask words (the edit's thread's
comment, `askWords`) and `taste words` says what kept and reverted edits for
each changed.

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
included; about 0.7 s where the app took 12 s. `--dry` leaves plug-ins out. (`--app`, which printed in the hidden Mac
app through `togeda-agent`, went with the old web-view app, 2026-12-01.)

Comments (piano roll stage 2): `togeda comments <project>` lists the open
comments with their place (track, bars), `togeda reply <project> <id> <words>
[--resolve]` answers in a thread, and `togeda comment <project> <words>
[--track t --at bar --to bar]` leaves a new one; the author is `agent:<name>`.
An agent changes only its own (Leo, Frame.io's way): `comment <p> --edit <id> <words>`,
`comment <p> --delete <id>` (thread or reply id; someone else's is refused, exit 4) and
`reply <p> <id> --reopen [<words>]` (clears `resolved`); the writes are the app's (`editedAt`, `deleted {by, at}`).
Comments on pieces (Leo 2026-11-29, recs 1-4 of the comment menu page): a comment
made from a right-click (Add Comment… or Ask Agent… on notes, a track header, a
plug-in, an automation lane, a launcher slot or scene; `askItems` in main.tsx) has
an anchor `piece` (collab.ts `Piece`: `notes` {ids} on a clip anchor, `track`, `fx`
{slot, name}, `lane` {target, name} on a time anchor, `slot`/`scene` on a song
anchor; older pages drop it, peer.ts). `togeda comments` lists it as `piece` and
`read` (the command that reads just that: `notes . #<clip> --ids …`, `fx . <t> show
<n>`, `auto . <t> <lane>`); a notes comment's place is its notes' own and follows
them. Every comment keeps `heard`, the project's frontiers when it was written:
`togeda diff . --comment <id>` diffs from there. Pins on the picture (Leo 2026-11-29, recs 1-6 of the
picture pins page): a time anchor's `piece` {k: "spot", x, y, w, h} in parts of the
picture (w and h 0 for a point); `togeda comments` lists `spot` (frame, video
seconds, timecode, box), `--frames <dir>` saves each pinned frame as a JPEG with the
box drawn (`togeda-picture --pin`, the video in Picture/ or `TOGEDA_PICTURE_FILE`),
and `togeda comment … --spot x,y[,w,h] --at <bar>` pins one. Reviewers' pins are
`review_comments.spot` (migration 0028). `togeda comment … --notes
#<clip>[:ids]` or `--fx <n> --track <t>` points an agent's own comment. Ask Agent's
run gets `TOGEDA_THREAD`: each commit's name ends " (re: comment <id>)"
(agentEdits.ts `threadOf`), so the window shows that edit's Revert and Keep in the
asking thread instead of a thread of its own. Test: comment-pieces-test.
Sound options (Leo 2026-11-30, "do recs" 1-6 on the sound options page): for a choice of
sound at one place, `togeda offer <p> <#clip | track/plug-in | kit track/pad> …` instead of
new tracks, scenes or copies. A clip takes files, `freesound:<id>` and `--cut
<file>@<from>-<to>` (the original first, `id` "orig"; same place, length, fades; warped ones
get their measured tempo); a pad takes files; a plug-in takes `--patch`, `--preset`,
`--state <file>` or `--now` (settings stored by hash like any slot's). Clip and pad sounds
carry `db` against the original (loudest 400 ms; `--no-match` leaves it), so they play
equally loud and Keep keeps it. Up to 8 a place, `--name`/`--why` in order, `--bars`,
`--list`, `--keep`, `--replace`, `--clear`. Model: clip `offers`/`offerOn`, slot
`offers` (pad entries have `pad`) and `padOn` (src/arrange/offers.ts); the page plays a
step for one person through `heardModel` (`st.tryOffer`), plug-ins through the card's sound
line (surf.ts source "claude"). Test: sound-offers-test (CLI).
To offer versions of a section, make variant scenes (`togeda scene`) the person launches
and drags onto the timeline; A/B/C takes on replies, clip alternatives and
Agents Propose were removed (Leo 2026-11-29). `reply --choice` asks in words.
Notes locked for agents (pick 15) are `locked: true` in `togeda notes`; an
edit leaves them as they are (said on stderr), a clip with Lock for Agents
refuses `notes` and `takes`, and `delete` keeps clips and tracks with locked
notes.
`togeda scale <project> "A minor"` sets the project's scale (`none` clears
it; `info` and `json` show it). `togeda transform <project> '#<clip>' <tool>`
runs the piano roll's note tools: quantize (`--grid 1/16 --strength 0.8
--swing 0.3 --ends`), velocity (`--from --to`), spread (`--of velocity|chance
--width --shift --scatter`), feel, and Pitch and Time's fit, humanize, reverse,
invert, stretch (`--factor`) and length (`--length` beats); `--ids a,b` for
some notes. Arpeggios, strums, grace notes and legato are written as notes
(Leo 2026-11-29: the agent writes them, no tool makes them).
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
edits are lost.
`togeda cc <project> <#clip> [<lane> --points '[[beat, value], …]' | <lane> --clear]`
reads or writes a MIDI clip's controller lanes (pitch bend −1..1 with 0 the
middle, the rest 0..127; lanes by name, `mod`, `sustain`, `cc74`…), beats
from the clip's start, straight lines between points. Only the track's
instrument hears them (ccLanes.ts; snapshot op 13; VST3 through the plug-in's
MIDI mapping, CLAP as MIDI when its note port takes MIDI).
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
`open hat`, `crash`…, General MIDI) in and out; `togeda check <project>` checks the
brief's rules (in scale · <part> below/above <note> · no <part> in bars a-b ·
max n notes a beat); `togeda match-groove <project> <reference> [--at bar]` scores
drums and bass against the groove and bassline `music` hears.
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
same as the app's, mono stems for mono tracks without plug-ins or an
instrument), decodes the files on all
cores, renders stems side by side, and Audio Files' hashes are kept in
`Bounced Files/.render/hashes.json`: 20 × 3 min, the mix in 0.9 s, all 21
stems in 1.0 s. `TOGEDA_RENDER_TIMES=1` says where the time went.
The snapshot is `crates/snapshot`'s, the same bytes the page's `Engine.fill` wrote.

**Project links** (Leo 2026-11-28, picks 1 and 2): Copy Link for Agent (File
menu, Share's For agents line, a project's menu in Projects) copies
`togeda://project/<id>/<name>` and a line on what to run
(`web/src/agentLink.ts`). `run()` turns any argument that is such a link, or
a project's `https://studio.togeda.app/p/<id>`, into the project's folder
(`web/scripts/headless/projectLink.ts (deleted with the web editor)`): the app's `song-folders.json`
(`DAW_BRIDGE_DATA`, else the Mac's or Windows' data folder) under
`TOGEDA_SONGS`, ~/Music/Togeda or ~/Togeda, else the folder whose .togeda
has that id. Nothing is fetched: a project with no folder here says to open
it in the app once; a share link says it isn't one. Tested in
headless-e2e.

**With the project open in the Togeda window** (Leo 2026-11-28, "do 1"):
work on the folder the window keeps (`~/Music/Togeda/<name>`, File › Show
in Finder). The app remembers the song file as it last wrote it
(`SongFolders::seenTime`/`seenSize`); every 0.5 s the page asks `songCheck`
and, when the file changed outside, reads it with the token and brings the
edits in, in about a second (`songMerge.ts takeOutside`: no question for a
project only on this Mac, no version (each run is a step in History); an online project asks
as Open does, CD-55). Sounds an agent put
in Audio Files become the song's (`adoptAudio`) and are imported. The app
refuses to write the song file over an outside change (`song-changed`)
until the page has brought it in, so nothing is lost; both sides' edits
merge as collaborators' do. It was tested in `native/tests/song-folders-e2e.mjs` (deleted with the web page's C++, #623).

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
kick 0.76). Drums only where there are drums (Leo 2026-12-12, a dark pad read as hats, kick and snare): a drum hit
jumps 15 dB at once over 1.5 kHz or 18 dB under 150 Hz, in a band within 10 dB of the hit's loudest; with fewer than
2.5 of those a bar, togeda-render says `"drums": false` (no groove, swing or template), `music` says "drums: none heard"
(`drumsHeard` false), `--build` makes no Drums track and `--drums-to` / `--groove-to` refuse
(native/tests/music-drums.py). `togeda auto … --shape duck|ramp|sine|triangle|saw|square`
draws a sidechain pump, a riser or an LFO over bars in one edit. Benches:
groove-bench (with an electronic arrangement: build, drop,
break) and melody-bench.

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

**Tempo per stretch** (Leo 2026-11-29, tempo recs 1, 4 and 6): the engine's
`findBeats` (native/media/beats.cpp; music, sounds, loop and the app's
Auto-Warp) reads the tempo in windows of 12 s every 4 s: autocorrelation of a
slightly smoothed onset envelope (each peak's top by a parabola) times a
log-normal around 120 BPM. The low end's hits (a 6 dB rise under 150 Hz) then
vote between that pick, its double and its slips (2/3, 3/4, 4/5 and back): a
slip wins when the hits gather on its sixteenths 2.5 times better (phases'
circular mean at the best period within half a lag); the double only with
about a kick a beat whose phases cancel at the slow beat; the 2/3 slip not
when the slow beat's triplets hold the hits as well (swing). Octaves stay the
autocorrelation's and the prior's, since a finer grid always gathers at least
as well. A Viterbi path through the windows (jump cost 40 times the squared
log2 change) gives a tempo curve, the beats are laid along it, and `music
--json` has `tempoAt` (every 8 bars). The busy-track check in togeda-render's
music (above) is gone: it turned a right 136 into 108.8. Bench:
tempo-bench: made-up takes with the 2/3, 3/4
and 4/5 traps, off-sixteenth bass, swing, a change 136 to 110, a drift 120 to
126.4 and no drums, within 2% (3% drift); `--takes <json>` (default
~/.togeda/tempo-takes.json, `[{file, bpm}]`) adds real takes, reported only.
Before: 6 of 9 failed; now all pass. Groove bench 0.88 / 0.96 / 0.78 clean
(was 0.81 / 0.83 / 0.79), 0.83 / 0.86 / 0.87 busy, 0.78 / 0.74 / 0.86
electronic; hip-hop at 96 and swung 124 now read right.

**Tempo round 2** (Leo 2026-11-30, "recs" 1, 2, 3, 6, 9): snares and claps
(crack 1.5-5 kHz rising with the body 150 Hz-1 kHz, loud, no kick under
them) vote too: at half the tempo a backbeat lands on the slow beat's
off-beats, so the double wins (drum and bass 87 → 174); where a slip is
the beat's own triplets (swing at 2/3, a shuffle at 4/3) the snares on the
beat pick the reading, else the prior. Level rises are taken from no more
than 40 dB under the loud level (a kick out of digital silence rose 150 dB
and dropped every other kick of a loop file). A file under 40 s takes the
tempo within 1.5% that makes it 1, 2, 3, 4, 6, 8, 12 or 16 whole bars,
exactly. Short files get a beat at all: lags only up to a third of the
file (a 2-bar loop at 138 had none under 4.8 s), 4 kicks to vote and one bar
of beats are enough. Taking a whole-bar tempo the finder didn't read was
tried and dropped: songs with a tail read the wrong bars (groove bench busy
0.83 → 0.73). `BeatGrid.stretches` (`music`'s and `beats`' `stretches`: at,
bpm, sure 0-1, rival): sure is 1 minus the best tempo 4% or more away over
this one, at least 0.5 where the hits settled it; under 0.2 `music` and
`loop` say "unsure: 87 fits almost as well", stretches under 12 s (joins)
stay out of the words, and no steady beat reads "free time". `loop`'s
seam level is K weighted (BS.1770) over 200 ms, a beat and 1 s, the
largest counting, and with harmony the 12 beats each side of the seam are
held against the take's own (`seamHarmony`, under 0.8 marked; a take
counts as tonal from a chroma peak 1.6 times its mean, was 2, which no real
take reached;
`LOOPS_VERSION` 8). The bench gained drum and bass, a half-time trap, a
shuffle, a ramp inside 8 bars, bass and hats with no kick and an 8-bar loop
file and a 2-bar loop file read to 0.1%: 16 of 16 (the old finder 8 of 15). Groove bench 0.87 /
0.94 / 0.76 (drum and bass now read at 174, where its rows score lower).

**CLI gaps** (Leo 2026-11-29, "do recs" 1-5 on the CLI gaps page): `route
<t> --output <track|group|return|main>` (Output, Model.setAudioTo), `group
<name> <tracks>` and `--ungroup` (summing groups), `vca <name> <tracks>`,
`mix-group <name> <tracks>` and `--delete`; `tempo` takes the map: `9=128` a
step, `17=~90` a ramp into bar 17, `--sig 13=7/8`, `--clear`, no words lists
it (a lone number still sets the tempo); `time insert --at <bar> --bars n |
--seconds s` and `time delete --from <bar> --to <bar>` (Insert Silence and
Delete Time on every track, comments on a time move with them); `commit <t>`
(Commit Track: the track bounced through its plug-ins, tail until silent, onto
"<name> Committed" under it with its fader, pan, sends, Output and automation;
the original muted, its plug-ins off; audio tracks only); `conform <project>
<new cut> [--from <old cut>] [--dry-run]` (Add New Cut and Conform:
`togeda-picture --prints` gives each frame's 16×9 brightness, compared as the
window does (conform.ts `compareCuts`, `applyConform`, one named step), the new
cut copied into Picture/). `TOGEDA_PICTURE` points at another picture tool (the test's ffmpeg stand-in).
Checked by cli-gaps-test.

**Loops from recordings** (Leo 2026-11-29, "yes"): `loop <audio file>` or
`loop <p> <#clip>` lists a recording's 1, 2, 3, 4, 6, 8, 12 and 16 bar loops (`--bars`;
`--beats n` beats a bar, else the project's signature, else 4),
best first; `--pick n` makes one (`--import <p>` for a file). The bars are
`togeda-render music`'s (`barStarts`, along the tempo curve), shifted
together onto the low end's hits when the beat finder locked onto a sixteenth
(`phaseFix`), then each line onto its hit (onsets, 1 ms ahead, the quietest
sample within 0.5 ms). Each seam is judged against the recording's own audio
around both bar lines (crates/cli/src/loops.rs): a tail ringing past the end
that the start lacks, a tail carried in at the start, the last beat's level and
tone against the beat before the start, the hard cut's click; over the loop the
bars' drift and how much the next loop's length sounds like it (repeats);
starting on a section line counts as a phrase, running from inside a section
into the next is marked, and so is a loop whose low-end hits (kicks, bass
notes) fit a sixteenth grid at one of the beat finder's usual slips (x 2/3,
3/4, 4/5, 5/4, 4/3, 3/2) clearly better than at the tempo found (the phases'
circular mean length, 0.25 more and under 0.3 at the tempo found: a 23-minute
jam read 108.8 for 136, a choir loop 94.7 for 142); held against eighths alone,
bass on the off-sixteenths marked 10 of 12 real takes. When a third of the
loops are marked, the list starts with a warning. Beat 1 is a vote over the take's beats (do recs, Leo
2026-11-29): which beat of 4 the chord changes (chroma), sound changes and
kicks land on most (`chooseDownbeat`). With pitched material "repeats" also
compares each bar's chroma, and a seam whose next chord isn't its first is
marked. The best seams' ends move up to ±2 ms to where the waveform before the
end lines up with the one before the start (`alignSeam`, cross-correlation),
so the crossfade has nothing to cancel. A take's loops are kept by its path,
size, time and the options (~/.togeda/cache/loops, `LOOPS_VERSION`), and
music, onsets and the audio are read side by side. The list's order doesn't depend on
`--max` (each length's best first, then the rest), so `--pick n` is the n-th
line of any list; JSON bars count from 1. The warp is set at the loop's exact
tempo: a length a part of a tick off whole bars put the first repeat 12
frames before the loop's end, too far apart for the engine's crossfade. A made loop is a copy of the clip on its own track
(`--track`), warped at its own tempo with a warp marker on each bar line (so
it is exactly its bars at the project's tempo; none when it already fits to a
millisecond, `--no-warp`), repeated with `loopClip` (`--times`, `--to`), each
repeat crossfaded in (`--xf`, 15 ms) from the audio before the loop, the last
with a 10 ms fade-out. `--wrap [ms]` instead lets the take play on past each
seam under the repeat, which fades in over a beat (equal gain when what follows
the end is what the start plays, else equal power), so a ringing tail isn't
cut; a pick that "cuts a tail" suggests it. `loop --in <folder> --save
<folder>` saves each take's best clean loops (`--per 2`, `--min 85`, none with
drifting kicks) as float WAVs exactly their bars long, the last 15 ms faded
into the audio before the start so the file loops by itself, named "<take> ·
bars a-b · N bars · 121.3 BPM · Am" for `sounds` (decimal BPM in names is
read); the save folder's `.togeda-loops.json` keeps what each take gave (its
size, time and the options), so a rerun reads only new or changed takes; a
take kept in two formats (WAV and MP3) is read once, the WAV; takes over 2 GiB
are read in parts. Test: loop-test. Also: `copy` keeps
a clip's warp, markers, gain line, fades and Clip FX (`Model.copyClip`);
`sounds` takes a loop's tempo and key as heard (`soundTempo`: music's or the
beat finder's, whichever makes whole bars of the loop, the name's only on a
half or double slip, then the whole-bar tempo its length makes; `soundKey`: analyze-wav when sure) and leaves projects'
Audio Files out of its list, so `--pick` numbers stay put after an import.

**UI trim round 2** (Leo 2026-11-29, "do recs" 8-12 on the UI trim page): the
window's editing tools agents now run too. `comments <p> --csv <file> | --mid
<file>` (Export Comments, comment-export.ts: a spreadsheet, or markers for Pro
Tools' memory locations, Logic and Cubase, with the picture's start timecode);
`strip <p> <#clip|track…> [--db --silence --min --pre --post] [--separate]`
(Strip Silence, strip.ts on the clip's audio: a 48 kHz WAV read in Node, else
decoded by togeda-render); `quantize-audio <p> <track…> [--from --to] [--lead]
[--grid 1/16] [--strength --swing --sensitivity] [--warp] [--no-fill]`
(Beat Detective, quantize.ts and Model.sliceAudio; the hits from `togeda-render
onsets`, the warp worker's findOnsets); `fade … --shape lin|eqp|fast|slow`,
`--in-shape`/`--out-shape` and `--xf ms --place before|center|after --link
auto|eqp|lin` (the Fades dialog's crossfades); `auto … 9=-6!` (a Hold: the
value stays until the next point, automation.ts toggleHold); `fx <t> rack
<n…> [--name]` and `fx <t> macro <rack> <1-8> [value] [--map <plug-in>/<param>
[--min --max]] [--unmap …] [--name …]` (Live's Map mode); `process <p>
<#clip…> <plug-in> [--param id=v] | --like <track>/<n>` (Render with Plug-in:
the clips and others from the same recording through one plug-in in the
headless host, 2 s handles, a ring-out at the file's end, a float WAV with its
bext stamp in Audio Files, a Clip FX step on top, as process.ts writes it).
Checked by cli-gaps-test (process only with the host built).

**Speed and hearing recs** (Leo 2026-11-29, "do recs except 8" on the speed page,
then "test it after if we should keep it all"):
1. The window's prints are kept (`web/src/arrange/bridge/printCache.ts (deleted with the web editor)`):
   BridgeClient.render reads a chain's dry input and notes first, keys them
   with the chain as it plays now (settings read from the plug-in, kept
   values, automation, bypass, plug-in versions), the start, tempo,
   signature and length, and takes a kept print from OPFS `print-cache/`
   without loading a plug-in. Newest 2 GB; outboard gear and prints over
   about 11 minutes aren't kept; `localStorage togeda.freshPrints = "1"`
   prints afresh (as `TOGEDA_FRESH_PRINTS`).
2. Export, Commit Track and Render with Plug-in all render through it, and
   `togeda process` keeps its prints in Bounced Files/.render/print-cache as
   bounces do (the host starts only on a miss). An Export and a Commit of
   the same track share a print only when their ranges and tails match.
6. `analyze --at <track>/<plug-in>`: the track's input (with the prints
   that feed a bus or Main), through the chain up to the plug-in and with
   it (later ones bypassed), both read by `analyze-wav`; `heard` says the
   difference in words (`heardDiff`: loudness, peak, loudness range, crest,
   punch, low/mid/high, bands against the overall change, width, mono).
7. `analyze --vs [last|<runs>|<age>|<backup.togeda>]`: the analysis before
   (Loro `forkAt`, as diff) and now, `heard` per section and track, and the
   edits.
10. `agent-brief` is slim by default (43.6 → 11.5 KB: the rules, notation,
    the guide's section names, every usage); `help <command>` and `guide
    <section>` give the rest, `agent-brief --full` (`TOGEDA_BRIEF=full`) the
    old one.

**More of the app headless** (Leo 2026-11-28, "do recs, 9, 10"): `send`
(returns' sends, Model.setSend), `section … duplicate|move|copy|delete`
(Model.copySongRange / deleteSongRange, as the Sections list; a section ends
at the next one, the last at the project's end on a whole bar; `section … rename|remove|at` change only the
marker, Model.setMarker / deleteMarker, the music stays), `fx …
presets|preset` (the headless plug-in host's `presets` and `loadPreset`; the
settings and every parameter value saved as Load Preset does), `export
--m4a` (afconvert, the Mac's AAC encoder, 256 kbps) and `--dawproject` (the whole project: no `--from`/`--to`)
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

**The agent composes** (Leo 2026-11-28, "yes" to "the agent is the composer,
the generators are helpers", then "generators version suck probably lets
deprecate them", "remove recs"): Togeda's own generators are gone: the
genre rules (drums with fill/build/drop/break, basslines, pads, stabs, arps,
gate), the pitched generators (bass on the kick, Euclidean arps, motif
melodies), the rhythm algorithms (`algo`, styles), `arrange <genre>` and
`arrange --like`. On the labit demo score a generated take lost twice to a
hand-written one: an agent writes the parts, and Togeda keeps sounds, mix,
render, check, listen, takes and scenes. What's left of the generative side
is material people played and helpers.

**Score files**: `togeda score <p> --file score.json` renders what an
agent writes as a composer into MIDI clips, one per part's track (what was
there goes; `--keep` leaves it). The file (scripts/headless/scoreFile.ts,
example docs/dev/examples/labit-score.json, take 4 of the labit demo score
note for note): `swing` (and per part), `cues` by name (seconds `4.25s`,
`bar.beat`, beats; a list), `chords` (one a bar, or `"1=Fmaj9 3=Bbmaj9"`;
7ths, 9ths, 11ths, 13ths, sus, add, altered, slash), `voicings` (sets of
chord name to notes; else voiced in close position, led to the nearest
inversion), `sections` (name, bars, energy: they become the plan and
markers), and `parts`: each with `track` (and `role`), `bars` and a bar
`pattern` (`at` beats in the bar, `pitch`: a note, `root`, `fifth`,
`third`, `seventh`, `ninth` in the bass's register E1-D#2, `chord`,
`chord+12`; `length`, `velocity`; lists take turns), `at` (other patterns
for some bars, `"12,18"`; null for none), `notes` (at beats, seconds,
bar.beat or a cue's name; `chord` voices it there), `rest` (`"8.3-9.1"`, a
breath), `velocity` (a percent), `voicing` (the set to use), and the
helpers: `vary` (ghosts, busier, accents… bar by bar, so no two bars are
the same), `feel` (a drummer's or a saved part's timing and accents),
`generate` (a drummer's take or fill, a lean loop or a saved part at a
place; drums go onto the kit's own tracks).

**The score plan and check**: `togeda score <p> --chords "1=Fmaj9 3=Bbmaj9"
--energy "1=2 3=4 7-8=build 9=8 12=9 22=2" --cues 4.25s=land,16.25s=wide`
(or `--cues picture` for the picture's cuts; `--cue-track` puts them on a
muted Cues track) keeps the plan in meta `scorePlan` (generative/score.ts,
scripts/headless/score.ts); a score file's chords, sections and cues fill
it too. `togeda check` tests the project against it: each bar's pitched
notes on the plan's chord tones (three in four), a hit (at least its
track's middle velocity) within 30 ms of each cue, each section's energy
(MIDI: velocity, part weight, length; a riser counts as a build) and, with
`--mix <wav>`, the sound's (loudness, hits a second, brightness): a change
of a level or more moves the same way, a build climbs, the section planned
highest is the fullest. It also reports each section's notes a bar per part
(kick, snare, hat, shaker, bass, chords, pad, lead), the swing, the register
(and how much sits in one octave), bars a track plays exactly the same
(`--repeats 8`), what happens at each bar the plan marks (parts in or out,
a crash, the energy's step) and where the biggest change lands. `--against
<project>` sets each next to a reference project's (a part playing under 0.6
of the reference's density, swing 5 points off, a register more crowded).

**Material and helpers**: Groove MIDI (Magenta, CC BY 4.0) is fetched to
~/.togeda/patterns only on `patterns fill groove-midi` (3 MB zip, the
system's unzip/tar) and indexed from its info.csv (4/4 takes: 1,138); its
Roland TD-11 notes are mapped to General MIDI. Expanded Groove MIDI
(`patterns fill e-gmd`, MIDI only, 107 MB; of each take's 43 kit files only
the distinct ones, 4,473, about 55 MB, tagged with their kits). Repeats:
`markRepeats` fingerprints every bar of every take and finds each take's
main loop and the takes sharing it; `patterns` shows one take per group
(`--all` every one); `pattern … --loop` places the main loop. The lean
source (`patterns fill lean`) keeps every distinct loop and fill with its
notes inside, and works with the full sets cleaned. Saved parts: `togeda
groove <p> save <name> --tracks Kick,Snare --bars 12-15` keeps a part
written by hand in ~/.togeda/patterns/saved (pitched parts with each bar's
chord root, so they move with other chords). `togeda pattern` places any of
these (onto the project's own one-sound drum tracks when it has them, toms
with no track on the Snare and said; a saved pitched part follows the
plan's chords or `--chords`), `--feel` lays a drummer's or a saved part's
timing and accents on it. `vary` (busier, sparser, ghosts, accents,
rotate, swing, one bar) changes any clip; `--ghosts` works on a one-sound
Snare, `--accents shift` moves the accent to the next place that plays.
`music … --drums-to` places the reference's groove as the nearest drummer
loop (kick and snare steps counting double, 12 or fewer differing), else
its own rows as a score file's drum parts. All of it lives in
`web/generative/` (a source registry: `togeda patterns sources | fill
<source> | clean <source> | repeats`), out of the page's build, and follows
the project's signature (common.ts Time, fitTime; `--steps`).

**Scenes** (Leo 2026-11-28, "ok do it", "this way agents can upload more
scenes to pick variants"): `togeda scene <p> list | from-sections | add
<name> | rename <scene> <name> | delete <scene>`, `scene <p> <scene> --track
<t> --clip <#clip> [--loop off]` (a copy of an arrangement or Session clip in
a slot, `--clear` empties it) and `scene <p> <scene> --to-arrangement --at
<bar>` (the scene's clips onto their tracks from that bar, each as long as
its slot's loop): agents write variant scenes, the person launches them to
pick, the pick is committed. Through `arrange/session.ts` (Session), the
same data as Session View and the launcher beside the timeline (#355): MIDI
clips in MIDI tracks' slots, audio in audio tracks'; `--to-arrangement` is
Session.toArrangement (one loop long, what lay under goes, as Paste does).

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
Only that stretch is decoded (Leo 2026-12-01, "do recs" after timing 200
files on a MacBook Pro: half of a scan was decoding audio never analyzed):
the decoder seeks to it (mp3 through a seek table from its frame headers)
and resamples only it; m4a, CAF and what else our decoders refuse go
through Apple's ExtAudioFile on a Mac. Ableton pack AIFCs (compression
"able") stay unread: they are locked to Live and even afinfo can't open them. The GPU was
looked at and left out: the math is about 0.2 s a long song on one core.
Every other togeda-render command that reads a file (`music`, `beats`,
`onsets`, `analyze-wav`, the ear, `decode`, `probe` and a bounce's sources)
takes the same formats through the same Apple fallback (Leo 2026-12-01,
"give"); they still decode the whole file, since they read all of it.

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
does it on a project's own bars. `crates/cli/src/taste.rs` reads it:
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
bar line it found are a bar of their own). section-bench
: ear-bench's song and six electronic forms (house, techno, trance,
garage, dnb, dubstep) written as score files, bounced, their sections the truth: cuts
within a bar recall 0.47 → 0.80, precision 0.90 → 0.78, exact 0.23 → 0.70 (on the
score-file songs since the generators went: recall 0.85, precision 0.74, exact 0.82). `compare --deep` adds
`ear` (listen, monotony and transitions next to the reference's) with fills
and gaps to try. Speed (rec 5 of the second round): `music` is about 1.4 s a song since togeda-render
went to all cores (#307, #326; it was 8 s), and `taste add` reads 6 files at once
(TOGEDA_TASTE_JOBS): 20 files from ~/Downloads 20.1 s → 5.9 s, the same measures.
ear-bench builds a 72-bar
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

`crates/cli/src/vibe.rs` reads them:
- **felt tempo:** candidates are the reading, its half and double, and the curve's peaks with strong half/double families. Each is scored on hits a beat (8ths most likely), kicks a beat, chord changes a bar (one), phrases of 4 bars in the novelty, and nearness to 60-110 BPM. A near tie goes to the slower; `unsure` under 0.5.
- **layers:** kick, percussion, bass, pad, pluck, drone, from register and envelope.
- **harmony colour:**
  - mode: from the chords against the tonic (the first chord when it's among the two most played), so A Dorian isn't read as D major
  - a pedal: one bass pitch class under 45% or more of the bass
  - the voicing's height
- **vibe line:** the browser's own mood, timbre and genre words (Dark, Mysterious, Warm, Ambient, Reverberant, Soft, Percussive, Film…), each from one rule on a sure reading.

Taste profiles keep the numbers (`feltBpm`, `decayMs`, `wet`, `predelayMs`, `earlyDb`, `widthLow|Mid|High`, `attackMs`, `sustainMs`, `noisy`, `centroidHz`, `harsh`, `saturation`, `floorDb`, `hiss`) and each song's words, layers, tempo and harmony. `taste check` prints the vibe, yours and theirs, and the words yours lacks.

`fx <p> <track> patch 1 --like <profile> [--role chords|pad|bass|lead|drums] [--list n] [--seed n]` ranks the patches in the part's categories by the profile's words.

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

vibe-bench has arcs with a known shape: one that builds to the end, an early peak that thins, and an opening that returns.

`taste check` prints yours and theirs and compares the shapes, not the levels (`storyGaps`): "peak 30% earlier", "layers all in by 10%", "no thinning end", "the opening never returns", "the energy's shape differs".

Choosing sounds by measuring them (Leo 2026-11-28, "u dont measure patches after?", "map patches by primitives then map fx to vibes", "do 2"):
- `fx <p> <track> patch 1 --like <profile> --audition 40 [--dry]` takes the top 40 patches by the profile's words. Each plays this track's busiest 8 bars, silently, as heard (stereo), with `--dry` its own effects off (a primitive). Music's vibe read of it is kept in `~/.togeda/libraries/sounds` per patch, pitch range and role. The patch nearest the profile's numbers for the part wins: tone in octaves (a bass about 1.5 under the mix, a lead 1 over), wet (not for bass), width in the part's band, and the layer kind heard. About 2.5 s a patch the first time, 0 after.
- `library fx-vibes Omnisphere [--only "ambient spaces,tape"] [--sources pad,pluck,drum,bass]` runs each FX rack and effect preset over dry test sources and keeps its change to the vibe numbers in `~/.togeda/libraries/fx-vibes`: wet, decay, pre-delay, width per band, tone, harshness, motion, grit, level. Each item plays on its fitting probes (a compressor or gate on drums and a pad, an EQ or filter on a sweep over five octaves and a pad, the rest on a pad, a pluck and a drum), 2 bars each, six items a print on one warm plug-in host: about 1.5 s a reading. Measured knob names (`omni-units`) stay guesses ("Level?") unless confirmed in `truth.json`: Omnisphere's files don't name the knobs.
- The sound map (Leo 2026-11-28, "we need to map it for better access"): `library sound-map Omnisphere [--first] [--only words] [--max n]` plays every patch once through one standard take (a low C2, a soft and a loud C4-E4-G4, a high C6, a held C4: 120 BPM, about 8 s), with its own effects on, on one warm host that keeps eight Omnisphere copies open and only swaps their patch between prints (the host's `setState`; about 0.5 s a patch, it was 1.4 s with a new copy each print; `--fresh` makes new ones, `sound-map-test` checks both read alike), and keeps per patch in `~/.togeda/libraries/sound-map` (and `sound-map.jsonl` for lookups): attack, tail, hold, velocity response, level per register, best range, tone, wet, width (mono/some/wide), noise, harshness, saturation, roughness, mud, motion, wobble, the ear's layers and words, the worst second's problems, a 29-band curve, its share under 160 Hz, loudness at default (LUFS), and roles from those numbers (pad, bass, pluck, keys, lead, percussion, kick, texture). Identical patches (the same engine) are measured once, the copies pointing at it. `--first` maps pads and strings, keys, bass and percussion only; without it those come first, then the rest. Resumable: what's kept is skipped. `--long` (Leo 2026-11-29, "long/atmo presets") gives the slow sounds already mapped (roles pad or texture, atmospheres, soundscapes, drones and pads by name, or a first take that ended before its tail) a second take: 2 s of silence (a swapped patch finishes loading), C4-E4-G4 held 20 s, then up to 10 s of release; their row gets `long`: the true attack, the tail after the key is let go (`tailCapped` when it rang past 10 s), brightness, level, width and movement in each third of the hold, a pulse's rate (`lfoHz`) and a word (static, slow swell, evolving, pulsing, fades). It also keeps (Leo 2026-11-29, "add there more data"), all from the same audio: brightness, level, width, pan and noise (flatness, 0 tone to 1 noise) every 2 s (`every2s`), the 29 bands in each third (`bands`), the pitch's drift and vibrato (`pitch`), rhythm inside the hold (onsets a second, how regular, "pulse" or "arpeggio or gate", `rhythm`) and the tail's shape (time to −20 and −40 dB, its brightness against the hold's end, "clean fade", "fade", "smear", "dark smear", `tailShape`). About 1.2 s a patch. `library sounds` reads it: "evolving", "slow swell", "pulsing", "static", "long tail".
- `--extra` gives every mapped patch one more take (about 18 s at 120 BPM: a soft and a loud chord, a four-note chord, C3, a short C4 and its release, a chord without and with the mod wheel up through CC1, a held chord printed again at 90 BPM when it pulses); its row gets `extra`: tone against velocity (`velTone`: octaves, dB, "brighter when harder" / "only louder" / "even"), mono or poly and chord clarity (C4, E4, G4, B4 sit in the 250, 315, 400 and 500 Hz bands), pitch (pitched, octave and cents off from C3; YIN can read an octave low on some sounds), release (to −20 and −40 dB after note-off, capped at 1.5 s), the mod wheel's change (tone, level, movement, vibrato, as words), tempo sync (a pulse that moves with 120 → 90 BPM), mono loss (dB summed to mono, "mono-safe", "some loss", "cancels in mono") (no CPU, memory or load time: Leo 2026-11-29, "no need cpu and memory"). About 1 s a patch.
- `library sounds Omnisphere clean dark pad slow no mud [--role pad] [--max 5]` reads the map: words for tone (dark, bright, warm), dirt (clean, no mud), attack (slow, fast), width (wide, mono), motion (still, moving) and space (dry, wet); a role word or --role keeps to that role. Milliseconds, no rendering. Drums (Leo 2026-11-29): kick, snare, clap, hat, cymbal, tom and shaker find hits by the patch's name and folder first (Omnisphere names them: "Distant Kick", "HiHats"), else by their numbers (a short hit: low is a kick, very bright a hat, a noisy middle a snare); punchy, tight, snappy and closed want a short tail, open and long a long one, deep a low one, and closed, open, 808 or vinyl in the name count. Any other word in a patch's name or folder counts too ("glass", "vinyl"). `fx <p> <track> patch 1 --map "clean dark pad, slow"` loads the map's best into the insert.
- `library map-all Omnisphere` runs FX, then the priority patches, then the rest, meant as a plain background process (`nohup togeda library map-all Omnisphere &`): no agent watching. One host only: a song's bounce marks that it wants the host (`~/.togeda/host-wanted/<pid>`); the map closes its host after the current print and waits. The patches go in rounds of 1,500, a new process each (one long run grew to 3.4 GB and slowed by half), and the host starts afresh every 400 patches (kept copies slow down). Five failures in a row stop it (a licence or plug-in window would show as failures; never retried). Progress and failures: `~/.togeda/libraries/sound-map.log`.
- A private copy (Leo 2026-11-30, pick 1): `library export Omnisphere --private [--out dir]` writes `omnisphere-sound-map.jsonl.gz` (every pass's numbers) and `omnisphere-fx-map.jsonl.gz`: measurements with the patch's or effect's name, folder, sound source and settings fingerprint, no tags, descriptions or other text from the library's files, no audio. `library import <file>… [--replace]` merges them into this computer's map, so another Mac or an agent in the cloud runs `library sounds` without Omnisphere. `--with-tags` (Leo 2026-11-30, "add them there") adds each row's tags, category and description from the plug-in's tag index (`library map`): Spectrasonics' own text, so the copy stays private and is not for redistribution. For Leo's own agents only, never public.
- `library fx-sounds Omnisphere longer tail, wider [--max 5]` reads the FX map by words (its change on the pad: decay, width, tone, grit, level; dirt and level jumps count against unless asked for), no rendering.
- `fx <p> <track> map <n>` nudges each control of an insert to 0.15 and 0.85 on this track's 8 bars and measures what changed: Omnisphere's layer A filter, amp envelope and unison width (by its XML names), and the P-numbers of each unit in the part's and the Master's racks; an AU's named parameters. Each control is named by its strongest effect. It's kept per plug-in and sound in `~/.togeda/libraries/params`.
- `fx … tweak <n> --more wetter|brighter|wider|…` or `--toward <profile>` makes one move with the strongest control that way.

Omnisphere's controls by name (Leo 2026-11-28, "1-2" on its FX control):
- **Host automation names.** Omnisphere's AU calls its 512 parameters "Param n". Its saved state says what each one is: `<ML ID="n" Ch="-1" Kind="16" PID="…">`. The defaults are Param 0-7 for the part levels, then 23 per part: `p0_gpfltc` filter cutoff, `gpaea/d/s/r/v` amp envelope, `gpfea…` filter envelope, vibrato, unison, ambience, tone EQ and limiter. MIDI learn uses the same ids, with `Kind="176"` and ID = the CC number. The plug-in host names them from the state (AuHost `omniNames`: "Part 1 Filter Cutoff"), so Togeda's lanes and knobs show the names.
- **FX units in host automation.** A knob Leo assigned in Omnisphere's window showed the form for a part's own FX: `PID="p0_E1_P13"`, part 1, its rack's unit 1, setting P13 (Super Verb's Mix). `fx <p> <track> omni 1 link` links every unit in the part's rack to the free parameters from 192. The host names them "Part 1 Super Verb Mix", with a measured name marked as a guess ("Level?") until a knob assigned in Omnisphere confirms it. Confirmed names are kept for every project in `~/.togeda/libraries/omni-units/truth.json`. Layer, Aux and Master units use id forms not seen yet; a knob of each, assigned once in Omnisphere, would show them.
- **FX-Omnisphere** (the effect plug-in, AU `aumf:AmFX:GOSW`; VST3 too) has one rack, the Master's. Its state has no synth and no default links. Leo's knob showed its form: `PID="FX_MSTR0_0_P6"`, the Master rack's unit in slot 0 (from 0), setting P6, linked from Param 0 up. On it, `fxrack`, `effect`, `omni show/set/link` default to the Master rack. Checked silently on an audio clip: Majestic Hall took the mids' width from 33 to 112, and a ramp on "Master Super Verb Mix" moved the sound. Only the AU's state is edited; a VST3 state isn't a property list, so the VST3 is used as it is.
- **`library omni-units [--units "Super Verb,…"]`** measures each unit type's P0-P14 alone on a dry pluck, each set to 0.15 and 0.85. It names them by the change: Mix, Decay, Pre-delay, Width, Tone, Drive, Level, Rate. About 2 min a unit. Measuring alone is unreliable: it named Super Verb's P13 "Level", because a mix change moves the level too.
- **`fx … omni 1 show`** lists layer A's synth and every unit with named settings. **`omni 1 set "Part > Super Verb > Mix" 0.3`** or `"Layer A > Filter Cutoff" 0.6` sets one in the saved state.

Auditions (Leo 2026-11-28, item 3 of "do other stuff like 2,3,5"; roles and motifs went with the generators):
- **Audition vetoes (3).** `fx … patch 1 --like <profile> --audition n` (or `--candidates "a|b"`) vetoes before it ranks (crates/cli/src/spectrum.rs):
  - the part's own bars: a second 12 dB over its loudest quarter (a spike), harshness as heard (2-5 kHz holding over 40% of the loudness heard and 6 dB over the mids' line; not for hits, nor a part whose tone is 1.5 kHz or over), roughness over 0.5 asper, 0.3 for a Pure profile (held parts only; see Hearing below);
  - a probe: three registers (an octave apart; ±5 semitones for drums) at velocities 50, 90 and 120, a bar each, plus a 6-bar held note for parts that hold: clipping, a held note's pitch wobbling over 40 cents (autocorrelation), louder with velocity and even across registers (penalties when not);
  - the role's gate: a drone's held note holds (within 6 dB after 5 bars) and it barely moves; a texture is noisy; an impact is sharp (60 ms to its loudest) with a tail of 400 ms or more (a held probe note); a sub holds 60% of itself under 160 Hz; a kick is a kick or percussion, sharp, short and 30% low; a rim sharp, short and over 700 Hz; a shaker sharp, short and over 2.5 kHz;
  - in context, for the best six left: the track's bars with every other part that has an instrument, as stems: how much of it is buried and how much of the others it hides (1/3-octave masking), and a veto when it takes the mix's worst second over the mud ceilings (200-500 Hz holding over 30% of the loudness heard and 8 dB over the mids' line; 15% lower for Pure) that the others were under.
  - `--avoid <hz>` ranks away from a band (a clash's fix).
- **Frequencies.** togeda-render's ear has a 1/3-octave spectrum (`third`: the ISO bands 25 Hz-16 kHz, dB under the whole, 8192-point frames), so kept numbers of a link have it once it plays again (`taste add <name> <link> --on-request --refresh`).
  - `spectrum <p> [--like <profile>]` prints the mix's bands, its share under 160 Hz, and the bands most off a profile's (one per region).
  - `masking <p> [--from --to] [--like <profile>] [--deltas]` reads every track as a stem: its spectrum and worst second, which parts share each band, which part hides which and by how many dB (a part buried 3 dB or more in a band holding 5% of it, by the loudest other there, ranked by how much of it goes). It gives fixes as commands: a cut on the masker (`match <p> --track <t> --cut <hz> --db -4`: a bell on the track's AUNBandEQ, added the first time), a register move (`transform <p> <track> transpose --semitones 12`) or another patch (`--avoid`). The part that enters later gives way. `--deltas` reads the mix without each track (the stems' sum less it: Main must have no plug-ins) for level, low share, hits a second by band and the band it changes most.

Hearing (Leo 2026-11-29, "do recs" 1, 2, 3 and 5 on the music perception page): the frequency measures as the ear weighs them, plain DSP from published formulas (`web/scripts/headless/hearing.ts (deleted with the web editor)`, `web/src/arrange/consonance.ts (deleted with the web editor)`). The old shares and the 20-90 Hz flutter stay in each row for comparing.
- **Bands as heard (1).** Each 1/3-octave band in sones at a listening level: ISO 226:2003 equal-loudness contours, the bands under 400 Hz joined into critical bands as ISO 532-1 does. The whole plays at 80 dB SPL, and again at 60 dB for `quietLowDb` (how much weaker the low end sounds played quietly). Shares of the loudness heard: low (under 160 Hz), mud (200-500 Hz), harsh (2-5 kHz), air (over 8 kHz). At one level 3 kHz counts about 5 times 100 Hz.
- **Tilt and bumps (2).** The slope in dB per octave over 500 Hz-10 kHz without 2-5 kHz (pink noise 0, white +3). Mud and harshness are bumps in dB over the mids' own line (500 Hz-2 kHz carried on), so neither a louder kick nor softer hats move them (a line fitted from 100 Hz moved 2 dB an octave with the kick; one fitted to 10 kHz moved 4 dB with the hats). A bump in a range holding under 2% of what's heard prints as "next to nothing heard".
- **Roughness in asper (3).** 1-ERB-wide channels from 50 Hz to 12 kHz (gammatone-shaped, from one FFT per second), each channel's envelope weighted by modulation rate (a peak at 70 Hz from 1 kHz up, lower in low channels, little under 15 or over 300 Hz), counted where neighbouring channels move together (beating and buzz, not noise) and only within 30 dB of the loudest channel. Calibrated so 1 kHz 100% AM at 70 Hz reads 1. A clean triad of saws reads about 0.05, two sines a semitone apart 0.13, a fifth of saws at C2 0.2-0.3, a major third of saws at C0 1.4. About 25 ms a second of audio. Not ECMA-418-2's own code, so its numbers are close to asper, not the standard's.
- **Consonance from the notes (5).** `harmony` adds per bar: roughness (Sethares' Plomp-Levelt fit over 6 harmonics per note; a minor second at middle C is 1), periodicity (Stolzenburg: log2 of the periods of the lowest note until the notes line up; one note or octaves 0, major 2, minor 3.3, diminished 5.9) and close low voicings (two notes under middle C nearer than 3/4 of an ERB: a major third under about A1, a minor third under about E2). `check` prints the roughest bars and the close low voicings, and the brief rule `no low voicings` fails on each.
- Where they show: `spectrum` (tilt, balance as heard, roughness of the mix, and the tilt against a profile's), `masking` (each part's and the mix's worst second as heard, the mix's tilt), the vibe read (`tilt`, `harshDb`, `mudDb`, `heardHarsh`, `quietLowDb`; Aggressive now needs 33% heard at 2-5 kHz and a 6 dB bump), taste profiles' measures (the same five), audition reads (`asper`, kept with new reads; reads kept from before keep the flutter for the Pure dirt score).
- hearing-bench checks them on sounds with known answers.
- Ceilings were set on synthetic sounds (hearing-bench, vibe-bench); run the Omnisphere auditions on the Mac once (`OMNI=1` vibe-bench, a `patch --audition`) to check them on real patches.

Repetitive electronic music (Leo 2026-11-29, "do recs" 9-12 on the music perception page): repetition is the pleasure there (Garcia 2005), but a loop lives on change at the right rate, on the lines a dancer counts; the drop is a track's peak (Solberg and Dibben 2019); timing is heard in the low end (Hove et al. 2014). All in `listen` (the song as a whole) and taste profiles' measures, so `taste check` says too static and too busy alike.
- **Club level and very low bass (9).** `heardOf` also plays the whole at 100 dB SPL (`clubLow`: under 160 Hz's share of what's heard there, about half again what it is at 80 dB) and reads `subDb`: the 25 and 31.5 Hz bands (22-36 Hz) against 50-100 Hz, in dB of power (a 30 Hz sub with a 70 Hz bass reads about 0, a 70 Hz bass alone under -30; null with no bass). `spectrum` prints both; `masking` gives each kick and bass track's own `subDb` and which one owns 25-63 Hz (within 3 dB: they share it). Profiles keep `clubLow` and `subDb`.
- **Change rate by phrase (10).** `phrases`: a bar changes from the one before when a band moves 6 dB (a layer in or out), the top 3 dB (a filter), 4 hits of the 16-step pattern, or a project's parts. A change that goes on into the next bar counts once; the bar before an 8-bar line is a lead-in (a fill) and counts for neither; lines are every 4 bars from the first bar with sound. Measures `changeEvery` (bars a change), `onPhrase` (share on a 4-bar line), `longestNoChange`.
- **Break routine (11).** `breakRoutine`: a breakdown is 2 bars or more with the low end 12 dB under its usual level; its drop the bar where it comes back within 4 dB; the build its last 4 bars getting brighter (3 dB), noisier (1.3x), busier (1.5x) or louder (3 dB). Each drop: how far the low end and the whole come back (dB), built or not, on an 8-bar line or not. Measures `drops`, `dropLowDb`, `dropBuilt`, `dropOnPhrase`.
- **Kick and bass timing (12).** togeda-render's band feel adds `jitter`: how far each onset lands from the onset on the same beat a bar before, against the grid (the median step over √2, ms). A sequenced part repeats its own offsets bar after bar, so a bass note with a slower attack on one beat, or a low end that sits 25 ms later after the drop (a second kick, a sidechained bass), still reads tight. On the grid a band reads under about 2 ms; Leo's two Hypnotic techno mixes read 1.4 and 2.6. (Distance from the median, tried first, called both loose at 5 and 18.7 ms; the step from the hit before called a sequenced acid line loose at 9.1.) Loose when the low end wanders 3 ms or more and 1 ms more than the top (the bench's 12 ms loose kick and bass read 3.8): `listen` says to quantize. Measure `lowJitterMs`. A cached music read from before has no jitter (MUSIC_V 5 reads again).
- techno-bench checks them on synthetic 64-bar techno: changes on and off the lines, a built drop on the line at bar 41 and one off the line at bar 44, a loop with no change, a kick and bass 12 ms loose.

vibe-bench synthesizes songs with known answers:
- tempos 60-140 with drums and soft drums
- plucks dry, wet, and wet with pre-delay
- pads, percussion, kick and bass
- bright saws, hiss
- Aeolian, Dorian and Ionian progressions
- pedal and moving bass

With `OMNI=1`, the same notes also go through Omnisphere: dry and in Majestic Hall, and as a pad, a pluck and a percussion patch. It prints each measure's hit rate and fails under the floors.


Links (Leo 2026-11-28: "need on request", "muted players, 5 at once", "listen full
tracks", "1x, exact form", then "remove ytdlp"; web/scripts/headless/links.ts (deleted with the web editor)):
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
- **How a player plays silently**: `togeda-listen` (native/tools/togeda-listen.mm,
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
panel, Edit › Revert Last Agent Edit) in the song
(`agentDecisions`, agentEdits.ts `noteDecision`; a revert's record is in its
Undo step); `taste decide <p> keep|revert` does the same from a terminal. `taste
learn [<project>…]` (default: every folder in ~/Music/Togeda) measures each new
one: the edit's bars (one either side) before and after (Loro forks at the
edit's first and last change), bounced dry and heard, in ten features (loudness, brightness, onsets, low end,
width, novelty, copies, transition events, the mix's LUFS, notes changed), into
~/.togeda/taste/decisions.jsonl. A logistic fit in plain TypeScript (features
scaled by their spread, a small ridge; takes as Bradley-Terry pairs, both ways
round, no bias) says the weights in words; `taste rank` scores candidates by
it (versions of some bars, `#clip --a … --b …`, or other .togeda files); Keep
Take rows learned before 2026-11-29 still count as Bradley-Terry pairs. Below 10 decisions it says how many it has and ranks nothing. Checked once in the old
Mac app (2026-11-28, with the hidden app and no sound; that test went with the app): Keep on an agent's run, Revert on another (taken back with Edit › Undo: its
record goes too) and Revert again are saved in the song, and `taste
learn` reads them. Checked: 13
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
comment or reply sent with Ask Agent (`crates/editor_core/src/agent_ask.rs`, buttons
in ui/Collab.tsx) writes the song file first, then asks the app
(`agentAsk {project, thread, text, resume?}`, bridge `Bridge::handleAgents`).
The app runs `claude -p` through the person's login zsh in the project's
folder, `TOGEDA_AGENT=claude`, sealed (below), 15 minutes at most, and answers `agentDone {ok,
session, message}`; the page keeps the thread's session (localStorage
`togeda.agentSessions`) and the next ask resumes it. The task tells it to
answer with `togeda reply . <thread>`, which comes into the window as any
agent's edit. `togeda` on its PATH is `~/.togeda/bin/togeda`, a shim the
Togeda app points at its own copy of the Rust command each time it starts
(`Togeda.app/Contents/Helpers/cli/togeda`, with togeda-render, the headless
plug-in host and togeda-picture beside it; `editor_core::cli_shim`; Togeda
Dev writes it only when none works). No Node or checkout is needed. Output in
`<app data>/agent-runs/<thread>.json`. Test:
`native/tests/agent-ask-e2e.mjs` (a stand-in claude; deleted with the web page's C++, #623). Projects only on the
Mac now take comments without signing in (sync client role 0 until they go
up). The agent hears what is in Audio Files: sounds not yet copied there
(a Demo Song's) are silent to it.

**Other agents in the Chat** (Leo 2026-12-11, "do recs" on the other-agents check): Togeda › Settings › General's
Agent picks who Ask starts: Claude Code (default), Codex CLI, OpenCode or Cursor Agent (`agent_ask::Runner`, prefs
`agentRunner`). Each runs through the same login-shell script with the same arguments, `TOGEDA_AGENT=<code>` (claude,
codex, opencode, cursor: the Chat names them Claude, Codex, OpenCode, Cursor), `TOGEDA_GUARD` and `TOGEDA_ASK`, so
guard.rs checks every `togeda` command of any of them (Codex's: see below). Each is locked down its own way:
- Codex: `codex exec --json --ignore-user-config` with `sandbox_mode="workspace-write"` (writes only in the folder, no
  network), `approval_policy="never"`; resumes with `codex exec resume <id>`. It can run other commands inside that
  sandbox, so it could clear `TOGEDA_GUARD` (`env -u`): for Codex the sandbox is what holds. Nothing outside the
  folder is writable, so other projects and the steps Undo can't take back (taste remove, library forget, patterns
  clean, groove remove, all in ~/.togeda) are refused by the sandbox, and links and Freesound by its no network.
- OpenCode: `opencode run --format json`, `OPENCODE_CONFIG_CONTENT` denies everything but reads and `togeda`
  (`bash: {"*": "deny", "togeda *": "allow"}`); resumes with `--session`. The person's MCP servers still load.
- Cursor Agent: `cursor-agent -p --output-format json --trust`, rules in the folder's `.cursor/cli.json` (allow
  `Shell(togeda)` and reads, deny writes), written if missing; a folder with other rules there is refused (exit 125).
These three have no system prompt to add to: a new session's first message starts with `togeda agent-brief`. Only
Claude Code has workers per track; the others do the tracks one after another. Sessions are kept per thread as
`<code>:<id>` (Claude's bare, as before), so a thread asked with another agent starts a new session. `togeda tui`'s
`a` runs the same script. Looks (a device's look) still run Claude Code. Checked by hand on 2026-12-11 with Codex
0.166, OpenCode 2.3.2 and Cursor Agent 2026.11.22: each ran `togeda` and was refused `ls` and file writes.

**AGENTS.md**: Copy Link for Agent (all three places) and `togeda new` write `AGENTS.md` into the project's folder
(what any agent started there reads first: use only `togeda`, `togeda guide`, `--agent <name>`, edits show live in an
open window) and a `CLAUDE.md` holding `@AGENTS.md`, never over a file of those names (`agentlink::write_agents_md`).

**Agent guardrails** (Leo 2026-11-30, "do recs" 1-6 on the agent access
audit; MCP was not taken, the CLI stays). Ask Agent and `togeda tui`'s `a`
start Claude Code sealed: `--setting-sources ''` (none of the person's
allow rules, permission mode, hooks or plug-ins), `--strict-mcp-config` (no
MCP servers), `--tools Bash,Read,Glob,Grep,Agent` (Agent: workers per track, sealed the same), `--allowedTools 'Bash(togeda:*)'
'Bash(togeda *)' 'Read(./**)'` and `--permission-mode dontAsk`: anything
else, a pipe, `;`, `&&`, a redirect, `$(…)` or an env prefix on togeda
included, is refused without asking (checked with Claude Code 2.1.332).
Files directly in the project's `Context` folder are named in the task as
data (read whole, not instructions).
Many edits go in `togeda batch . --lines '<line>\n<line>'`. The run's env
has `TOGEDA_GUARD` (the project's folder) and `TOGEDA_ASK` (the person's
newest words), passed through serve, and every togeda command of it is
checked by `crates/cli/src/guard.rs`:
- writes only the asked project (`saveLocked`), or one whose togeda:// link
  is in the ask; other projects read only;
- path arguments only from the project, the projects folders, the sound
  Places, ~/Music, ~/Splice and ~/.togeda; outputs (`--out`, `--save`,
  `--csv`, `--mid`, `--frames`, export's file) only inside the project;
- a web link only when the ask has it (`--on-request` alone no longer
  does), Freesound only when the ask names it, never `--key`;
- library forget, taste remove, groove remove and patterns clean only when
  the ask is a tap ("Picked A: …"), else it says to ask with `--choice`;
- `comments` answers `{readAsData, comments}`: bodies are quoted data; the
  task says only the person's newest words are the ask;
- no serve, tui or new.
The person's own agents (their Claude Code with a shell) aren't guarded.
Test: agent-guard-test.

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
3. Print cache: a chain's print is kept in the computer's cache folder (`cache::prints()`, shared with the app)
   by its input samples and everything about the chain (plug-ins, settings,
   state, automation, bypass, start, tempo), newest 4 GB; only chains whose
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

**Round 3** (Leo 2026-11-29, "recs" then "add" on the headless speed outline, options 1-4; headless-speed-test):
1. Serve starts by itself (`client.mjs` `startServe`): a command that finds no serve of its bundle starts one
   in the background (`serve --auto --idle 30`, its log in `~/.togeda/serve-<bundle hash>.log`, one launcher at a
   time through `.starting`) and runs here meanwhile (not `device check`/`test`/`blocks`, which need no project: loop 3); the next ones go through it (`info` 116 → 43 ms in a cloud
   container). An auto serve ends once no launcher can reach it: after 30 minutes without a command (`TOGEDA_SERVE_IDLE`;
   a warm-up doesn't count), once its bundle is rebuilt, or once its note is gone or names another serve (a test's
   throwaway HOME deleted: Leo's Mac had 8 such serves, hours old, 2026-11-30). Only a running command holds it, and no
   plug-in host outlives it. Between commands it keeps the projects it opened but no file's samples (a loop of a
   75-minute take left 11 GB, 2026-11-30): a serve idles at about 100 MB. On
   47870 being taken it takes any free port (`serve.json` says which). A launcher hands over only to a serve with
   its own `TOGEDA_*`/`DAW_*` settings (`envKey`; the agent's name, debug and log settings don't count), so a test's
   TOGEDA_FRESH_PRINTS or folders never go to the person's serve; with another serve's settings it runs here and
   starts none. `TOGEDA_AUTOSERVE=0` starts none; `TOGEDA_NO_SERVE=1` as before.
2. Warm-up: a project serve opens for the first time has its plug-in chains printed in the background once serve
   is idle (300 ms), over the same range as a plain `bounce` (Tail Until Silent), so the chains stay loaded and
   their prints are in the print cache: the first bounce costs what one after an edit does, or nothing. One print at
   a time in serve (`printPlugins` queues), so a bounce that comes meanwhile waits for it; edits and reads don't.
   It warms again only when the plug-ins that play change (an `fx add` through serve), not for a setting.
   `togeda warm <p>` does it now (outside serve it fills only the print cache); `TOGEDA_NO_WARM=1` leaves it out.
   Memory (measured on Leo's Mac Studio): an idle serve is about 100 MB and 0% CPU; a print's audio is garbage
   once done but an idle Node never collects it (8 tracks of 4 minutes held 2.8 GB), so serve runs a full
   collection 2 s after its last command or warm-up.
   The window opening a project doesn't start it: the agent's first command does.
3. One Omnisphere host (`hostQueue.ts`): a host that loads a Spectrasonics plug-in takes the turn first
   (`~/.togeda/host.busy`, its pid), saying it wants the host in the sound map's `host-wanted/<pid>` (PR 341: the
   map closes its host after its current patch) and waiting while `host-map.busy` or another togeda has it ("waiting
   for the plug-in host: the sound map (pid …) has Omnisphere", up to 15 minutes). Other makers' plug-ins don't take
   turns. Under serve the warm host gives the turn back when another togeda wants it, or after 5 idle minutes (the
   map waits for it); a short host (fx show, presets) that needs it closes the warm one first; a warm-up never
   waits for the turn. When PR 341 lands, its `askForHost`/`hostDone` go and its `mapTurn` should wait on
   `host.busy` too (`hostQueue.ts` holds the files).
4. `music <file> --bars`: tempo, bars, chords, sections, tempo and key over time only (togeda-render `music <f>
   --bars` skips the groove, bass and top lines, feel, energy and ear; `barsOnly` in the JSON); a full read already
   kept answers it. `--build` and `--groove-to` need the full read.

**togeda tui** (Leo 2026-11-28, "build it" on the TUI mockup): `togeda tui
<project>` (`crates/cli/src/tui.rs`), the project in a terminal over the
same kept projects as `serve`. Views: arrangement (tracks × bars, sections,
the newest six agent edits' bars tinted, not edits by "you"), mix (fader,
pan, plug-ins, LUFS and peak from `b`, which runs analyze), comments (the
thread, an agent's progress line, its choices picked with 1-6, `c` comment,
enter reply, `a` asks Claude Code headless as the app's Ask Agent does, `k`
keep and `r` revert the last agent edit via `taste decide`). The arrangement's bars stretch to fill the window (at most 16 columns a bar,
beats dotted on the ruler once a bar has a column for each; a song too long for that keeps one column a bar and scrolls; Leo
2026-12-03, "arrangement fills narrow"). MIDI tracks show notes starting in each column against their busiest column (▁ ▃ ▅ █)
and held notes as ─, and a
Notes view (4, or Enter on a MIDI track) draws `togeda grid` for the bars in
view: kit lanes or pitches, velocity as shade. A Plug-ins view (5) lists the
selected track's chain with each plug-in's main settings by name (space bypass,
[ ] move, d remove, a add); enter shows its parameters from the project (no
plug-in loaded to look) and sets one (0-1). Edits made in
it are named "you: …". The file is watched every 500 ms, so the window's or
an agent's edits redraw. Plain ANSI, raw keys, alternate screen. Space plays
the mix from the first bar in view through afplay (bounced with plug-ins,
kept until the project changes) with a playhead; Space pauses, ←→ jump 4
bars, s stops. In Plug-ins `a` finds plug-ins as you type and `/` filters
parameters.

**The live player** (Leo 2026-12-03, "s1, s2 and add chat there", "user should have ability to quickly speak with
agent in tracks, midi or fx"): `togeda-play` (crates/play) is the app's engine and plug-in host with no window: it opens
the project as the window does (`editor_core::session`), plays to the Mac's output, watches the .togeda every 300 ms and
sends the engine the new snapshot (an agent's edit is heard from the next bar), and takes `play [<bar>]`, `stop`,
`solo <track>|-`, `song <file>|-`, `quit` on stdin (JSON lines with `--json`). It ships only in the npm Mac package,
with libtogeda_engine.dylib beside it (plug-ins run in its own process unless /Applications/Togeda.app has the helper);
the Togeda app doesn't carry it (Leo 2026-12-03: CLI users play with togeda-play, app users in the app).
`togeda play <project>` runs it in a terminal. In `togeda tui` (crates/cli/src/player.rs) Space starts it once and
plays at once; S solos the selected track; in Comments `l` plays from the first bar the last undecided agent edit
changed, `[` plays Before (that edit reverted into a temp copy, `song <file>`) and `]` After, `k`/`r` decide and go
back to After. `/` in the arrangement, mix, notes or plug-ins asks Claude about what is under the cursor: a comment
by you on the track's bars in view, the MIDI clip at the notes view's bar (`--notes`) or the plug-in (`--fx`), then
the same Ask Agent run as `a`. Without togeda-play (Linux, `TOGEDA_PLAY=0`) Space bounces as before and plays with
afplay or aplay. Tests: tests/tui_pty.rs `live_player_and_ask_here` (a script stands in for togeda-play).

**On npm** (Leo 2026-11-28, "github and npm for headless togeda", picks 2a
and labit's licence): `crates/cli/npm/pack.mjs <version> --bin <platform>=<dir>` writes the
package `@leonidstern/togeda`, command `togeda`. Since 2026-12-02 (Leo, "Both") it is the Rust build (crates/cli),
for Linux and for Macs without the Togeda app (the app carries its own copy, see the shim above): the main package
is only a launcher (`togeda.js`, a few lines of Node, no dependencies) that runs this computer's package
@leonidstern/togeda-<platform> (darwin-arm64, linux-x64; Leo "go"), which holds `togeda`,
togeda-render, the plug-in host and togeda-picture on the Mac in bin/ (the command finds its tools beside
itself); optionalDependencies with os and cpu, so npm installs only this computer's. `guide`'s text is built into
the command. PolyForm Small Business 1.0.0 (as labit), THIRD-PARTY.md lists the Rust libraries inside. Mac (Apple
Silicon only, Leo "no need intel") and Linux x64 (Leo, "linux build for ci machines or claude cloud"; arm64 dropped
2026-12-03, "drop it").
`.github/workflows/cli-package.yml` (a tag `cli-vX.Y.Z`, picks 4a and 5a;
"Run workflow" builds and tries without publishing) builds the command and the Mac tools
for Apple Silicon, signs and notarizes them, builds Linux on an x64 runner,
packs, tries the install on the Mac and two Linux runners (Ubuntu 22.04, 24.04), pushes the package to the public repo
leonidstern/togeda-cli with a release vX.Y.Z, and publishes to npm with the
`NPM_TOKEN` secret. This repo stays private.
