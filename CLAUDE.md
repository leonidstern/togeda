# Togeda: notes for Claude

Togeda is a collaborative DAW in the browser (studio.togeda.app). Owner and
only decision maker: Leo (GitHub `LeonidStern`). This file holds the context
that is not obvious from the code: product names, Leo's rules, and the
decisions already made, so nobody asks him again. Read it before any work.
README.md and docs/dev/ explain the code (docs/dev/map.md: every part and where it lives, start there); this file
explains the choices.

Focus (Leo 2026-10-29): Togeda is a collaboration tool for music and for
TV/film post-production ("we support all they need"), not a generic DAW.
Docs, videos and feature research lead with working together (share,
comment, review, history) and picture work (spot, stamps, AAF, conform,
deliver, loudness).
Offline first (Leo 2026-11-09, "now its offline first with online
possibility"): docs, README and intro pages present Togeda as working on your
computer first (the Mac app: no account, projects on the Mac) and online when
you share (Share › Put Online and Share); studio.togeda.app in a browser is
the other way in, where projects are online from the start.
No co-editors (Leo 2026-12-03, "no collaborators, we are now only sharing for listening", "clean it up", "clean code
as well"): nobody else edits a project. Share › Put Online is for others to listen and review (listen view, project
link off/listen/comment, review links, albums, reviewers' comments); agents still edit. Gone from the app, crates, api
and pages: presence (others' avatars, cursors, selections, playheads), Follow, Protect Track (older files' `protect` /
`tempoProtect` keys are ignored), invites, roles and member lists for editing (an old edit link only lets people
comment), and wording naming another editor ("Kept a newer change by Ben" is "Kept a newer change"). Don't add
features for several editors.
No relay (Leo 2026-12-03, "remove the relay service and live peer sync; what remains goes over plain api calls"; picks
1a and 2b): the owner's Mac sends the project doc and everyone's comments go up and come down over
`/v1/projects/{id}/docs/{doc}/updates` on each Save (only what is saved; comments within 2 s) (services/api docs.rs,
crates/sync docs.rs, crates/app push.rs,
web/src/listen/docs.ts; docs/dev/architecture.md "Sharing"); pages and the app poll (15 s in front, 60 s behind).
No server auto versions (1a: online versions are named ones, Put Online's and reviews'; explicit save left none on the Mac either).
Session jams wait in `jam_imports` as pending (2b: the import into a project is parked, jam-e2e with it). Don't bring
back sockets, rooms or live sync.

Keep this file current: when Leo makes a decision that later work must
follow, add one line here in the same PR.

## Names and wording

- **Togeda** = this browser DAW, the desktop app and the domain togeda.app.
  Not "Togeda Studio", not "the DAW" in UI text. The desktop app
  is just **Togeda** on Mac and Windows (Togeda.app, Togeda.exe; Leo
  2026-11-09, "rename app to just Togeda, without bridge"): never "Togeda
  Bridge" in anything a user sees (app, page, downloads `Togeda-macos.zip`
  and `Togeda-windows.zip`, guide chapter 03-togeda-app.md). "Bridge" stays
  only as the code's name (folder, classes, `togeda-bridge://`,
  bridge.togeda.app, Windows registry and data folder). Page text says "the
  Togeda app" ("Open Togeda App", "Download Togeda for Mac/Windows") through
  `web/src/arrange/bridge/name.ts`; the Togeda window never offers to
  download or open the app it is, and calls the part that runs plug-ins
  "Plug-ins" ("the plug-in host" in sentences).
- **Session** = the separate jam app (VST3 plug-in, iPhone/iPad AUv3, repo
  LeonidStern/o11-session). Never rename Session to Togeda. App Store name
  "Session: Jam Online".
- What you open, share and save is a **project** in all UI text, the Mac
  app, chat cards and the guide, never a "song" (Leo 2026-11-09, "1 q2 1"):
  the .togeda file, its folder, Open as New Project, and the timeline too
  ("Comment on Whole Project", "Fit Project in Window", "the project's
  start"). An **album** is a group of projects. Only reviewers' pages say
  "song" (an album plays songs). "Demo Song" stays the demo's name; code
  names (`songFile.ts`, `albums.songs`) stay.
- The main output is **Main** in all UI text (as in Live 12), never "Master".
  Code identifiers (`master`, `masterTrack`, track id "master", DAWproject
  role) stay as they are.
- **US spelling** everywhere: Color, Quantize, center, canceled.
- Mac notation in docs and UI: Cmd, Option (not Alt), Shift, Control.
- Guide and README tone (Leo 2026-11-09, "in tone of marketing websites",
  then "do all docs like this"): read like ableton.com and avid.com. Every
  chapter and every section opens with a short bold headline ("Bring the
  plug-ins you already own.", "Seamless edits."), then "you", what it does
  for you, short sentences. Steps stay plain like their manuals: "To …:" and
  numbered steps. New guide text follows the same pattern.
- Pro Tools wording first when naming editing features (Render with
  Plug-in…, Clip FX, Delete Time, Commit Track), Live wording for Session
  View and racks. A track's routing is **Output** and **Input** (Pro Tools'
  words, Leo 2026-11-08 "output input"), not Live's Audio To / Audio From,
  in every menu, the strips and the guide.
- The repo is GitHub `LeonidStern/togeda` (renamed from `browser-daw`; the
  old name redirects).

## How Leo works (workflow rules)

- **Merge only on Leo's word.** Open the PR, show the result, and wait for him
  to say "merge". Never auto-merge. When he says merge, don't hold it for CI;
  watch main afterwards and fix any red fast.
- Until the native/GPUI migration is done (Leo 2026-12-01, "automerge all until done with native/gpui migration"):
  a thread merges its own migration PRs once CI is green, no merge card; real choices still go to Leo.
- **Research first for terse or new asks.** For a new feature, integration or
  a short/ambiguous request, write up options with a recommendation (and
  mockups for UI), then wait for his go before writing code.
- **Docs move with the UI.** Every PR that adds, removes or changes something
  a user sees also updates `docs/guide/*.md` in the same PR. Removed features come out of the
  guide. The guide is public at togeda.app/docs and deploys from main.
  Guide pictures wait for a release (Leo 2026-12-04, "yes" to re-shooting only before a release): PRs don't re-shoot
  `docs/guide/images/*.png`; before a Bridge release run, one PR re-shoots them all with the native editor's
  `guide-shots` (offscreen, docs/dev/native.md "Guide pictures") and merges first. A new picture still gets its
  `shot(...)` line in the PR that needs it.
- Guide pictures are dark (Leo 2026-12-11, "do recs" on the dark guide pictures): `guide-shots` draws them in Graphite ·
  Bold, the `dark-bold` start, to sit on the site's dark pages; the app itself stays Paper only.
- **No animations on the website** (Leo 2026-12-11, "strip website contents to its core, no animations, super lean
  copy"): togeda.app/docs has no videos (docs/guide/videos deleted); the logo's motion stays (Leo 2026-12-11, "keep logo
  motion", below); the home page and download page stay short. This replaces the guide videos rule (2026-10-29).
- **UI and screenshot tests are local only**. Don't add GitHub Actions jobs for them. Actions minutes are
  limited: avoid pushes that start CI nobody needs.
- Smallest Actions use (Leo 2026-11-29, "cut it to smallest possible", "and
  clean actions storage"): open pull requests as **drafts** (they run
  nothing), push freely, mark ready once when done; nothing of Bridge runs
  on main: the Mac and Windows app release is a manual Bridge run on main
  (start it when Leo wants a Bridge change out); Deploy staging redeploys
  only the Railway services whose code changed (a manual run deploys all);
  the engine job runs only when the engine (native/rt, media, include/daw) changed (native tests; smoke reads daw-media from the cache);
  artifacts keep 1 day (optimize baselines 30); Clean storage (manual)
  deletes old artifacts and caches.
- CI on the Mac Studio (Leo 2026-11-30, "move ci to mac studio", then
  "do recs": option 1): GitHub's self-hosted runner under its own hidden
  user `togeda-ci` (`.github/runner/install-mac.sh`); jobs go there while the
  repo variable `CI_RUNNER` is `togeda-mac` (`runs-on: ${{ vars.CI_RUNNER ||
  'ubuntu-latest' }}`), else GitHub. Windows, the CLI's Linux tools and
  optimize.yml stay on GitHub. Workflow steps stay portable (no apt-get
  without a check, `shasum -a 256`, no `stat -c` / `base64 -w0`) and a native
  build's cache key names `runner.os` (docs/dev/setup.md).
  Five runner copies there (Leo 2026-12-01, "run 5", "do recs"): `mac-studio-1..5`, five jobs side by side; a
  job's database and ports come from `.github/runner/slot.sh` (per copy, never fixed), and the long manual jobs
  (GPUI bench, GPUI editor on a Mac) ask for `togeda-mac-heavy`, which only copy 1 carries.
- Togeda Edge (Leo 2026-12-03, "can i always have edge build?"): after each merge to main that touches the app, the
  Mac Studio's heavy runner builds "Togeda Edge" (`bundle.sh --edge`, own bundle id, port 47820, no updates) and installs
  it in /Users/Shared/Togeda Edge (linked from /Applications), never over an open Edge (edge.yml, docs/dev/setup.md).
  Togeda.app stays the released fallback.
- **Heavy tests run on Leo's computer** (Leo 2026-10-29): CI's smoke job
  keeps only smoke; the other browser e2e tests
  run with `web/scripts/local-tests.sh`, optionally nightly. A new e2e test
  goes into that script, not ci.yml. The web editor's own browser tests, benches and the 43 browser scenarios
  were deleted (Leo 2026-12-01, "recs" on the web removal page, step 5; 2026-12-02): what stays in `web/scripts`
  tests the services and the pages browsers still open (listen, review, share, waitlist); the Node CLI's tests and benches went with it (2026-12-02, below).
  The native app's own workflow tests are `shots --test` scripts in
  `crates/app/scenarios/` (`local-tests.sh --native`, migration gaps T1/T2, 2026-12-02); its numbers are
  `perf-native.mjs` in perf.json. The Bridge's browser tests are in it
  too and run when 47800 is free (Togeda Bridge app closed); the summary
  says when they were skipped (Leo 2026-10-30).
- The nightly (Leo 2026-12-02, "run nightly tests, performance"): `.github/workflows/nightly.yml` on the Mac Studio's
  heavy copy at 02:30 UTC when main changed: every unit suite, ctest (labels engine, bridge, nightly), perf-native and
  perf-engine against the median of the last 7 nights (slowdowns warn, tests fail the run). New tests and benches go
  where docs/dev/nightly.md says.
- Testing picks from open-source DAWs (Leo 2026-12-04, "do recs" = 1-5 of the testing survey; not 6 shots diff, 7
  bad plug-in pack, 8 coverage; Ardour's long sessions, frozen files and save-reopen not picked either): the nightly's
  `sanitize` step builds one sanitizer a night (`-DTOGEDA_SANITIZE=address|thread|realtime`, RealtimeSanitizer on
  `DAW_NONBLOCKING`, `sanitizer_canary` must trip), `golden_render_test` keeps reference FLACs (a sound change re-records
  with `TOGEDA_GOLDEN_RECORD=1` and says so), `transport-probe-test` checks what a CLAP plug-in reads, and
  `kill_recover` SIGKILLs a saving editor (docs/dev/nightly.md "Sanitizers, golden renders, the transport probe, kills").
- Property tests, fuzzing and a failing audio-thread check (Leo 2026-12-06, "yes"): proptest for undo mixed with edits
  (`undo_interleaved`), odd values in opened projects (`load_fuzz`) and controller messages (`midi_in_fuzz`); cargo-fuzz
  targets in `fuzz/` and the MIDI byte parser's fuzz, run by the nightly's `fuzz` step; a lock or allocation in
  `DAW_NONBLOCKING` code is a build error (`-Werror=function-effects`), not a warning (docs/dev/nightly.md).
- Agentic UI testing (Leo 2026-12-04, "ok do all" on the 15 options of the agentic UI testing page, separate PRs; UI tests
  use 50 tracks and about 500 clips, 5,000 only in perf benches): `shots` steps name what they press (`click:@Split`,
  `drag:@clip:Bass>@lane:Keys|9`; crate::targets, docs/dev/native.md "Steps by name"); new scripts use names, numbers
  only where the point itself is checked.
- The monkey covers everything (Leo 2026-12-04, "cover everything"): every command, control and menu row is touched by
  the default round or listed in EXCLUDED with a reason; coverage.txt says what isn't.
- Bench gaps (Leo 2026-12-07, "do recs" on the parts with no bench: 1 browser with 2,000 plug-ins, 2 Chat with 1,000
  messages, 3 AAF/DAWproject in and out, 4 the agents' history walk, 5 `togeda loop`/`similar`/fingerprints, 6
  native-edit-bench in the nightly): not benched on purpose, plug-in scans, hardware inserts, audio I/O, the online
  services and the listen page (they hang on this Mac's plug-ins and devices or the network) (docs/dev/nightly.md).
- Waste benches (Leo 2026-12-07, "write benches on speed, waste cleanup"): allocations a still frame (`frame.allocs`,
  the shots binary's counting allocator), memory added by repeated opens and undo (`bench --leak`) and the engine's idle
  CPU are perf.json numbers like the speed ones (docs/dev/nightly.md); a still frame rebuilding what didn't change is a
  bug (the piano roll and Session View keep their clip data while the song is the same Rc).
- More benches (Leo 2026-12-07, "do recs" 1, 3, 4, 6, 9 of what was still unmeasured): Track View with 12 full cards,
  drags on the timeline (first edit, clip move, fade, trim, Option-copy), the app's start on Togeda Edge, bounces and
  Commit Track with and without plug-ins, `listen`/`music`/`compare --deep`; not picked: Audio Clip View (2), picture
  (5), device compile (7), Versions/History (8) (docs/dev/nightly.md).
- Visual fluency (Leo 2026-12-07, "do recs" 1, 3, 5, 6): two-second motions in `shots run:` (scroll, zoom, clip drag,
  Detail View resize, playing, Session View scroll and playing) give p50/p99, frames over 8.3 ms and jumps in perf.json;
  the real window at 120 Hz is `crates/app/macos/present-bench.mjs`, by hand; not picked: pacing (2), GPU time (4),
  signposts (7) (docs/dev/nightly.md).
- Code map for agents (Leo 2026-12-07, "yes" to writing the map down for agents): docs/dev/map.md lists every part of the
  code map with its folders and files; a PR that adds, moves or deletes a folder or a part's main file changes its line,
  and `node .github/map-check.mjs` (CI's `changes` job) fails a path that doesn't exist.
- Build disk (Leo 2026-12-08, "do recs" on the agent tools page: cargo-gc and a sweep; not twig, semguard, spock, blaze):
  run Cargo as `cargo gc build|test|clippy` where cargo-gc is installed (the Macs), `[gc]` in .cargo/config.toml; `cargo
  xtask sweep` (weekly LaunchAgent via `--install`) deletes target/ of merged or 7-day idle worktrees (docs/dev/native.md
  "Chores").
- Performance numbers live in local-tests' `perf.json` (nightly and `--perf`,
  `web/test-results/<date>/`, compared night to night in `perf.txt`); a perf
  PR quotes its before and after from it (Leo 2026-10-29).
- **Show, don't describe.** Leo often reads on his phone: give results as
  screenshots or a short page, not long text. Lead with the result.
- He picks among options quickly ("1-3", "b", "all recs"). Read his short
  answers literally and say how you read them. "recs" or "do recs" means
  build exactly the options you marked as recommended, nothing more; so
  every research page numbers its options and marks the recommended ones.
  Options he didn't pick are not offered again unless he asks.
- **Leo calls the info bar the "text bar".** Icon-only toolbar buttons are
  fine when the info bar names them (Leo 2026-10-28: no captions under the
  toolbar's compact fields).
- Real-device tests (persona and scenario rounds) run on Leo's MacBook Pro
  through Remote Control (visible Chrome, real Safari, the signed Bridge with
  his own plug-ins); headless cloud Chromium is for quick regression checks
  only. Phones stay emulated.
- During scheduled or overnight runs never ask or wait for Leo: pick the
  documented defaults, note each call, and leave a morning summary.
- PR optimize check (Leo 2026-11-28, "do recs" 1, 2, 3, 4, 6, 7, 10, 15, then
  "do 8 and 9 too"): every PR gets one comment, edited per push, with size,
  instruction-count and unused-code changes (TypeScript, Rust crates, C++
  functions) against main (`.github/optimize/`, docs/dev/setup.md); the
  unused code found on 2026-11-28 was removed, so each list starts at zero.
  Advice only, never a failing check; it rides in the existing Linux jobs
  (optimize.yml only for native/ and headless changes). Timings are
  instruction counts, not wall time. `/review` adds a Claude optimize read.
- The Claude GitHub App isn't installed on this repo, so PR events (CI,
  reviews, merges) don't reach sessions: check PRs and CI by hand.
- Claude in Actions (Leo 2026-11-02): `@claude` in a comment runs
  `claude.yml`; the Claude Code Review runs only when asked (`/review` on a
  PR, or by hand from Actions), never on every push.
- **Don't re-raise parked or dropped ideas** (list below) unless he does.
- Shortcuts: Pro Tools first, Live where Pro Tools has none or the browser
  keeps the key. Three key sets: Pro Tools, Live, Logic. Every new key goes into the native command table (`crates/app/src/commands.rs`, whose tests check every key set)
  and `docs/guide/11-shortcuts.md` together.
- Live's track keys in the Mac app (Leo 2026-12-07, "cmd+t to add a track etc"): Cmd+T is New Audio Track in the Live
  set (Pro Tools Cmd+Option+T since the shortcut check; Logic keeps Cmd+Option+A); in Live's set Cmd+Option+T is New
  Return Track, Cmd+Option+L the Detail View, Cmd+Option+B the browser (View › Show or Hide Browser), Cmd+U Quantize
  Audio…, and Cmd+Shift+T New MIDI Track ("do new midi as live"), so Reopen Closed Tab is Cmd+Option+Shift+T there.
- Delete on a track (Leo 2026-12-07, "delete track just delete key", "make one track always there"): a track picked by
  its header (and nothing since: clips, time, points go first) is deleted by Delete, in every key set; a project always
  keeps one track, as in Live (`Song::leaves_a_track`; `delete_track` refuses the last for the app, CLI and agents).
  Cmd+D on a picked track duplicates it ("duplicate track cmdd?"); a plain header press lets picked clips go (Live).
- Shortcut check (Leo 2026-12-07, "do recs" on page 1dp48kjM7KV2BuxQh95JwE, recs 1-6, 14-19, 24-44; 45 Shift+Cmd+T Song
  Tempo skipped, Logic's Reopen Closed Tab keeps it): each set takes its DAW's published key. Pro Tools: Cmd+T Trim to
  Selection, Option+Shift+7/8, Cmd+Option+Shift+R, Option+Shift+C Commit, Control+Option+L Lock, F12/Keypad 3 Record.
  Live: Export Cmd+Shift+R, Option+Shift+F, Cmd+Option+U takes, Cmd+F10/F11 loop, Cmd+R renames a picked track, no
  Cmd+B Delete. Logic: Cmd+G Snap, Cmd+Shift+D/U group, Cmd+T Split, Cmd+R Repeat, Option+M Make Inactive (MIDI Map keeps
  Cmd+M) and the rest in docs/guide/11-shortcuts.md's table.
- Full map against the Live 12 manual (ch. 42) and Apple's Logic key command tables (Leo 2026-12-11, "map thoroughly
  ... and update us after"): a set never keeps a key its DAW publishes for something else. Live: Cmd+Shift+E Save as
  MIDI File, Cmd+B Commit Track, Cmd+Option+V the picture window (Paste and Fill has no Live key), F12 Clip or Track
  View; Cmd+Option+R (returns) and Option+Shift+T (take lane) left its set. Logic: Control+Cmd+X / V Cut / Paste Time,
  Cmd+\ Trim to Selection, Cmd+[ / ] trims to the insert line, ; moves a clip's start there, Option+Shift+P Render,
  Control+Cmd+T Find Track, Cmd+Option+↓ / ↑ selected tracks taller / shorter (no key moves tracks), Shift+↑ / ↓ extend
  the track pick (or the range), Shift+F all after, Shift+L loop contents, Shift+Space Play Selection,
  Cmd+Option+Shift+. / , double / halve the loop, Control+` Follow, Q Quantize Audio, Cmd+Page Down Lock Clip,
  Cmd+Option+E Save as MIDI File, Shift+→ / ← select to the next hit; Logic's own key first in its menus. Nothing kept
  against the DAW (Leo 2026-12-11, "dont keep decided do it as them"): Live R Reverse, F9 Record, C Record Enable Track,
  M Computer MIDI Keyboard, O Click, 0 mutes the track when no clip is picked, Option+= / - selected tracks, Cmd+F
  Search in Browser, no I / O, comment, Fades or Taller Tracks key; Logic Cmd+T Split only, Cmd+Shift+T Song Tempo
  (tabs reopen from the menu), Cmd+M Minimize, Control+R Record Enable, Cmd+F Search in Browser, no Consolidate, H,
  Option+C, Fades, MIDI Map, comment (Shift+C selects same-colored clips) or I / O key (O is Project Files).
  Pro Tools the same way (Leo 2026-12-11, "and map protools like it too"; Avid's Pro Tools Shortcuts guide 2025.10, its
  Commands Keyboard Focus taken as always on): letters as its a-z keys (Z/X/C/V, A/S trims, D/G fades, F crossfade,
  B split, E Zoom Toggle, R/T zoom, H/K clip start/end to playhead, L/' clip edges, P/; select track, N, [, , / .
  nudge), Tab / Option+Tab hits, Cmd+= Session View, Cmd+Space / F12 / Keypad 3 Record, Shift+R Record Enable,
  Shift+K MIDI keyboard, Cmd+M Mute Clip, Cmd+H Heal (the Mac's Hide has no key there), Cmd+Shift+N New Audio Track,
  Cmd+Control+S Save As, Option+A Fit Project, Control+↑ / ↓ selected track heights; gone there: arrows nudge / select,
  Esc, I / O, M / S / 0, U, W, X / Z zoom, Option+→ / ←, Option+1-3 grid, Option+= / -, Option+H, Option+C,
  Option+V, Option+P, Option+Shift+N / P, Cmd+K, Cmd+J, Cmd+I, Cmd+Option+T / R / O / ↑ / ↓, Cmd+Shift+G / T,
  Control+Tab tabs, Control+Option+, / . comments and Cmd+Shift+↑ / ↓ in the roll.
- The native app's key set picker lists Live first and Live is the default until a person picks (Leo 2026-12-02,
  "live first, default"); the commands' key tables stay Pro Tools, Live, Logic.
- Pro Tools key set clashes go the Pro Tools way (Leo 2026-10-29): Option+R
  is Repeat (Render with Plug-in on Option+Shift+P; other sets keep Option+R
  for Render) and Cmd+Option+F is Find Track (Crossfade on F). Stop leaves
  the playhead exactly where it was heard in every key set (Leo 2026-11-30,
  "should be exact moment"); Control+N turns on Pro Tools' return to where
  play started. Point edits (split, paste, fades, trims) use the insert line while stopped.
- Native keys in the Mac app (Leo 2026-11-30, "make shortcuts desktop native as well", "do it" on recs 1-4,
  then "and 5"): the page keeps its keys and sends the app its key map, which Play keys it leaves free and where
  Play starts (arrange/appKeys.ts); the app plays and stops Native itself on those keys and tells the page
  (bridge `keyPlay`/`keyStop`, App.mm "Keys in the app"); Togeda's keys run from plug-in windows, helpers'
  included, except arrows, Tab, Esc, Delete, Cut/Copy/Paste/Select All and anything while a plug-in text field
  types (plugin_host/Keys.h); keys from System Settings › App Shortcuts for Togeda's menu items replace that command's
  keys (`userKeys`). Set Loop Start / Set Loop End are I / O (Live has none; picture editors' in and out).
  Windows keeps the page's keys for now.
- Live's small details (Leo 2026-12-02, "do recs" 1-12, 16 on the Live feel page 5SAFSwRoevYZBRyoRxscfP): new projects
  start on Live's adaptive grid (Narrowest..Widest, Medium 24 px, Option+5 swaps with the last fixed grid; grid.rs
  `Div::Auto`), Cmd during a drag skips the grid or brings it back when Snap is off, Option copies only after 12 px
  (`COPY_PX`), range drags snap to clip edges, markers and the playhead first. With the Live key set only: Cmd+1..5
  grid keys (project tabs keep Control+Tab), Option+←/→ to the next clip edge (hits have no key there), Cmd+Shift+J
  Crop, Cmd+R Rename, Shift-click takes clips in between, Cmd-click toggles one, Shift+Option slides audio or MIDI
  (not a looping MIDI clip), Shift on an edge stretches, Option+scroll sizes the track, and a click on the loop brace
  picks it (arrows move it, Cmd+arrows double/halve/lengthen/shorten, Cmd+Shift+L selects its time).
- Live's small details round 2 (Leo 2026-12-02, "do recs" 21-24 and 28-31 on the same page): clips dropped below the
  last track get new tracks (`EditDoc::move_clips_to_new_tracks`), a plug-in or card dropped on a lane goes at the end of
  that track's chain and below the tracks makes a new track; Session View columns take plug-in and card drops; Tab
  while a clip drag runs carries it to the other view (`Doc::carry`, `Editor::arrangement_to_slot`); Clip View zooms
  out to the whole file with draggable S/E flags (trims), edits every selected audio clip (gain steps relative), and
  warp markers take Live's moves (press a hit, Shift slides, Cmd free, Cmd+I). Audio clips loop (pick 28): clip key `ml`
  [start, length] in source frames (a MIDI clip's is in ticks), Clip View's Loop; the engine gets one clip per pass
  (`snapshot::audio_loops`), trims may pass the file's end; a warped loop with markers inside is approximate at its end.
- Tab switches Arrangement and Session View in the Live and Logic sets (Leo
  2026-11-28, "tab switch to session view"); since 2026-12-11 Pro Tools' set has Tab to Transients on Tab
  (Option+Tab back) and Cmd+= for the views. A control someone tabbed to keeps
  Tab for focus, text fields keep it.
- Ardour edit picks (Leo 2026-10-29): Lock Clips is Pro Tools' Time Lock
  (no move, nudge or trim; shared; an Option-copy still works), Solo Safe is
  shared; Pro Tools' Cmd-click S, Logic's Control-click S, Live only from the track menu; a safe S shows a lock
  (Leo 2026-12-18, #919 option 1), section edits (duplicate, move, delete with time, the
  Sections list) move every track's clips and automation.
- QoL picks (Leo 2026-10-29, "recs"): Make Inactive (Pro Tools) is shared and
  stops playback, plug-ins and solo; comments on a time move with Delete
  Time and Insert Silence, and keep their time on a tempo change only with a
  picture or on a Time track (else they stay on their bar).
- Test personas are long-time Pro Tools and Logic users: critique a feature
  against what they expect there.
- Permissive licences only (MIT, BSD, zlib, Apache, MIT-0). GPL/AGPL/LGPL code
  (openDAW, LibAAF, LAME, Rubber Band, SonoBus) is reading material only,
  never copied or linked. Never copy vendor plug-in GUIs or logos.

## UI rules (Leo's taste)

- **Values drag as in Live** (Leo 2026-12-05, "recs" on the number drag options 1-5): a vertical drag on a value
  changes it, up more, Shift fine, the part under the press alone (BPM or hundredths, signature beats or unit, bar,
  beat or sixteenth); the pointer hides and comes back where the press was; one Undo step a drag; double-click
  types, Option-click resets; the wheel changes nothing. A single click picks it (ring), ↑/↓ step it until Esc, a
  click elsewhere or focus loss. `kit::value` (ValueDrag, follow, ValuePick), `editor_core::value_drag` for the math;
  number fields get it from TextField (`Doc::drag_writes` for ones that write on Enter).
  Times drag by their size (Leo 2026-12-07, a 1318 ms Fade In moved 1 ms a step): ms fields (Clip View's fades with
  "ms" and Gain with "dB" after the box, the Fades dialog, Strip Silence's pads) step about 5 % of the value on 1-2-5
  steps, whole ms, Shift a tenth of that (`TextField::scaled`, `value_drag::scaled_step`; scenarios/fade-drags.test).
- **Design system** (Leo 2026-12-01, "create ds rules and system to stay in it"): the rules are
  docs/dev/design-system.md, for the web app and the native GPUI editor alike. Tokens only (theme.css on the web,
  `crates/app/src/kit/theme.rs` in GPUI, one for one), controls only from the kits, nothing raw in a screen.
  `node .github/ds-check.mjs` (CI's `changes` job) fails raw colors, sizes, corners, weights, GPUI presets and
  token drift; run it before pushing UI code. A token is written only in design/tokens.json; `node design/tokens.mjs` writes theme.css's and theme.rs's blocks. Tokens
  (Leo 2026-12-01, options 2, 4, 5 and recs on the tokens page): semantic names, hard surfaces solid (page, float,
  edge), the flow soft (white at 8, 12, 20 %, text 88, 60, 36 %), no orange, people take the track colors.
  Two greys (Leo 2026-12-04, grey option 7 on the strip-pack page, "lets try 7"): the frame is fill-2 (browser, toolbar,
  headers, ruler, mixer) and the work is fill-2 twice (`well` too: slots, the waveform well, the clip editor); fill-1
  was merged into fill-2.
  Sizes (Leo 2026-12-01, recs 1-4): heights ctl-xs/ctl-sm/ctl/bar/toolbar/ruler/track only, spacing on the 2 px grid
  as Tailwind steps (no `p-[Npx]`).
- **No hover-only information.** Visible full-text labels; no truncation with
  "…" plus a tooltip where space allows (wrap to two lines instead, breaking
  between words). Tooltips may exist as extras, nothing may depend on them.
  The info bar at the bottom explains what is under the pointer.
  Names never reflow a layout (Leo 2026-12-03, "do not change panel bc of text cut text, look how live and others
  solve it"): a track or plug-in name in a header, a name in a button (Ask Claude about …) or a box's words stay on one line
  ending in "…" as in Live, Bitwig and Logic; the info bar names the track whole (design-system.md rule 7).
  Truncation rules everywhere (Leo 2026-12-07, a card knob's "…om The Next Ro…"): names end in "…", files lose their
  middle, numbers keep their digits (unit, then decimals go first), nothing is cut at a box's edge; `looks` in `shots`
  fails on cut words (design-system.md rule 7, `glyph::Fit`).
- **No native browser controls**: no `<select>`, visible checkbox/radio
  inputs, `<progress>`, resizable `<textarea>` or browser right-click menu.
  Use the kit in `web/src/ui/kit.tsx` (Select, Checkbox, Radio, Push, Tool,
  Seg, menus) built on React Aria. Text fields keep the browser's own
  copy/paste menu. Hidden file inputs behind our buttons are fine.
- **Square and compact, like Ableton Live**: corner radius 1 px (dense small
  parts) or 2 px (controls, menus, sheets, cards, clips); round only avatars,
  dots and radios. Tight gaps, compact controls, control heights from the
  tokens in `web/src/theme.css`.
- OKLCH and P3 (Leo 2026-12-03, "do recs" 1-3 on the OKLCH and P3 page AdEx3G3jLbWKreMiHWafqi): every color in
  design/tokens.json is `oklch(L% C H)` (design/oklch.mjs makes the same hexes for theme.css/theme.rs); the Mac app's
  windows are Display P3 (`theme::p3_window`), colors converted exactly, picture frames in P3; only Level, Danger and
  Fade lime are wide (`{oklch, p3}`). Not taken: warning/accent in P3 (4), track colors in P3 (5), rounded OKLCH (6).
- Menu keys (Leo 2026-12-05, pin "use icons for cmd/opt/shift"): keys beside kit menu rows are Mac glyphs in the Mac's
  order (⌃⌥⇧⌘, ⌫), `kit::menu::glyphs`; VoiceOver keeps the words (`aria_keys`).
- Track View (Leo 2026-12-05, pins on the Track View page: 1, 2, 4b, 6, 7, 8, 14, 15, Bitwig views; 3 "no"): slim cards
  (one head row, foot only while playing), inserts list + track strip fixed left (devices_chain.rs), "+" in each gap,
  power glyph + whole card grey when off, A|B on every card and rack, views and Strip/Inserts in the Detail bar, rack
  toggles in its head (no view columns); no meter numbers.
  Leo 2026-12-07 ("no empty space bottom and top, also where is open plugin window icon"): the strip, inserts list and
  cards run from the Detail bar to the info bar, and every card's head keeps Live's Show/Hide
  Plug-In Window (a wrench right of the fold arrow, lit while open, never moved to ···). The inserts list and the strip are
  gone (Leo 2026-12-07, "also remove inserts", "and in/out panel"): Track View is the cards alone, edge to edge, and
  the Detail bar has only the views (In, Out, sends, volume and pan stay on the track header and in Session View).
- Inputs audit (Leo 2026-12-05, do recs on the inputs audit, 10a–19a): an open value field covers the whole value at
  its box's size, words centered as shown (kit TextField `center`, toolbar `open_at`); fields typed in place have one
  solid fill-3 and no veil while typed in; a header volume/pan box picks on a single click (↑/↓ step, Esc); a section
  name opens over the name only; a clip's name bar renames on a double-click; the Chat hint is `kit::field::hint`; a
  refused toolbar value keeps its box open (red edge, reason in the info bar via `info::refused`); every kit control is
  a Tab stop while a sheet is open; Tab commits a typed number field.
- States audit (Leo 2026-12-05, "do recs" on the states audit, picks 1a 2a 3a 4a 5a 6a 6b 7a 8a 9a): painted boxes
  (headers, strips, knobs, faders, roll keys) hover and hold through kit/hot.rs; a selected clip's track lane is lit (the clip keeps its color, 2026-12-08; the open clip's body in Live's selection shade, 2026-12-10, #837);
  a ghost is its clip's color at half with a 1 px accent outline; Session View's selected head and empty-slot hover show;
  Solo | Cue picks grey; a pressed row is a step past a picked one. Rules: docs/dev/design-system.md (States).
- Paper only (Leo 2026-12-05, "keep only paper theme for now"): Paper is the app's one theme and its default; tokens.json
  `themes` holds Paper alone, the rest (Graphite, Mid Grey, Daylight, High Contrast, Paper · Live, the d3 and bold demos)
  moved to `theme-starts`, which only the lab's Theme tuner reads (Start from, track palettes). A kept pick or
  `TOGEDA_THEME` naming a removed theme reads as Paper (theme.rs `a_removed_theme_reads_as_paper`); Settings' Theme tab
  picks Paper or Custom (below). The web pages keep the base tokens (Graphite's colors). The lines
  below on Themes, Token trim and Paper · Live are how it was until then.
- Settings › Theme (Leo 2026-12-08, "add this to theme in settings"): Togeda Settings has a Theme tab: Paper or Custom;
  Custom shows the tuner's controls (Start from, Mode, seeds, track palette) and writes this Mac's
  custom-theme.json in the app's data folder (`TOGEDA_LIVE_THEME` first), derived in Rust (kit/theme_derive.rs, a test
  holds it to tokens.mjs for every theme and start), no Node or repo. The lab's Theme tuner shares the controls
  (panels/theme_tuner.rs). The audio Clip View's grid is the piano roll's (Leo 2026-12-08, "match clip midi and audio
  grid colors", "on other themes too"): page grey, zebra, bar and beat lines from the same tokens.
- Themes (Leo 2026-12-04, "just build a theme thing and then show me real results as demos", after the themes page): a
  theme is seeds in design/tokens.json `themes` (mode, neutral hue and tint, page/float/well lightness, fill steps, text
  strengths, accent, selected time, track lightness/chroma); tokens.mjs derives every color token and the kept track colors
  per theme into theme.rs (`THEMES`, `Col::at` ids, `Col::now`, `track_now`), the first being today's tokens. A setting of
  this Mac (prefs `theme`, Togeda Settings › General › Theme; `TOGEDA_THEME` and shots/guide-shots `--theme` first); web
  pages keep the first. Words on track colors are `LABEL`, words on the accent `ON_ACCENT` (never PAGE or WHITE).
  Themes with their own track palette (Leo 2026-12-04, "bold super contrast options with new track colors", then "just
  theme i commented for now"): a theme's `palette` lists its kept slots' colors; Paper (light, warm) ships beside Graphite,
  Mid Grey, Daylight and High Contrast; the demos Ink, Neon and Mono were left out (branch claude/bold-themes-all-themes).
- Theme tuner (Leo 2026-12-04, "how i can quickly test new options for themes and track colors, contrasts?", "lets do 1,2"):
  the lab's Theme tuner page drags a theme's seeds and writes the live file (design/themes.live.json, git-ignored, or
  `TOGEDA_LIVE_THEME`); `kit::theme_live` watches it and every window redraws within a second, no build (theme "Live file"
  in Settings, `TOGEDA_THEME=live`). tokens.mjs `--theme FILE` is the one derivation for shipped and live themes (a test
  holds THEMES to it); Save as Theme writes the seeds into tokens.json `themes` (`--save`). The page shows each track
  color on a head and a clip and the WCAG contrast, low pairs marked. A held value follows the pointer anywhere in the
  window (tests/theme_tuner.rs drags it). Note names in the piano roll are as faint as a clip's name (`clip_name_a()`,
  the theme's `track-use` clip-name, 0.85 since 2026-12-18). The tuner starts from the theme in use (`--theme`), the live file when that's
  in use.
- Paper · Live contrast (`paper-live`, Leo 2026-12-04, "give me contrast like live track colors and waveforms for our paper
  theme"): Paper's page, saturated mid-light clip colors, waveforms and notes 94 % toward black (`track-use` ink), names
  solid (`clip-name` 1). Held to Ableton Live's own light theme numbers (its theme file, measured, not copied): color on
  page, waveform on clip and name on clip at least Live's. Removed 2026-12-05 with the other themes (Paper only, above;
  its seeds in `theme-starts`, its contrast test dropped with it).
- UI zoom (Leo 2026-12-04, "build ui zoom in settings as well", "can u do as plugin without fork?"): Settings › General ›
  Zoom, 50–200 % in Live's steps, prefs `uiZoom` (this Mac; `TOGEDA_ZOOM` first). No GPUI change: app/zoom.rs hands GPUI
  its own Platform wrapping the Mac's; each window says scale ×z and size ÷z, input positions come in ÷z, so the editor
  lays out in fewer points and rasterizes sharp. The window buttons (toolbar room CHROME_W/z) are mapped back to real
  points. Shots: `Shooter::open_zoomed`, scripts `zoom: 150`, checks `w@`/`h@`/`dy@`
  (screen points), `overlaps`, `fits@` (scenarios/ui-zoom*.test). Zoom.rs's pass-through must follow a GPUI version bump.
- Quiet at rest (Leo 2026-12-18, "build recs" on the design update page, recs 1-4, 5a, 6): what is on, changed or wrong stands out. Record Enable is a hollow ring in the button grey until armed (red then); the track number (activator) is the button grey while the track plays and the panel's grey when off, never amber (amber is for problems); Out Main, 0.0 and C are FG_3 until changed (`mixer::values::DEFAULT_VOL_TEXT`/`DEFAULT_PAN_TEXT`; scenarios/quiet-headers.test); clip names 85 %; a track is always selected; Session View shows at least 8 scene rows.
- A value drag cut short keeps its value (Leo 2026-12-18, #936 option 1): when the window goes behind mid-drag (a plug-in's
  window taking focus) or the release never comes, Session View's faders, boxes and Cue stop where the pointer left them
  (`drags::let_go`, `watch_end`); only Esc puts a drag back; other drags still go back.
- Values never change on the scroll wheel (Leo 2026-12-04, "Values never change on the scroll wheel"): the wheel only
  scrolls, over headers' volume and pan, strips, knobs and fields too (scenarios/wheel-values.test).
- Values are typed on double-click only (Leo 2026-12-04, "typing into a value starts only on double-click"): a single
  click or drag on a value keeps doing what it did (drag changes, click selects or nothing) and never opens a field; a
  double-click types it (whole value selected); only Option-click resets to the default. One rule, `kit::value`
  (`types_on`, `value_press`), for the toolbar's displays, header and Session View strip boxes, the info bar's selected
  time, MIDI Map Min/Max and number fields (`TextField::digits`: Clip View, piano roll, sheets); names and search boxes
  still type on a click (docs/dev/design-system.md rule 14, scenarios/dblclick-types.test).
- Only the toolbar's empty space is the title bar (Leo 2026-12-07, a double-click on the tempo also zoomed the window):
  a double-click there zooms (or minimizes, as System Settings says); one on a value, a button or a pill only does its
  own thing. Controls on the bar take their presses (`prevent_default`, `shell::title_bar_control`;
  scenarios/dblclick-no-zoom.test).
- Judge sizes in the real window (Leo 2026-12-04, "find a reason its different from screens"): lab pages show 2x shots
  at half width (real size), and Edge-vs-shot pairs at real size decide sizes, not zoomed boards.
- Words keep their case (Leo 2026-12-04, "revert lowercase thing", "ill old"): a lowercase try for captions, buttons and
  units was picked on the layout options page and reverted the same day; don't bring it back.
- Joins (Leo 2026-12-04, clip-splits pick 2, "i like this"): where clips, scenes or notes touch (Session View, Arrangement,
  piano roll) the split is a device pixel of their own color 30% darker (`kit::line::seam`), never grey ink or a gap; it
  sits on the row line's pixel so a split and the empty slots' row line beside it are one line.
- Lines (Leo 2026-12-04, "do recs" L1, L3-L6 and L2b "everything 1pt" on the line audit page 1xGcYDwrhKJiQHb6aKNoAB): every line is 1 pt
  in a line token (line-edge, line-dark over line-light, line-grid-bar, line-grid, line-grid-well, line-outline; derived per theme), drawn
  through `kit::line` (was kit::groove): edges between regions, grooves (a dark half and a light half across, dark down),
  grid lines, outlines; focus is the accent ring, marks the playhead/insert/accent. Controls have no outlines (only focus, a
  warning, a field in a well); the well is one step below the page. ds-check fails 2 pt borders, other border colors, black
  at an opacity and device-pixel lines outside the kit; the lab's Lines page shows them.
  Hairlines and edges (Leo 2026-12-04, pins on the bold themes board): grid lines are one device pixel (`kit::line::grid_v`/
  `grid_h`), the ruler's ticks (`tick_v`), loop notches and the insert line sit in the grid line's slot exactly; no edge line
  between the browser and the headers, nor beside the overview (their fills part them).
- Semantic tokens (Leo 2026-12-04, "do all" on the semantic tokens page FPWDE3g9kL5Rk13hnSvcwY, picks S1-S14): screens read
  roles and parts, never numbers: state and surface roles (hover, pressed, zebra…), accent/warning/selection washes, scrims
  and veils, meter zones, opacities (`O_*`), text styles (`TS_*`, `.text_style()`), spacing by purpose (`SPACE_*`, the
  kit first), part sizes (`P_*`: knobs, icons, panels, columns, marks), motion (`M_*`), layers (`Z_*`) and track color
  uses per theme (`track-use`); design-system.md rule 12, ds-check enforces it, the lab shows each group.
- Token trim (Leo 2026-12-04, "do recs" 1-8 of the trim list): themes Graphite, Mid Grey, Daylight, High Contrast (Deep,
  Ink Blue, Night Session, Graphite Mint gone; an old pick reads as Graphite); Push uses hover/pressed; accent-map is
  accent-pick; shade is scrim; text styles name, label, caption, body; motion fast, base, slow, pulse; layers float, pop,
  sheet; no knob-sm, knob-cell, field-lg, space group/pad-x. (Since 2026-12-05 Paper is the only theme: Paper only, above.) O_HOVER and T_NANO stay (pick 9: both in use). Add a token
  only when a screen needs it.
  Type and panels (Leo 2026-12-04, "text size a)", "panels can be smaller", "do recs"): the app's text is 8 (only names inside
  piano-roll notes), 10 (the browser's lists, the strips' In/Out/Ch, level boxes and fader scale: 8 was "way to small" in
  Togeda Edge; Leo 2026-12-04, "keep fixes but adapt": today's layouts stay, their sizes read in the real window), 11 (the toolbar's
  project name too, board pin 141) and 13 (12 became 11, 15 became 13; sm/title/display are the web pages' only, ds-check);
  panels are 240, 280, 340, 440 (the browser and side panels 280), and floating panels measure their own height.
  Margins (Leo 2026-12-04, "do it"): one inset per kind of box, set in the kit container (sheet 16, panel 10, pop 8, card 6;
  tokens `inset`), screens never pad a box; ds-check fails other padding there.
  Hit size and states (Leo 2026-12-04, "do recs" 5 and 6 of the gaps list): every mark is clickable over at least `hit` 16 pt however small it's drawn (nearest wins); every kit control has rest, hover, pressed, focus, disabled, selected and mixed from state tokens, the lab's States page shows them, a test fails a missing one.
  Sheets (Leo 2026-12-04, "do recs" round 3): three widths, a confirmation panel-lg 340, a sheet 440, Export and Keyboard
  Shortcuts sheet-lg 780; columns sized by spacing steps use the part token that matches. Spacing stays on the 2 px grid (no
  sp(0.25/3.5/6.5); Leo "looks good" on the spacing page).
- Compact controls as in Live (Leo 2026-12-03, "shrink inputs like live", Live size on the card): fields, buttons,
  pickers and segments are 20 px (ctl; ctl-sm 16, ctl-xs 14) with 11 px words (small ones 10), set in design/tokens.json;
  the Clip View's labels and units match them.
- **Font weights:** Regular (400) only, in the app and on the web pages (see "One font weight" below); ds-check fails
  font-medium and CSS weight 500+.
- **Inter everywhere** (Leo 2026-12-02, "i like chromium inter best", over SF Pro Display): the native app bundles it
  on every system and every window root sets `theme::font_family()` (a root without it falls back to the system font:
  DejaVu on Linux, SF on a Mac); the web's `--font-sans` is Inter.
- Numbers (Leo 2026-12-03, "use tabular numbers, do apple tricks for fonts and numbers"): Inter's tabular digits on
  every text (`theme::features()`, roots `.ui_type()`; the bundled font is "Togeda Inter", its tnum narrowed to digits
  and signs by crates/app/fonts/tabular-digits.py), signs as the true minus − (`editor_core::typo`); ds-check fails
  a root's own font_family/font_features and format's `{:+}`.
- Icons are 1 px line drawings (`svg.icon.stroke`).
- Icon drawing rules (Leo 2026-12-09, "others ok" on the icon-drawing-skill try-out, wrench pick 1 "this one"): strokes never
  touch unless they join (half a stroke clear), no part under 2 px, corners 1.5 (1 on small parts), one arrow head size
  (2 x 2 legs), dots as 1.3 px circles; checked with plyuto-lgtm/icon-drawing-skill's `icon.py check` (run, not copied:
  no licence) and a 1 px Togeda style (kit/icon_svgs.rs).
- **Colors**: dark theme, Apple-style greys and accent (#0a84ff = selected/on;
  blue means on or selected, nothing else). Track colors are the earthy, muted
  palette (Leo 2026-12-02, P5 on the component lab; was his #f18701 #7678ed #f7b801 #f35b04 palette), in design/tokens.json.
  Leo rejected Apple system colors for tracks: don't propose them again.
  One label color (Leo 2026-12-01, "remove colors that needed diff font
  color"): every track color takes the page's dark text; indigo velvet
  (#3d348b) and amethyst (#9d4edd) are retired slots 3 and 9 that show as
  medium slate blue, offered by no menu (palette.ts / project `KEPT`), and
  ds-check fails a track color under 4.5:1 with dark text.
  All colors are tokens in theme.css (palette.ts reads the same CSS vars).
  Buttons on track headers and strips are the button fill (`fill-3`, was `ctl`),
  never `fill-2`: a selected header is `fill-2` and hid the S box (Leo 2026-10-29).
  Track headers are H6 (Leo 2026-12-02, "too much black lines in track header"): plug-ins on light fill-2 rows with
  no border, "+" / "+ Add Plug-in" as words, 0.0 and C in the S button's grey (fill-3) with no frame, no black lines
  inside the header (debossed under each track and down the right edge); Main's the same.
  The lighter panels recipe (Leo 2026-12-03, "do it"): Clip View, plug-in cards, mixer strips, browser, Chat box, Export
  and the roll's fields (fill-3 fields, no black lines, debossed dividers via `kit::line`); Session View not (P-d).
- Track headers are Live's grid (Leo 2026-12-03, option 1 of the compact header page, "do pr on compact trackhead"):
  name on one line with the chat button, Out under it, plug-ins on one line; number, S and Record Enable over volume
  and pan on the right; a track 84 px or taller (`header::TALL_H`) shows In and every plug-in one per line; a plug-in row is one box at any height (18 tall, square, name at 20, as wide as its name: `inserts::insert_w`; Leo 2026-12-04, "plugin shown different depends on track header size"). Headers
  never grow for their plug-ins (the person's height or 64). No per-track In/Auto/Off monitoring yet.
- A selected track is lit as in Live: its header (fill-2 twice) and its lane (fill-3) a step lighter (Leo 2026-12-03,
  "selecting track should be more visible", look 1).
  Browser layout (Leo 2026-12-03, the Bitwig sketch on the labit browser page: "keep this one but reimagine font size
  to be smaller like in live (everywhere to fit)"; replacing the Live sidebar of names, which replaced the Bitwig icon
  row): Bitwig's source icons on top (Projects, Sections, My Library, Plug-ins; the five Collections as color squares at
  the row's end, right-click Rescan Plug-ins / Rename Collection…, the name field in the head line), the search under
  it, a head line naming what the list shows (with New Project / Reload Library); plug-in lists get Bitwig's filter
  column (Kind, Category, Maker, Format: All and each choice counted, one count a plug-in in two formats; an AU takes
  its twin's Category) beside one line a plug-in by name (its AU, else VST3, else CLAP) with the maker on the right
  where both fit (`LINE_CHARS`, no word broken), and a selected plug-in's maker, kind, categories and formats at the
  foot; Racks and a collection's Presets closed until clicked, no makers' folders or filter chips; rows of their own
  height (`gpui::list`); the preview bar in My Library, inside a plug-in and on any list with sounds, kept for the whole list, and a plug-in
  list's two-line details foot always there, empty until a plug-in is picked (Leo 2026-12-07, "make browser not jump
  while surfing": stepping never resizes the list). The preview bar's line is Live's preview waveform (Leo 2026-12-07):
  the file's peaks once heard (`nativePreview` answers `peaks`), a click jumps playback there (`nativePreviewSeek`),
  a drag scrubs, a click before it plays starts it from there (`at`). Every word in the browser is
  11 px (Live's size): `kit::ListRow::compact()` rows 18 px, 11 px words, fill-3 selected (Medium), the 2 px color bar
  kept; the search stays 28 pt and the source icons 16 px in 28 pt (Leo 2026-12-03, "icons weird and too small", "this
  also too small" on the search).
- The arrow cursor on buttons and controls, as on a Mac (Leo 2026-12-02, recs of the UI map); the pointing hand
  only on links. A muted or Inactive track's clips fade like a muted clip; selected time is solid light blue
  inside clips, name bar included, under the waveform, its ends a 1 px accent line (Leo 2026-12-03, "selection is wrong").
  Main's header is Live's: no plug-in lines, one fixed height, a click shows its chain in Track View (Leo 2026-12-03,
  "do same as live do"). The overview has no playhead (Leo 2026-12-03).
  The timeline's right-click menus (clip, range, lane) end with Live's grid section (Leo 2026-12-03, "we need grid
  settings"): Snap to Grid, Adaptive Grid ▸, Fixed Grid ▸ (8/4/2 Bars, `Div::Bars`, outside Narrow/Widen's walk), Narrow,
  Widen, Triplet.
- The grid you see is the grid you snap to (Leo 2026-12-08, "it lands but grid is on zoom level invisible"): lanes, clips,
  the returns, Main and the ruler's notches (above the loop brace) draw the toolbar grid's lines at every zoom, Snap off
  too (`grid::Grid::lines`, `grid::snap_in`, EDT-GRID-10); the loop's drags and I/O land on them.
- Drop marks are 1 px of the accent color. Fade handles are Live-size, lime
  #8cff5a. Selected time is light blue with the grid through it. Hover is a
  very subtle brightness change. Scrollbars 4 px, square.
- Tracks size only from their headers (Leo 2026-12-10, "dont allow to expand track from arrangement, only from track
  panel"): a header's bottom edge drags its height; the lanes' row line takes no press.
- Splitters (Leo 2026-12-07, "draggable widths ... like Ableton Live"): the browser's right edge (240–560, starts 280) and
  the track headers' right edge (220–480, starts 260) drag their widths, left-right pointer, double-click puts it back,
  kept in this Mac's prefs (`browserW`, `headerW`; app/splitter.rs). A wider header grows the body (name, Out, plug-ins);
  Live's grid on the right moves with the edge (`editor_core::header::w()` and its part functions).
- Pop-ups are at least as wide as their button, same font size.
- A press outside any pop-up only closes it, as in Live and on the Mac (Leo 2026-12-07, a mixer strip's Output
  drop-down): a click on the button that opened a menu closes it (never closes and opens again), and a click or
  right-click anywhere else closes it without acting on what is under the pointer (`kit::menu::swallow` in each
  pop-up's `on_mouse_down_out`, the Audio and MIDI menus' layer occludes; kit/menu.rs's test checks every one).
- Sheets and confirmations sit in the middle of the window (Leo 2026-12-03, "confirmation modals … should be in central
  screen pls not in top or from where"): every one is `kit::sheet` (Versions' Delete and Restore too), a sheet taller
  than the window keeps its title and scrolls.
- Short settings text (Leo 2026-11-10, "suppose user know details"): menus and popovers
  like the Audio menu show settings and numbers, and a line only where something needs doing
  (a short warning); explanations live in the guide.
- The Slab mark (the Bridge icon) is also the Togeda favicon and logo.
- Toolbar (Leo 2026-12-04, toolbar option 3, Logic's order; was 2026-10-28's): the sidebar icon and the project name left;
  transport, then one display in the middle (position · tempo · signature), the loop's position, button and length; Snap
  and Nudge (Launch Quantize in Session View) start the right side, then the icons each in its own pill (History, Share,
  Export, Import); the numbers 11 pt, the pickers the transport's height. Audio, MIDI Map and the view switch are info
  bar icons. Track headers keep a colored line on the left; Leo rejected tinting the whole header (2026-10-28).
  + Audio, + MIDI, + Video and Automation sit on the browser's search row (Leo 2026-12-04, pin 110, `inserts::ADD_LIFT`).
- Zoom speed 1.28x per wheel notch, 1.5x for keys: don't slow it. A trackpad pinch is exp(4 x its magnification) a step (#902,
  keynav::pinch_zoom: a whole pinch 7-55x, was 1 + step, 2x). Zoom stays on the project (Leo 2026-12-02, Z2 + Z3
  on the lab): out no further than the whole project, the view never past half a screen before its end, and a pointer
  past the clips zooms round the project's end (nav::limit, anchor_on_project). The grid shows faintly over clips too
  (Live, Logic), bar lines debossed, the line between tracks a half-strength device pixel, the playhead's triangle 7 x 5
  (T2) and the playhead drawn last, one white line over everything from the ruler down through Main (Leo 2026-12-03, "timeline white thing should be over everything"), a clip's loop mark ∞ or its count ×N (LC6), a selected clip keeps its color and waveform, its track's lane and header lit a step instead (Leo 2026-12-08, "dont change clip color change only track timeline color lightly like live does"; was S2, the clip a step deeper), except the clip open in the Detail View: its body under the name bar takes Live's selection shade, the light blue 70 % over its color, quieter than a time selection's solid blue (Live's StandbySelection; Leo 2026-12-10, #837 reopened, "highlight it like in live"), and the notes selected in the roll show on it in the track's color, framed (#838), the piano roll
  zebra'd too; debossed dividers (`hgroove`/`vgroove`) under track headers, between headers and lanes, under the toolbar,
  on Main's top and the roll's key column, while the ruler's foot, the Detail View's top and the browser's edge stay
  solid (D1-D8); the overview shows what you see by darkening the rest, no blue box (O5) (Leo 2026-12-02).
- The time ruler (minutes and seconds) runs along the foot of the tracks under Main, as in Live (Leo 2026-12-03, "maybe
  time timeline indicators to the bottom?"; `draw::paint_time_foot`); the top ruler is
  two rows (Leo 2026-12-03, "make top ruler same size as time ruler", one 18 px row): sections, then the bar numbers
  with the loop brace as a thin filled strip under them (Leo 2026-12-03, "loop slightly below", "smaller and filled": 4 px along the row's foot, grabbed and drawn in its bottom 6 px, `looping::LOOP_BAND`; the numbers above are the playhead's), the
  punch range and a picture's timecode; no play strip. No dropout marks there (issue #901, 2026-12-12: a click to play
  left yellow lines where play started); the Audio menu lists them.
- Bar numbers act like Live's scrub area (Leo 2026-12-10, issue #831, "Bar numbers act like Live's"): a click anywhere in
  the row plays from there when stopped; while playing it jumps at the next Launch Quantize step, to the clicked place
  rounded down to that step (`looping::scrub_jump`); a drag still zooms and scrolls; the pointer is the pointing hand
  (GPUI has no speaker cursor). Still no play strip.
- Loop brace menu (issue #840, 2026-12-10): a right-click on the brace selects its time on every track and lists Copy,
  Cut Time, Paste Time, Duplicate Time, Delete Time, Insert Silence, Select Loop Contents, Loop Playback, Add Comment to
  Loop…; selected time's menu has the same time commands. Live's keys Cmd+Shift+X / V / D (Delete Time stays
  Cmd+Shift+Delete); Logic's Repeat Section Control+Cmd+R for Duplicate Time (its Cmd+Shift+D stays Group Tracks); Pro
  Tools publishes none. Duplicate Time copies clips, automation and sections inside; Paste Time pastes the clip clipboard
  (no automation) into new time.
- Follow Playback is off by default (Leo 2026-12-08, "do not follow trackhead while playing on zoom", "by default not
  follow"; prefs `followPlayback`, the old `follow` key and the web's `daw.follow` are not read): on, the page turns as in
  Live and Bitwig's default, and a scroll or zoom while playing pauses it until the next Play (Live's pause).
- The overview strip is as tall as the ruler's two rows, sections and bar numbers (Leo 2026-12-08, "timeline+ intro
  line"; `overview::H` = `looping::BARS_END`, 36 pt, was 38).
- Returns and Main are pinned to the foot of Arrangement View as in Live (Leo 2026-12-04, A1 + B1 + B2 on the
  Arrangement recs; was "Main under the last track while they fit", 2026-10-28): the return tracks (letter A-D in the
  number box) right above Main and its automation lanes, whatever the track count; the tracks scroll above them
  (`Rows::pin_top`). The space between the last track and the block is the drop area: "Drop files and plug-ins here"
  (FG_3, T_XS) in the header column, the lanes' canvas, zebra and grid running on through it.

## Product decisions already made

- Sign-in is **Google only**. New sign-ups land on a **waitlist**; only
  admins (repo variable `ADMIN_EMAILS`) and let-in people may create
  projects; others are guests in projects shared with them. Admin page:
  `/waitlist` (no link in the app). No email is sent anywhere yet (no mail
  service chosen; Leo said "not now").
- No projects page: `/` opens the last project, a first sign-in gets its own
  "Demo Song". Projects are managed in the left browser panel.
- New projects start with one empty "Audio 1" track and **no default
  returns** (up to 4 returns, added by users).
- Session View looks (Leo 2026-12-02, S5c on the lab): compact heads (the name over a thin line in the track color),
  18 pt slots on a 1 px grid, clips as color bars with their names at 10 px 85 % (45 % until 2026-12-18), a compact scenes column.
  The scenes column (Leo 2026-12-02, SC6): a column like a track's, head "Scenes" over a thin grey line, each scene a
  color bar like a clip (play triangle, name at 10 px 85 %) in the track palette's next slot until sections have colors.
- One font weight (Leo 2026-12-04, "no bold", "add weight only with color"): Regular everywhere; emphasis is a color
  step (FG_2 → FG), never Medium or bold. ds-check fails any other FontWeight.
- Session View's track columns and strips are 80 pt (Leo 2026-12-04, "much slimmer", "30-40%"; was 124); the scenes column
  stays 124, Main is 80 too; returns and Main stay at the right, every column width can be dragged (Leo 2026-12-04).
- Session View is one panel edge to edge (Leo 2026-12-04, pins 84, 92, 105-107, "no white gaps"): no page between the
  browser, the tracks, the spare room, the returns and Main; the empty slot grid fills from the last track to the returns
  and down to the mixer; "+ Track" and "+ Return" are heads like a track's (words over a grey line); slot rows part with
  one dark hair, no light half (pins 102-104). Returns and Main stay at the right; a project has at most 4 returns, and
  + Return goes at 4. Main's slim strip: Mono, Bypass, the Solo/Cue switch, its name at the foot, the Cue knob in a pan's
  place. A MIDI track's strip (Leo 2026-12-04, pins 68 and 101, recs 1-3): no instrument shows "+ Instrument" where Input
  is, a Ch box under Out, the last note heard (name over velocity) where peak and volume are, and the notes' level bar in
  the track's color on a 127/64/1 scale where the fader is.
- **Session View (Tab) is the mixer.** There is no separate Mixer panel and
  no Alt+M. Clip launches are personal (each person hears their own). The
  arrows scroll the grid to the slot they select, clear of the column heads,
  Stop row and mixer (Leo 2026-10-29).
- Solo beats mute (Leo 2026-12-08, "play solos even if group/track is off", unlike Live): the groups a soloed
  track plays into are heard while muted (activator off), but Mute on the soloed track itself mutes it (#855); an Inactive track stays silent (snapshot `fill::solo_lifts`, EB-R12).
- **Cue** (Leo 2026-12-04, "do recs" G1 and G3 of the cue options): Live's Solo/Cue switch, S becomes cue (PFL) into Cue Out (a pair of the output device) with Cue volume on Main; previews and the Click can go to Cue only; never in exports.
- Scenes in the arrangement (Leo 2026-11-28, Bitwig/Logic style, for
  auditioning agents' variant scenes): the clip launcher sits between the
  track headers and the timeline on the same rows (ui/Launcher.tsx), hidden
  until the person shows it (View › Show Clip Launcher, localStorage
  `togeda.launcher`; Leo 2026-11-30, "do not show session view in arrangement
  view"); the arrangement loop waits only while a launched clip plays (its
  brace says so), not while tracks merely stay off the arrangement; launching overrides those tracks (their clips grey,
  Back to Arrangement); a scene's head or a cell dragged onto the timeline
  becomes arrangement clips one loop long at the drop (`Session.toArrangement`,
  one undo). MIDI tracks' slots hold MIDI clips (kind "session" + `midi`,
  notes `n:<id>`, `ml`, as on the timeline; `Session.addMidiClip`), played by
  the launcher through the engine's note path; DAWproject export still skips
  them.
- **Recording is back** (Leo 2026-11-10, "add it back", for outboard gear;
  hidden 2026-10-27 to 2026-11-10): Record, Record Enable, R/F9 and a
  track's Input show by default, `?record=0` hides them
  (`web/src/arrange/features.ts` RECORDING). One armed track, a mono take
  from the browser's input or a track's output after its fader in stereo
  (a Hardware Instrument's track records its synth).
  Recording recs (Leo 2026-11-10, "do recs" 1-4, then "and 8?"): a track's
  Input can be an interface pair (`hw:0` is In 1-2, `arrange/inputs.ts`),
  recorded only in Native, on the interface's clock (the app records,
  `NativeEngine::recordStart`; the mic stays Browser-only); Loop Playback
  keeps looping while recording and each pass is its own take lane (the
  last whole pass plays); Calibrate in the Audio menu (Browser: the mic's
  latency; Native: the interface's round trip, saved per interface and
  buffer); Input Monitoring in Native plays the armed track's interface
  input at its fader and pan, plug-ins not yet (decision card option a).
  A track's Input is None by default (Leo 2026-11-10, "input should be none
  by default", "not microphone"): `in` null is None, "mic" the microphone;
  Record with no armed track or an Input of None says to pick one (no new
  track is made).
- **MIDI tracks and the piano roll** (Leo 2026-11-28, "midi piano roll like
  in ableton", the agent-first plan: agents write notes, you refine them).
  Stage 1: a MIDI track is an audio track with `midi: true`; a MIDI clip is a
  clip with `midi: true`, blob null, a steady 120 BPM "source" (warp on,
  `wb` 120, so trims, splits and copies work as on warped audio) and one key
  per note `n:<id>` = [pitch, tick, length, velocity] in source ticks (two
  people's edits of different notes merge), loop `ml`. The piano roll is in
  the Clip View (fixed 304 px, ui/PianoRoll.tsx), Live's mouse moves. No
  instruments for now ("no need synths now maybe s1 for tests"): notes play
  the engine's test tone (snapshot op 12, `renderNotes`). Agents write notes
  through `arrange/midiOps.ts` (beats from the clip's start, pitch names, C3 =
  60), one named commit per call. Later stages: changed bars tinted, comments
  on ranges, agent edits wait while you edit, A/B/C versions; instruments
  stay parked. Smart undo (Leo 2026-11-28, "do it"): an agent's edit is the
  commits named "<agent>: <what>" (one run, `arrange/agentEdits.ts`); the
  Comments panel (an agent thread per open edit, Revert/Keep; ui/Collab.tsx
  AgentActions, ui/agentRevert.ts; Leo moved it there from a bar, 2026-11-28)
  and Edit › Revert Last Agent Edit revert it
  from `doc.diff(deps → change)`, keeping values changed since, as one Undo
  step; the headless thread owns backups and versions on the file side.
  Stage 2 ("do 2"): bars an open agent edit changed (`editPlaces`; their tint
  was removed 2026-11-30), agents read and answer comments (`togeda comments`,
  `reply`, `comment`; author `agent:<name>`), a pickup waits while you drag
  or type (`untilFree`). Stage 3 (A/B/C takes on replies), clip `alts` and
  `agentsPropose` were removed (Leo 2026-11-29, "1,2" on the trim page): agents
  offer versions as variant scenes and ask with reply choices; model.ts Takes
  stays only for `taste rank #clip --a … --b …`.
  Live ideas (Leo 2026-11-28, "do recs and quantize"): project scale (meta
  `scale` {root, mode}), note chance `c` and velocity range `r` (note values
  6 and 7, rolled per play by `Engine.noteSeed`), note tools in
  `arrange/midiTools.ts` (Quantize, Velocity Shaper, Spread; Strum,
  Arpeggiate, Ornament and Connect removed 2026-11-29: agents write those
  notes; `togeda transform`; the roll's Tools tab keeps only Quantize since
  2026-11-29, ui/NoteTools.tsx), Fold
  (off/notes/scale) and Draw mode (B in the roll, keysTaken keeps it from
  Split).
  Groove quantize (pick 55): togeda-render's `music` gives `grooveTemplate`
  (16 offsets in 16ths, 16 accents), kept in meta `grooves`; Quantize's
  `groove` + `feel` follow it.
  Agents, picks 56-62 (Leo 2026-11-28): track `role` (drums/bass/chords/
  lead/pad, from the name when not given), GM drum names on drum tracks,
  `togeda check` on the
  brief's rule lines, `togeda match-groove` against `music` (`match` is the EQ match), `comments --for`.
  Bitwig recs (Leo 2026-11-28, "do recs" 63, 64, 66, 69, 70): note ops
  (value 8 `op`: repeats `rp`/`rc`, occurrence `oc`, recurrence `rec`,
  model.ts `playedIn` for the engine and drawing), Snap to Key in the roll
  (Cmd places off the scale, drums skip it), Clip Aliases (clip key `alias`:
  editNotes and setMidiLoop write every linked clip, same note ids; a copy
  stays linked; `togeda alias`), Spread tool (velocity or chance: width,
  shift, scatter).
  Torture tests (Leo 2026-11-28, "write some torture tests and run them
  headless"): `crates/project/tests/midi_torture.rs` (cargo test, about 4 s
  in release; `TORTURE_SEED`, `TORTURE_ROUNDS`; note tools in crates/cli/src/midi.rs). What it found and what follows from it:
  an alias group plays its lead's notes (smallest clip id) and every edit
  goes through the lead, so two people's edits can't leave copies apart;
  notes are at most 1,024 bars long; Split skips a cut that rounds to a
  clip's edge; `togeda` writes take a lock file and merge what another run
  saved meanwhile. Loro's WebAssembly runs out of memory at about 10 million
  operations in a project's history (~400 bytes each, 4 GB): not fixed, the
  test keeps under it. Render torture (Leo 2026-11-28, "what about headless
  render torture"): `web/scripts/render-torture-test.mjs` (local-tests,
  about 20 s) bounces extreme projects through togeda-render and reads each
  WAV back (finite, length, sound and silence, same file twice, operators
  heard, ranges, stems). For it agents got notes' `repeats`/`curve`/`plays`
  and `togeda midi --loop`. Plug-in torture (Leo 2026-11-28, "heavy on
  plugins"): `web/scripts/plugin-torture-test.mjs` (local-tests, about 2.5
  min, Mac): Apple AUs and free ones through the headless host. It found a
  print failing "out of order" when a plug-in's latency grows mid-print
  (AUPitch): prints (headless and the page's Export, bridge/client.ts) now
  feed silence until every frame is back and take realigned positions again.
  Headless prints run without real-time priority (Leo 2026-11-28, "yes"):
  the CLI starts the plug-in host with `DAW_BRIDGE_RT=background` (no audio
  workgroup, user-initiated QoS; helpers inherit it), so agents' renders give
  way to what's playing; it was also faster (132 plug-ins 18.9 → 15.0 s).
  Speed recs 1-5 (Leo 2026-11-28, "do recs" on Fable's audit): in a plug-in
  helper AUs load in process (AuHost, out of process only as a fallback;
  the app's own process keeps out of process first); chains of one routing
  level print side by side (8 at a time, 192 plug-ins; togeda-render
  `--order` gives `levels`, `--print-inputs` makes a level's inputs, each
  loading only the prints that feed it); the loudness meter is vectorized
  and on its own thread; renderNotes skips notes that already ended
  (`Snapshot::noteEndMax`). Same files to the bit; 132 plug-ins 15 s → 1.2 s.
  The host's per-track cap went 16 → 64 (kMaxSlots dropped the 17th plug-in
  and on silently); the CLI fails a chain the host took only part of.
  Options 6 and 7 ("try"): the prints talk to the host over plain WebSocket
  on loopback with a zero mask (web/scripts/headless/printChain.mjs) and wait
  for its "listening" line instead of polling: 132 plug-ins 1.31 → 1.2 s, a
  2-minute one 8.15 → 7.2 s. Worker threads with a connection each were
  slower (7.2 → 9.7 s) and were left out.
  Instruments (Leo 2026-11-28, "it should be just instrument on track", "do
  it"): a MIDI track's first plug-in can be an instrument (FxSlot `inst`,
  `instrumentOf`); it gets the notes as note on/off with each audio block
  (Protocol.h BlockHeader `events` + `MidiEvent`s after the audio; Chain gives
  them to the first slot; AU MusicDeviceMIDIEvent, VST3 EventList, through
  plug-in helpers' shared memory; CLAP note events, or MIDI for a MIDI-only note port), and the engine skips their
  test tone (NotePlay `out`; snapshot note record + pitch, velocity, out).
  The browser engine (BridgeSendSlot `event`), the Native engine, printed
  exports (`daw_export_events`) and headless bounces (togeda-render
  `--print-inputs` ev<i>.bin) all send them. The picker offers instruments
  on MIDI tracks only, first; `togeda fx add` too. VST3 instruments show
  once a plug-in is scanned again (new or updated, or Rescan): no forced
  rescan, which would open every plug-in (iLok windows).
  Test Synth (Test:Bridge:Synth:1) for tests.
  Controller lanes (Leo 2026-11-28, pick 2): pitch bend, pressure and CC
  0-119 on MIDI clips (clip key `cc:<lane>` = [source tick, 0..1] points,
  one key per lane; `arrange/ccLanes.ts`), drawn in the roll's bottom lane
  (its name opens a lane menu), played only by the track's instrument as
  controller changes (snapshot op 13 `ctrl`, at most one every 2 ms a lane,
  chased on any jump: bridge.cpp `evNext`), `togeda cc`. VST3 gets them
  through IMidiMapping, CLAP as MIDI when its note port takes MIDI.
  Step sequencer (pick 4): a Drums track's MIDI clip opens as steps
  (ui/StepSeq.tsx; Notes › View switches to the roll, per person): a hit is
  a note starting inside the step, a step long; the clip's loop or whole
  clip, 64 steps a page; 1/8, 1/16, 1/32.
  Native piano roll look (Leo 2026-12-02, P2 and L10 on the component lab; notes N-b; 2026-12-03 its grid as the arrangement's: lane grey, debossed bar and row lines, zebra): notes in the track's color with square corners,
  soft rounded keys, the velocity lane a filled curve with dots; the clip's fields on one line above the roll (Live 12),
  Notes and Tools as buttons that open the old panel beside it.
  Piano roll layout (Leo 2026-11-29, "do recs" 71-76 on the Live/Bitwig page): rows 6-48 px, 18 to start (notes 16 pt, Leo 2026-12-04, "this size for midi note pls"; Leo 2026-12-03, "notes also mega small need bigger maybe 2x": older roll.json rows doubled; zoomed out the ruler's numbers and bar lines go every 2, 4, 8 bars, = and − zoom) (Option+scroll
  or a sideways drag on the keys; every white key named from 14 px), a drag down or up on the roll's ruler zooms
  (Live), a click on a key selects that pitch's notes (a drag down the keys a range), a bar over the lanes with
  Velocity, Chance, Pitch Bend, Mod Wheel and More (one lane at a time since Leo 2026-12-02, "one at a time picked at top"; its free part sizes it), the selected
  notes' Pitch, Start, Length, Velocity and Chance typed or dragged in the Notes tab (Bitwig's Inspector), and
  Expand (Option+Shift+E; in the native app replaced by dragging the Detail View's edge, 2026-12-02). Row height
  and lanes are per person (localStorage `togeda.roll`, arrange/rollPrefs.ts; roll.json in the app).
  MIDI recording and Capture (pick 1): controllers through the app reach the
  armed MIDI track (else the selected one) twice: the app hands them to its
  chain's first plug-in with the next block (`midiThru`, Chain::liveMidi),
  and the page (`midi` with `age` ms) records them at the heard tick
  (arrange/midiRecord.ts); a take goes into the MIDI clip it falls inside,
  else a new clip on whole bars, lanes included. Capture MIDI (Cmd+Shift+C,
  Live's key) takes the last phrase (10 s gaps) of the last 10 minutes.
  Chains run only while playing and ahead of the output (BridgeStreams, in
  Browser and Native), so the instrument sounds only while playing and late
  by the cue; stopped, in Native only, the controller's track plays live at
  the interface's buffer (live edits 5); in Browser it plays only while playing.
  Live edits (Leo 2026-11-29, "do recs" 1-4 on the live edits page): notes
  are chased at every jump (play, locate, loop; exports too) and a lane lets
  go of notes an edit took away or the loop left (`BridgeStreams` `held`);
  a preset of the same plug-in goes into the playing slot (same key,
  `placePreset`; page `pushStates` → app `setState`, older apps Reload);
  another plug-in's preset or a rack keeps the old slot playing until the
  new one is ready, and a new first slot gets the held notes (Chain
  `held_`); in Native the tracks being touched (selected, the controller's,
  plug-in window open: `nativeFocus`) lead by their latency + 2.5 blocks +
  what downstream lanes need instead of 300 ms, back to safe after a dropout.
  Live edits 2 (Leo 2026-11-29, "do recs" 1-9 on the second page): the
  focus takes in every track a touched one plays or sends into, in Browser
  too (the worker's lead from measured round trips); Main's and returns'
  plug-in inputs ramp mixer moves; a jump or loop change while playing
  keeps plug-in state and held notes (block flag kSoft) and, without a
  plug-in on Main, doesn't hold the output; plug-ins fade in and out; edits
  under the playhead crossfade; a tempo change while playing relocates to
  the same beat. Docs: docs/dev/bridge.md.
  Lock for agents (pick 15): a note's 5th value 1 (`lk`) or the clip's `nl`;
  `editNotes(…, "agent")` leaves them, the person still edits them. Leo
  2026-11-28: don't offer instruments again; if sound is wanted, ready-made
  ones.
  MIDI and audio stay apart (Leo 2026-11-28, "make midi tools not work in
  audio tracks", "ui for adding midi track vs audio track"): MIDI clips only
  on MIDI tracks, audio clips only on audio tracks (`fitsTrack`; placeClips,
  setSpan and pasteClips skip the other kind, editNotes refuses a MIDI clip
  left on an audio track, audio dropped on a MIDI track gets its own track);
  MIDI tracks have no Input (their Session View slots hold MIDI clips since 2026-11-28; Record Enable came
  back for MIDI recording, pick 1); + Audio,
  + MIDI and + Video (was Add Video…, to fit 260 px) above the headers (New MIDI Track Cmd+Option+Shift+T), a MIDI chip on MIDI headers; `togeda` refuses the same.
  The drum step sequencer was removed (Leo 2026-11-28, "remove drum midi
  for now", "delete"): drum clips open in the piano roll.
  MIDI *controllers* work through Togeda Bridge (not Web MIDI);
  mappings are private per user.
- Controller surfaces (Leo 2026-12-02, "ok do 1-5" on the controller scripts page 3axrLyJmBpQ5MpRHEGmGow): a
  controller gets its own layout from a TOML controller file, not a script (editor_core surface/, the o11's built in,
  others in ~/Music/Togeda/Controllers, read again on change): the selected plug-in on the knobs by the o11's AutoMap
  rule (its cases kept as they are in o11hq/o11) or the person's map per plug-in (`controller-maps.json`, never in the
  project), and steps of the selected MIDI clip on 16 keys (Push and o11 clip steps); a surface's ports never play or
  record (bridge `midiSurface`). The o11 app links Togeda as a third DAW over its 47012 link (surface/link.rs), and the
  messages are in the public guide so other apps can do the same. Not picked: Mackie/HUI (6), the o11's Identity reply
  (7), JavaScript scripts (8).
- **The browser is for listening and reviewing** (Leo 2026-11-30, "browser will be now just for listening mostly or
  reviewing", "do it" on B1-B5; plan page Xrk5tREP6Je1mqiYxmKVPX): making happens in the Togeda app. B2 built: a project
  link in a browser opens the listen view (listen/main.tsx, listen/player.ts, listen/Listen.tsx: the newest review mix from
  `GET /v1/projects/{id}/mix` in an <audio>, pins, sections, the editor's Chat/Pins/Notes/Versions panel; no track
  audio loads), Open in Togeda is `togeda-bridge://open/p/<id>`. Edit in Browser was removed (Leo 2026-11-30, "1,2" on
  the Wasm picks): no URL parameter or stored key opens the editor in a browser, and the listen view's MediaPipeline
  has no media worker or media.wasm (`noWorker`). The web editor is deleted (Leo 2026-12-02, web removal
  step 6): a project link opens the listen view for everyone, dev users too. B1 built (Leo "merge all dont wait for me"): the window is always Native, no
  Playback Engine switch; the Wasm engine plays only when Native can't start (Audio menu: why, Try Native) and while
  a microphone take or Calibrate borrows it (`borrowBrowser` in main.tsx). B3 built on the page: a browser never
  reaches the app (`PLUGINS_HERE` in arrange/bridge/name.ts: the window, or a dev user for the e2e tests), so no
  pairing, Places through the app or Chrome local network prompt; its plug-in and MIDI spots say they work in the
  Togeda app with Open in Togeda, and the guide's pairing section is gone. The app's own pairing UI is gone too
  (Settings › Browsers, the notice, Set Up Safari; PR 5). B4 built: in the Togeda window a named version of an online project gets its mix
  (main.tsx `versionMix`, `makeMix` shared with Send for Review: made in the app, AAC, uploaded, `PUT
  /v1/projects/{id}/versions/{v}/mix`, db `versions.mix*`), Put Online saves a named version "Put Online" for it,
  and a review's mix goes on its version on the server; `GET …/mix` is the newest of both (`?version=` one), and
  the listen view's Versions have Listen. Auto versions and a browser's editor make none (Q2). B5: the browser
  engine gets fixes only, no features.
  The listen view is its own entry since 2026-12-01 (Leo "do recs", option 8 of the native map): `listen/main.tsx`, loaded by `listen/boot.ts`; since step 6 (2026-12-02) `web/src/arrange` keeps only what the listen and review pages read (model, collab, comments, undo) and CanvasKit is gone (docs/dev/architecture.md "The listen page").
  Not picked (need his word): B6 new projects only in the app, B7 hiding studio tools in browsers, B8 docs leading
  with Download.
- **No master limiter** and nothing applied to stems or mix by default.
  Exports: 24-bit/16-bit dithered/32-bit float WAV, 48 or 44.1 kHz, M4A AAC
  256k of the mix, Tail Until Silent by default, DAWproject, plug-ins printed
  via Bridge. No MP3 (LGPL encoders).
- Tempo (Leo 2026-10-28): each track is Bars or Time (Pro Tools' tick/sample
  timebase, `tb` on the track); sections can be locked to time (`lock`).
  With a picture, audio tracks default to Time and sections to locked.
  Tempo map (gap plan 4b): steps and linear ramps (root map `tempo`) and
  signature changes on whole bars (`sigs`). No Tempo track (Leo 2026-12-05, like Live):
  tempo changes are Main's "Song Tempo" automation lane (Main's lane chooser, drawn over
  Main or in its own lane), signatures a thin strip under the ruler (shown once the song
  has a change, or by Show Time Signatures). Stored data unchanged. Session View clips and Togeda
  Bridge plug-ins still see the song's first tempo.
- Group tracks are Logic summing stacks (tree nodes with `group: true`,
  tracks as children, nestable, always summing). Cmd+G (Logic keys: Cmd+Shift+D) groups selected
  tracks; in Track View it still groups plug-ins into a rack. .dawproject
  groups import and export as real groups.
- Tempos are whole numbers unless typed (Leo 2026-10-28, "bpm rounded number
  unless typed different"): found and default tempos round, fields show
  "120" not "120.00"; a loop whose length needs 87.5 gets Seg. BPM 88 and two
  warp markers that keep its length.
- Quantize Audio (gap plan 5, Beat Detective): Slices (same cuts on every
  selected track, Fill Gaps with crossfades) or Warp Markers; lead track or
  all, strength, swing, sensitivity; timeline preview; one undo. No key.
  Its crossfades end at each cut (Leo 2026-10-29): the piece before never
  plays on into the next hit, which made flams.
- Mix groups (Pro Tools wording) link volume (relative), mute, solo and
  selection, not pan or Out; VCAs are fader-only tracks (`vca: true`,
  members' `vcaOf`) applied in the engine. Both are made from the track menu,
  no keys (Cmd+G stays group tracks).
- Bitwig recs (Leo 2026-10-31, "do recs"): typed Time/Value/Hold for
  selected automation points in the Clip View (Hold is a jump made of
  existing `sub` points, no engine change; no curvature); Pro Tools'
  Automation Follows Edit, off by default and per person (localStorage
  `togeda.autoFollows`, main.tsx `placeFollowing`); each insert's latency in
  ms on its header line and card; −6 −1 +1 +6 dB clip gain buttons. Bitwig arrangement recs 8 and 9 (Leo
  2026-10-31, "do recs"): Control+Cmd+drag (Ctrl+Shift off a Mac; Cmd+Option
  stays the hand) slips the audio inside a clip, and on an edge stretches the
  clip like Pro Tools' TCE Trim via its Seg. BPM (unwarped clips turn Warp on
  in Complex).
- Presets (Leo 2026-10-29): racks and single plug-ins save to the person's
  account (db `presets`, settings at `preset/<user>/<hash>`) and load in any
  project as a copy, so collaborators hear them. Design A: a preset line
  ‹ name ▾ › Compare Save in each rack's title bar (Pro Tools/Logic). Plug-in
  cards have no preset line and no factory presets (Leo 2026-10-29, "keep only
  ability to save users presets there"): Load Preset › and Save Preset… in
  the card's ··· menu.
  Collections in the Save sheet are toggled colors, no "None" chip. Clicking a
  rack's name doesn't open presets (double-click still renames).
- Preset surfing (Leo 2026-11-30, "surf options for fx/vst presets right away", "in plugins itself ok build it
  not in headers", "need without map dependencies"): each plug-in card has a sound line ‹ name ▾ › under its title
  (not on track headers): Library (Spectrasonics patches read from their own files in the Mac app, no sound map),
  Its Presets (the plug-in's own, back on cards for surfing only) and Mine. Steps play only for the person until
  Keep (one Undo step) or Back; Before surfing (slot key `was`) keeps the settings from before, tweaks included
  ("save state if was changed by user so i can return to it"). arrange/surf.ts, ui/Surf.tsx.
- Sound options (Leo 2026-11-30, "do recs" 1-6 on the sound options page): an agent offers a few sounds for one
  place with `togeda offer` (max 8), never new tracks, scenes or copies for a choice of sound: a plug-in's settings
  (the card's sound line, source Claude), other audio for a clip (same place, length, fades; "2 of 4" on its name
  bar, the ‹ name › line and list in the Clip View) or other files for a kit pad. Clip and pad sounds play at the
  original's loudness and Keep keeps that gain. Each step plays only for the person (`st.tryOffer` in
  `heardModel`) until Keep (one Undo step) or Back. The agent's Chat message has Open (picks it, loops its bars,
  plays). arrange/offers.ts, ui/Offers.tsx. Not taken: a Bitwig-style selector with all loaded (7), Logic Track
  Alternatives (8). Later (Leo, "Later, separate PR"): Omnisphere's 8 parts as instant options, after he tries 1-6.
- Racks are compact like Live's (Leo 2026-10-29, compact rack A): a view
  column (Macros, Devices, Map; Rand removed 2026-11-29) down the left edge, plug-ins and racks
  fold to 22 px strips with the name written bottom to top (a folded rack is
  46 px with its view column), the rack's preset line sits in its title bar,
  and only the macros in use show, in one column, plus "+ Macro".
- Automation shows on the track (Leo 2026-10-29, "automation track should not
  change height of tracks", option 1): A draws each track's first lane over its
  own clips (Live, Logic), so no track changes height; its pickers sit under the
  track name, the clips' name bars still move them, and another lane opens
  under the track only from "Show Pan in Own Lane".
- A track with takes chooses them in its header like Out (Leo 2026-12-04, pin 91, "put takes same as out, with
  selector"): a "Take" chooser under Out ("Take Comp of 3"), its menu each take and the comp.
- Takes: comping like Pro Tools playlists (copy any range to Main, Shift+
  Option+Up); take lanes hidden by default.
  Takes edit like clips (Leo 2026-11-08, "make takes like in live/protools"):
  the name bar moves them (to another lane, or onto the track), edges trim,
  corners fade, Clip View works; below the name bar selects for comping. The
  comp sounds the same after any take edit (`Model.keepComp`: what it played
  becomes the track's own clips, a `cmp` with lane "" plays no take there);
  Copy to Main replaces the track's own clips under it.
- Cmd+V (Leo 2026-11-02, "one rule for both"): clips and audio files copied
  in Finder/Explorer paste on the track under the mouse (lane or header),
  else the insert line's track, else the selected track; the time is the
  insert line, else the playhead; a range wins (its start, first track).
  Pasted files clear the audio under them, as Paste does; the last copy wins
  (a clip copy writes a private marker to the system clipboard).
- Clip mouse zones like Live: the clip's name bar moves it, the rest selects
  time. Clicking a track never moves the playhead (only bar numbers, the play
  strip and the filmstrip do). Play while stopped starts at the selected
  time's start, else the insert line, else the playhead, as in Live (Leo
  2026-11-03, picks 1 and 2); a playhead moved after the click wins until
  the next click (`playFromCursor`). A click on the piano roll's empty grid (or a box there) sets it too, with the
  insert line on the clip's track (#893, `DocEvent::PlayFrom`).
- Comments while playing (Leo 2026-11-28, "ask agent should not replay moment on click, other
  comments too, only on listen"): opening a comment card while playing scrolls the view only; the
  playhead moves only when stopped, and only Listen plays a moment.
- Version History shows name and time only, no per-edit summaries. A version's
  ··· menu has Rename… and Delete Version… for editors; a version a review was sent from can't be
  deleted (QoL 2026-10-29).
- Working together QoL (Leo 2026-10-29, package 1 of the QoL audit): Next and
  Previous Comment (buttons on the open comment, Control+Option+. / ,; on
  Windows Ctrl+Alt) go there, select its bars and stop; one shared Notes tab
  beside Comments (song doc text `notes`, editors write, Undo skips it,
  Stems' Session info.txt takes it; the Export window's own notes box is
  gone); Follow a collaborator from their toolbar avatar (removed 2026-12-03; playhead and view,
  per person, your own Space or Stop ends it); Pin to Top in Projects (per
  person, account metadata `togedaPins`); the info bar counts your uploads
  and the song's audio still loading; a missing plug-ins bar on open plus a
  list in the Audio menu (information only); Share shows the project address
  with Copy Link after Invite.
- Duplicate Track names the copy as the Finder does (Leo 2026-12-03, "Bass copy" on the card): "Bass copy", then
  "Bass copy 2"; a copy of "Bass copy 2" is "Bass copy 3" (`trackcopy::DUPLICATE`).
- Tracks between projects and versions QoL (Leo 2026-10-29, package 2): one
  copier, `Model.copyTracksFrom` (`arrange/trackCopy.ts`), for Bring Back
  Tracks… (a version card's ··· menu and the Preview banner; deleted-since
  tracks ticked; a track still here comes back beside it as "Name (Version)";
  the rest of the song stays), Import Tracks… (Option+Shift+I in every key
  set, or a project's menu in Projects; At Their Time or At the Insert Line;
  sends go to a same-named return, else a copied one while there's room) and
  Save as New Project… (track headers; the returns and groups they play into;
  Only the selection ticked when there is one; comments off unless ticked; the
  new project takes tempo, signature and markers and imports once via
  `?from=`, `madeFrom` in meta). Nothing uploads again: `POST /v1/blobs/adopt`
  marks audio verified in the other project as readable here (CD-80), and
  plug-in settings are stored again under the new project. `GET
  /v1/projects/{id}/snapshot` (`?doc=comments`) reads a project as it is now,
  for anyone who can open it. Bars tracks keep their bar, Time tracks their
  time, when the tempo maps differ.
- Protect Track (removed 2026-12-03, no co-editors; was Leo 2026-10-29, 19a and 19b): the header's menu and the
  tempo track's; the track's `protect` key ({by, name, at}, meta
  `tempoProtect`) locks clips, clip gain, fades, automation, plug-ins, volume,
  pan and mute for everyone, checked in the model before anything is written
  (`Model.shut`, Session View too), so an edit there does nothing and the page
  says "X is protected by Anna". Name and color stay free; anyone who can edit
  unprotects, and the toast names who protected it. Song-wide Delete or Insert
  Time waits until no track is protected.
- A file dropped from My Library (Leo 2026-10-29): its clip goes in at once,
  in the loading look, and the server's yes comes behind it; if the server
  refuses, the clip comes back out (Undo skips that) with "Couldn't add …".
- Voice notes (Leo 2026-10-29, design 2 of the voice note page): any way out
  of a comment box while its note records asks "Stop recording?" (Throw Away,
  Keep Recording, Stop Recording keeps the take and stays), `leaveVoice` in
  `ui/VoiceNote.tsx`; a box that closes some other way stops and keeps the
  take, so the mic is never on out of sight.
- Undo (Leo 2026-10-29, "do recs" on the undo audit): Cmd+Z undoes only your
  own edits and never puts back a value a collaborator changed since (it says
  "Kept a newer change", no name since 2026-12-03); each step has a name ("Undo Duplicate: 4
  clips removed"); a knob drag or a run of plug-in window moves is one step;
  mixer moves stay undoable (no Pro Tools-style setting). History per tab,
  200 steps. Undo History (Leo 2026-10-29, design A): an Undo tab beside Versions in the History panel (Option+H), no key of its own (Cmd+Option+Z is Pro Tools' Restore Last Selection), newest on top, name and time only, a click goes back or forward to a step. Undo brings back the selection from before the step and Redo the one from when it was undone (Ardour, Leo 2026-10-29 "do recs"); a long Undo History jump runs a few steps per frame, Esc stops it.
- Project loader (Leo 2026-10-29, pick 19 of the loader page; R2 of the
  moving logo page 2026-10-30): the Slab over "Opening the project", no
  progress line or made-up steps (`ui/ProjectLoader.tsx`). In the Mac app it
  waits for the project's plug-ins and counts them ("Loading plug-ins: 7 of
  17 (Omnisphere)", a 1 px bar; Leo 2026-11-28, "finish loading plug-ins
  first, loading state with progress, then the full responsive UI";
  `arrange/openWait.ts`, at most 60 s, browsers don't wait), and the app
  sets new plug-ins up (saved settings, parameters) off its main thread,
  4 at a time (`Bridge.cpp` SetUps; in-process plug-ins stay on main).
  Opening faster (Leo 2026-11-28, "do recs" 1-4 and 6, "why reloading project
  when changing, cant be in place?"): a project file from the Finder, Open
  Recent or the Dock, Stop Sharing and renaming the open project all change
  the project in the page, no reload (`switchProject`); the loader shows as
  soon as a file is opened; a Finder open's server check waits at most
  1.5 s; a plug-in in its own process is set up in its helper right after
  it's made and comes back at once (`Host::createStarted`), and the page's
  asks of it (parameters, settings, changed values) wait on its own queue,
  never on the main thread. Pick 5 (settings before an AU starts) was 2.7 s
  faster but Omnisphere lost two layers' waveforms: not done, don't retry.
  Save as New Project still loads the page (it imports through `?from=`). While it's open the
  logo's four motions take turns back to back: Together, Playhead, the stereo
  meter with peak marks that hold and fall (one round), Speaker, again. The
  browser's Web Animations play them, no animation library (Leo 2026-10-29:
  motion was dropped as a dependency); with reduced motion the meter stands
  still.
- Moving logo in the guide (Leo 2026-10-30, picks 1, 2, 6, 7, 8, timing B+,
  plan R2): the header's Slab plays Together when a page opens, then the next
  in turn (Playhead, Meter without peak marks at 20 px, Speaker, Together...)
  each time the mouse points at it or about every 2 minutes on its own, only
  with the tab in front and never within 1.5 s of a scroll; one at a time;
  nothing with reduced motion; the plain logo without script. The four
  motions live once, in `web/src/ui/slabMotion.js` (plain JS): the loader
  imports it and `docs/site/build.mjs` writes it into every page. Kept when the site went lean (Leo 2026-12-11, "keep logo motion").
- Update bar: "New version is ready" + Reload, never auto-reload. Bump
  PROTOCOL in `services/common/src/lib.rs`, `crates/sync/src/consts.rs` and `web/src/protocol.ts` together
  when old open pages or apps can't work with new services (7 since the relay went, 2026-12-03); old apps get 426,
  so a bump wants a Bridge release right after the merge.
- Picture/video: the video file stays on each person's computer; a 720p Share
  Copy is uploaded only when the owner chooses it from the track menu (never
  prompted right after Add Video). Review links: reviewers only comment, no
  approvals.
- Agent video (Leo 2026-12-01, "do recs" 1-5 on the video page, then the After Effects list 1-7 and diff; page
  1n1U4YKRFgJAHCG3Zq2Wcb): the picture can be a cut list (code kind `cut`, `.cut` JSON kept like .svg/.html;
  arrange/cutList.ts) played live in the window from Picture/ (proxies in Picture/Proxies), titles and motion drawn
  natively (text by letter/word/line, boxes, shapes with draw-on, images, blur/glow/grade/LUT/vignette, blend modes,
  masks, track mattes, keys with easing, values following the mix); agents look at stills, sheets, strips and
  `describe` instead of renders, and export renders once on the Mac, kept per stretch (`togeda video`,
  togeda-picture --cut, services/CutRender.mm). Not taken: precomps (later), expressions, 3D and particles, Remotion,
  ffmpeg, AI clips. Next picks (Leo 2026-12-01, "1,3,4,5"): Export Video › To Share of a cut list made in the Mac app
  (whole list, kept per stretch), pins on its frame name the layer or shot under them, `video shots` for raw
  footage, cutting to bars, beats and cues (`grid`, `snap`, `fit`). Not taken: live loop with Before/After (2), shot
  sound (6), title packs (7), two cuts (8), captions (9).
  Played natively (Leo 2026-12-01, "do it now web leaves app soon"): `CutLive` in services/CutRender.mm (AVPlayer for the
  shots, the same layer drawing as the export, CVPixelBuffer frames on the engine's clock) for the GPUI app's picture
  through `togeda_engine_cut_*`; the web view's cutPlayer.ts stays until the web view goes. Drawn on the GPU (Leo
  2026-12-01, "1"): live and export composite the layers with Core Image on Metal, each layer rasterized once, up to 4K
  live; `TOGEDA_CUT_CPU=1` keeps the Core Graphics path to compare. Then (Leo "go" on recs 1-3): To Share and agents'
  stills and sheets on the GPU too, and plain picture files play through the same player (`togeda_engine_cut_video`)
  for the native app's picture.
- Picture mode in the native app (Leo 2026-12-02, "check picture mode from protools doc and what we built in web
  version ... why u dont migrate it right"): the native editor follows the web's picture mode one for one, not a
  picture docked above the timeline: the picture track's row at the top of the band under the ruler (header, filmstrip
  from the first frame, cut marks; click shows the frame), the picture's timecode on the ruler's bar row, a floating
  window over the timeline (title drags, edges size, double-click fills; Dock in the Detail View, Float), and the frame
  at a dragged clip edge (docs/dev/native.md "Picture").
  Picture track like a track (Leo 2026-12-05, "do recs" A, B, D1-D4 on the picture track page, plus the filmstrip): its
  header is a 64 pt track header on the header grid (Picture + cut chip + Chat, Show | Lock; the file as Output, offset,
  Sync; rate · size · start on row 3; Start Timecode and Guide Audio in its menu), a click picks it and the Track View
  shows its cards (picture, Timing, Cut, Display, Share), the ruler keeps only 1 pt whole-minute ticks, the window's bar
  is kit Tools (Set Offset… in Window ▾), the burn-in reads the project's picture timecode; the filmstrip lane runs
  tile to tile over the bar grid with 1 pt cut ticks. Not built: C (docked as the whole Track View), Make Proxy.
- Picture pins and formats (Leo 2026-11-29, "do recs" 1-6, 8, 9, 11, 12,
  14-17, 20 on the picture pins page): Pin in the picture window comments on a
  point or box of a frame (anchor piece `spot`, parts of the picture; only its
  author moves it, as the api's comment rules allow), shown on its frame, faded in its shot,
  a dot while playing; the card shows the frame; reviewers pin
  (`review_comments.spot`); `togeda comments --frames`, `comment --spot`; CSV
  box columns. WebM/MKV (own EBML reader, `mkv.ts`); Make Playable Copy… in the
  Mac app (AVFoundation H.264 into Picture/); Video from Link… (the app downloads
  any https file link, a browser only with CORS; YouTube/Vimeo refused, no
  players). An animated .svg or .html page is the picture (text in the project,
  sandboxed iframe, Togeda drives its clock, cuts from the code, live reload);
  no pop-out or filmstrip for it. The native app keeps them (Leo 2026-12-02, "Draw them in a hidden web view"): an
  off-screen WKWebView runs the page with the same runtime (crates/app/src/picture-frame.js, a copy of
  web/public/picture-frame.js) and hands each frame back as a snapshot (macshell swift/CodePicture.swift). The window sizes from any edge or corner and
  a title-bar double-click fills the screen. Not taken: tracking (7), stills
  (10), YouTube/Vimeo players (13), rendering code to video (18), Lottie (19).
- Song and album reviews (Leo 2026-11-08, "lgtm" on recs 1, 2, 3, 7, 8, 10,
  11, 12): a review with no picture opens a music page on a computer too
  (`review/Phone.tsx` wide: cover, name, waveform, sections, comments beside
  it; it streams the AAC copy like the phone page); the song's sections go in
  the review's info and every comment names its section; a review can have a
  square cover (`card/<project>/<review>.cover` in the bucket), which a new
  version keeps. Albums (`services/api/src/albums.rs`, `review/Album.tsx`,
  `AlbumSheet.tsx`): one person's group of projects in the Projects panel;
  sent, one link per reviewer (`/a/<album-name>/<code>`) for the mixes
  already sent from each song, with gaps; behind it one hidden reviewer row
  per song (`reviewers.album_reviewer`), so song comments land in each
  song's project; album comments are answered in the album's window.
- Share links (Leo 2026-10-29, "ok" on recs 1, 3, 6): `/p/<song-name>/<code>`
  and `/r/<song-name>-v<n>/<code>` (16-letter code, only the code counts; old
  links keep working). Chat previews show a card the sharer's page draws
  (arrangement or mix waveform, never a picture frame), served by the Pages
  Functions in `edge/pages`. The web editor drew those cards; since it went (2026-12-02) no new
  ones are made until the Togeda app draws them (cards made before still show).
- Picture tools (Leo 2026-10-29, "go with recs" on the Pro Tools picture
  comparison): Add New Cut compares the cuts frame by frame and offers
  Conform (moves clips, automation, sections, comments per shot, one undo; no
  EDL needed); Set Picture Timecode, head and tail pops with a 2-pop check,
  window sizes / Full Screen / Keep on Top, a per-person timecode overlay that
  also places To Share's burn-in, a dropped-frames line after a play, and
  Option+Shift+. / , for the next/previous cut mark.
- BWF time stamps (Leo 2026-10-28): the song's Start Timecode lives in
  Project Settings (the picture sets it when there is one). Native app (Leo 2026-12-02, "Remove it" on the lab):
  no Project Settings window; tempo is the toolbar's, the picture's frame rate its header's rate line, the Start
  Timecode File › Set Start Timecode… (a small sheet; the picture header's Starts line opens it too). Stamped WAVs land
  at their time (ENG-55 1-hour rule), Spot to Original Time Stamp on clips,
  and every WAV Togeda writes (exports, Commit, Render, Consolidate, Save to
  Computer) carries bext. Video sound has none.
- Ableton Live Sets (Leo 2026-12-09, "do 1-9" on the Ableton import page CF5amq7otXGPqPHkyE9HiP): Togeda opens a .als
  (Live 10-12) as a new project with its own reader (crates/editor_core/src/als/, GPL parsers read only) into the
  DAWproject plan: File › Open, Finder/Dock, Import and `togeda new <folder> --from <set.als>`; MIDI with notes (the
  DAWproject import now brings MIDI too), VST3/AU plug-ins with state and racks, samples looked for by name, frozen
  tracks play their freeze audio, Session View, clip envelopes, take lanes, the Groove Pool. Stand-ins only for EQ
  Eight (AUNBandEQ), Delay (AUDelay) and Utility (track volume/pan); other Live devices are reported (freeze them in
  Live). Never saving back to .als (10, not picked); no Ableton logo, no Live content shipped.
  A plug-in the set uses that this Mac doesn't have comes in bypassed (Leo 2026-12-09, "Import missing ones bypassed"):
  VST3 by the shared scan, AU by the Components' Info.plists; the report names them. Exports keep failing on a missing
  plug-in that's on.
- AAF: import first (own reader, pyaaf2 as reference), then export for Pro
  Tools, then linked media. No OMF. Stems/M&E inside the editor's .mov are
  on hold.
- Togeda for Mac (Leo 2026-11-08, offline-first plan, "do recs"): the main
  DAW works offline in a window of the Mac app, studio.togeda.app stays for
  sharing and quick edits. In the window no sign-in is needed to make music
  (Leo 2026-11-08, "login only on share", reversing pick A): it opens the
  last local song or a new local Demo Song; Share signs in with Google, and
  the waitlist applies only when a song goes online. The window is
  Apple's web view inside Togeda Bridge, not Electron (Electron ships LGPL
  FFmpeg); one app named Togeda (the web build adds about 6 MB zipped), the
  web build inside it served from 127.0.0.1:47801, paired by itself, Google
  sign-in on the web (Leo 2026-12-01, "move sign in to the web only", pick 1: the person's browser, then
  studio.togeda.app/signed-in hands the code to the app, which keeps the session), updates through Sparkle with the bar's Restart,
  the browser engine. Songs in a folder (rec 3, first version): the window
  copies the open song to ~/Music/Togeda/<Song name>/ (the song file,
  Audio Files, Bounced Files, Backups: newest 10, one per 5 min); a copy only,
  browser storage stays the working copy. The song file `<Song>.togeda` is
  one zip with the song (history), its comments and every plug-in setting it
  uses (`web/src/arrange/songFile.ts`); audio stays in Audio Files.
  DAWproject is import only (Leo 2026-11-08, "let dawproject be extra on
  import only"): nothing in the folder is a DAWproject. Double-click, Dock
  drop or File › Open… (Cmd+O) opens a .togeda (the song itself, or a new
  local song with its history from another Mac) and imports a .dawproject
  as a new local song. A .togeda of a song this Mac has offers its new edits
  (Leo 2026-11-08, "do 1-4" item 4): Bring In saves a version first and
  merges the histories; an online song only takes the person's own peers'
  edits (CD-55), anything else opens as a separate song.
  The window's Togeda follows studio.togeda.app without an app release: the
  app downloads each new web build (`/app-files.json`, checked by SHA-256)
  and the bar's Restart reloads the window on it (Leo 2026-11-08, "do next
  things").
  Offline first, online only after sharing (Leo 2026-11-08): in the window
  every new song starts on this computer with its own id and nothing about it
  (edits, audio, comments, versions, plug-in settings) goes to the server
  until Share's Put Online and Share (`client_genesis`, no server start); its
  folder copy is the backup meanwhile. Songs already online work as before;
  browser tabs make online songs as before. Plan item 9 needed nothing: songs have
  no schema migrations (schema 1, new fields are flat keys read with
  defaults, CD-14), so an offline song never waits for an upgrade.
  Versions, Trash and presets work offline (plan item 11, Leo "1,2,3"): an
  outbox of api calls sent when online (`web/src/outbox.ts`); a version saved
  offline is the song as it was then (`vv`, `at`) and shows "Waiting to
  upload"; presets are kept on the computer (`web/src/kept.ts`). Restoring an
  old version offline was not taken (pick 4).
  What goes up and when (Leo 2026-11-09, picks 1-9 of the cloud upload
  page): only on sharing. Send for Review and Albums from a song on the Mac
  send only the mix, cover and section names (a review-only entry; reviewer
  comments come back into the song). Put Online makes a clean copy by
  default (the song as it is now, only the audio it uses, a "Not sent" list);
  the whole history goes only when "Include history" is ticked, and the song
  with its history stays on the Mac. A file the shared song starts using
  later uploads by itself. Quick copies (Opus, made on the Mac, per song,
  never global by hash) go before originals; the app, not the window,
  uploads from the song folder. Stop Sharing (any time): collaborators'
  audio comes down first, the song is local again, the online copy goes to
  Trash or Delete Now. A per-song lock keeps a song on the Mac. Collaborators'
  Macs ask before downloading originals over 2 GB. Not taken: quick copies
  only, FLAC originals, backup without sharing, history trimmed inside one
  song (breaks versions and Bring In).
- Togeda window chrome (Leo 2026-11-08, "reuse topnav for app", "also add
  menus"): no separate title bar, Togeda's toolbar is it (transparent title
  bar, the window buttons centered in its 52 px, `html.in-app` pads #toolbar
  and #bar; its empty space drags and double-click zooms). The Mac menu bar
  (Leo 2026-11-08, "run ux agents and critics on menu bars and reorganize
  it") has ten menus, Pro Tools' places first: Togeda, File (New Project,
  Open, Close Window, Save Version, Import ▸, Picture ▸, Export, Share, Send
  for Review, New Album, Project Settings, Show in Finder), Edit (with Trim
  Clip ▸, Fades ▸, Time ▸, Select ▸, Automation ▸), Clip, Track, View (panels
  incl. Comments, Notes, Version and Undo History; Zoom, Grid, Position),
  Transport (sections, comments, cut marks, Loop Playback), Audio (Buffer
  Size, plug-ins, MIDI), Window, Help (Send Feedback); no Share
  or Picture menu (a 13" notch fits ten). The page sends it (`setMenus`,
  web/src/app.ts; `MENU_WORDS` in main.tsx) with submenus, check marks and
  what can run now (`canRun`, the keys' checks); the same shape updates in
  place. A check mark goes on property words (Mute Clip, Lock Clip, Snap to
  Grid) and one-of-N picks; only verb pairs flip their label (Show/Hide,
  Play/Stop). Cmd chords sit in the shortcut column but the page keeps the
  keys (pageCommand: skips a key from the window); other keys are grey text,
  so a letter never takes typing. Edit's Undo (named: "Undo Split"),
  Cut/Copy/Paste/Select All go to Togeda unless a text field or a plug-in
  window has the keyboard. Cmd+H is the Mac's Hide; Cmd+S is File › Save
  (explicit save, Leo 2026-12-03; replaces PUX-2's "saves by itself").
- Project tabs (Leo 2026-11-30, "i think we need tabs like in figma for projects", picks "a1, no home",
  then "d recs" = recs 7, 9, 10, 11, 14): in the Mac window a tab row above the toolbar (window buttons at
  its left), one tab per open project (Figma's file), no Home tab; each tab is its own web view and page
  (`Studio.mm` keeps the list, `web/src/tabBar.ts` draws it), so every feature works unchanged in a tab.
  Full names wrap, × always shows, + and Cmd+N open a new project in a new tab, Cmd+W closes the tab,
  Cmd+Shift+W the window, Cmd+Shift+T reopens, Control+Tab and Cmd+1-8 switch. Only the front tab plays
  (a tab sent behind stops and suspends its audio); the front and the 2 last-used stay loaded, older ones
  sleep (plug-ins unloaded, "Asleep") and memory pressure sleeps more. Bridge tracks each page's open
  project (`openSongs_`, heartbeats per tab, `songFront`). A tab is never narrower than its name in two
  lines. No tabs on Windows yet (Leo 2026-11-30, "no windows version yet"): its window stays one project.
  The browser's listen view has no tab row: a Projects list and Open in Togeda (which opens a tab).
- Bridge in the one app (Leo 2026-11-08, "do recs" on the redesign page,
  recs 1-6 and 8): Togeda is a normal
  Mac app (Dock icon always, closing the window keeps it running, Window ›
  Togeda Cmd+0); no Bridge menu; the menu bar icon only when Settings ›
  General asks; one Togeda Settings window (General, Plug-ins; MIDI controllers are the MIDI menu's since 2026-12-02);
  no pairing in the app's UI since B3 (no Browsers tab or notice; its panel
  says "Plug-ins ready" and shows a code only while a dev user's page waits);
  inside the window the page says "Plug-ins" (info bar "Plug-ins ·
  214", Audio menu Plug-ins section). The app never says "Togeda
  Bridge" (Mac or Windows, since 2026-11-09). Plug-ins run in their own process (rec 8,
  `plugin_host/RemoteHost.h`, Togeda Plug-ins.app in the app's Helpers): one helper
  per plug-in by default; a crash stops only that plug-in's card ("Stopped
  working · Reload"), never the window or the song. An export's or render's own
  copies (`render:` chains, Host::Start `group` "print") get helpers apart
  from the playing ones (Leo 2026-11-28, "no audio" after Export: Omnisphere
  crashed disposing the export's copies and took the 11 playing with it). Windows: in process.
- Engine (Leo 2026-10-29): the browser engine comes first (dropout causes,
  load meters, safe mode, disk streaming). The native engine (Leo 2026-11-08
  "do 6", phase 1): in the Togeda window on a Mac, Native (always on since B1,
  2026-11-30; it was the Audio menu's Playback Engine switch) plays the song in the
  same C++ engine in the app's process through Core Audio, fed the page's
  snapshot and the song folder's Audio Files (docs/dev/bridge.md). Its
  plug-ins are the window's own Bridge chains, fed in-process (phase 2,
  "1,2,3,4,6"); a warped clip just edited plays a live warp stream until its
  render is made in the app (part 3).
  Buffer Size in Native (Leo 2026-11-09, "do 1-3"): 64-2048 samples in the
  Audio menu and Audio › Buffer Size instead of Low/Safe, 256 to start, per
  Mac; the Mac's overloads go in Dropouts; no automatic step up, no 32.
  CPU priority in Native (Leo 2026-11-08, "priority cpu thing must be
  best"): every thread that makes sound for the output joins the device's
  audio workgroup at real time (the link, warp workers, and plug-in chains
  while Native plays); decoding, cache, pager, scans and page serving run at
  lower QoS; the window's web view isn't throttled when hidden
  (`rt/AudioPriority.h`, numbers in docs/dev/bridge.md).
  The window's page runs under the build's Content-Security-Policy
  (`app-csp.txt` from web/vite.config.ts, sent by AppServer); the Web
  Inspector only in local builds or with the `TogedaInspector` default; no
  Reload/Back/Download in WebKit's right-click menu.
  Mac app basics (best practices): Open Recent and a Dock menu of recent
  songs, the window opens the last song at once (offline too), Quit and an
  update's restart ask when playback, recording or an export would stop,
  About lists the bundled libraries, the window's place per screen setup,
  the song comes back after the page's process ends, and a hang watchdog
  writes `hangs.log` in Bridge's data folder (now `crates/macshell`).
  Files of 30 s or more stream from disk (OPFS, a 192 MB page cache, see
  docs/dev/architecture.md); warped and Session View clips stay in memory.
- Mac and Linux for users, Windows when park/windows is back (Leo 2026-12-06, "do recs" on the code map's findings;
  Linux added 2026-12-11, "release versions update website"): README,
  the user guide and the download page (native/site/index.html) offer Togeda for Mac and Linux and say Windows is on hold;
  the Windows parts of guide 03 live on park/windows. The publish job still keeps the old Windows zip on the site.
- Mac app on Apple silicon only (Leo 2026-12-11, "only apple silicon", after "why macos 69mb": the universal zip
  was twice the size): bridge.yml builds arm64 only and the appcast item carries `sparkle:hardwareRequirements arm64`,
  read by Sparkle 2.9+ (2.10.1 shipped first in a last universal release), so Intel copies stay on that release.
- Togeda for Linux (Leo 2026-12-11, "run several threads and do it" on the Linux scope): the app builds and runs on
  Linux from the same code (docs/dev/native.md "Linux"), offered to people as an x64 AppImage since the 2026-12-11
  release (Bridge run with "Also build Linux"; guide 03 "Togeda on Linux", the download page). Defaults the build chose, not his
  picks yet: the window draws its own menu bar
  and Minimize/Maximize/Close (app/linux_bar.rs, undecorated); Ctrl is the command key and Super the Mac's Control
  (app/zoom.rs `os_keys`), so keys stay written in the Mac's words; data in ~/.local/share/togeda. CI's `linux-app` job
  builds it and opens the Demo Song on GitHub's Linux runner.
  The sign-in keyring is Rust's keyring-core with its zbus Secret Service store, not libsecret (Leo 2026-12-11,
  "switch": libsecret is LGPL, even loaded at run time).
  Picture and video on Linux run the person's own `ffmpeg`/`ffprobe` as separate programs (Leo 2026-12-11, "yes" to
  item 8, then "merge with all prs" on option 1): never linked, loaded or shipped (FFmpeg is LGPL/GPL); the AppImage
  only asks for it; GPU decoding first (Vulkan, else VAAPI). Cut lists and .svg/.html pictures stay Mac-only.
- Togeda for Windows (Leo 2026-11-10, Windows spec page 1xmZ2NTWVfCHM7XthLX9kn):
  no code signing and no ASIO, ever unless he asks ("dont want sign any";
  picks 9c, 4d, 5b). W1 ("go recs"): the window is WebView2 (1a), the
  page's own menu row is the title bar with minimize, maximize and close
  (2a, `web/src/winBar.ts`), Close quits unless a browser uses Togeda's
  plug-ins, then the app stays next to the clock (3a), one Togeda.exe that
  installs itself into %LOCALAPPDATA%\Programs\Togeda with the web build
  inside (8a), projects in Music\Togeda unless OneDrive syncs it, else
  C:\Users\<you>\Togeda (10a), Windows 10 22H2 and 11 x64 (11a). W2
  (Leo 2026-11-10, "go w2"): Native on WASAPI (`NativeOutWasapi.cpp`),
  shared by default, Low Latency (Exclusive) the person's own switch in the
  Audio menu (off to start, remembered per PC; when the output can't, it
  plays shared and says why), one helper process per plug-in (Togeda.exe
  --plugins, pipes, file mappings with events; 6a, 7a). Later: W3 gear with
  its own device apart from the output (5b).
- Outboard gear (Leo 2026-11-09, "do 1-3" on the external hardware page):
  Hardware Insert (Pro Tools' H/W Insert: Output/Input pairs, Send, Return,
  Mix, Invert, Delay with Ping) and Hardware Instrument (MIDI Clock and
  Start/Stop to a synth's own sequencer, its audio back into an audio track;
  no MIDI notes to the synth yet) are built-in plug-ins of the Togeda
  app (`native/plugin_host/Hardware.h`, docs/dev/bridge.md), on a Mac and on Linux (Leo 2026-12-11, "do plugins and
  inserts and native things": the same plug-ins on the Linux interface; through PipeWire's ALSA plug-in a dropout can
  still move the return by a cycle, docs/dev/bridge.md),
  with the Audio menu's Hardware Interface. Prints (Commit Track, Render with Plug-in,
  Export) run through the gear in real time; the gear stays on the Mac it was
  set up on, others play the track without it and hear it through Commit.
  Gear latency (Leo 2026-11-11, "why its 100plus ms?", pick 1): in Native a
  chain with gear runs inside the interface's own I/O cycle, so the insert's
  latency is just the round trip (Delay from Ping, else Calibrate's or an
  estimate of two cycles); Browser keeps the ~0.1 s pipe on top.
- Roll and clip system (Leo 2026-12-04, "do recs" = picks 1-14, 16, 17, then "skip 14", on the labit page "Piano roll and clip system"):
  one row over the roll and the Clip View, the Detail View's bar merged in (`DetailBar::ends`, no bar of its own while
  they show): clip half in fixed 84 px slots (Start, Length, Loop), the right half follows the hand (selected notes'
  fields, else the note count; Claude's change in place, pick 14, not built); Grid, Draw, Snap to Key,
  Preview at its end; Set, Lock for Agents, Scale ▸ and Quantize Settings… in the right-click menu (no Notes panel). Pick 3
  (a near-black well) was undone the same day (Leo 2026-12-04, "Grey, as before"): the roll's grid is the lane grey again, notes in the track's
  color by velocity (45 % floor), overlapping notes on a row each their own part (the latest-starting note owns a stretch, its name only in its own part, a seam where it starts; Leo 2026-12-04), selected in the track color at full strength with LABEL words (`track-use` note, every theme; Leo 2026-12-04, a fixed white came out black in Paper), the rest 70 %; the lane bar on the roll's foot (dots on lanes with data,
  none on Velocity, which every note has: pin 100; the value at its right end), lanes in the track's color; Fold a word in the corner; scale rows lighter; under 220 px the
  lane closes; the loop a 4 px brace strip, the well dimmed outside it. The thread: a 2 px track-color spine on the row
  and the open clip's body in Live's selection shade on the timeline, its name bar in its color, the roll's selected
  notes on it (Leo 2026-12-10, #837 "highlight it like in live", #838; was its own color 2026-12-08, a step darker
  before, pick A and pin 75, and the name bar inside out before that).
  Transpose keys in the roll (Leo 2026-12-10, #833): Cmd+Shift+↑/↓ an octave in every key set (Live's own is velocity
  deviation, which Togeda hasn't), ↑/↓ a semitone and Shift+↑/↓ an octave (Live, Pro Tools), Logic Option+↑/↓ and
  Option+Shift+↑/↓ (`commands::ROLL_KEYS`), its Shift+↑/↓ Select Highest / Lowest Notes as Logic (each chord's top or
  bottom note among the selected notes, all with none; `ROLL_PICKS`, Leo 2026-12-10); a move past C-2..G8 is refused whole, one Undo step a press. In the roll the bar and beat lines run through the row lines, the C
  rows' lines over them (pin 109: the stronger line wins a crossing). Audio Clip View: waveform full width, a task
  Choice (Gain and Fades · Warp · Clip FX; grabbing a fade/gain or a marker picks it), Warp's state always in the row.
  Drum tracks (`project::music::is_drum_track`) show pad names on 76 px keys and only their rows. With a picture Start is
  timecode. Header status slot replaces the plug-in line ("Muted while Claude works"). Clips by width: marks from 120 px,
  name from 40, a 6 px grab strip under it, color only under 8. Kit `value_row`/`value_box`; lab pages Value, Roll parts.
- Detail View (Clip/Track View) starts at 304 px and its top edge drags it taller or shorter, as Live's (Leo
  2026-12-02, "piano roll expanding by dragging", "not by button"): no Expand button or key; a double-click on the
  edge fills the room and back; the height is the person's, per project (prefs `detailH:<project>`, the last one
  for a new project), clamped to 140 px and the window less 280 (editor_core/detail.rs `clamp_height`).
- No Kind filter (Leo 2026-12-08, "remove kind"): the plug-in browser's filter column is Category, Maker and Format;
  New Device… is the first line of the whole Plug-ins list (no filter picked, no search) and My Devices sit among the plug-ins by name (this
  replaces Kind › Devices in the browser layout and device onboarding lines below).
- Plug-ins are picked in the browser, as in Bitwig (Leo 2026-12-07, "chose or add plugins can be like in bitwig, from
  browser panel not dropdown", "do recs" 1-3): every "+", Add Plug-in and Swap… (headers, Track View's gaps, Session
  View's instrument box) shows the browser's Plug-ins with the list's head line saying where the pick goes and Cancel (in the head line's place,
  nothing moves: Leo 2026-12-10); no blue line marks it (Leo 2026-12-10, "dont do blue line pls"): Track View's "+"
  there is a picked box, the pressed "+ Add Plug-in" words are lit, Swap… washes the insert it replaces; double-click or Return places it, Esc,
  Cancel or the same "+" stops; a browser shown only for it hides again. No pop-up picker. With nothing waiting, a
  double-click still adds at the end of the selected track.
- Plug-ins: Togeda Bridge only *runs* plug-ins (AU via Apple APIs, VST3 on
  Steinberg's MIT SDK, CLAP; no JUCE). Search, chains, racks, params and UI
  live in the browser. **Pairing is the only trust step: no per-plug-in load
  prompt.** Plug-in favorites are five Live-style colored collections.
- MIDI clips in the native app (Leo 2026-12-02, M2d on the lab): the clip in its track color with white notes, all
  the same strength; the notes in the waveform's dark ink since 2026-12-03 ("black midi notes on arrangement"). Before that (web):
- MIDI clips on the timeline (Leo 2026-11-30, look 2 of the MIDI clip page plus 3-6): a dark shade of the track
  color under the name bar with the notes in the track color (Bitwig/Logic), the clip's own pitch range filling the
  body (rows up to 8 px), notes as strong as their velocity, Live's notch in the clip's top edge where the loop (`ml`) starts
  over (Leo 2026-12-03; was a dotted line with notches), a name too long wrapping to more name-bar lines (MIDI clips; the hit test reads `DrawClip.head`). Clips fill
  their grid cells exactly (Leo 2026-12-03, "fit perfectly in the grid", "check all alignments"): square, no gaps, no
  lines round them, every debossed line shared by what it divides: the dark half on the side before or above it, the light half below it, and only lines across have a light half (pick 3 of the crossing options, "check other places where it would be beneficial add as a rule": grid lines, a clip's start, `kit::line::v` and the roll's grid are one dark hair; docs/dev/design-system.md rule 6), the row line the same over clips and lanes, vertical lines stopping short of it so a crossing is one color; no line under Main over empty space (Leo 2026-12-03, "black line under main looks like a bug") (Leo 2026-12-03, "where they interact there several colors on square"; "i dont like that alignment", "half line one part one another so it would look seamless");
  notes sit a device pixel beside grid lines, in the waveform's ink; the grid over clips is debossed and under the waveform and
  notes; nothing under Main where it meets the Detail View's edge. Audio clips keep look D.
- Waveforms like Logic (outer peak + inner RMS); clips solid in track color
  with a darker waveform. Native app (Leo 2026-12-02, W3 on the lab, "i like filled"): the peaks as one filled,
  smoothed shape, not 2 px bars, Clip View too; the ink 75 % of the way to black (V2). Clip gain is drawn as an
  automation line (G7), the tempo track's line white (T2), the canvas zebra'd every other bar (Bitwig), the loop button
  Logic's Cycle shape (L3); all Leo 2026-12-02 on the lab. A peak rim under 4 px round the RMS isn't drawn
  (the RMS fills to the peak; Leo 2026-10-29 "drop" the grey outline).
- Solo server use (Leo 2026-10-29, "ok" on options 1-4; since 2026-12-03 there are no sockets at all): the owner's
  online project goes up on each Save, and only what is saved (Leo 2026-12-03, explicit save; crates/app push.rs:
  after Save, Put Online, a named version, Send for Review and on close, never unsaved edits); it's the backup. (In the Togeda window, projects stay on the computer until shared: Leo 2026-11-08, see Togeda for Mac.)
- Storage cleanup (Leo 2026-10-28): projects in Trash are deleted for good
  after 30 days; a blob no project references is deleted 30 days later;
  unverified uploads after 7 days (media-jobs cleanup.rs). Projects' Trash
  (Leo 2026-11-30, "there is no delete in context menu"): Move to Trash on
  every project you own, only-on-this-computer ones and the open one too (the
  newest other opens), Cmd/Shift-click picks several, Delete moves them;
  Trash's own menu has Empty Trash…, a trashed one's Restore and Delete
  Immediately… (PATCH `deleted`: past its 30 days, so cleanup deletes it).
  A local project's Empty Trash drops its storage, not its Music folder.
- Tails after Stop (Leo 2026-12-11, "do recs" 1 and 5 on #850): plug-ins ring on after Stop, notes let go, until quiet
  or 10 s (`Chain::stopTail`), Play cuts them; plug-ins keep running ahead (no 10 ms lead, 2), no feed past the stop
  point (3), no setting (4). Test `native-stop-tail-test`.
- Fades and crossfades (Leo 2026-12-12, "All 20, in two PRs" on the tester issues #847/#848/#849): new audio clips
  (dropped or imported files, pasted pieces) get 4 ms fades stored as their own (`clipverbs::micro_fades`; projects
  already saved are unchanged); a moved or copied audio clip's overlap with another becomes a crossfade and clips end
  to end get a 4 ms one, in the move's Undo step (`clipverbs::auto_crossfades`); Crossfade over a selection fades both
  clips over the whole of it, drawn as one X with one handle that bends both curves (clip key `xs` may be a bend).
- Clip FX Preview (Leo 2026-10-31, picks 1-4 and "playhead on clip"): as
  Pro Tools' AudioSuite Preview, it never moves the playhead (it stops the
  song only if it plays), Play, Space and Stop end it, turning it off always
  stops it, a time selection inside the clip previews only that part, and a
  yellow line moves over the clip where the preview plays.
- Send Feedback in the native app (Leo 2026-12-02, "make it much simpler"): the words box, one line on what goes
  with it (Show What's Sent), Send; the optional ticks (earlier session, names) behind Options, closed by default.
- Feedback trace (issue #218, Leo 2026-10-31): Send Feedback carries what
  the person was doing from Togeda's own code, never screenshots, screen
  recordings or session replay ("low level code"). Built as its own package
  (`web/src/trace/`, no imports from Togeda pages; `web/src/traced.ts` wires
  Togeda in) so it can become a product later. Ids, not names, unless they
  tick "Include names"; nothing leaves the browser before Send; the last
  session stays in IndexedDB 7 days; context kept 180 days. Build order: 1
  trace (this), 2 Claude conversation + morning triage, 3 Hold to Talk with
  on-device Whisper, 4 backend join. Open picks in #218 (P1, Opus 5.5, ids
  only, frontend first) taken as the defaults. Voice (Leo 2026-10-31): no
  speech to text for now ("remove voice model"; the whisper.cpp WebAssembly
  build is parked on local branch park/whisper-wasm), but a voice note of up
  to a minute goes with feedback ("record voice"), the comments' recorder,
  kept in the feedback row 180 days, played on /waitlist.
  Pop-ups and layout (Leo 2026-11-12, pick 1 after the trace vs screencast
  pilot): the trace logs where each menu, list or dialog opens and whether it
  fits (`popup`), and Send Feedback keeps the window's layout as text
  (`layoutLines` in `web/src/trace/browser.ts`: regions, cut-off text,
  overlaps, past the edge, rows that wrapped, buttons with no visible edge;
  words only from the app's own controls), so visual bugs need no
  screenshot. Keys the page acts on outside named commands are logged too
  (`key`, `watchKeys`), never keys typed in text fields (Leo 2026-11-12,
  "do recs" after round 3). After the UX round (Leo 2026-11-12, "do only
  trace fixes here"): presses that run no named command (`press`), wheel
  scrolls over lists (`scroll`), each pop-up's item names, and layout
  problems as they first show (`looks`, `watchLayout`: at most every 4 s,
  idle, never while playing). UI test scripts that read the trace stay out
  of the repo ("dont add it to togeda"). Keys, presses and
  commands say what they did (Leo 2026-11-12, "do recs" on trace reading
  time): the last word of a `key`, `press` or `cmd` line (`did`, "→ slot
  t2/s1→t2/s2; #session-grid scrolled down 96px", or "→ nothing changed")
  from `watchEffects`: the page's `trace.glance` (a few cheap values in
  main.tsx: selection, slot, insert line, playhead, view) before and after,
  the focus, lists that scrolled, what opened; a new thing a key can change
  goes in the glance. Round 8 (Leo 2026-11-13, "do recs" twice, after
  research on how others feed sessions to AI): "Where you are" sends this
  tab's whole session in the project (`tab`, from the session store; the
  tickbox is now "Include an earlier session"), as an overview (`events`:
  whole near flags and in the last 2 minutes, a line per quiet minute) plus
  every line in `whole` for a reader to look up; `squeeze` says each thing
  once (repeated menu rows in a `rows` table, a layout problem once, echo
  lines, play start and stop as one line; no loop folding, it cost accuracy
  in LogSieve); the glance sees every edit (each track's `mix`, `soloed`,
  `panel`, a `names` hash, `edits` = my own op count) and a drag's `step`
  gets its "→" too (`at`: the selected clips' track and bar). The reader
  stays Opus 5.5 (Leo 2026-11-13, "1" after round 9: Opus 18/18, Sonnet
  15.5, Haiku 15 with more wrong claims). Goal (Leo 2026-11-13, "goal to make blind claude
  better than with eyes", picks 2-5 of the universal senses): `web/src/trace/senses.ts`
  and layoutLines add, for any web app, what each press did to the page's own elements
  (control states, elements that came or went, address, requests; "nothing changed, 3
  times in a row" is !again), visibility from computed styles (faint, faded, squeezed,
  covered), timing (`lag` per key or click with wait/run/paint and the script, `stutter`
  in drags, `slow` with its script; !lag) and the draw sense (what each canvas drew in a
  sampled frame: shapes by kind, color and box, words by row; Canvas 2D (the CanvasKit hook went
  with the web editor); words other than numbers hidden unless
  names are ticked). Still no pixels. Fable's recs (Leo 2026-11-13, "lets try and test recs", options 1, 3, 4, 7 of the
  Fable 5.2 review): `faint-drawn` / `hidden-drawn` layout problems for canvas words and
  one to three thin shapes in their background's color, and for words or shapes covered by
  a solid fill drawn after them (a grid, many thin lines or anything half see-through is
  subtle on purpose and left alone); a lag's time after the handlers splits into `block`
  (script still running: a timer, a promise) and paint, with every handler of the click
  counted as run; with `whole`, `events` keeps only what whole doesn't say; play, view,
  sheet and toast lines say `by key Space` / `by press …` / `by itself`, and the glance's
  playhead reads "moving from <bar>" while playing (where play started or last jumped to).
  The style census (every style value on screen counted and named by a design system's words, for a blind
  AI design check) is its own public MIT repo, LeonidStern/census (Leo 2026-11-13, "lets move it as a
  separate thing there", "Public, MIT licence"): it is not in Togeda; the trace keeps layoutLines.
- Headless for agents (Leo 2026-11-28, "to run headless with agents",
  "trully headless fast access", "no mcp"): `togeda` (`crates/cli`, Rust)
  edits a project folder's .togeda with the project crate and bounces
  through the native engine (`togeda-render`), no app, window or Node; no MCP. It was the Node CLI in
  `web/scripts/headless/` until 2026-12-02 (web removal step 4): that, `web/generative/`, its tests and benches
  (headless-e2e, cli-gaps-test, the torture tests of renders and plug-ins, the `-bench` scripts) and the parity
  harnesses against it are deleted; notes below that name those files describe the design the Rust modules follow
  and numbers measured then.
  `togeda-agent` (the Mac app hidden, `DAW_HEADLESS`) stays for screen
  checks (Leo "keep 2"). The open window brings in agents' edits to its
  project folder live, without asking for a project only on this Mac
  (Leo "do 1"). Every CLI commit is named "<agent>: <what>", a backup goes to
  Backups/Agents before each run; the window saves no version for agents'
  runs (Leo 2026-11-28, "drop": each run is a named step in History, which
  Revert Last Agent Edit undoes; was one per run, then one per 10 minutes)
  (Leo "backups with agent edits too, versioning, smart undo"); Revert of an agent's run is built in the MIDI thread on those names.
  Sync with the open window (Leo 2026-11-28, "do recs" 1-3): while the window
  has a project open, the app keeps a heartbeat in its folder
  (`.togeda-window`) and `togeda` asks the window through `.togeda-inbox/`:
  for its unsaved edits first (since explicit save: written to the hidden copy, which the run reads) and to take its edits (the
  window is the song file's only writer). Settings changed in a plug-in's own
  window count (read on close and every 3 s while open); a preset picked there
  is a named edit ("Rhodes: Omnisphere preset → Humble Rhodes") and diff, info
  and fx name the loaded preset. A .togeda opened from a folder no project
  keeps stays in that folder (no "name 2" copies); the same project opened
  from a copy of its folder moves to that folder (Leo 2026-11-28, "it should
  not open tons of scores projects": one project, one folder), and Projects
  names a project's folder when it isn't named like the project.
  Agent comms (Leo 2026-11-29, "do recs and 5"): `togeda selection` (what the
  person selected), `togeda show <bars> [--track] [--play]`, `togeda watch
  --window` (their edits, comments, play, selection live) and an agent cursor
  in its color where it last changed something.
  docs/dev/agents.md.
  An agent's picture shows by itself (Leo 2026-11-28, "build it"): `togeda
  picture --attach` copies the video into the project folder's Picture/ and
  the window links it from there (Bridge `songPicture`), no Link Video…;
  edits brought in from a file are kept in the window's storage (`take`).
  Live agent edits (Leo 2026-11-28, "do recs" on live agent edits 1, 2, 3): the window never writes its folder
  copy over history its doc doesn't hold (the file's oplog version not <= the doc's): it imports the file's new
  changes first, else (unreadable, another project's: no shared start, `sameProject`) keeps the file, says so and
  stops writing (songFolder.ts `held`); the app counts a never-seen file as changed; a .togeda opened as a new
  project is listed only once its history is stored (`seeded`, never a fresh start). Folder edits import as
  updates, while playing at the next bar line (tempo, sections, tracks, clip places: the next section), info bar
  "Claude: Bass −6 dB, from bar 17"; Before / After on an agent's thread plays the edit or the song without it
  (`st.tryEdit`, any edit, while playing; not the removed A/B/C takes).
  Links for taste profiles (Leo 2026-11-28, "remove ytdlp"): only ever played,
  never downloaded (no yt-dlp or any downloader): up to 5 hidden muted players
  through the sites' own pages, whole tracks at 1x, measurements kept, audio
  deleted; once per track, 50 a day per site. Only on request: an agent takes a
  link only when the person asked for it (`--on-request`).
- Project links for agents (Leo 2026-11-28, "need link in a project so i can
  send it to agent/claude app", picks 1 and 2): Copy Link for Agent (File,
  Share's For agents, Projects) copies `togeda://project/<id>/<name>` and a
  line on what to run; every `togeda` command takes it (or the project's
  studio address) as the project and finds the app's folder for it on this
  computer. Only an id, no key: nothing works from another computer (pick 3,
  `togeda pull`/`push` with an editor key, not taken).
- togeda music for agents (Leo 2026-11-28, "do recs"): top line as one voice
  with motifs, drum accents, fills and breaks by bar, an energy map with
  builds and drops; `togeda auto --shape` (duck, ramp, LFOs). Kept honest by
  groove-bench and melody-bench in local-tests (docs/dev/agents.md).
- Find similar and compare (Leo 2026-11-28, "do recs", "other recs", "more
  on 5", "and 6"): `togeda similar` ranks your own library by a fingerprint
  per file (timbre, rhythm, key-free harmony; no learned models, no Spotify),
  `compare --deep` adds sections, arrangement, groove, low end and harmony,
  `match` an Apple AUNBandEQ from the band gaps, `ab` level-matched clips.
  Genre targets (compare 8) not built: no measured references.
  Fingerprints decode only the 2 minutes they read (Leo 2026-12-01, "do recs" after the timing: mp3 seek table, Apple's
  decoder for m4a; Ableton's locked pack AIFCs stay unread); audio work stays off the GPU (the math is ~0.2 s a song; real-time audio never). Every togeda-render command reads m4a/CAF through Apple's decoder too (Leo "give"); those that read a whole song still decode all of it.
- Taste ear (Leo 2026-11-28, "do recs as well", recs 1-5): `togeda listen`
  (listening notes, monotony, transitions), taste profiles in
  ~/.togeda/taste (measurements only; links as below under Headless), and a local fit of Keep/Revert (and Keep Take rows from before 2026-11-29) that ranks agents' ideas
  only from 10 decisions. Rules and plain TypeScript, no outside models.
  The vibe read (Leo 2026-11-28, "do recs" on vibe measures 1, 3, 5, 9, 10,
  11, 12; not 2, 4, 6, 7, 8): plain DSP in togeda-render's ear plus
  `web/scripts/headless/vibe.ts` (space, sound character, felt tempo, layers,
  texture, harmony colour) and a vibe line in Omnisphere's browser words built
  only from sure readings (each measure carries how sure it is); `fx … patch
  --like <profile>` picks by the words; vibe-bench in local-tests gives each measure's hit rate. Then
  "add 6": motion (sweeps, swells, width and pan moves, throws, tremolo) and
  `auto --like`. Choosing sounds by measuring (Leo 2026-11-28, "map patches
  by primitives then map fx to vibes", "do 2"): patches auditioned dry as
  primitives (`patch --audition`), FX mapped to vibe deltas (`library
  fx-vibes`), and a parameter map under them (`fx … map`, `tweak`); all kept
  in ~/.togeda/libraries on the computer, plus a private copy for Leo's own agents (Leo 2026-11-30, pick 1: `library export --private` / `import`; numbers, names and folders; never public; private copy now includes tags and descriptions, Leo 2026-11-30: `--with-tags`). Omnisphere FX control (Leo
  2026-11-28, "1-2", not 3 the panel): its host automation named from its
  state's `<ML … Kind="16" PID>` entries; a part's FX units linked to free
  AU parameters (`PID="p<part>_E<unit>_P<n>"`, `fx … omni link`) so lanes,
  knobs, Touch/Latch and prints use them; measured setting names are
  guesses ("?") until a knob assigned in Omnisphere confirms them.
  Story (Leo 2026-11-28, "do recs" on story 1, 2, 3, 6; 3 held, an
  independent review: story in ambient lives in timbre, density, register):
  curves per 4-8 bars, acts, peak, ending, returns; `taste check` compares
  the shapes. Bass balance by the low band's share of the mix.
  FX-Omnisphere (the effect plug-in, Leo "i mean fx-omnisphere vst") the
  same on its one rack, the Master's (`PID="FX_MSTR0_<slot>_P<n>"`).
  Hearing (Leo 2026-11-29, "do recs" 1, 2, 3, 5 on the music perception page): mud and harshness as
  heard (sones on ISO 226 contours, bumps over the mids' line), tilt in dB an octave, roughness in asper and
  consonance from MIDI notes (`harmony`, `check`, `no low voicings`); the vetoes judge these
  (hearing.ts, consonance.ts, docs/dev/agents.md "Hearing").
  Techno (Leo 2026-11-29, "do recs" 9-12): club level (100 dB) and very low bass (`subDb`, kick or bass
  owns the sub), change rate on 4-bar lines, breakdown-build-drop, the low end's timing jitter (togeda-render
  feel `jitter`), in `listen` and profiles (taste.ts `phrases`, `breakRoutine`, `lowTiming`; techno-bench).
  Audition vetoes (Leo 2026-11-28, item 3 of "2, 3, 5"; the roles and motifs of
  that pick went with the generators, A/B/C takes with the trim of 2026-11-29).
  Agents decide musically with their own reasoning and make every change
  through togeda commands (missing abilities get added to the CLI first);
  measures check the decisions (Leo 2026-11-28, "tools + your reasoning").
- Plug-in libraries (Leo 2026-11-28, "1 map on user request"): `togeda
  library map` maps a plug-in's sounds only when the person asks, kept on
  the computer (~/.togeda/libraries); readable library files are names, tags
  and descriptions to suggest. Spectrasonics' are the exception (Leo
  2026-11-28, "load from your Omnisphere library", "load all patches", "by
  category and filters too?", "omnisphere fx as well?"): agents load any
  patch, FX rack or effect from the person's own library files on this Mac
  into Omnisphere's saved state (`fx … patch|fxrack|effect`, filters from
  `library filters`), locally only, never uploaded or shared outside the
  project.
  Omnisphere for agents (Leo 2026-12-02, "opens as au and read what we had mapped"): `fx add Omnisphere` is always
  the AU (Spectrasonics ranks AU first whatever formats are hidden; `patch` refuses a VST3), agents pick patches from
  the measured map (`library sounds`, `patch --map`/`--like`) without rendering candidates, and shape the sound with
  Omnisphere's own controls (`omni`, `effect`, `omni link` + `auto`), not another plug-in (.claude/skills/togeda).
  The agent composes (Leo 2026-11-28, "yes", then "generators version suck probably lets deprecate
  them", "remove recs"): Togeda has no generators (its rules, rhythm algorithms, `arrange` and
  `arrange --like` were removed after generated takes lost to hand-written ones twice). An agent
  writes a score file (`togeda score <p> --file`: parts, bar patterns, cue-timed notes, voicings,
  swing) and keeps a plan (`togeda score`: chords, energy 0-10, cues; meta `scorePlan`) that
  `togeda check` tests against, `--against` a reference project too. Material and helpers stay:
  Groove MIDI drummers' takes (CC BY, fetched on request, credited; no other MIDI pattern
  sources), parts saved by hand (`togeda groove save`), `vary`, `--feel`; in web/generative/ (a
  source registry, `togeda patterns fill|clean <source>`), outside the page's build. Drums go onto
  a project's own one-sound drum tracks, never toms it has no track for (they play on the Snare
  and the command says so).
  Scenes headless (Leo 2026-11-28, "ok do it"): `togeda scene` makes, fills and commits Session
  View scenes through arrange/session.ts, so agents offer variant scenes to launch and pick.
  Freesound is the one third-party sound service allowed (Leo 2026-11-28,
  "use freesound for now"): the person's API key, every sound's license
  shown, credits kept in the project's Notes and Credits.txt.
- Loops from recordings (Leo 2026-11-29, "yes"): `togeda loop` finds a take's
  bar lines and ranks its 1/2/4/8 bar loops by the seam (tails, level, tone,
  click, drift, repeats; web/src/arrange/loops.ts); a picked loop is warped to
  exactly its bars and its repeats crossfade from the audio before it.
  `sounds` trusts the audio's tempo and key over a file's name. Loop recs
  (Leo 2026-11-29, "do recs" 1, 2, 4, 5, 6, 8): seams lined up to ±2 ms,
  `--wrap`, chords in repeats and at the seam, beat 1 by a vote, 3/6/12/16
  bars and `--beats`, `loop --in … --save …` (a loop library of WAVs). Not
  taken: overlap-add seams, a self-similarity map, a bars-only read, beat
  warp markers, Find Loops in the app (mockups first), learning picks.
- Clip trim (Leo 2026-12-01, "do it" on recs 1, 2, 3, 6 of the clip trim page, "what clip features can be
  removed now with more agentic flow?"): Find Loop… left the app (agents: `togeda loop`), Remove Gaps… and
  Quantize Clip Starts to Grid are gone; every other clip feature stays (Pro Tools/Logic users do them by hand).
  Not taken: Combine into Kit agent only (4), Clip FX without versions (5). Round 2 (Leo 2026-12-01, "do it" on
  recs 7, 8, 11): DAWproject export is agents' only (`togeda export --dawproject`; import stays) and the piano
  roll's Notes tab has no Repeats or Plays (`togeda notes` writes `op`; the roll still draws them); the rest of
  Export stays. Not taken: dropping Tail "2 s" (9), M4A copy agent only (10).
- Sample cutting (Leo 2026-11-30, "do recs" on the sample cutting page): Separate
  Clip › At Transients / On Grid (clip and range menus, Edit menu; cuts just
  before each hit, `PRE_HIT`, nothing moves), hits fixed by hand in Quantize
  Audio (click a yellow line removes, Option-click adds; Separate there cuts
  without moving), and the CLI's split --hits/--every, hits, trim,
  heal, cut, normalize, reverse, consolidate (web/src/arrange/cutting.ts).
  Side sheets (`Sheet side`) are non-modal so the timeline stays clickable.
  `togeda loop` folds a loop played again into one row (`also`, ALIKE 0.8). Drum
  kits (pick 5): Slice to MIDI Track (At Transients, On Grid, New Drum Kit
  from Clips; Mac window only) and `togeda kit` put WAV slices in Apple's
  AUSampler on a new MIDI track (keys 36-120, notes as long as their slices,
  the audio muted); the kit's state holds `togeda-audio:<sha256>`, never a
  path, made local by Bridge::localKit or `togeda` (sampler.ts, model `kit`).
  Demucs ideas (Leo 2026-11-30, "recs" 1-5; no model, agents only for real
  stems): At Transients kits name hits (Kick, Snare, Hat… on GM keys, what a
  hit adds over what sounded before it), alike hits share a pad at their own
  velocities (`--alike`), `togeda kit` checks the kit against the audio,
  hits come from findHits (HPSS: findOnsets plus soft hits), and hits-bench
  scores them on made-up drums and ~/.togeda/hits-takes.json. After the
  second Mac slice check (2026-11-30): an instrument's or plug-in track's
  stem is stereo (`trackChannels`), a hit over 90 Hz is a Tom only when its
  pitch holds, extra pads and Perc go from key 84, shared pads' notes move
  to their hits, and the window slices a warped clip from its render.
  After the third and fourth: a hit whose slot is over 20 ms longer than its
  pad gets its own pad (the gaps), notes line up on level lines, a Tom must
  ring 150 ms and differ in pitch from the Kick, and a ride cut at the next
  hit is read from its wash.
- Sound groups (Leo 2026-11-30, "do recs" 1, 2, 4 on the sound groups page; arrange/kitTracks.ts): beds go
  into group tracks that start closed (score parts' `group:`; `score` groups by name family itself at 8+ loose
  tracks, `--no-tidy` not), short one-shots on their own instruments become one AUSampler kit (Combine N Tracks
  into Kit in the Mac app, `togeda kit --tracks`): each source printed and cut at its own notes, a pad per sound
  named by its track, the sources kept in a closed, inactive "<kit> Sources" group, Update Kit prints them again
  into the same pads (track key `kitFrom`), `--pad` levels; `togeda tidy [--dry]` does both. Not taken: one
  Omnisphere with parts by MIDI channel (3, later), Live-style key-zone racks (5).
  A kit's card (Leo 2026-11-30, "do pad grid", option 2 of the kit card designs; ui/Kit.tsx): any kit Togeda made
  shows its pads as Live's Drum Rack grid, 4 x 4 a page, name and key in full, the picked pad's Level (zone gain,
  `setPadLevel`, also `togeda kit <kit> --pad` on any kit) and Listen; Update Kit there for a kit from tracks.
  Live/Bitwig recs (Leo 2026-11-30, "recs" 1-4; "all controls like this not sliders": knobs, never faders): a 128-key
  pad map, M/S/Play on every pad (pads' mute and solo are slot keys `padMute`/`padSolo`, shared, the engine skips
  those notes: `quietPads`; `kit --mute/--solo`), pads light while their notes play, the picked pad as Bitwig's
  strip (M, S, Level knob, Listen). No pan until AUSampler's zone pan is checked on a Mac. Not taken: drop a file
  on a pad (5), swap pads (6), choke groups (7).
- Convert to MIDI (Leo 2026-12-11, "do recs" 1-6 on the audio and voice to MIDI page; not 7 live singing into the mic,
  8 our own polyphonic transcription, 9 a downloaded model): no models, our own code: a pYIN-style pitch tracker
  (project/src/transcribe.rs: notes, velocities, pitch bend, key), drums and beatbox on GM keys from findHits and
  kit::hit_sound, chords a beat from chroma templates (project/src/edit/tomidi.rs). Clip › Convert to MIDI ▸ Melody,
  Drums, Beatbox to Drums, Chords opens a floating panel (Sensitivity, Shortest Note, Snap to Grid and Amount, Pitch
  Bend, Snap to Key) and puts a new MIDI track under each source track, the audio kept playing, one Undo step; agents
  `togeda tomidi`. The bench is made-up takes (crates/project/tests/tomidi.rs); real takes stay on the Mac
  (`TOMIDI_FILE`, an ignored test).
- Tempo recs (Leo 2026-11-29, "recs" 1, 4, 6 on the tempo page): `findBeats`
  reads the tempo per stretch (12 s windows, a Viterbi path, beats along the
  curve; `music` `tempoAt`), the low end's hits vote only between the pick,
  its double and its slips, and `web/scripts/tempo-bench.mjs` keeps it honest
  (local-tests; real takes from ~/.togeda/tempo-takes.json, never in the
  repo). Not taken: a tempogram (2), name hints (3), Identify Beat (5), a
  neural tracker (7), the paired FFT (8).
  Round 2 (Leo 2026-11-30, "recs" 1, 2, 3, 6, 9): snares settle half or
  double, loop files take whole bars, each stretch says sure or unsure (and
  "free time"), the bench has DnB, half-time, shuffle, ramp, no-kick and
  loop-file traps, and loop seams hear level (K weighted, 3 lengths) and
  harmony. Not taken: chord-change beats (4), 3/4 and 6/8 (5), marking tempo
  changes (7), beats to the sample (8), skipping the same take twice (10),
  long takes in parts (11).
- CLI gaps (Leo 2026-11-29, "do recs" 1-5 on the CLI gaps page): `togeda`
  does routing (route, group, vca, mix-group), the tempo map (steps, ramps,
  signatures), Commit Track, Delete Time / Insert Silence and Conform to a new
  cut (`togeda-picture --prints`).
- One code path for the app and `togeda` (Leo 2026-12-03, "do recs" 1-3 of the CLI cleanup, PR #648): the engine
  snapshot is built only by `togeda_snapshot::song::input`, keeping audio in Audio Files and BWF stamps only by
  `project::import` (`keep`, `stamped_places`, `start_seconds`), scales and Quantize only by `project::music`; the CLI
  never keeps a copy of these.
- CLI behavior picks (Leo 2026-12-03, "do recs" on the 8 picks of the CLI specs, crates/cli/spec): values out of range are
  refused with a usage error naming the range, never clamped; track names stay unique ("Kick 2", renaming onto a taken
  name refused), returns are Return A-D, a taken mix group name is refused; a track name matches in any case when no
  exact match; `transform … transpose --in-scale` moves by scale steps; a second `midi` clip where one is refuses and
  names it; notes written past a MIDI clip's end lengthen it to the next bar (refused when the next clip is in the way);
  agents edit and delete their own comments (`comment --edit/--delete`) and `reply --reopen`; `auto` takes
  `<plug-in>/<parameter>`, `comments --csv/--mid` work with a picture, `check --mix` and other unbuilt parts say
  "isn't built yet".
- Stratawright recs (Leo 2026-12-03, "do recs" 1-3 on the comparison with github.com/Goldwaterfung/Stratawright): `togeda
  phase` (tracks of one source: correlation matrix, offset within ±10 ms, polarity, sum loss; `--align` slides the late
  track's audio inside its clips), a `hint` in every `--json` failure (`EXIT_CODES`), `togeda schema commands`
  (every command's args and flags from its usage line). No polarity switch on tracks yet: phase only reports a flip.
- UI trim round 2 (Leo 2026-11-29, "do recs" 1-3 and 8-12 on the UI trim
  page, after critics): the Cubase, Studio One and REAPER key sets, Rack Rand
  and the roll's Velocity Shaper and Spread are gone (a saved set reads as
  Pro Tools; both tools stay in `togeda transform`); `togeda` gained comments
  --csv/--mid, strip, quantize-audio (`togeda-render onsets`), fade shapes and
  --xf, auto holds (`9=-6!`), fx rack/macro, and process (Render with
  Plug-in). Fade presets, the ±dB buttons, Close Gaps and the trace's canvas
  senses stay (the critics split).
- Speed and hearing recs (Leo 2026-11-29, "do recs except 8" on the speed
  page, "test it after if we should keep it all"): the window keeps plug-in
  prints (OPFS, `bridge/printCache.ts`) for Export, Commit Track and Render
  with Plug-in; `togeda process` uses the print cache; `analyze --at
  <track>/<plug-in>` and `analyze --vs`; a slim `agent-brief` (`--full`
  keeps the old). Live meters in `watch --window` (8) not taken.
- Headless speed round 3 (Leo 2026-11-29, "recs" then "add", options 1-4): `togeda` starts its own serve
  (`--auto --idle 30`, only for the same settings; `TOGEDA_AUTOSERVE=0`; never for `device check`/`test`/`blocks`), serve warms a project's plug-ins when it
  first opens it (`togeda warm`), one Omnisphere host at a time through `hostQueue.ts` (the sound map's
  host-wanted files, `host.busy`), and `music --bars` (docs/dev/agents.md).
- Where `togeda` comes from (Leo 2026-12-02, "Both" on the card, web removal step 4): the Togeda app carries the Rust
  command and its tools (`Contents/Helpers/cli/`) and points `~/.togeda/bin/togeda` at them when it starts
  (`editor_core::cli_shim`), and the npm package ships the Rust build for Linux and Macs without the app; the Node
  CLI was deleted the same day.
- togeda on npm (Leo 2026-11-28, "2 a, 3 same as on labit"): the package
  `@leonidstern/togeda` (command `togeda`) holds only the built CLI (the Rust build since 2026-12-02, `crates/cli/npm/pack.mjs`) and the Mac and Linux tools, in the public repo
  leonidstern/togeda-cli under labit's licence (PolyForm Small Business);
  this repo stays private (docs/dev/agents.md). Publishing waits for Leo. Platforms: Mac Apple Silicon and Linux x64 only (Leo 2026-12-03, "drop it": no Linux arm64).
- `togeda tui`'s arrangement fills the window (Leo 2026-12-03, "arrangement fills narrow", then "Stretch bars to fill"): bars
  stretch up to 16 columns each, beats dotted on the ruler, MIDI notes per column with held notes as ─; a song too long for
  one column a bar scrolls as before.
- Agent guardrails (Leo 2026-11-30, "do recs" 1-6; MCP not taken, the CLI stays): serve needs the key in its 0600
  note and refuses web pages (Origin, Host); Ask Agent and tui run Claude Code sealed (no user settings or MCP,
  dontAsk, only togeda and reads in the folder); a run asked from a comment (`TOGEDA_GUARD`, `TOGEDA_ASK`) writes
  only its project, reads only the music places, opens links and Freesound only from the person's words, waits for a
  tap before steps Undo can't take back, and reads comments as data (web/scripts/headless/guard.ts,
  docs/dev/agents.md).
- Other agents (Leo 2026-12-11, "do recs" after "do we need mcp?" / "opencode etc?" / "would they work in app?"): still
  no MCP. Settings › General › Agent picks who the Chat's Ask (and `togeda tui`'s `a`) starts: Claude Code, Codex CLI,
  OpenCode or Cursor Agent, each locked down its own way and guarded the same (docs/dev/agents.md "Other agents in the
  Chat"); Looks stay Claude Code. Copy Link for Agent and `togeda new` put an AGENTS.md (and a CLAUDE.md pointing at it)
  in the project's folder, never over the person's own.
- Ask Agent (Leo 2026-11-28, "try it"): in the Mac app a comment or reply
  can go to an agent: the app starts the person's Claude Code headless on
  the project's folder, only `togeda` commands allowed, one run per ask,
  a thread's next ask resumes its session (docs/dev/agents.md). Browsers
  can't (no programs from a page). Local projects take comments offline.
  Comment menu (Leo 2026-11-29, "do recs" 1-4): Ask Agent… under Add
  Comment… in every right-click menu (notes, track headers, plug-ins, lanes,
  slots, scenes too), opening the box on that piece with Ask Agent its main
  button (a browser starts the comment with @Claude); comments point at the
  exact piece (anchor `piece`) and keep the version heard (`heard`, `togeda
  diff --comment`); an asked agent's Revert/Keep shows in the asking thread
  (TOGEDA_THREAD). Quick-word chips and several pieces in one ask: later.
- Agent edit cards (Leo 2026-11-30, "no need to say each detail"): a card says what changed in a few words
  (`arrange/agentSay.ts`: "Whoosh volume −9 dB", "Whoosh AUFilter: Cutoff, Resonance"), the commands behind
  Show Steps; a track's fader or plug-in edit places the card on its clips' bars, so Listen plays them; Before
  plays the plug-ins' old settings too (main.tsx `heardModel` feeds the engine and Bridge); a fader or plug-in edit
  has no pin and no tint (bar-1 pile-up, "why comments cluttered here"). No agent tint on the timeline at all (Leo 2026-11-30, "why its all
  green", then "no need this"): an agent's changes show in the Chat and as pins, clips keep their track's color. New from an agent (Leo 2026-11-30, "do
  recs" 1-2): a track it adds plays muted and a plug-in it adds bypassed, for this person only, until it's done (its
  Ask Agent run ends, else 10 s without a run; `arrange/agentHold.ts`), the header says "Muted while Claude works".
- Quieter agent chat (Leo 2026-12-03, "do recs" 1, 2, 3, 5 on the quieter agent chat page): an agent's edits are one Chat
  message per ask (a terminal agent's runs until the person writes or 20 min pass; `agent_say::group_runs`), right
  under the ask, in one line with Listen, Before/After and Revert; no Keep (what isn't reverted stays), Revert turns it
  into "Reverted" in place; runs that cancel out don't show and a message with nothing left is hidden
  (`agent_edits::what_is_left`); the working line is one muted line under the ask that becomes the message; Show Steps
  is in the message's ··· and right-click menu. Not taken: folding older changes (4), changes only in History (6).
  Listen and Before/After only on a message with something to hear (Leo 2026-12-10, "make sure its on messages that
  actually can be listened", "if its names or so just keep revert"): renames, colors, a new track with nothing on it,
  track order, markers and comments keep Revert alone (`agent_edits::edit_heard`); Main, a return or the tempo: Listen
  plays the whole song.
- Agent chat board (Leo 2026-12-08, pins on the labit board "Agent chat"): the Chat's box is labit's, one line with the
  words and an arrow inside it (grey while empty, FG once there are words; not the accent), "/" picks where it's pinned
  (no pin button), no help text; Claude's working, waiting and stopped are its own message with Stop; messages take
  their author's track color lightened (`theme::track_light`), a message on a track has that track's color down its
  edge; no Show Steps or ··· menu on Claude's messages, plainer change words ("Added the Pad track, set Bass to −3 dB");
  Ask Agent is Cmd+Shift+K in every key set; the plug-in chat card has the side strip. Queue recs 1-3: asks on the same
  track (or the whole project) wait in the Chat (`AgentState::queue`), others run side by side; Claude gets the Agent
  tool for one worker per track; parts are written whole in one command. The browser's words are 11.
- Chat input (Leo 2026-12-10, "do them" on issues #825 and #826; #827 dropped): the Chat's box grows with its words from 1 to 6 lines
  (`TextField::multi`, every other field stays one line), then scrolls inside with the kit scroll bar on the right as on
  a Mac, down the arrow's column above the arrow (Leo 2026-12-10, "825 why scrol on left?": not beside the arrow); Return sends, Shift+Return breaks the line. Every kit TextField's right-click is our own menu (`kit::menu`):
  Cut, Copy, Paste, Delete, Select All, greyed with no selection or no clipboard text. Not built (#827, Leo 2026-12-10,
  "edit doesnt make sense", "just make text selectable and copy with shortcuts", "no need" to the arrow as Stop): no
  edit-and-resend, no right-click menu on Chat messages (their words select and copy with Cmd+C) and the arrow is always
  Send (Stop stays on Claude's working message).
- Pictures in the Chat (Leo 2026-12-11, "1,2" on the screenshots answer; 3 a Screenshot of Togeda button not taken): a
  screenshot pasted (Cmd+V) or picture files dropped on the Chat's box wait there as thumbnails and go with the message,
  kept in the project's folder `Chat Images/` (key `images` on a comment or reply, bare names only; project/chat_images.rs;
  PNG, JPEG, GIF, WebP, 8 a message, 25 MB each); a message shows them, a click opens one. The ask hands them to the agent:
  Claude Code reads them (paths in its task), Codex gets `--image` on a new session, OpenCode `--file`, Cursor's agent the
  paths only (its headless mode takes no pictures). Not built: agents sending pictures back (4).
- Agents' line breaks (Leo 2026-12-10, issue #836): an agent's `togeda reply`/`comment` words with no real line break
  get the escapes a shell's double quotes leave unescaped (`\n`, `\r\n`, `\t`, `\"`, `\\`; any other backslash stays),
  when written and when read, so replies stored before show right too (`project::comments::unescape_agent`); a person's
  words are never touched. Ask Agent's prompt says to write a break as `\n` on one command line.
- Floating buttons are solid (Leo 2026-12-10, issue #830): a control over a scrolled list (the Chat's Jump to Latest)
  is `Push::floating()`, the button's solid twin with the pop shadow, never the soft fill (design-system rule 3).
- Consolidate on MIDI (Leo 2026-12-10, issue #839): as Live's Cmd+J, a MIDI track's clips in the selection join into one
  MIDI clip (notes in place, loops written out, CC lanes kept, gaps empty, the first clip's name and color, one Undo
  step; `Editor::join_midi`); mixed selections do each track's kind. Audio-only clip verbs (`canrun::AUDIO_ONLY`) grey
  with only MIDI clips picked and their key says why (`canrun::why_not`).
- The Chat panel's width (Leo 2026-12-10, "do them" on issue #828): its left edge drags it wider, from today's 280 up to
  half the window (`Split::Side`, `splitter::clamp_side`), lit in the accent while held, double-click back; the width is
  never kept: each project opens at 280.
- Agents read on demand (Leo 2026-12-05, "agent read only when user activate any agent features first not before"): the
  window walks the history for agents' runs only once the person uses an agent feature (Ask Agent, the Chat, Review,
  Revert Last Agent Edit) or an agent's run comes in (`AgentState::on`, `Doc::agents_on`); before that the Claude marks,
  what is held and the menus read nothing, and Revert Last Agent Edit and Review stay enabled.
- Chat and pins (Leo 2026-11-30, "do recs" 1-5 on the chat page, "whole project should be like chat in labit"): the
  Comments panel's tabs are Chat · Notes (Leo 2026-11-30, "merge chat and pins": no Pins tab). Chat (`collab.chat()`,
  ui/Collab.tsx ChatList) is every comment and ask, pins included, oldest at the top, a box at the foot (Send, Ask
  Agent, a pin button for New Comment…; a pin being placed takes the foot). Answers as in labit (Leo
  2026-11-30, "answer similar behaviour as in labit"): every message and reply on its own in time order (ChatMsg;
  yours right, others left with their name), an answer quoting what it answers (click goes there), ✓ on yours once
  answered, a New line over the first unread; while the agent's answer is the newest (under 20 min) the box's Ask Agent
  is "Answer Claude" and replies in that thread (`chatAnswering`). The Chat is a chat with agents (Leo 2026-12-07, "its
  only with agents chat"): where an agent can be asked the box has no Send, only Ask Agent (or Answer Claude), and
  Return asks it (`enter_does` in panels/side.rs); Send shows only where no agent can be asked. An ask's edits follow its newest message as a list
  (EditGroup: Listen, Before/After, Revert All, Keep All), and a terminal agent's runs under 20 min apart are one
  message too. A comment on a track, clip or bars is
  a pin: the author's dot at its start on the track, its card opening in place (`openPin`, `#pin-card`; no track: on
  the ruler); an agent edit is a pin only where it changed notes or clips, and its chat entry links there. A pin's
  messages in the Chat say where it is (`placeOf`) and a click opens its card; replies are written in the card. The
  Chat keeps resolved ones (marked Resolved) and has Cmd+F Find (jump between matches, nothing hidden; Leo 2026-12-18,
  #912 option 1) but no From filter (Leo 2026-11-30, "filtrer for people"); exports take the open comments; Next/Previous
  Comment open pins' cards in timeline order.
  Chat per track (Leo 2026-12-02, recs 1, 3, 4, 6, 7, 8, 9 on the agent chat page): the one Chat narrows to a track or
  the picture (an "Only Drums ×" line, this person's view, nothing stored apart; `chat::chat_key`), from a chat button
  with a count on every track header and the picture's (blue number when one is new) or Show Chat for … in the header
  menu; narrowed, a message goes on that track and Ask Agent reads "Ask Claude about Drums"; the Chat opens from
  "Chat · N new" in the info bar, the toolbar has no Comments icon (Show Comments keeps its key).
- Buttons that open something close it on the next press (Leo 2026-12-03, "plugin window one clic open second should
  close, same with chat, also chat should be in input"): a click on a header insert or a card's Plug-in Window opens the
  plug-in's window and the next closes it (Pro Tools; the app's `editor` message with `close`), the info bar's Chat and a
  header's chat button toggle the Chat, and the Chat opens with its box taking the keyboard. Panels show on the click's
  next frame: nothing a redraw reads may re-read the project or the comments doc (`Doc::threads_kept`; the Chat draws its
  newest 80 messages); time a press with `shots … timed:<step>` on `shots --make-bench DIR N`.
- User devices (Leo 2026-12-03, "ok start it" on issue #631, option 1 of page XzMTf5dCbMuSpFq9feQuta): Max for Live style
  effects a person describes and an agent writes as a `.togeda-device` file (TOML: knobs, Togeda's own blocks, one-sample
  exprs; crates/device reads, checks and compiles it), played by the built-in format `Togeda` (plug-in id `Togeda:Device`,
  native/plugin_host/DeviceHost.cpp: a stack VM, no JIT, nothing that locks, allocates, opens files or loops, output held
  at +12 dBFS). Its program is the slot's settings, so it lives in the project; My Devices is ~/Music/Togeda/Devices.
  `togeda device`. Stages: effects now, then instruments, then MIDI devices. Not Faust (LGPL), Cmajor (GPL), Wasm or JSFX.
  Next (Leo 2026-12-03, "do 2,3,4,5", "1-4", "lets stay on what users can do and build tools for this not new devices",
  "correct"): Togeda ships no devices of its own; each step is an ability of the format plus its tools (check, test,
  blocks, the card): instruments (`kind = "instrument"`, voices reading note/freq/velocity/gate, `osc`), MIDI devices,
  sidechain, a device moving another knob (modulation), samples, richer cards. The card shows the version and who made
  it, Change with Claude, and Save to My Devices (never over a newer version).
  Built since (Leo 2026-12-03, "do recs" twice on the Max blocks page): `[mods]` move other plug-ins' knobs (`device map`,
  every 128 samples) and `kind = "modulator"` devices hear the track's notes; `[samples]` (WAVs beside the file, kept in
  the slot's settings, a plug-in part past MAX_FX_STATE) and `[tables]`; shaping, `record`, `history`, `counter`, MPE
  `pressure`/`slide`/`voice`; `[display]` meters, scopes and XY pads; sidechain: one source per chain, slot key `sc`
  (`set_fx_side`, snapshot op 14, blocks of 4 channels, prints too). Devices always run in the app's process (RemoteHost
  `inProcess`), never in a helper.
  Onboarding (Leo 2026-12-03, "do recs" = 1 and 2 on the device onboarding page): the browser's Kind has Devices (always,
  at 0 too; My Devices, format Togeda) with New Device… on top and one sentence when none are kept; New Device… (double-click
  or a drag onto a track) puts a blank card at the end of the chain, on screen only (devices_blank.rs): Build posts the
  words in the Chat on the track and asks Claude; it goes when a device comes onto the track. No first-run card or tour. The card is a chat (Leo 2026-12-03, "make chat window in plugins more chat"): Claude asks first, your words and
  its answers as messages, a box with Send at the foot; later messages reply in the same thread.
  Change with Claude (Leo 2026-12-03, "chat for changing existing plugin?", option 1, devices only): the device card's
  button opens the same chat right after that device (your words on the device in the Chat), open after each version
  until × or Esc; other plug-ins keep Ask Agent… in their menu.
- Look inside a device (Leo 2026-12-08, "do recs" = 1-4 on the look-inside page THACx4guUhJmA9aGuzR8f8, after Bitwig's
  Grid; not 5 hand edits, not 6 a patching editor): a device's Show Plug-In Window opens its Inside window
  (panels/devices_inside.rs, model `togeda_device::inside`): blocks in running order as columns, cords (feedback dashed),
  inputs as math in words, knobs on the left lighting their readers, read-only. While open the engine taps it (`inside`
  message, levels' `k`, DeviceHost `takeTaps`): cords thicken with level, the picked block's inputs and output as scopes.
  Listen Here and Bypass Block are this person's, on the playing slot only (prints never hear them; not on control
  blocks); Ask Claude about a block is Change with Claude with the block named.
  Controls (Leo 2026-12-08, "looks minimalistic can u add controls and bells and whistles", "do recs" 1-4; not 5 cord
  levels, 6 scope tools, 7 zoom): the knob column turns the device as the card does (same drag, one Undo step), each
  input shows its value now while playing (taps' per-block values), LFO/follower/env/delay/saturate/filter/mix blocks
  draw a picture (devices_inside_pics.rs), and the picked block's foot has Listen Here, Bypass Block, Ask Claude.
- Plug-in card system (Leo 2026-12-03, "do recs and look presets" on the lab page "Plug-in card system"): CF/CD/CE/AA/AD/AE.
  A card's body is a look on a unit grid (a knob cell, 56 pt; 3 units tall, 1-6 wide, ¼-unit snap) with kit controls only;
  layers: this person's try, Mine (~/Music/Togeda/Looks/<plug-in key>.toml), Device (`[look]`), Auto;
  Configure's knobs are the pins. editor_core::look, togeda_device::look, panels/devices_looks.rs, `togeda look`.
  No Look line and no ‹ › look stepping (Leo 2026-12-03, "look can be hidden into context menu", "or in footer
  look:mine", "no need look navigator"): the foot's "Look: …" is a button that opens the Look menu (Auto, Mine
  with a check, then Edit Look, Ask Agent for a Look…, Save Look…),
  also Look › in the card's ··· and right-click menus; Save Look's name field sits in the foot.
  Looks have no other people (Leo 2026-12-03, "drop [Shared With Me]", "no collaborators we are now only sharing for
  listening"): no Shared With Me, no `by` author (old files' `by` is read and dropped). No Use Look in Project
  either (Leo 2026-12-03, "use look in project remove it"): a project keeps no looks; an old slot's `lookFile` is
  ignored and dropped by its next Configure write.
- Plug-in card blocks (Leo 2026-12-04, "ok build it" on the card variants pages, stage 1): Auto lays a card out as
  blocks (look kind `block`: a titled box, its own switch optional) of rows (kind `row`: name left, value on the right
  edge, a small knob, switch or steps mark first), stacked in two-unit columns, the last block of a column reaching the
  card's foot (Auto fills the card's room, `look::auto_h`; look files stay 3 units); a picture is its own three-unit
  block in the track's color on black (C9), readouts top-left, its knobs as rows under it; knobs grey until held. Three steps: card fill-2-twice, block
  fill-2-solid, wells page. Values white 10 px, blue only while held. Values drag as Live's (Shift fine, Option-click
  default, arrows step; double-click types, once the host's text-to-value is in); no scroll-wheel changes. Components (pick 3): a knob row fills to its value (Level field, from the middle for pan or a range across
  zero, `look::zero_of`), 3-4 short choices are segments (`segments_of`), a group's mode is the block head's corner menu,
  a group of switches is buttons two to a line; read-only outputs as meters wait for the host's read-only flag. The preset sits in the title bar under the name (the sound
  line opens only while surfing; a narrow card's title is one line, its sound and Swap… in ··· and right-click, Leo
  2026-12-04 "on small sizes can put it in context"); pages whose names fit are tabs (`tab_names`). Inks: a value a lane plays or a macro or
  device turns is in the track's color (`ink_of`). A/B in a wide card's head (narrow: ··· Compare), parameters only,
  kept for the session (`ab_press`); a device's version is one row with Sidechain and Map, Change with Claude… at the foot. Next stages: typing a value (needs the host's
  text-to-value), instruments/MIDI/modulator displays.
- Plug-in meters stand in the chain between the cards, not inside them (Leo 2026-12-04, "meters should be before and
  after plugin not inside"): one bar before the first plug-in (its input), one between two (the second's input = the
  first's output), one after the last (its output); none before an instrument or around a kit or MIDI device
  (`chain_meter`, `metered`). Since Leo 2026-12-07 ("width similar for + and between plugins and meters (show meters
  maybe as well"): a gap between cards is one "+" column wide (`chain::GAP_W`), the "+" on top and the meter under it,
  shown as an empty well while stopped; Track View is one panel with no page in it ("without white holes"); the
  cards read as one rack ("still not feels cohesive"): a gap is the cards' grey with their head band running through it,
  the "+" in the band, the meter under it as the seam (`chain::gap_col`). Then Bitwig's chain (Leo 2026-12-07, "maybe
  plguins like this?", "ok lets try"): the "+" in the middle of the gap, the meter on its foot (`chain::METER_H` of the
  height, kept empty with no meter so every "+" sits level); a rack's inside is a chain of its own, its gaps' "+" adding
  into the rack (`gap_in`, `Pick::Insert(i, Some(rack))`, `Edit::set_fx_rack`).
- A card's head is Bitwig's side strip (Leo 2026-12-07): `card::side_strip` down the card's left: switch, fold arrow,
  Show/Hide Plug-In Window, the MIDI dot, the name bottom to top (`fit_line`: whole while the strip's height holds it,
  "…" past that), then Look, Search and ···; Swap and A|B are in ··· always. Every strip
  one width, no "approx." mark (Leo 2026-12-07, "same width pls, what is approx. idk delete it"). The body has
  the card's full height. A rack keeps its one-row head (macros, devices, preset need its width).
- A card's head gives the name its room first (Leo 2026-12-04, "Ech…" and "No pre…" on 3-unit cards): the name and the
  preset line under it are measured, "Off" always shows, and Swap, then Search, then A|B, then "approx." go to the ···
  menu when they would cut either; only a head with nothing left to move ends its preset in "…". Replaced by the side
  strip (2026-12-07, above): `head_extras` is gone.
- Notes in, sound out (Leo 2026-12-04, pick 13 on the card variants): an instrument card's head shows a dot (in its side strip since
  2026-12-07, no "MIDI" word) in the track's color while a note sounds (FG_3 when quiet), its edge meter is the output bar only, and a keyboard strip
  at the body's foot lights the held notes in the track's color (`strip_keys`, C2..C5 widened by octaves; notes from
  `kitpads::lit_pads` while playing, `held_for_picture` in lab shots).
- Big synths (Leo 2026-12-04, pick 14 on the card variants): an Auto instrument past 16 parameters (`SYNTH_MIN`) with
  three or more groups has a page per group (`look::synth_tabs`), Macros first, five tabs then More (the Pages list);
  a tab named Macros, Filter, Amp/Env or Osc brings a display three units wide (`synth_word`, drawn in
  `devices_synth.rs`: held notes over a keyboard, the low-pass curve, the envelope, the wave) and its foot keeps no
  keyboard strip. An instrument never gets an effect's picture (a "Reverb" knob made Omnisphere a reverb). Groups are
  the device's or name prefixes; the host doesn't pass VST3 units, AU groups or CLAP modules yet.
- Small instruments (Leo 2026-12-04, pick 15 on the card variants): an Auto device of kind instrument with up to six
  knobs is four cells (`look::small_inst`): its first osc block's wave 2 units square (`wave_named`), its knobs two
  columns beside, its voices as a number, a glide/portamento knob as a drag number (`field_el` narrow: name above),
  and the keyboard strip; device files have no glide of their own yet, so it's a param the device names.
- MIDI devices (Leo 2026-12-04, pick 16 on the card variants): an Auto device of kind midi is its notes beside one
  column of its knobs (`look::midi_card`): a `[seq]` is a note grid (`Device::seq_steps` evaluates its exprs with the
  tables, `chance` over 16 rand values) with lane tabs Notes, Velocity, Chance, Length (`seq_lane`), beats lined and
  the playing step a lighter column (FILL_2, never blue); an `[arp]` shows its order as a read-only segment and the
  held notes over a keyboard; rules only, the keys. Its edge is eight dots, one lit per note sounding, no meters; a
  MIDI device of no knobs still draws. Changing the arp order needs Change with Claude (it's in the file, not a knob).
- Notes → sound (Leo 2026-12-04, pick 17 on the card variants): on a MIDI track a 22 pt "notes → sound" column stands
  before the first card after the leading MIDI devices (`notes_mark_at`, `notes_mark`; none in Review, none without a
  MIDI device or with nothing after them). The order itself is the project's: `settle_note_fx` keeps note-fx slots
  first after every add, move or drop, so a MIDI device dropped after the instrument snaps back ahead of it.
- Modulators (Leo 2026-12-04, pick 18 on the card variants): an Auto device of kind modulator, or any with `[mods]`
  (the Ducking Delay), is its motion beside its knobs (`midi_card` "motion"): the block its first output reads draws it
  (an lfo its wave, a follower a duck, `motion_at`), then a read-only line per map "→ Little Keys · Cutoff" (Map and
  depth stay in the version line's row). The knob moved gets the track-color ring (`knob::paint_ring`) beside its inked
  value. Third-party plug-ins' modulators aren't known to the host, so this covers devices only.
- Kits (Leo 2026-12-04, pick 19 on the card variants): the kit card's pads stay 4 x 4 with the picked pad's strip
  beside; now the hit pad is the track's color (words PAGE on it), a muted pad's name FG_3, the page line is tabs
  (`kit::page_starts`: pages of 16 from the view, those holding pads, five nearest) between ‹ and ›, and the strip has
  Listen (`kit_listen`: a MidiNote on, off 300 ms later, to the engine only, nothing written).
- Card views (Leo 2026-12-04, pick 7 on the card variants): a view column on the chain's left edge, Graphic (the default, Leo 2026-12-04 "more graphic on default not detailed", pins on the Graphic cards page: a plug-in's Auto card is its picture over its ranking's top five as rows and a search, `look::graphic`; no picture: its top four as big knobs; an instrument's picture by its controls, `inst_word`; devices made with Claude and kits keep their own cards; prefs code stays "regular"), Detailed (the full Auto blocks), Compact (Auto
  cards one column, the ranking's first five, the rest in ··· Search Parameters…), Mix (level controls and meters), Review
  (only plug-ins and values Claude's newest ask changed, "N more Claude didn't change" at the end; on a track it left alone Review is disabled and the chain draws as Graphic,
  the pick kept: Leo 2026-12-04, "review on not mine plugins"); this person's, prefs
  `cardView`. Design and Play views not built.
- Claude's marks (Leo 2026-12-04, pick 5): a value Claude's newest ask set has a white corner (a shape, never a color);
  where it was before that ask or this surf is two 3 x 1 px ticks along a row's top and bottom edges (a click goes back),
  a tick outside a knob's ring.
- Ranked list (Leo 2026-12-04, pick 8): each Auto card orders its controls pins, changed by Claude or a surf, played by
  a lane, used most, then the plug-in's order (`look::ranked`, `Signals`); a paged card's first page is Top (`WIDE_TOP`
  18), narrow shows `NARROW_TOP` 5. Use is learned only on Auto cards, per Mac (prefs `cardUse`), ranked when a chain
  opens and frozen while it's open; Forget What I Use in ··· resets a plug-in.
- Big knobs (Leo 2026-12-04, "Big knobs (Live)" on the card variants): in Auto, a plug-in of up to six knobs and nothing
  else (no pages, no search) is Live's small device, no blocks: up to three as large 2 x 2 knobs side by side, four to six
  as knob cells in two rows, three across (`look::big_knobs`, `BIG_KNOBS`), values white under them, inks as on rows, Claude's
  white corner on the cell and its was a tick outside the ring (`knob::paint_was`).
- Fit on open (Leo 2026-12-04, pick 9 on the card variants): when a chain opens (another track) and runs past the panel in
  Graphic or Detailed, Auto cards go narrow (Compact's top five, one column) from the far end until it fits (`look::fit_from_end`):
  never a selected card or a look the person made (Mine, a device's); it happens once, drawn unseen and measured first,
  then the chain scrolls as before. No card edge to drag yet (option 1 wasn't picked).
- Plug-in automation (Leo 2026-11-28, "1"): any plug-in parameter has a
  lane (target `fx:<slot>:<param>`, 0..1), opened from the lane's
  right-click Show Plug-in Lane, played by the plug-in host every 128
  samples live and in every print (docs/dev/agents.md); Touch and Latch
  record them (a parameter with a lane; the lane lets go while held, Leo
  "do recs"). `togeda auto` writes them; `fx add`/`show` read parameter
  names from the headless plug-in host.
- Plug-ins that didn't load (Leo 2026-12-03, SSL "Fatal Error" stacks from agents' test runs): kept for the computer
  in `load-failed.json` beside the shared scans (both in the real home, whatever HOME says); headless hosts,
  `togeda-play` and tests never open one again, the app tries once for all its slots, a working load or Rescan clears
  it; a card that didn't load has Reload. Agents' and CLI tests' runs use `TOGEDA_PLUGIN_FORMATS=test`.
- iLok pop-ups (Leo 2026-11-28): plug-in scans are shared by every Togeda on
  the computer (`plugin_host/Scan.cpp` shared cache, docs/dev/bridge.md), so agents,
  the headless host and tests never open a plug-in the app already read;
  `daw-bridge-headless` defaults to the test plug-ins; helpers end with their
  bridge. Agents and tests keep to existing plug-ins, no extra tools.
- Export from the window (Leo 2026-11-28, "export there seems long", "its not what in togeda"): a
  routing level's chains print side by side, 4 at a time, loading one after another (`daw_export_levels`, prints.ts; outboard
  gear alone); each print takes the plug-in's settings from the playing chain (kept parameter values
  left out), and a window's settings read also brings the slot's kept `p:` values to what the plug-in
  reports (model.ts `syncParams`, lanes excepted), so a patch loaded in a plug-in's own window prints,
  bounces and reopens as heard. The M4A copy writes its own AudioSpecificConfig (WebKit's encoder hands
  an esds) and an edit list for the encoder's priming (measured once, 2112 on Apple);
- Muted out of stems (Leo 2026-12-03, "work with muted or turned off like others", "muted/off groups" too): a muted or Inactive track, and every track inside a muted or Inactive group (or playing into a muted track), gets no stem and no print (`export::stem_skip`, `export_print_tracks`, `project::silence`; a track there with sends still prints for the returns); the other stems keep their numbers. Commit Track still prints a muted track.
- Exports made in the app (Leo 2026-11-30, "can export be native", then "do 1 and 3"): in the Togeda window
  a mix and stems render in the app's process (the page's snapshot and passes, prints tapped, the engine's export
  code, same samples) straight into the project's Bounced Files with Show in Finder (#905: the save panel asks where
  first, starting in Bounced Files with the export's name, the project's to start with; the app still writes into
  Bounced Files and a kept export moves to the pick, `export::place_done`, the editor writing Session info.txt there),
  and To Share is made with
  AVFoundation on a Mac when the original is in the folder's Picture (docs/dev/bridge.md); outboard gear, audio
  not in the folder yet and browsers keep the page's path.
  More in the app (Leo 2026-11-30, "recs" 4-7): Commit Track, Consolidate and Render with Plug-in render in the app
  into Audio Files (same samples); what the window still makes (AAF, DAWproject, M4A, gear prints) saves straight
  into Bounced Files, no download; a video picked in the app's panel is remembered, so To Share works for it
  anywhere; the app reads the picture with AVFoundation (cut marks, Conform's fingerprints, guide audio:
  services/PictureRead.h), the page's worker only when it can't.
  More in the app (Leo 2026-11-30, "11,12,13,14,15,16, 8 and 9?"; 8, warp renders in Browser mode, skipped): in the
  window plug-in prints are kept on disk in the Mac's cache folder (newest 4 GB; lean folders 2026-12-03) by their chain's key and
  input; Measure Loudness measures in the app and writes no file; Auto-Warp's beats, hits and Strip Silence's levels
  are found in the app; Save to Computer copies into Bounced Files and shows it in the Finder; an AAF's linked media
  is read from disk; M4A/AAC/ALAC/CAF imports are turned into FLAC with Apple's decoders; voice notes are recorded by
  the app (AVAudioRecorder, no echo cancellation). docs/dev/bridge.md "More in the app".
  More in the app 3 (Leo 2026-11-30, "17,18,19,21,22"; 20 Freesound and Video from Link not taken): files the
  window was handed go into Audio Files from disk (`songAdopt`), the app writes the .togeda from parts
  (`songAssemble`, base/Zip.h), the Mac's microphone records and calibrates in Native (`nativeMic`, a beep out of
  the speakers), Share Copy is made with AVFoundation (`pictureRead` copy); Main's meters were already Native's.
  Commit and Render speed (Leo 2026-11-30, "do recs" 1, 3, 5, 6, 7; not 2 binary read-back, 4 background commit):
  the page uses an app-made file at once (peaks sent, played from Audio Files, its own copy read behind), prints
  decode only the files and stretch they play, Commit Track takes several selected tracks (4 at a time, one Undo
  step), Render with Plug-in keeps its chain loaded 60 s (docs/dev/bridge.md).
- No WebAssembly in the window (Leo 2026-11-30, "so can all be native instead and remove webassembly?", "1,2"): the Mac
  window does every Wasm job in the app and loads no engine or media Wasm (services/MediaStore.h, a second WebSocket;
  page `appOnly`, web/src/media/app.ts; docs/dev/bridge.md "The window's media"); if Native can't start the window
  says why, no fallback. Step 2 is done (Leo 2026-11-30, "delete it dont care now about windows"): the engine and media Wasm are
  removed everywhere (the engine builds natively only, no emsdk, no `web/public/engine`, `pnpm dev` is plain `vite`);
  browsers are listen-and-comment only and the e2e tests go through the window path with daw-bridge-headless. Windows
  keeps no engine until it gets a native window.
  loro-crdt stays Wasm in the pages (the data layer; CanvasKit went with the web editor; a native Loro would make every editor read
  a round trip: Leo kept it, 2026-11-30). GPUI spike (spike/gpui, "lets try"): a native editor is only measured, not
  decided.
- The Mac shell (Leo 2026-12-01, "rewrite", "do recs" 1-7, "do it" on 9, "use apple macos app gudelines"): one
  process, the GPUI editor with the C++ engine in it (native/capi, crates/engine) and a thin Swift shell
  (crates/macshell: Quit question, Open Recent, Dock menu, links, Sparkle); crates/app/macos/bundle.sh builds
  Togeda.app (`--dev`: Togeda Dev beside the installed one, signed with the Mac's own identity so macOS keeps its
  answers). The shell follows Apple's HIG, the editor's drawing the design system. The toolbar is the title bar
  (window buttons inside it). Plug-in windows float above the editor, hide behind other apps and hand Togeda's keys
  back (app/native.rs PLUGIN_KEYS). GPUI needs gpui_platform's `font-kit` feature on a Mac, else no text draws. A Mac
  output with inputs (an interface) makes macOS ask for the microphone once: expected.
- Audio and MIDI menus (Leo 2026-12-02, "midi and audio menu do same style"): the info bar's Audio and MIDI icons open
  menus in one frame at the same spot (panels/audio.rs `pop`, `tab_row`): Audio has Output, Input and Plug-ins tabs (the
  last one comes back), MIDI has Controllers and a Map Mode button (its Map tab went). MIDI Map Mode is Live's (Leo
  2026-12-02, MP6 on the lab, "i like this one"): Cmd+M (Option+M too; Minimize lost Cmd+M) or Esc, mappable controls
  tinted (transport, track number/S/volume/pan, Main's volume, running plug-in knobs), a click picks one, a mapping
  written on its control ("1/CC 21"), the Mapping Browser in the browser's place (Path, Name, Ch, Control, Min, Max;
  Delete, Min/Max typed); Session View ends it; no floating MIDI Map panel. Recs 1-3 ("recs"): Output Device picked in Togeda (System Output follows System Settings;
  a Core Audio UID kept per Mac, prefs `outputDevice`, NativeOut::setDevice on the HAL unit, the system's output while
  it's gone), an activity dot per controller, no MIDI tab in Settings.
- Every menu but the menu bar is ours, drawn by the kit in every build (Leo 2026-12-05, "make right clicks menu ours
  too"; right-click menus were the Mac's NSMenus from 2026-12-01): items built as `kit::menu::MenuItem`, the owner
  keeps where it opened in a field and draws `kit::menu::Menu` on render. Every menu but a submenu takes the keyboard
  when it opens (arrows, Return, Esc, Tab, typed letters; key context `DropMenu`) and gives it back when it closes;
  a submenu opens under the pointer. No `kit::menu::pop`, `NativePopup` or Swift Popup any more (a test fails them).
  Colors in those menus (Leo 2026-12-01, "put track colors compact inside first menu just colors no names"): Clip,
  Track and Section Color are one row of color squares in the menu itself, no submenu and no names (`MenuItem::colors`).
  Drop-downs (kit Select: Snap, Nudge, Export's pickers and the rest) are the kit's own drawn menu, not NSMenus (Leo
  2026-12-04, option 1): under the button, never over it (Leo 2026-12-07: where the room below is short its rows
  scroll; it opens above only when above has more room), at least its width, a check on the pick, the arrows, Return, Esc and typed
  letters (key context `DropMenu`), the same in every build. The plug-in picker and a card's sound list
  stay drawn panels (search field, arrows audition). A menu's Add Comment… / Ask Agent… opens the Chat even when closed.
- Menu bar trim (Leo 2026-12-02, "do recs" 1-8 on the menu bar trim page 2YVqaGEetErfNuNuNdGuut): keys that move,
  select or zoom keep their keys and Keyboard Shortcuts line but have no menu bar line (`commands::OFF_BAR`, as Logic
  and Pro Tools), and neither do items whose home is the Share sheet, Projects list, Chat menu, picture window menu or
  track header menu; File › Import ▸ (Alternatives ▸ removed 2026-12-07), Clip's Separate Clip ▸, Slice to MIDI Track ▸, Alias ▸ and
  Spot ▸ (items named without the submenu's words, `sub_label`); Mono, Bypass All Plug-ins and Reopen with Plug-ins Off
  in Audio; Find Missing Audio… only while audio is missing (`MenuState::hidden`). Not taken: one Show Chat (9), no
  Clip menu (10), a Navigate menu (11), hiding what can't run (12). A new command with only a moving/selecting key
  goes in OFF_BAR.
- Qt ideas for the native editor (Leo 2026-12-01, "do recs" on the Qt page = 1-6, then "check 8 and 9 too"): an edit's
  save and engine snapshot run off the window's thread, newest only (`Timeline::run_behind`, `EditDoc::save_job`;
  2, the incremental read, is `ReadCache`); one clip selection shared through the Doc; the browser, Chat and device
  chain are cached views; keys and menus come from one table (crates/app/src/commands.rs, Split on Cmd+E and B as
  the guide says, not S); kit controls carry VoiceOver roles; view tests click real views with no screen
  (src/view_tests.rs). Kept waveform drawings (9) only if frames measure over budget on the Mac. Checked and not
  needed, don't raise again: a spatial index, virtualized lists, undo merge, an animation framework, a render thread.
- Section notes for agents (Leo 2026-12-02, "maybe instead of plan put @descriptions for agents", then "do recs" 1-6):
  no Plan row. What the person types after "@" in a section's name ("Verse @dark, sparse") is its note for agents
  (marker key `about`; the name stays "Verse"), shown in full in a band under the ruler and in the Sections list, edited
  there or with Edit Togeda Note… (the band and menu call them Togeda Notes, Leo 2026-12-02); Lock from Claude is in the section's menu (marker `noAgent`, `locks::song_locks`).
  `togeda plan`, `section list`, the briefs and every Ask Agent run read the notes; agents write notes only when asked.
  An older project's vibe words, marks and bar locks fold into notes, comments and section locks on open
  (`Editor::fold_plan`). Tension, phrase lines, marks and Ask Claude about Bars are gone: don't re-add.
- Version control for Mac projects (Leo 2026-11-30, "do recs" 1-6 on the version control page, after 44 look-alike
  folders in ~/Music/Togeda): one project, one folder. A variant is an **alternative** (Logic's word) inside it
  (`<Main>/Alternatives/<name>/`, its sounds in the Main's Audio Files; local project `altOf`; arrange/alternatives.ts):
  the toolbar's name menu and File › Alternatives switch at the same spot (playhead, view, loop, playing), New
  Alternative…, Use as Main (a "Main before …" version first), Bring Tracks to Main…, Rename, Delete; Projects folds
  them under the Main; alternatives stay on the Mac (Use as Main to share). Versions of a Mac project
  are kept in its .togeda (`versions.json`, arrange/localVersions.ts: marks in the song's history, merged by id),
  with Preview and Restore offline. Combine into One Project… in Projects and `togeda fold` fold copies in (sounds
  once, the rest to the Trash). `togeda alt`, `version`, `versions`, `--alt`; `new` refuses look-alike names
  (`--force`); the skill tells agents never to copy a project. The app no longer makes "<name> 2" folders for a
  project it already keeps, and an empty window opens the newest project in the folder instead of a new Demo Song.
- Alternatives are groups (Leo 2026-12-07, "remove the 'alternative tracks' feature and use plain groups instead. The
  main version becomes one group, and each alternative becomes its own separate group"): no alternatives in the app or
  `togeda` (no File › Alternatives, Switch, Use as Main, Bring Tracks to Main, Rename/Delete Alternative, Projects' Alt
  rows, `togeda alt`, `--alt`: refused with a line saying so). An idea is a group, the one not heard Inactive. A project
  that still has `Alternatives/` gets them on open (app) or its first `togeda` command (`project::alt_groups::to_groups`):
  a version "Before alternatives became groups" first, the Main's tracks into a group "Main", each alternative's tracks
  (trackcopy: plug-in settings, returns, Session View clips) into a closed, Inactive group named after it ("drums · 126
  BPM" at another tempo; clashing track names get " (<alternative>)"), then the folder moves to Backups/Alternatives
  (kept, its backups on the Main's plug-in store); the info bar says so once. Combine into One Project and `togeda fold`
  make Inactive groups the same way. Not carried into the groups (kept in the old files): an alternative's comments, its
  Main-track plug-ins and returns' own plug-in differences. The lines above and below on alternatives describe before.
- Project safety (Leo 2026-12-02, recs 2, 3, 4, 5, 10 from the release-notes list): a damaged .togeda opens with what
  reads (`project::check`, editor_core/repair.rs), the original copied untouched to Backups as "<name> (damaged
  <date>).togeda" before the repaired file is written; a file of an older `format` is copied as "<name> (before format
  N).togeda" first; Backups' pruning never drops these (`is_kept_copy`). `running.json` in the app's data folder marks
  a launch until a clean quit (editor_core/crash.rs): after a crash or forced quit, a project with newer edits in its
  hidden copy of unsaved edits (`.<file>.unsaved`, below) offers Recover (Bring In) / Open Last Saved, and the project that was
  loading plug-ins or playing opens in safe mode for the session (File › Reopen with Plug-ins Off by hand). Anything
  that deletes from Audio Files goes through `project::inuse::unused_audio` (Main, alternatives, backups, whole history).
- Explicit save (Leo 2026-12-03, "do recs" Q1a): the Mac window saves like Logic and Pro Tools. The .togeda changes
  only on File › Save (Cmd+S) and explicit writes (Save Version, Put Online, Stop Sharing, Clean Up, Save as Template,
  the alternatives' actions; Bring In and Recover are unsaved edits); every edit goes into a hidden copy beside it,
  `.<file name>.unsaved` (`edit::unsaved_path`, written off the window's thread; crash recovery offers it). Edits since
  the last Save (`EditDoc::unsaved`: the docs' versions against the saved ones, plus versions/settings/id) show as the
  window's edited dot and "Edited" in the info bar, and Quit, Close Window, closing a tab and Restart ask Apple's
  Save / Don't Save / Cancel (Don't Save drops the copy). Agents read the window's unsaved edits from that copy
  (flush answers `unsaved <path>`, docs/dev/agents.md) and their edits come in unsaved; a tab with unsaved edits never
  sleeps; Backups copy the saved file; the engine starts from the window's doc, not the file.
- No auto versions (Leo 2026-12-03, "drop", replacing the lean auto-version plan Q2a): nothing makes a version by
  itself (no quiet-minutes version, none on Save); Versions lists named ones, "Before restoring …", "Main before …",
  "Before bringing in …" and review / Put Online ones. An older file's "auto" entries are dropped when read
  (`versions::drop_autos`, also the CLI's `merge_versions`) and gone from the file at the next Save. Backups (the
  Backups folder copies of the saved file) stay.
- Lean project folders (Leo 2026-12-03, "recs" 1-7 and 12 on the lean folders page): a project folder holds only
  what is the person's. Plug-in prints and render scratch live in the computer's cache folder (`project::cache`:
  ~/Library/Caches/Togeda, `TOGEDA_CACHE` first; prints shared by the app and `togeda`, newest 4 GB), never in the
  folder; the .togeda is Deflate-compressed; backups keep plug-in settings once in `<Main>/Backups/plugins`
  (`project::backup`, togeda.json `shared`, alternatives' backups use the Main's store), agents' copies the newest 5;
  `togeda import` keeps only the sounding part of a one-shot in a long silent WAV (`--whole` not) and never copies
  the same bytes twice; File › Clean Up Project… and `togeda clean` (`project::clean`) list old caches, unused audio,
  plug-in settings nothing in the history names (ticked) and bounces (unticked), the ticked ones to the Trash.
  Option 11 (Togeda-made audio as 24-bit FLAC) waits: renders over 0 dBFS would clip.
  Print less (Leo 2026-12-03, "recs" P1-P4): a chain with silent input, no notes and no automation isn't printed; a
  whole-project print is indexed by snapshot and slots (`<cache>/Prints/whole/`) so ranges are cut from it; print runs
  say on stderr what they printed; `--dry` on analyze, masking and spectrum; the skill says look before listening.
  A small player (Leo 2026-12-03, "s1, s2 and add chat there", "speak with agent in tracks, midi or fx"): `togeda-play`
  (crates/play, only in the npm Mac package with the engine library beside it: the app doesn't carry it, Leo 2026-12-03 "people with cli using togeda play, with app using app") plays a project live through the engine with no window, edits
  heard from the next bar; `togeda play`, and tui's Space uses it (bounce + afplay/aplay without it). tui: S solo, `l`
  listens to the agent's last edit, `[` `]` Before/After, `/` asks Claude about the track, notes or plug-in under the
  cursor. Not taken: a player window (S4), a player for listeners (S5).
- Click, Countoff, Punch, Low Latency (Leo 2026-12-02, "do recs" 1-4 on the deeper release-notes list): the native
  app's Click is synthesized in the engine (`daw/metronome.h`, Beep or Wood, no samples) on every beat of the tempo
  map, output only (never takes, exports or meters); Countoff counts 1/2/4 bars in silence before Record (`nativePlay`
  `count`, state says playing at `from` while counting); Punch In/Out (Cmd+Shift+P) is per person like the loop, set
  from the selected time, plays from a bar before and keeps only the range (`record::punch_passes`); Low Latency
  Monitoring (Logic's) turns off plug-ins over 5 ms on the armed track and Main while recording (`Chain::setLowLatency`,
  instruments stay). Click, Countoff and Low Latency are this Mac's settings (prefs `click`, Audio menu); keys Keypad 7
  and 8 (Pro Tools), K and Shift+K (Logic).
  File safety (Leo 2026-12-02, "do recs" 9-13 of the deeper list): a project locked, on a read-only disk or in an
  unwritable folder opens Read-only (`project::file::read_only`, EditDoc `read_only`: edits stay in memory, saves
  refused) with File › Save a Copy… into Music/Togeda; File › Find Missing Audio… and `togeda find-audio` match by
  bytes (`project::find_audio`); every WAV writer turns RF64 past 4 GB (`daw/wav.h`; dr_wav needs decode.cpp's Guard
  to read one); exports and commits carry an ACID chunk and iXML note only when the tempo holds over the range
  (editor_core export.rs `fixed_tempo`); the Mac stays awake while playing, recording or exporting (io/KeepAwake).
- Save As (Leo 2026-12-10, #835): File › Save As… (Cmd+Shift+S in every key set: Pro Tools, Live and Logic all publish
  it) opens the Mac's save panel at Music › Togeda › <name>; the project with unsaved edits is written under the picked
  folder's name with the whole folder (Audio Files, Bounced Files, Backups, Picture, anything else not hidden), as a new
  local project (new id, never linked online, like Open as New), and the tab switches to it at the same spot; the old
  project stays as last saved (its hidden copy of unsaved edits is dropped). Refused: its own folder, inside it, a
  folder holding it, a folder that isn't empty or a project (Replace trashes only those), too little room; works on
  read-only projects, whose messages now point to Save As (editor_core/save_as.rs). Save a Copy… stays.
  A Save that fails while closing (folder moved or deleted, can't write; #890) asks why with Save As… / Don't Save /
  Cancel (`save_as::CANT_SAVE_ANSWERS`, tabs.rs `ask_cant_save`): Save As… writes the edits to a new project
  (`save_as_closing`: the doc then has nothing unsaved) and the close or Quit goes on; Cancel keeps it open.
- Collect All and Save (Leo 2026-12-10, #834 "do like in live"): File › Collect All and Save (no key: Live, Pro Tools
  and Logic publish none) copies in what the project uses from outside its folder and saves; a sheet groups it by where
  it is (Elsewhere on this Mac, In other projects' folders) with a tick a group and sizes; nothing outside just saves and
  says so; read-only refused (Save As first). Outside means paths in plug-in settings (an AUSampler's zones become
  `togeda-audio:<sha256>`, other text settings the copy's path, non-text settings listed as left) and sounds or a
  picture missing from the folder found in other projects' folders; imports, video, cut lists, device samples and an
  .als set's samples already come in when added. `togeda collect [--dry]` the same (editor_core/collect.rs).
- Deeper options 15, 20, 23 (Leo 2026-12-02, "do recs"): safe mode brings plug-ins back a track at a time (Load Next on
  the bar and in the Audio menu: Main, returns, then tracks; a track's Load Plug-ins on This Track; chains.rs `safe_on`);
  the output pick is the Audio menu's Output Device (PR #597), and the microphone never opens a Bluetooth input on its own
  (native io/DevicePick.h); templates (editor_core/templates.rs, `Editor::make_template_from`): File › Save as Template… into
  ~/Music/Togeda/Templates with plug-ins and settings, no clips unless Include Audio, New from Template ▸ with Default for
  New Projects (pref `defaultTemplate`), a fresh history and id per project; `togeda new --from` the same.
- No Project Audio list (Leo 2026-12-02, "remove this section and its features", after double-click kept stacking
  clips): the Mac app's browser has no Project Audio section, Unused filter, double-click add, Load Demo Song or Export's
  Add the mix to Project Audio. The files stay in the project (Share's Choose Files… still lists the ones no clip plays).
  Then (Leo 2026-12-02, "remove tracks, recodings, places, show collections right away"): no Tracks, Recordings or
  Places sections (nor Settings' Places tab); the browser is Projects, Sections, My Library, Plug-ins, with the five
  Collections always open.
  Bitwig-style browser (Leo 2026-12-02, pins "like this" on option 1 and "go" on option 5 of the browser variants page):
  a source icon row on top (Projects, Sections, My Library, Plug-ins, then the five Collections as color squares), search
  under it, Kind/Vendor/Category/Format filters on the plug-in list (editor_core plugin_filters.rs), one line a result;
  a plug-in's › lists its sounds in the list (Library, Its Presets: preset files on disk, Mine), ‹ goes back, and a drag
  or double-click adds the plug-in with that sound (`AddPlugin.sound`, surf.rs `add_with_sound`).
- All of a plug-in's presets in the browser (Leo 2026-12-03, "show all plug-in presets in the browser"): Its Presets
  lists the plug-in's built-in ones first (AU factory presets, VST3 programs; "Built-in"), kept for the computer in
  builtin-presets.json beside the shared scans whenever something asks a plug-in for its presets, else read once from
  the plug-in opened on its own as a print copy; then its files, makers' own formats included
  (native plugin_host/VendorPresets.cpp, editor_core plugin_filters `vendor_files`, same names and folders): FabFilter
  .ffp (its floats written over in its settings' FFBS/FabF block), Valhalla .vpreset (parameters by name, 0..1), SSL
  preset XML (parameters by name, values found through the plug-in's text; the older Drumstrip kind 0..1 by JUCE's
  hashed ids), Eventide .tide (its JSON written into the plug-in's settings' JSON) and UADx preset JSON (the chunk's
  floats from byte 40, one per parameter in order; Leo 2026-12-03, "check em"). Not read: Soundtoys .toy, Softube
  .spt, Kontakt .nkp, Arturia's database, Melda (closed formats).
- Opus proxies only for shared projects (Leo 2026-10-29, solo server use
  option 4): uploads always get peaks; the proxy is made once a project with
  the file has another member or a share link on (reviews don't count),
  and until then everyone loads the original.

- Grid cuts refuse past 1,000 pieces (Leo 2026-12-04, "refuse"): Separate Clip and Slice to MIDI Track On Grid count
  first and change nothing past the limit, with a message (`cutting::MAX_PIECES`, At Transients and `togeda split`/`kit`
  too).
- Opening and editing on a real project (Leo 2026-12-05, "do recs" on the real-use profile: recs 1-4, 7-10): the
  project shows once the engine can play, tracks still loading say "Loading…" in their header; plug-ins load
  heard-first from the playhead, copies of one plug-in in up to 4 helpers side by side (`DAW_BRIDGE_PLUGIN_SPREAD`); a
  note held while its instrument loaded plays when it's up. A held tempo drag writes once at the let-go (shown and
  heard before, spliced into the engine past the playhead with no relocate); a held drag saves the hidden copy once at
  the let-go, and that copy is stored, not compressed (the saved file still is).

### Parked or dropped (don't raise again)

Capture/BPM-detect-when-stopped (dropped), asking the picture's owner to share it (Ask … to Share, Leo 2026-11-30: removed; Link Video… stays), Togeda's own pattern generators, rhythm algorithms, `arrange`
and `arrange --like` (removed 2026-11-28: the agent writes the parts), the Strum, Arpeggiate, Ornament and Connect note tools, A/B/C takes on replies, clip Alternatives and Agents Propose (removed 2026-11-29, same reason), Togeda's own MIDI instruments (parked; plug-in instruments and MIDI
tracks are back, see above), the timeline playhead layer, meters on the Clip FX card, Apple
track colors, the Mixer panel, edit summaries in History, FLAC for Clip FX
renders, renaming inserts (Leo 2026-10-29: inserts keep the plug-in's name),
an Electron app (2026-11-08: the Mac app is Togeda Bridge's own window),
GPU shader waveforms (parked 2026-10-29 after smooth zoom "works fast";
raise only if Leo reports zoom blur or lag), Sequence Clips, Align Starts to
Insert Line, showing a knob's automation lane when it moves, pushing later
automation points, fade-anchored trims, and Pro Tools' Scrub, audition with
pre-roll, zoom presets and named track heights (left out as rudimentary),
Loro rebuilt for size (Leo 2026-11-28, "keep og loro": stock loro-crdt in the app and the CLI; 4.2 → 3.0 MB was
not worth a slower open and a binary in the repo), likes on comments (Leo 2026-11-28, "remove likes feature": gone from the
panel, review pages and the .csv; the api's like route too, the db column and
the review reply's `likes` fields stay for pages from before; claimComments
still rewrites old offline `reactions` keys so the api takes them),
new comments in Togeda Bridge (banners, an inbox that works with the browser
closed, reply from a banner; Leo 2026-10-29 "no"),
the patch nudge and mix commands (`fx … nudge`, `fx … mix`, and a faster nudge by predicting knob effects or a warm patch; Leo 2026-11-29, "drop it": removed; `library fx-sounds` and the sound map stay), and from the QoL audit triage (Leo 2026-10-29, "do them if they improve QoL,
no clashes, no rudiments"): Samples/Feet+Frames/Timecode 2 scales, Current
Timecode Position, interleaved multichannel stems, 48.048 kHz pull-down,
Shuffle mode, Clip Groups, the Separation Grabber, Cut/Paste Time (built after all for issue #840, 2026-12-10),
auto-numbered split names, and pencil waveform repair.

## Hosting and deploy

- Web: Cloudflare Pages project `browser-daw-staging`, served at
  studio.togeda.app. Docs site: Pages project `togeda-site` at
  togeda.app (togeda.app/docs, togeda.app/privacy). App downloads and
  update feeds: Pages project `togeda-bridge` at bridge.togeda.app
  (togeda-bridge.pages.dev must keep serving for old installs).
- Services (api, media-jobs): Railway project `daw-staging` (the relay service went 2026-12-03).
  Database and auth: Supabase (EU). Audio: Cloudflare R2, reached only through
  the media edge Worker (`edge/media`); media-jobs has no R2 keys.
- **main deploys automatically** (deploy-staging.yml after CI). There is one
  environment; Leo tests on studio.togeda.app.
- Dashboard steps (Cloudflare, Railway, Supabase, GitHub settings and
  secrets) are Leo's: the repo has no credentials for them. Ask him and say
  exactly where to click.
- "Deploys have been paused temporarily" in Railway logs is a Railway-wide
  pause: wait, don't change code.
- The Togeda app: the Mac build is the native GPUI app (`crates/app/macos/bundle.sh`), universal, signed and
  notarized in the manual Bridge run, Sparkle auto-update (same bundle id and feed, so installed copies update in
  place); Windows unsigned for now (SmartScreen "Run anyway"), own updater. The app's
  plug-in server lets in only the window's own page (127.0.0.1:47801), the
  Vite dev server in local builds and `DAW_BRIDGE_ORIGINS` (the CLI, tests):
  no site's origin, so a new DAW domain needs no Bridge change (2026-11-30).
- Pages are not cross-origin isolated (Leo 2026-12-01, "recs" on the web removal page, step 2): no
  `Cross-Origin-Embedder-Policy` from Pages, the share-link Function or the dev server, since only the Wasm engine
  needed SharedArrayBuffer. COOP `same-origin` and CORP `same-origin` stay (the old app's AppServer is deleted).
- The old web-view Mac app is deleted (Leo 2026-12-01, "recs" on the web removal page, step 3): releases are the native app; `togeda-agent` and the app e2e tests went with it; the web build stopped writing `app-files.json` and `app-csp.txt` with the web editor (2026-12-02).
- Chrome needs Local Network Access ("Apps on device") granted for a page
  to reach Bridge on 127.0.0.1: since B3 only the local stack's dev users do.

## Engineering notes

- Stack: C++20 engine, native only (the Togeda app; tests and media-jobs; no Wasm build
  since 2026-11-30), the native GPUI editor; the web pages (listen, review,
  waitlist) are React + React Aria + Tailwind 4, Loro CRDT docs sent
  and polled over the api, Postgres schema `daw`, Zod 4 Mini only at trust
  boundaries (DAWproject/AAF import, Bridge messages, API replies, peer
  edits). Effect-TS is not used.
- Every Bridge-to-page message needs a Zod schema in
  `web/src/arrange/bridge/messages.ts` or the page drops it.
- All C++ is `native/`, one CMake tree with a library per folder (Leo 2026-12-01, options 4 and 7 of the native map; once `engine/` and
  `bridge/`): rt, media, io, plugin_host, services, wire, base, capi (`include/togeda_engine.h`, all the Rust app sees),
  helpers, tools, tests. `-DTOGEDA_ENGINE_ONLY=ON` builds just the
  engine and daw-media. The Windows app is parked on the `park/windows` branch: nothing on main builds or publishes it
  (the site keeps its last build), and Windows notes in this file describe that branch. docs/dev/bridge.md.
- Repo layout (Leo 2026-12-01, "do recs" on the native map): the app side is one Cargo workspace at the root
  (`crates/*`, one Cargo.lock, one toolchain file); `cargo test` takes the default members, `crates/engine` and
  `crates/macshell` are named with -p or come with the app's `native` feature. The editor's logic that draws nothing is `crates/editor_core`
  (no GPUI, tests run on Linux; `crates/app` re-exports its modules under their old paths) and `crates/app/src/main.rs` only
  starts `gpui_timeline::app::run()` (the app's code is `crates/app/src/app/`). `services/` keeps its own workspace.
  GPUI is crates.io's `gpui` and `gpui_platform`, pinned exactly in `[workspace.dependencies]` (from github.com/zed-industries/gpui
  since 0.3.0, 2026-12-10; windows open in a task since then); only Apache-2.0 crates may be added (never Zed's GPL `ui`, `theme`, `settings`, `editor`, `rope`, `text`; `deny.toml` bans them by name and allows
  permissive licenses only, `cargo xtask licenses`). The TypeScript model's answers are frozen as files in `crates/fixtures`, so
  `cargo test` needs no Node (Leo 2026-12-01, "do recs" 9 and 11 of the native map); `cargo xtask` lists the chores.
  docs/dev/native.md.
- Screenshots of the native editor (Leo 2026-12-02, "can u use it now for tests etc?"): `shots` (feature `shots`, src/app/shots.rs) draws it offscreen through GPUI's headless renderer with steps (keys, commands, clicks), ~9 ms a shot on a Mac, no window or permission; prefer it over Xvfb + `import` or `screencapture` (docs/dev/native.md "Shots with no screen"). Check words before pixels (Leo 2026-12-02, "ok" on LoopUI's test ideas): `state`, `expect:`, `frame` (work per frame) and `shots --test` scripts; a new thing a step changes goes into `Shell::glance`.
- Direct calls between editor and engine (Leo 2026-12-02, web removal step 7, the shell plan's 9c): the editor
  reaches the engine in its own process through `togeda_engine_connect` (togeda_engine.h), the same messages as the
  WebSocket with no socket, port or pairing (applink `conn.rs`, docs/dev/native.md); the loopback WebSocket stays only
  for headless hosts, tools and an editor whose own engine couldn't start.
- No Node parity checks (Leo 2026-12-02, web removal step 7): the TypeScript model's answers are frozen in
  `crates/fixtures` and `crates/snapshot/parity/out`, and the Rust tests compare with those; there is no TypeScript
  editor left to run against.
- Sound on Linux (Leo 2026-12-03, "need sound on linux for our tests"): the native engine plays through ALSA
  (`io/NativeOutAlsa.cpp`, libasound by dlopen, no build dependency) and falls back to the null clock with no sound
  card; `TOGEDA_OUT_WAV=<file>` keeps what any output played, so tests in containers listen to real playback.
  MIDI and recording on Linux (Leo 2026-12-11, the Linux app's engine piece): the ALSA sequencer for MIDI in and out
  and ALSA inputs for the microphone and the Hardware Interface, Output Device picking, all through the same dlopen'd
  libasound (io/AlsaLib.h).
  PipeWire and JACK (Leo 2026-12-11, "do plugins and inserts and native things"): Togeda talks to PipeWire itself
  (MIT, dlopen'd, our own declarations) and to JACK only through PipeWire's own MIT libjack, never JACK2's LGPL one;
  the Audio menu's Sound System picks PipeWire, JACK or ALSA (docs/dev/bridge.md "PipeWire and JACK on Linux").
- Nothing outlives Quit (Leo 2026-12-07, "when quit stop running in backgroud what ever u run"): whatever the app starts
  runs in a process group it ends on Quit (`agents::stop_all`: Ask Agent and look runs with their `togeda` commands),
  plug-in helpers end with their socket, a `togeda serve --auto` started under the app ends with it
  (`TOGEDA_SERVE_OWNER`), and `togeda tui` quits, with its player, when its terminal closes. A new background process
  follows the same rule.
- Never stretch or scan plug-ins on a real-time or main thread.
- Wireless outputs (2026-12-10, a Sony WH-1000XM5 stuttering every app's sound on macOS 26.2 until coreaudiod restarted):
  Togeda never sets a Bluetooth or AirPlay output's rate or buffer size, nor opens one as the Hardware Interface; a
  wired device's rate is asked once per device (no ping-pong with another Togeda) and given back at Quit; the output's
  reopen tries back off to 8 s (io/DevicePick.h `output`, `retryAfter`).
- AppKit calls that spin the run loop while they wait (NSWorkspace Reveal, runModal) go through Shell.swift's `later`
  (2026-12-08, Togeda Edge crashed on Reveal in Finder): run inside a GPUI update they let GPUI's tasks find the app
  borrowed and abort; crates/macshell/tests/runloop.rs fails a bare one.
- Code rules from Vercel's UI SDK (Leo 2026-12-02, G1 and G2 of the Vercel UI page HU5BLoKhwHvfSMhevBEU1P): a fix comes with
  a test that fails without it (one behavior per test, titled as a sentence, waiting on real conditions, never a
  sleep; view tests or `shots --test`); nothing allocates on hot UI paths (pointer move, scroll, drag, each frame: no
  allocation, no re-read of the song, no layout read after a write; the UI thread's twin of `DAW_NONBLOCKING`).
- Component lab (Leo 2026-12-02, "outline lab with our current components", "lets build our \"storybook like\" for ds"):
  `lab` (src/lab) shows every design-system token and kit control on its own page in all its states, as a window, as
  pictures (`lab --shots`) and as words (`--words`); every file in `src/kit/` needs a page (a test fails without one).
  Steps B (timeline parts) and C (panels and sheets) follow; docs/dev/native.md "Component lab".
- Icons (Leo 2026-12-02, "ok keep ours" on the o11 icon pack page Eo1KyxbnVEsCvk9c9wMPJj): Togeda keeps its own kit icons; the o11 app's pack (o11hq/o11) is not adopted, renamed to or mixed in. Don't raise it again.
- Kit behaviors (Leo 2026-12-02, Vercel UI recs 1-22): kit controls take the keyboard only from Tab (with the Mac's
  Keyboard Navigation on; fields always), the 1 px accent ring shows only then, Space/Return press them; a sheet keeps
  Tab inside and Return presses its Main button; renames are fields in the words' own place and size
  (`TextField::inline`), with the Mac's text keys; a held arrow on a knob or fader is one Undo step
  (`panels::state::held_steps`, `Undo::hold`); waits show after 150 ms and stay 400 ms (`kit::wait`).
- Engine Rate (Leo 2026-12-02, "do it this way" after "live not per project and logic?"): Ableton's way, a setting of
  this Mac (Audio menu and Audio › Engine Rate: 44.1/48/88.2/96 kHz, pref `engineRate`), not of the project; the native
  engine, plug-ins and output run at it, files are decoded and resampled to it, the editor scales song frames to it
  (build_snapshot), exports' bodies stay in 48 kHz frames and Bridge scales them; the interface (inputs, gear) and
  the mic run at it too (HardwareHub::setRate reopens them; round trips kept per interface, buffer and rate).
- Vector code (Leo 2026-12-02, "5,7,9", "and 8", "do recs" on the NEON and Accelerate pages): playback and export stay
  bit-identical, so their NEON kernels (`native/include/daw/simd.h`: min/max, peaks, 24-bit conversion) give the plain
  loops' values exactly and tests compare them; analysis may round differently (`daw/vecmath.h`: vForce logs and
  magnitudes on a Mac), and its medians of 17 are a min/max network (`daw/median.h`), the same values as sorting.
- Real-time code is marked `DAW_NONBLOCKING` (native/include/daw/rt.h, Leo 2026-12-01, "do recs" 1-4 on the
  C++ features page): Clang 20+ builds with `-Wfunction-effects` flag a lock, allocation or wait inside it; a new
  function the audio thread calls gets the mark too, and a call that is safe on purpose sits between
  `DAW_RT_TRUSTED_BEGIN/END` with a comment why. Blocks reach plug-in chains through a ring the chain's
  thread reads without a lock (producers share a mutex; a full ring drops a live block, a print waits; the native
  engine's `Chain::pushBlock` allocates nothing per block, the page's `push` still does); the FFT (ours and Signalsmith's) is Accelerate's vDSP on a Mac; the
  Bridge core builds with precompiled headers (single-arch builds). Native's link thread, disk pager and warp
  workers wait on a bell (`shm::waitHere`) that render, Play or a new stream rings, never a bare sleep poll.
- Performance recs 10, 11 and 14 (Leo 2026-10-29, "do recs"): Bridge lanes
  share one catch-up budget per quantum (`BridgeStreams::kCatchUp`) and a
  loop change restarts a stream only when the audio sent can't follow; a
  locate while playing waits (up to 400 ms) for its first pages with the old
  place playing; a late page fades the clip (64 frames); the streamer reads
  up to 4 pages a read; a plug-in that fails 3 blocks in a row is stopped
  (delayed dry, card "Stopped working · Plays without it · Reload") and an
  export or Commit that needs it fails naming it. Not built yet: 48 kHz PCM
  played straight from the original (11d), raising cue caps for chains over
  1 s, crash breadcrumbs/watchdog (14 step 2).
- Timeline waveforms (2026-10-29, "zoom like native"): builds share a 4 ms
  budget per frame (stretched shapes stand in), copies of a file share one
  shape, and the fills under sample lines and lines with a few samples a
  pixel are triangle meshes, never filled or unantialiased paths (a zigzag
  path is a GPU stencil of overlapping fans: ~10 ms a clip each frame, and
  the draw timer doesn't see it). Their edges are antialiased by a faded
  rim one device pixel wide (vertex alpha, drawn with BlendMode.Modulate;
  Leo 2026-10-29 "smoother edges").
- The engine gets the song as one ESN1 snapshot (ENG-123): a new field goes
  in `crates/snapshot` and `native/rt/snapshot_io.cpp` together
  (layout in `native/include/daw/snapshot_io.h`), then
  `TOGEDA_WRITE_FIXTURE=1 cargo test -p togeda-snapshot --test fixture` refreshes the shared fixture.
  Engine.fill only reads (it runs in `model.reading()`).
- Comments are read through `collab.threads()`, which keeps its list until
  the comments doc, the song or the reviews change (`pinTicks()` for the
  overview); don't read the comments doc per frame. The overview draws its
  tracks into a kept image and only the box, loop, pins and playhead on top.
- Review-only projects (cloud upload pick 2): Send for Review or an album
  from a project only on the Mac makes `projects.review_only` with the
  project's own id (`POST /v1/projects {only: "reviews"}`, `localProjects.ts
  reviewOnly`). The api's docs routes refuse it (409), Projects doesn't list it, its
  reviews have no server version (the window keeps one) and no picture; Put
  Online with history turns it into the full project in place, so reviews
  and links stay. The page's api() lets only review calls through for it.
- Uploads (security review 2026-11-09): a staged file is written once (the
  edge answers 409 to a second PUT, multipart start or complete; uploaders
  treat 409 as sent), media-jobs promotes only with the ETag it hashed
  (`?etag=`, 412 means it changed), staged files older than 9 days are swept,
  and the page hashes every original it downloads before keeping, playing or
  saving it. An upload's `kind` is its own claim until one checks out.
  `/v1/blobs/adopt` needs membership of `from`, not a link; a file's holder
  shows only to their own project. Outbox calls go only as the account that
  made them. Bridge reads no symbolic links from a song's Audio Files.
- Quick copies (cloud upload pick 5): in the Togeda window on a Mac the app
  makes an opus-v1 of each file in the song's Audio Files (`songQuick`,
  kept in Bridge's data folder `quick/`), and the page's MediaPipeline
  (`quick` option) claims and sends them as blob kind `proxy` with `of`
  before any original's bytes, in timeline order. media-jobs checks one
  with `daw-media check-proxy`; `client_proxies` ties it to its original
  in that project only (never global by hash, never adopted elsewhere);
  `/v1/blobs/status` names it as `quick` and collaborators play it until
  the original is ready.
  You always see it (Leo 2026-11-10, quick-copy marker "do recs" 1-3, any
  proxy, not only the Mac's): a clip playing one says "Quick copy" at its
  name bar's right end (`media.quick`); the info bar counts them ("Quick
  copies: 3 files", amber dot); Export, Commit Track, Render with Plug-in,
  Consolidate and Save to Computer wait for the originals by default
  (When Ready, `ui/QuickWait.tsx`, the Export window in itself) or go
  ahead With Quick Copies, named in Session info.txt.
- App uploads (cloud upload pick 6): in the Togeda window the page claims
  each original and hands the claim to the app (`songUpload`,
  `native/services/Uploads.h`), which sends it from the project's Audio
  Files with the upload token alone (the api's complete takes
  `X-Upload-Token`), queued in `uploads.json`, through NSURLSession on a Mac
  (Low Data Mode: originals wait). The page sends it itself only when the
  app can't (not in the folder yet, an older app). The app uploads only to
  the addresses in `kUploadHosts` (native/services/Bridge.cpp): a new api or
  media domain goes there too. Tests:
  `native/tests/uploads-test.cpp`.
- Stop Sharing, Lock, Download Originals (cloud upload picks 7-9): Stop
  Sharing (`web/src/arrange/stopSharing.ts`, owner, Togeda window) brings
  every original, voice note and plug-in setting down first, makes a new
  local project (new id) with the doc's history, comments and named versions
  (as outbox versions with their `vv`), hands it the song folder
  (`songMove`), then `POST /v1/projects/{id}/stop-sharing {delete}` drops
  members, invites, link users, app links and the link, turns reviewers off
  and trashes the project (`delete`: trashed 31 days ago, so the next
  cleanup deletes it; Trash lists and Restore skip anything older than 30
  days, 410). Lock to This Mac is `locked` in localProjects and in the
  app's song-folders.json (`songLock`; a lock on either side holds; the app
  refuses songUpload and songQuick for it). The window holds a shared
  project's originals when more than 2 GB aren't here (`askAbove` in
  MediaPipeline, sizes from `/v1/blobs/status`) until Download Originals;
  the api's side is tested in `crates/sync/tests/stack.rs`.
- React and React Aria stay for the panels (Leo 2026-11-30, "do recs" on the
  React review: no Preact, Svelte, Solid or web components rewrite; the
  timeline, piano roll and meters already draw outside React). Panels keep
  only what's near the view (measured at 100 tracks): track headers
  and the clip launcher render rows inside `rowWin` (a screen past each edge,
  `ctx.rowWindow`), Session View its columns and scenes (`kept` in
  Session.tsx), plus the focused, renamed or dragged one; a test or feature
  that needs an off-screen header or slot scrolls to it or reads the model,
  never the page. Session View's reads cache on `model.sessionStamp()`, so a
  track edit doesn't re-read every Session clip. A track header redraws only when its `rowSig` (Headers.tsx) changes: anything new a header reads goes into it; Project Audio's list caches on `model.audioStamp()`. Session View is built hidden once the page is idle and nothing plays, so the first Tab only shows it; `ctx.others()` is read once per task.
- Reading a project in Rust (crates/project): `Editor::song()` re-reads only the roots and clips Loro's events named
  (`read::ReadCache`, `Dirty`), clips are `Arc<Clip>` shared between reads, and a save exports only the changes since
  the last one into a kept copy of the file (`FileSnapshot`; a snapshot export of the live doc keeps a file's worth of
  memory each time). A new thing a clip's read depends on goes into `CtxKey`; run tests with
  `TOGEDA_VERIFY_READ=1`. One edit of 5,000 clips: 85 → 18 ms (`bench --edit`). A tempo change re-times the kept clips' ends
  instead of reading them again (75 → 7 ms, `bench --tempo`); an edit that knows which roots its pending writes touched
  reads through `song_after`; `Work` (an edit's clips by id) borrows the song's ids and lists a lane only when asked.
  The `togeda` CLI's allocator is mimalloc (Leo 2026-12-01, "CLI only" after the Mac numbers: `info` 30 → 23 ms, same
  memory); the editor keeps the system allocator (it would hold about 20 MB more for 1 ms an edit): don't raise again.
  The shipped `togeda` (npm, the app's Helpers/cli) builds with `--profile cli` (Leo 2026-12-03, "optimize it make it
  smaller"): no debug info, stripped, fat LTO, size-optimized except Loro and the project read: 133 MB (16.6 stripped) → 12.6 MB
  on Linux x64, reads as fast.
- The web view goes from the Mac app (Leo 2026-12-01, "removing webview"): what the page keeps between launches
  (projects on this Mac, the sign-in session, per-person settings) goes through `appState` (web/src/appState.ts),
  never `localStorage` directly; in the Mac window the app keeps it in app-state.json (bridge services/AppState.h) for
  the native editor too, elsewhere it is localStorage. What it keeps to work offline (presets, settings, voice notes,
  the outbox, pending uploads) goes through web/src/kept.ts, never its own IndexedDB (app: Kept/, services/KeptStore.h);
  each project's docs are handed to the app as working copies (Docs/, services/DocStore.h, docs/dev/doc-store.md).
- Never write a clip's `span` raw: use `model.setSpan` / `stored()` (Delete
  Time counters).
- Undo steps go through `undo.step(name, fn)` (web/src/arrange/undo.ts), never
  raw `groupStart`/`groupEnd`; no `await` inside a step (wait first, then
  write); writes Undo skips use `undo.quiet` or a `found`/`midi-map` origin.
  A mass edit reads `clips()` once (`workingClips`): every unsaved write makes
  `clips()` read the doc again.
- Big sessions (5,000 clips): ask a lane by time (`model.lane(track, lane)`,
  `lanes()`) and use `model.clipEnd(c)`, never a walk over `clips()` per
  clip or per pointer move. A change only to what I see (a range or height
  drag) goes through `viewChanged`, not `invalidate()` (the edit path:
  engine, Bridge, every panel).
- Repo tooling (Leo 2026-11-06, the lean option, not Turborepo): one pnpm
  workspace at the root for web, edge/media and edge/pages (one lockfile);
  CI's `changes` job runs each job only when its part changed; the engine's
  native build comes from the Actions cache while the engine's folders in `native/` are
  unchanged (key = their hash), shared with Deploy staging. Code that
  reads a file in another folder needs that path in the job's filter in
  ci.yml; `.github/ci-filters-check.mjs` fails CI when it's missing.
- Local stack: docs/dev/setup.md. `pnpm dev` is plain `vite` (no engine
  Wasm to build). Let the api
  create schema `daw` itself (it runs the migrations; hand-applied ones land
  in `public` and the api then panics).
- Force pushes are often blocked: after a squash merge, restart the branch
  from origin/main and `git merge -s ours` the old branch tip before pushing.
- Kill local services by PID.
- Docs over the api (2026-12-03, performance picks 2 and 15 kept): an update is answered only after it is written
  (under the project's advisory lock 4243, which packing and named versions take too). Packing
  (`common::history::pack`, past 1,000 unpacked rows) checks the new snapshot opens before recording it and keeps two
  generations (the previous snapshot and the rows after it); never trim update_log up to the newest snapshot. Opening
  goes through `services/common/src/history.rs` (falls back, logs "FELL BACK").
- Keep committing each plug-in window move locally: a pending (uncommitted) write makes the model re-read the whole
  song on every read.

## Specs

`docs/specs/` holds the brief and original specs (2026-10-26): product-ux (`PUX-n`),
engine-media (`ENG-n`), collab-data (`CD-n`), automation (`AUT-n`), jams
(`JAM-n`). Requirement IDs in code comments point there. They predate many
decisions above: where they disagree, this file and the code win.
`docs/specs/editor.md` (2026-12-02) is the native editor's behavior spec (`EDT-<area>-<n>`), tested by
`crates/editor_core/tests/spec_*.rs`; a change to a behavior there updates the rule and its test together.
`docs/specs/engine-behavior.md` (2026-12-03, Leo's nightly tests ask) is the engine's behavior spec (`EB-n`): the
tests in `native/tests/engine/*_test.cpp` name its IDs and `engine_bench` its budgets; a change to engine behavior
updates both.

## Other DAWs and licence

Togeda is under PolyForm Small Business 1.0.0 (LICENSE at the root; `license = "PolyForm-Small-Business-1.0.0"` in every
Cargo.toml and package.json). No GPL, LGPL or AGPL code is copied in or translated; GPL projects are never read for code.
No other DAW is named in commits, PR titles or bodies, issues, release notes or new site copy (Leo 2026-12-11), except
where a real feature needs the name (opening an .als, a key set, an AAF or DAWproject for another app). Notes mapping
other DAWs' manuals or source are not kept in the repo.
The website (docs/guide, the home and download pages) makes no comparisons to other DAWs ("as in X", "X's feature")
(Leo 2026-12-11, "comparison from website remove"); it names another app only for a real feature: key sets, opening an
.als, AAF and DAWproject in and out, marker files for other apps.
