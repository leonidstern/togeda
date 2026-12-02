# Run Togeda locally

Needs CMake, Ninja, Rust stable, Node 22 with pnpm and Postgres 16. No
Emscripten: the engine and media library are native only (the browser's
WebAssembly engine was removed 2026-11-30).

The JavaScript packages (web, edge/media, edge/pages) are one pnpm
workspace with one lockfile: `pnpm install` anywhere in the repo installs
them all.

```sh
# Engine tests
cmake -S native -DTOGEDA_ENGINE_ONLY=ON -B build -G Ninja && cmake --build build && ctest --test-dir build

# Services (each serves GET /healthz). The api applies db/migrations at
# start-up; then load the dev users and project (never on staging).
cd services
export DATABASE_URL=postgres://postgres@localhost/postgres
PORT=8081 cargo run -p api      # waitlist off in dev: WAITLIST=on ADMIN_EMAILS=anna@dev.local to try it
psql "$DATABASE_URL" -f ../db/seeds/dev.sql
PORT=8080 cargo run -p relay   # dev sign-in while SUPABASE_URL is unset
cargo test                     # relay tests use DATABASE_URL when set

# Web app (dev server sends COOP, as production does).
cd web && cp .env.example .env.local && pnpm install && pnpm dev

# Or only the frontend, against the staging servers (no Postgres or Rust). Open
# http://localhost:5173/arrange; staging lets this origin in.
cd web && pnpm install && pnpm dev:staging

# Whole-stack check in headless Chromium
cd web && pnpm build && pnpm preview & node scripts/smoke.mjs http://localhost:4173/

# Alignment check, on your own machine (not in CI): with the api and relay
# above and pnpm preview running, measures every icon and label against its
# button (fails past 0.5 px) and saves each view to web/ui-shots/. Pass an
# earlier run's folder as a baseline to see what moved:
#   node scripts/align-check.mjs http://localhost:4173/ ws://localhost:8080/v1 ui-shots ui-shots-before
cd web && pnpm ui:check

# Audio pipeline: the media edge with local R2, then media-jobs
cd edge/media && pnpm install && pnpm exec wrangler dev --local --port 8787 \
  --var APP_ORIGIN:http://localhost:5173 --var MEDIA_TOKEN_SECRET:dev
cd services && MEDIA_TOKEN_SECRET=dev MEDIA_EDGE_URL=http://localhost:8787 \
  DAW_MEDIA=../build/daw-media PORT=8082 cargo run -p media-jobs
# (start the api with MEDIA_TOKEN_SECRET=dev too), then
# or run the end-to-end test (starts its own edge and media-jobs):
MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
  DATABASE_URL=... MEDIA_TOKEN_SECRET=dev node web/scripts/media-e2e.mjs http://localhost:4173/

# Live sync: open these in two browsers, then
#   http://localhost:5173/sync.html?dev_user=anna
#   http://localhost:5173/sync.html?dev_user=ben
# or run the two-browser test (starts and kills its own relay on :8090)
RELAY_BIN=services/target/debug/relay node web/scripts/sync-e2e.mjs http://localhost:4173/

# Arrangement view, then "Load Demo Song"
#   http://localhost:5173/arrange.html?dev_user=anna
# two-browser test: demo song, playback, clip drag, cursors, takes (relay on :8091);
# with MEDIA_JOBS_BIN, DAW_MEDIA and MEDIA_TOKEN_SECRET also upload and scratch recording
RELAY_BIN=services/target/debug/relay node web/scripts/arrange-e2e.mjs http://localhost:4173/

# Zoom and scroll smoothness at 30 tracks: draw time per frame and the
# slowest frames for scroll, pinch, wheel zoom and deep zooms (relay on :8097)
RELAY_BIN=services/target/debug/relay node web/scripts/zoom-bench.mjs http://localhost:4173/

# The React panels at 100 tracks and 12 scenes (TRACKS, SCENES): main-thread
# time per header click, track edit, height drag and scroll, and in Session
# View per slot click, arrow key, fader move and edit; elements in the page
# (relay on :8098; PROFILE=1 lists the hot functions, best on vite build --minify false)
RELAY_BIN=services/target/debug/relay node web/scripts/panels-bench.mjs http://localhost:4173/

# Publishing the song to the engine (Engine.sync) at 2,000 clips: per edit
# and with nothing changed (relay on :8122; PROFILE=1 lists the hot functions)
RELAY_BIN=services/target/debug/relay node web/scripts/snapshot-bench.mjs http://localhost:4173/ 2000

# Clip gain lines: points play and export through the engine, Clip View
# adds, drags and removes them (relay on :8095). Optional screenshot folder.
RELAY_BIN=services/target/debug/relay node web/scripts/clip-gain-e2e.mjs http://localhost:4173/

# Pro Tools' small edits: Shift+click extend, Trim to Selection, Restore Last
# Selection, Delete and Close Gap, Repeat, Paste to Fill, the insert line as
# the edit point, Spot, a typed position, Stop returning to play start,
# hidden tracks and Find Track (relay on :8102).
RELAY_BIN=services/target/debug/relay node web/scripts/edit-details-e2e.mjs http://localhost:4173/

# Main's checks: the live loudness meter while playing, Mono and Bypass all
# plug-ins, and 1 to 9 jumping to sections (relay on :8097). Optional
# screenshot folder.
RELAY_BIN=services/target/debug/relay node web/scripts/main-checks-e2e.mjs http://localhost:4173/

# Inserts in the track headers: names one per line, "N more", on/off, the
# right-click menu, reordering, moving and Option-copying between tracks,
# Main's inserts, Main staying in view with many tracks (relay on :8089).
# Optional screenshot folder.
RELAY_BIN=services/target/debug/relay node web/scripts/inserts-e2e.mjs http://localhost:4173/

# Rack and plug-in presets: saving a rack and a plug-in to the account,
# Compare, a plug-in card's Load Preset menu, the browser's Racks group, loading onto
# another track, racks dragged between tracks' inserts (relay on :8107; needs
# the api with MEDIA_EDGE_URL and the media edge above). Optional screenshot
# folder (the guide's presets-*.png).
DATABASE_URL=... RELAY_BIN=services/target/debug/relay BRIDGE_BIN=build-bridge/daw-bridge-headless \
  node web/scripts/presets-e2e.mjs http://localhost:4173/

# Automation lanes: volume, pan and Main lanes in exports (not in For Mixing
# stems), point editing with the pointer, Touch, Latch and Write to Selection
# (relay on :8099). Optional screenshot folder.
RELAY_BIN=services/target/debug/relay node web/scripts/automation-e2e.mjs http://localhost:4173/

# Range selection: the top half of a clip selects time, the bottom half moves
# it; Delete, Copy/Paste, Duplicate, Split and Heal on a range; Option+arrows
# to the next hit; Delete Time and Insert Silence; crossfades, heard in an
# export (relay on :8100). Optional screenshot folder.
RELAY_BIN=services/target/debug/relay node web/scripts/range-e2e.mjs http://localhost:4173/

# Cmd+V: audio files (a synthetic paste event, as from Finder) and copied
# clips land on the track under the mouse, else the insert line's or the
# selected track; the copy marker on the real clipboard; the no-paste-event
# fallback (relay on :8101). With docs/guide/images it takes paste-audio.png.
RELAY_BIN=services/target/debug/relay node web/scripts/paste-e2e.mjs http://localhost:4173/

# Undo: the selection coming back with Undo and Redo, a long Undo History
# jump running a few steps per frame (frame gaps, progress, Esc stops it)
# (relay on :8121). Optional screenshot folder.
RELAY_BIN=services/target/debug/relay node web/scripts/undo-e2e.mjs http://localhost:4173/

# Printed plug-ins: exports with Plug-ins Printed or Left Out, latency taken
# out, Main's plug-ins in the mix only, Commit Track and its undo, with the
# headless Bridge's test plug-ins (docs/dev/bridge.md; relay on :8093)
RELAY_BIN=services/target/debug/relay BRIDGE_BIN=build-bridge/daw-bridge-headless \
  node web/scripts/prints-e2e.mjs http://localhost:4173/

# Picture track: timecode math on its own, then Add Video, cut marks, the
# picture in sync while playing, Spot, Go to Timecode, a second person linking
# their copy, Lock, a new cut, + Guide audio (relay on :8103). Optional
# screenshot folder (the guide's images).
cd web && node scripts/timecode-test.mjs
RELAY_BIN=services/target/debug/relay node web/scripts/picture-e2e.mjs http://localhost:4173/
# fixtures/picture-v13.mp4 is the same picture with a tone from 2 s to 2.5 s (AAC):
#   ffmpeg -i web/scripts/fixtures/picture.mp4 -f lavfi -i "sine=frequency=1000:sample_rate=48000:duration=7.007,volume='if(between(t,2,2.5),4,0)':eval=frame" \
#     -map 0:v -map 1:a -c:v copy -c:a aac -b:a 64k -ac 2 -timecode 01:00:00:00 web/scripts/fixtures/picture-v13.mp4
# fixtures/picture-h264-pcm.mov is an editor's .mov: H.264 with B-frames, the tone as 24-bit little-endian PCM (left only):
#   ffmpeg -i web/scripts/fixtures/picture.mp4 -f lavfi -i "sine=frequency=1000:sample_rate=8000:duration=7.007,volume='if(between(t,2,2.5),4,0)':eval=frame" \
#     -filter_complex "[1:a]pan=stereo|c0=c0|c1=0*c0[a]" -map 0:v -map "[a]" -c:v libx264 -preset slow -crf 34 -bf 2 -pix_fmt yuv420p \
#     -c:a pcm_s24le -timecode 01:00:00:00 web/scripts/fixtures/picture-h264-pcm.mov
# The guide's picture pictures use 1080p clips (the 1080p clip below, and it with that sound):
#   ffmpeg -i /tmp/picture-1080.mp4 -i web/scripts/fixtures/picture-v13.mp4 -map 0:v -map 1:a -c copy -timecode 01:00:00:00 /tmp/picture-1080-v13.mp4
#   PICTURE_VIDEO=/tmp/picture-1080.mp4 PICTURE_VIDEO_2=/tmp/picture-1080-v13.mp4 ... picture-e2e.mjs http://localhost:4173/ docs/guide/images

# The picture tools (Set Picture Timecode, cut mark keys, Sections from Cut
# Marks, window sizes and overlay, dropped frames, head and tail pops with the
# 2-pop check, Conform to a new cut) on a recut test reel (relay on :8117).
# Optional screenshot folder (picture-overlay.png, picture-conform.png).
RELAY_BIN=services/target/debug/relay node web/scripts/picture-tools-e2e.mjs http://localhost:4173/
# fixtures/conform-v1.mp4 and conform-v2.mp4: 160×90 VP9 from 00:59:57:00, a leader with a flash on frame 24,
# then shots A to E; v2 trims A, adds X, moves E up, takes B out and is regraded a little:
#   R=24000/1001; S=160x90
#   gen(){ ffmpeg -v error -y -f lavfi -i "$1" -frames:v $2 -r $R -pix_fmt yuv420p -c:v ffv1 $3.mkv; }
#   gen "color=black:s=$S:r=$R" 24 lead1; gen "color=white:s=$S:r=$R" 1 flash; gen "color=black:s=$S:r=$R" 47 lead2
#   gen "testsrc2=s=$S:r=$R" 48 A; gen "mandelbrot=s=$S:r=$R" 72 B; gen "cellauto=s=$S:r=$R:seed=7:rule=110" 48 C
#   gen "life=s=$S:r=$R:seed=3:mold=10" 48 D; gen "gradients=s=$S:r=$R:speed=0.05:seed=5" 72 E; gen "zoneplate=s=$S:r=$R:kt2=1:kx2=3:ky2=3" 36 X
#   ffmpeg -v error -y -i A.mkv -vf "trim=start_frame=12,setpts=PTS-STARTPTS" -c:v ffv1 A2.mkv
#   cat_(){ out=$1; shift; n=$#; inputs=""; f=""; i=0; for x in "$@"; do inputs="$inputs -i $x.mkv"; f="$f[$i:v]"; i=$((i+1)); done
#     ffmpeg -v error -y $inputs -filter_complex "${f}concat=n=$n:v=1:a=0,format=yuv420p$EXTRA[v]" -map "[v]" -r $R \
#       -c:v libvpx-vp9 -crf 48 -b:v 0 -row-mt 1 -g 48 -timecode 00:59:57:00 $out; }
#   EXTRA="" cat_ conform-v1.mp4 lead1 flash lead2 A B C D E
#   EXTRA=",eq=brightness=0.03:contrast=1.05" cat_ conform-v2.mp4 lead1 flash lead2 A2 X E C D

# Share Copy: the copy made in the browser, uploaded, checked by media-jobs,
# and played by a second person on the same frames (its own relay :8101,
# media-jobs :8102 and the media edge on :8787). Optional screenshot folder.
RELAY_BIN=services/target/debug/relay MEDIA_JOBS_BIN=services/target/debug/media-jobs \
  DATABASE_URL=... MEDIA_TOKEN_SECRET=dev node web/scripts/share-picture-e2e.mjs http://localhost:4173/
# The guide's share pictures use a 1080p clip, so they show a 720p copy:
#   ffmpeg -i web/scripts/fixtures/picture.mp4 -vf scale=1920:1080:flags=neighbor \
#     -c:v libvpx-vp9 -b:v 2M -timecode 01:00:00:00 /tmp/picture-1080.mp4
#   PICTURE_VIDEO=/tmp/picture-1080.mp4 ... share-picture-e2e.mjs http://localhost:4173/ docs/guide/images

# Share links: /p/<song-name>/<code>, its preview card, a visitor joining,
# an older link, Make New Link. With API_BIN it starts its own media edge,
# api (:8093) and the built app behind the Pages Functions (wrangler pages dev
# web/dist --cwd edge/pages, :8798), so the preview tags are checked too.
API_BIN=services/target/debug/api DATABASE_URL=... MEDIA_TOKEN_SECRET=dev \
  node web/scripts/share-links-e2e.mjs http://localhost:4173/

# Clip FX: a split clip rendered with Test Gain (2 s handles, both
# pieces), the Version menu, Edit Settings with its undo, and Delete, with the headless
# Bridge (relay on :8091). Optional screenshot folder (process-clip.png).
RELAY_BIN=services/target/debug/relay BRIDGE_BIN=build-bridge/daw-bridge-headless \
  node web/scripts/process-e2e.mjs http://localhost:4173/

# Update bar (src/update.ts): a newer build, then pages the relay, the api or
# version.json turn away; no services needed. Optional screenshot folder.
cd web && node scripts/update-e2e.mjs http://localhost:4173/

# DAWproject import and export: reader and writer on their own, then the import end to end in the app
# (a second browser, one undo)
cd web && node scripts/dawproject-test.mjs
RELAY_BIN=services/target/debug/relay node web/scripts/dawproject-e2e.mjs http://localhost:4173/

# AAF import and export: the reader and the import on built files (aaf-fixtures.mjs),
# the writer read back and a project out and back in, then
# end to end under a picture (timecode, crossfade, stereo join, a second
# browser, one undo, Export > AAF read back; relay on :8105). Optional screenshot
# folder (aaf-import.png, aaf-export.png).
# aaf-dump.mjs prints a real file's objects when one doesn't come in right.
cd web && node scripts/aaf-test.mjs
RELAY_BIN=services/target/debug/relay node web/scripts/aaf-e2e.mjs http://localhost:4173/
# BWF time stamps (bwf.ts): the bext chunk read and written, then end to end
# (Start Timecode, stamped drops, Spot to Original Time Stamp, the 1-hour rule,
# a stamped mix export; relay on :8106). Optional screenshot folder
# (project-settings.png).
cd web && node scripts/bwf-test.mjs
RELAY_BIN=services/target/debug/relay node web/scripts/bwf-e2e.mjs http://localhost:4173/
```

## Native editor

The Mac app's Rust crates are one Cargo workspace at the root; how they fit is in [native.md](native.md).

```sh
cargo test                                                 # default members (not engine, macshell)
cargo build --release -p gpui-timeline --features native   # the app with engine and Swift shell (Mac)
crates/app/macos/bundle.sh                                 # Togeda.app
```

`cargo test` needs no Node: the TypeScript model's answers are checked in (`crates/fixtures/README.md`).
Chores: `cargo xtask` lists them (`fixtures` regenerates the answers with Node, `tokens --check`, `licenses` runs
cargo-deny, `bundle [--dev]`, `ci`; see native.md "Chores").

## Pages

| Address | What |
|---|---|
| `/` | Sign-in. Signed in, it opens the last project, or the newest; a first sign-in gets a new "Demo Song", opened with `?demo=1` so the arranger loads the demo |
| `/p/<song-name>/<code>` | A project's share link: only the 16-letter code counts (`GET /v1/links/<code>` finds the project) |
| `/p/<id>` (or `/arrange?project=<id>`) | A project. `&link=<token>` opens an older share link, `&version=<id>` an earlier version read-only |
| `/r/<song-name>-v<n>/<code>` | A reviewer's link (older ones are `/r/<token>`) |
| `/connect` | The Session app's "Connect with Togeda" sign-in sheet |
| `/check.html` | Staging check: api and database health, relay, sign-in (no engine check since the Wasm engine was removed) |

With the dev services, add `?dev_user=anna` (or `ben`, `carl`) to sign in
without Supabase. `?record=1` shows the hidden recording controls.

## Could this PR be lighter?

Every pull request gets one comment, edited on each push, that compares it
with main's last build of each part: the web app's size (gzip, by kind and by
built file, and the source files that grew), the togeda CLI's bundle and
Loro, togeda-render's size and the functions that grew, the headless
`togeda`'s instruction counts (valgrind, Node in V8's predictable mode: the
same on every run within about 0.01%, so a 2% change is real), and unused
TypeScript (knip, `knip.json`), Rust crates (cargo machete) and C++ functions
that the PR adds. The C++ list comes from an -O0 Linux build of
native/ whose links print what they keep; a function whose name is written
more than twice in native/ is left out, since a Mac or
Windows build may call it. It only advises: CI never fails
on it. The web and services jobs in ci.yml write their parts, optimize.yml
the native one (only when native/ or the headless CLI changed); main
keeps its numbers 90 days as `optimize-<part>` artifacts. `/review` adds a
Claude read of those numbers and the diff. Locally:

```sh
pnpm dlx knip@5.88.1                                      # unused TypeScript
(cd services && cargo machete)                            # unused crates
node .github/optimize/optimize.mjs cpp /tmp/cpp.json      # unused C++ (Linux: binutils, cmake, ninja)
node .github/optimize/optimize.mjs web /tmp/web.json      # after pnpm build in web/
node .github/optimize/optimize.mjs report web /tmp/web.json /tmp/main-web.json
```

## CI on the Mac Studio

CI can run on Leo's Mac Studio instead of GitHub's machines (Leo 2026-11-30,
"move ci to mac studio"): GitHub's own self-hosted runner (actions/runner)
runs there as a background service under a hidden user, `togeda-ci`, so jobs
use none of the Actions minutes and never touch the desktop, open apps, focus
or sound (the native engine's output is `null` for every job). One repo
variable decides where jobs go:

- `CI_RUNNER` = `togeda-mac` (GitHub › Settings › Secrets and variables ›
  Actions › Variables): every job of ci.yml, Deploy staging, Docs site, the
  Bridge workflow (except Windows), the CLI package's Mac part and release,
  `@claude`, `/review` and Clean storage run on the Mac Studio.
- Empty or deleted: everything runs on GitHub as before, no code change.

Always on GitHub: the Bridge's Windows build, the CLI's Linux tools
(`cli-package.yml` linux and try-linux) and `optimize.yml` (valgrind's
instruction counts need Linux). With the Mac off or asleep, jobs wait in the
queue until it's back (up to a day); clear the variable to send them to
GitHub meanwhile.

The Mac Studio runs **five copies** of the runner, `mac-studio-1` to
`mac-studio-5` (Leo 2026-12-01, "run 5"), so five jobs run side by side:
with one copy, pull requests from parallel threads waited up to 43 minutes
for each other and for the long manual runs. Each copy has its own folder
(`/Users/togeda-ci/runner-N`), service (`app.togeda.ci-runner-N`), log and
`TOGEDA_CI_SLOT` (0-4). A job that needs Postgres or ports starts with
`bash .github/runner/slot.sh ${{ runner.environment }}`, which gives it its
copy's own empty database and ports (smoke: 18080 and up plus 1000 a slot;
native/tests: 479xx plus 10000 plus 100 a slot, `BRIDGE_TEST_PORT_SHIFT`), so a
new job or test that opens a port takes them from there. Each copy also has its own Rust toolchains
(`RUSTUP_HOME=~/.rustup-<slot>`): with one shared `~/.rustup`, a job installing
a toolchain or component took `rustc` away from another copy's build. And its own
`CARGO_HOME=~/.cargo-<slot>` (bin seeded from `~/.cargo/bin`, first on PATH): a shared one lost
`cargo` mid-job to another copy's rustup install and served half-fetched git dependencies. pnpm too: each copy installs it into `~/setup-pnpm-<runner name>` and keeps its store
in `~/.pnpm-store-<slot>` (`npm_config_store_dir`), set in every job that uses `pnpm/action-setup`. Only `mac-studio-1`
carries `togeda-mac-heavy` as well: GPUI bench and GPUI editor on a Mac
(runs of up to 90 minutes) ask for it, so they hold one copy at most.

To set it up (once, in Terminal on the Mac Studio, as yourself):

1. GitHub › togeda › Settings › Actions › Runners › New self-hosted runner ›
   macOS: copy the token after `--token` (valid one hour).
2. `bash .github/runner/install-mac.sh <token>`: it installs what CI needs
   from Homebrew (cmake, ninja, node@22, postgresql@16, openssl@3) and rustup for the
   CI user, makes the `togeda-ci` user, downloads GitHub's runner (checked
   against its SHA-256) and starts its five copies at boot as
   `app.togeda.ci-runner-1` to `-5`, at lower priority than your apps (one
   token registers all five; an older single `mac-studio` runner is stopped).
   It asks for your password once.
3. When the copies show Idle, set `CI_RUNNER` to `togeda-mac`, and remove
   the old `mac-studio` from the Runners list if it's there.

On the Mac, Postgres is the CI user's own (port 5433, shared by the copies,
an empty `togeda_ci_<slot>` database for each job, `.github/runner/postgres.sh`)
instead of GitHub's Docker service. Logs: `sudo tail -f
/Users/togeda-ci/runner-1.log` (one per copy). To remove them:
`bash .github/runner/install-mac.sh --uninstall`, then remove the runners in
Settings › Actions › Runners and clear `CI_RUNNER`.

## Tests on your computer

CI runs only the quick checks (unit tests, builds, smoke, two-browser sync and
the audio pipeline), so Actions minutes go further. Draft pull requests run
nothing: push to a draft while you work and mark it ready once, which runs CI
one time. Deploy staging sends only the Railway services whose code changed;
the Mac and Windows apps build only in a manual Bridge run (docs/dev/bridge.md);
Actions › Clean storage › Run workflow deletes old artifacts and caches. Everything heavier runs on
your own Mac with one command:

```sh
brew install postgresql@16 cmake ninja ffmpeg rustup node pnpm   # once
web/scripts/local-tests.sh                  # builds, starts its own stack, about 20 to 25 min
web/scripts/local-tests.sh --e2e            # only the browser tests
web/scripts/local-tests.sh --scenarios LP-03 MX-08   # some scenarios
web/scripts/local-tests.sh --app            # only the Togeda window tests (Mac; part of --e2e too)
web/scripts/local-tests.sh --perf           # only the performance numbers, about 10 min
PERF=1 web/scripts/local-tests.sh           # everything, then the performance numbers
web/scripts/local-tests.sh --nightly-on     # every night at 04:00 when main changed, with PERF=1 (--nightly-off)
```

It needs the ports 8080, 8081, 8082, 4173, 8120 and 8106 to 8111 free (stop a local stack
first); the media edge takes the first free port from 8787. With the Togeda
Bridge app open (port 47800), the Bridge's browser tests (a plug-in that stops
working, MIDI, plug-in tracks, printed plug-ins, Clip FX, presets) and the
scenarios that need Bridge are skipped, and the summary says so: quit it to
run them. It finds Homebrew, Postgres 16 (keg-only), cargo and nvm's node
by itself, also when launchd runs it, and makes a `togeda_tests` database on
the local Postgres (or set `DATABASE_URL`).

On a Mac it also builds the Togeda app (`build-bridge/Togeda.app`) and drives
the Togeda window with real AppKit input through the app's test driver
(`native/old_app/mac/TestControl.mm`, only in local builds; `web/scripts/app/`).
That app runs on its own ports (47961 to 47963) and data, beside your own
Togeda. If it doesn't build, the window tests are skipped and the summary
says so.

It cleans up after itself: the services it starts are stopped by PID (each
browser test in a process group of its own), the temp folder with the local
uploads, Bridge data and browser profiles is deleted, and `togeda_tests` is
dropped at the end (made fresh at the start). It keeps the newest 14 runs'
results (about 10 MB each), the fixtures (about 90 MB, remade only when they
change) and the build folders, which make the next run faster. Without `emcmake` on the path the engine comes from
staging, which can be behind your branch. `CHROME=1` runs the scenarios in
Google Chrome, where AAC and M4A work.

Results go to `web/test-results/<date>/` (`latest` points at the newest):
`summary.txt` has one line per test, `scenarios/report.html` each scenario's
checks, habit keys and pictures, and `e2e/*.log` each browser test's output.
The nightly run tests a clean copy of main (in `~/Library/Caches/togeda-nightly`),
so your own branch is never touched, and shows a notification when it's done.

The browser tests are the `*-e2e.mjs` scripts the smoke job used to run, plus
newer ones such as `window-nowasm-e2e.mjs` (the window path with daw-bridge-headless).
The scenarios (`scripts/scenarios-e2e.mjs`, `scripts/scenarios/`) are the 36
Pro Tools and Logic workflows from the perf-test personas, plus 7 for later
features (Import Tracks, Bring Back Tracks, Save as New Project, Protect
Track, typed automation and Follows Edit, slip and stretch, Cmd+V of files): each does what the
persona does, with their habit keys, and measures the result on exports. They
make their own audio and picture fixtures (`web/scenario-fixtures/`, once). A
scenario is Pass, Gaps (works, with things Togeda doesn't have yet, listed as
Missing), Fail or Skip (a service or the Togeda app wasn't there).

### Performance numbers

The nightly run (and `--perf`) ends with `scripts/perf-stage.sh`, about 10
minutes. Each script writes its numbers to `perf.json` in the run's folder,
with the load average and the busiest processes at that moment (Ableton Live
or a browser left open slows everything; the summary names them):

- `zoom-bench.mjs`, `timeline-bench.mjs`: draw time per frame (median, p95)
  for scrolling and zooming 30 tracks.
- `panels-bench.mjs`: the React panels at 100 tracks and 12 scenes: main
  thread per click, edit and scroll frame in the headers and Session View,
  the longest task, and how many elements each view puts in the page.
- `perf-streaming.mjs`: 64 and 128 different 3-minute stereo files streamed
  from disk: frames the engine missed while playing, the disk and output
  dropout lines the app shows, underruns, silence after a jump, a switch to
  Safe. Its files are made once with ffmpeg in
  `~/.cache/togeda-tests/perf-audio` (4.4 GB); the browser profiles (up to
  13 GB while it runs) are deleted after each.
- `perf-collab.mjs`: what Anna's edits cost Ben's page in a 1,920-clip song:
  busy ms per remote mute, and a plug-in window sending 100 knob messages
  (her commits a second, his busy %).
- `perf-relay.mjs`: edit and presence latency (p50, max) at 20 edits a
  second with Postgres 10 ms away (a TCP proxy that delays each packet).
- `bridge-cpu.mjs`: the Bridge menu's Run Plug-in Stress Test (8 tracks x 2
  test plug-ins) for 10 s: the Bridge's CPU, plug-in load, round trip and
  dropouts. Skipped while the Togeda app holds port 47800.

`perf-compare.mjs` then compares `perf.json` with the previous run's (normally
last night's) and writes `perf.txt`, also the last part of `summary.txt`:
numbers more than 20% worse are flagged (WORSE), small changes under each
number's noise floor are not. A script that fails is a Fail line; a worse
number is news, not a failure. `FULL=1 node scripts/perf-compare.mjs
<perf.json> [<earlier perf.json>]` lists every number. Each script also runs
on its own (its usage line is at its top); with `PERF_JSON=<file>` it adds its
numbers to that file. A performance PR quotes its before and after from these.

## A quick stack for screenshots

```sh
service postgresql start            # Postgres 16, user postgres
cd services && cargo build -p api -p relay
DATABASE_URL=postgres://postgres:pg@localhost/postgres MEDIA_TOKEN_SECRET=dev PORT=8081 ./target/debug/api &
psql postgres://postgres:pg@localhost/postgres -f ../db/seeds/dev.sql
DATABASE_URL=postgres://postgres:pg@localhost/postgres PORT=8080 ./target/debug/relay &
cd ../web && cp .env.example .env.local && pnpm install
pnpm build && pnpm preview --port 4173
# open http://localhost:4173/p/00000000-0000-4000-8000-00000000da00?dev_user=anna
```

The guide's pictures now come from the native editor (`guide-shots`, docs/dev/native.md "Guide pictures");
`node scripts/guide-shots.mjs http://localhost:4173/` is the old web app's tool, kept only for the pictures the
native one can't take yet. `scripts/tempo-shots.mjs` (timebase.png,
tempo-track.png) and `scripts/plan-shots.mjs` (plan-row.png, plan-ask.png,
plan-menu.png) retake their chapters' pictures the same way.

`node scripts/guide-videos.mjs http://localhost:4173/ [clip ...]` records the
guide's videos into docs/guide/videos: silent 2x 60 fps loops (H.264 .mp4 with a
.jpg poster), all of them or the named ones. The pages run in slow time while
recording (SLOW, default 3) because the screencast only manages 20-30 frames a
second, so a run takes about half an hour. It needs ffmpeg; `review` also needs the
media edge and media-jobs above, with the api started with
`MEDIA_TOKEN_SECRET=dev`. A user guide change ships with its videos too.

For Track View with plug-ins, run the bridge's headless build with its test
plug-ins (see [bridge.md](bridge.md)):
`DAW_BRIDGE_CODE=123456 DAW_BRIDGE_FORMATS=test build/daw-bridge-headless`,
then pair with 123456.
