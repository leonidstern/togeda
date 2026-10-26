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
| `services/relay` | Sync relay: WebSocket rooms (section 6 of collab-data) | Rust |
| `services/api` | REST API, runs `db/migrations` at start-up | Rust |
| `services/media-jobs` | Upload verification, peaks, Opus proxies | Rust |
| `services/common` | Shared start-up code (logging, `/healthz`, shutdown) | Rust |
| `web/` | Thin shell: panels, menus, sign-in, networking | TypeScript, Vite |
| `edge/media/` | Token check and range reads in front of R2 (CD-83) | TypeScript, Cloudflare Worker |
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
mkdir -p web/public/engine && cp build-wasm/daw_engine.{js,wasm} web/public/engine/

# Services (each serves GET /healthz)
cd services
PORT=8080 cargo run -p relay
PORT=8081 DATABASE_URL=postgres://postgres@localhost/postgres cargo run -p api

# Web app (dev server sends COOP/COEP, so SharedArrayBuffer works)
cd web && cp .env.example .env.local && pnpm install && pnpm dev

# Whole-stack check in headless Chromium
cd web && pnpm build && pnpm preview & node scripts/smoke.mjs http://localhost:4173/
```

The page at `/` is a staging check for now: it shows cross-origin
isolation, api and database health, the relay connection, sign-in, and
plays a test tone through the Wasm mixer on its worklet thread.

## CI and deploy

`CI` runs on every push and pull request (Linux only): engine native tests,
engine Wasm build, Rust fmt, clippy and tests, web and edge builds, and the
whole-stack smoke test. `Deploy staging` runs after CI passes on `main`.
See [deploy/STAGING.md](deploy/STAGING.md).
