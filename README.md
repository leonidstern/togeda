# browser-daw (working name)

Collaborative music production in the browser. Specs live outside the repo
(browser-daw/specs in the project files); requirement IDs such as CD-54 or
ENG-87 in code comments point there.

Private. Dependencies must be permissive (MIT, BSD, zlib, Apache); GPL and
AGPL code is reading material only.

## Layout

| Path | What | Language |
|---|---|---|
| `engine/` | Audio engine: native build for tests and servers, Emscripten build for the AudioWorklet | C++20, CMake |
| `engine/src/media`, `engine/tools` | Media library (decode, SHA-256, peaks, Opus proxies, FLAC takes, latency calibration): `media.wasm` for the browser's media worker, `daw-media` for media-jobs | C++20; dr_libs (MIT-0), libopus and libFLAC (BSD) |
| `services/relay` | Sync relay: WebSocket rooms (section 6 of collab-data) | Rust |
| `services/api` | REST API, runs `db/migrations` at start-up | Rust |
| `services/media-jobs` | Upload verification, peaks, Opus proxies (runs `daw-media`) | Rust |
| `services/common` | Shared start-up code (logging, `/healthz`, shutdown) | Rust |
| `web/` | Shell: panels and menus (React with React Aria, styled with Tailwind 4; colours in `src/theme.css`), the CanvasKit timeline, sign-in, networking | TypeScript, Vite |
| `edge/media/` | The only door to R2: token-checked downloads (CD-83), uploads to staging (CD-78), internal routes for media-jobs | TypeScript, Cloudflare Worker |
| `web/src/media/` | Audio pipeline in the browser: import, upload, cold-open loading, scratch recording | TypeScript |
| `web/src/arrange/dawproject/` | DAWproject (.dawproject) import and export: reader, writer, plug-in presets, import report; stretched clips render with Signalsmith Stretch (MIT, vendored in `engine/third_party/signalsmith`) | TypeScript, C++ |
| `db/migrations/` | Postgres schema, in schema `daw` | SQL |
| `deploy/` | Staging setup and Railway service configs | |

## Run locally

Needs CMake, Ninja, Rust stable, Node 22 with pnpm, Postgres 16, and
emsdk 4.0.10 for the browser engine.

```sh
# Engine tests
cmake -S engine -B build -G Ninja && cmake --build build && ctest --test-dir build

# Engine for the browser
emcmake cmake -S engine -B build-wasm -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build build-wasm
mkdir -p web/public/engine && cp build-wasm/daw_{engine,media}.{js,wasm} web/public/engine/

# Services (each serves GET /healthz). The api applies db/migrations at
# start-up; then load the dev users and project (never on staging).
cd services
export DATABASE_URL=postgres://postgres@localhost/postgres
PORT=8081 cargo run -p api
psql "$DATABASE_URL" -f ../db/seeds/dev.sql
PORT=8080 cargo run -p relay   # dev sign-in while SUPABASE_URL is unset
cargo test                     # relay tests use DATABASE_URL when set

# Web app (dev server sends COOP/COEP, so SharedArrayBuffer works)
cd web && cp .env.example .env.local && pnpm install && pnpm dev

# Or only the frontend, against the staging servers (no Postgres, Rust or
# Emscripten: the engine is copied from staging). Open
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
# (start the api with MEDIA_TOKEN_SECRET=dev too), then open
#   http://localhost:5173/media.html?dev_user=anna
# or run the end-to-end test (starts its own edge and media-jobs):
MEDIA_JOBS_BIN=services/target/debug/media-jobs DAW_MEDIA=build/daw-media \
  DATABASE_URL=... MEDIA_TOKEN_SECRET=dev node web/scripts/media-e2e.mjs http://localhost:4173/

# Live sync: open these in two browsers, then
#   http://localhost:5173/sync.html?dev_user=anna
#   http://localhost:5173/sync.html?dev_user=ben
# or run the two-browser test (starts and kills its own relay on :8090)
RELAY_BIN=services/target/debug/relay node web/scripts/sync-e2e.mjs http://localhost:4173/

# Arrangement view (needs the engine build in web/public/engine:
# cp build-wasm/daw_arrange.* web/public/engine/), then "Load Demo Song"
#   http://localhost:5173/arrange.html?dev_user=anna
# two-browser test: demo song, playback, clip drag, cursors, takes (relay on :8091);
# with MEDIA_JOBS_BIN, DAW_MEDIA and MEDIA_TOKEN_SECRET also upload and scratch recording
RELAY_BIN=services/target/debug/relay node web/scripts/arrange-e2e.mjs http://localhost:4173/

# DAWproject import and export: reader and writer on their own, then end to end in the app
# (a stretched clip rendered by media.wasm, a second browser, one undo)
cd web && node scripts/dawproject-test.mjs
RELAY_BIN=services/target/debug/relay node web/scripts/dawproject-e2e.mjs http://localhost:4173/
```

The page at `/` is a staging check for now: it shows cross-origin
isolation, api and database health, the relay connection, sign-in, and
plays a test tone through the Wasm mixer on its worklet thread.
`/media.html` checks the audio pipeline: drop files, watch them upload and
verify, record a scratch take, calibrate latency; `?open=<hash>,<hash>`
cold-opens blobs as a collaborator would.

## Audio pipeline

1. Drop a file: the media worker hashes it (SHA-256, CD-76), keeps the
   original in OPFS, decodes it at the device rate into the OPFS cache and
   builds peaks. The clip can play at once, offline too.
2. `POST /v1/blobs/check` answers `have` (the user already proved they have
   these bytes) or `upload` with a session. Bytes go to the media edge at
   `staging/<upload>`: one PUT up to 16 MiB, else 8 MiB parts, resumable
   after a reload. `POST /v1/blobs/{hash}/complete` queues verification.
3. media-jobs streams the staged copy, checks the hash, runs `daw-media` for
   format, peaks (`peaks-v1`) and the 160 kbps Opus proxy (`opus-v1`),
   copies the original to its content key, and notifies; the relay sends a
   `BLOB` frame to every room that uses the hash.
4. Cold open: peaks for visible clips, then proxies, then originals, nearest
   the playhead first, 6 at a time, with 1-hour per-hash tokens.
5. Scratch recording: the engine worklet copies one input channel into a
   ring; the take is shifted by the calibrated (or estimated) latency,
   stored as 24-bit FLAC and uploaded like a dropped file.

## CI and deploy

`CI` runs on every push and pull request (Linux only): engine native tests,
engine Wasm build, Rust fmt, clippy and tests, web and edge builds, and the
whole-stack smoke test. `Deploy staging` runs after CI passes on `main`.
See [deploy/STAGING.md](deploy/STAGING.md).
