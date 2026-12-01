# How the code is laid out

| Path | What | Language |
|---|---|---|
| `native/` | All the C++ in one CMake tree, a library per folder (see [bridge.md](bridge.md)): `rt` the audio engine, `media`, `io`, `plugin_host`, `services`, `wire`, `base`, `capi` (the GPUI app's C interface), `helpers`, `tools`, `tests`, and `old_app` (the web-view app until it goes) | C++20, Objective-C++, CMake |
| `native/media`, `native/tools/daw_media.cpp` | Media library (decode, SHA-256, peaks, Opus proxies, FLAC takes, latency calibration): in the Togeda app's media connection, `daw-media` for media-jobs | C++20; dr_libs (MIT-0), libopus and libFLAC (BSD) |
| `crates/` | The native Mac editor and its tools: the GPUI editor, the project reader and writer, the Rust `togeda` command line, the engine and Swift shell glue; one Cargo workspace at the root, see [native.md](native.md) | Rust, Swift |
| `services/relay` | Sync relay: WebSocket rooms (section 6 of collab-data) | Rust |
| `services/api` | REST API, runs `db/migrations` at start-up | Rust |
| `services/media-jobs` | Upload verification, peaks, Opus proxies (runs `daw-media`); daily storage cleanup (trash after 30 days, unused blobs, stale uploads) | Rust |
| `services/common` | Shared start-up code (logging, `/healthz`, shutdown) | Rust |
| `web/` | Shell: panels and menus (React with React Aria, styled with Tailwind 4; colours in `src/theme.css`), the CanvasKit timeline, sign-in, networking | TypeScript, Vite |
| `edge/media/` | The only door to R2: token-checked downloads (CD-83), uploads to staging (CD-78), internal routes for media-jobs, the relay and the api | TypeScript, Cloudflare Worker |
| `edge/pages/` | Pages Functions for the web app: a pasted `/p/…` or `/r/…` link gets preview tags (project name, who shared it, the card the sharer's page drew, `web/src/shareCard.ts`) from the api (`services/api/src/links.rs`) | TypeScript, Cloudflare Pages Functions |
| `web/src/arrange/` | The project page: `main.tsx` (commands, drags, sync), `model.ts` (the shared document), `canvas.ts` (timeline) and `peaks.ts` (its waveform levels), `ui/` (panels), `session.ts` and `launcher.ts` (Session View), `warp.ts` and `warpmap.ts` (warping), `bridge/` (the Togeda app's client) | TypeScript |
| `web/src/media/` | Audio pipeline in the browser: import, upload, cold-open loading, scratch recording | TypeScript |
| `web/src/arrange/dawproject/` | DAWproject (.dawproject) import, and export for `togeda export --dawproject` (not in the page since 2026-12-01): reader, writer, plug-in presets, import report; stretched clips render with Signalsmith Stretch (MIT, vendored in `native/third_party/signalsmith`) | TypeScript, C++ |
| `web/src/arrange/aaf/` | AAF import and export (Premiere Pro, Media Composer, Resolve, Pro Tools): compound file and AAF object reader and writer (the object model and MetaDictionary from pyaaf2's model, MIT), the sequence as a plan, embedded audio as WAV, placement by timecode; export writes the project as a sequence with mono 24-bit WAVs inside | TypeScript |
| `db/migrations/` | Postgres schema, in schema `daw` | SQL |
| `native/old_app/` | The old Togeda.app: the Togeda window in Apple's web view and its page server, on the same services (see [bridge.md](bridge.md)); goes when the GPUI app covers it | Objective-C++ |
| `web/src/app.ts`, `localProjects.ts`, `outbox.ts`, `kept.ts` | The page inside the Togeda window: the Mac menu bar, projects only on this computer until Share puts them online, api calls kept until online, presets kept on the Mac | TypeScript |
| `web/scripts/agent/` | Togeda for agents: `togeda-agent` (CLI) runs the Mac app headless, see [agents.md](agents.md) | JavaScript |
| `deploy/` | Staging setup and Railway service configs | |
| `docs/guide/` | The user guide, published at https://togeda.app/docs by `docs/site/build.mjs` | Markdown |


The native Mac app (editor, engine, Swift shell, helpers) is described in [native.md](native.md).

Specs live in [docs/specs](../specs/README.md);
requirement IDs such as CD-54 or ENG-87 in code comments point there.

## The listen page

A project link (`/p/<id>`) is served by `arrange.html` for everyone, but `arrange/boot.ts` decides before it
loads anything heavy (`listen/decide.ts`): a browser gets the listen view, the Togeda window, a version's
preview and a dev user on the local stack (`?listen` there shows the view) get the editor. The listen view is its
own entry, `listen/main.tsx` (page `listen/App.tsx`, bar and stage `listen/Listen.tsx`, the mix's `<audio>` in
`listen/player.ts`): it never imports `arrange/main.tsx`, the timeline (CanvasKit), the engine or the bridge client.
It still shares the model, `collab.ts`, `ui/Collab.tsx` and `sync/client.ts` (Loro) with the editor. The service
worker's file list leaves out the editor chunk and CanvasKit (`vite.config.ts` offline plugin). The editor has no
listen branches; the comments' panel reads `LISTEN` from `listen/player.ts`, which only the listen entry sets.

## Collaboration

A project is one Loro document (CRDT). Each browser edits its own copy and
sends changes through the relay (`services/relay`), which keeps the document
in Postgres and passes changes to everyone in the room. Presence (cursors,
playheads) goes through the same socket. A browser alone in a project sends
no presence (joining says it once, and it all goes out when someone comes),
sends its edits together at most every 2 s, and a tab hidden for 10 minutes
with everything saved closes its sockets until it's shown, so the relay can
unload the room (`web/src/sync/client.ts`). Plug-in slots, racks, Session View
slots and warp markers are stored as flat keys so that edits by two people at
once merge instead of overwriting each other.

The relay passes each change on as soon as it has checked it, and writes it
to Postgres behind that: one writer task puts everything in flight (all rooms,
and every change a busy room took meanwhile) into one statement. The sender's
ack, and so its "Saved", comes only after the write; until then the change
stays in its IndexedDB and goes again after a reconnect. Presence never waits
for a write, and history packing runs off the room's task. Moves in a
plug-in's own window (12-20 a second) are committed and stored locally as
they come, but go out to the relay together at most every 250 ms, the last
one 250 ms after the last move (`SyncClient.sendSlowly`, `bridge/panel.ts`
saveParam).

Delete Time and Insert Silence don't rewrite positions: they add to a root
counter `dt:<id>` per clip, section and automation point, and a position is
the stored value plus that counter (`model.ts` shifts). Two at once both apply,
and a move made meanwhile stores its place less the counter, so it keeps both.
A Touch or Latch pass and Write to Selection also write their range to
`autoWr`; points someone else wrote in it at the same time stay hidden until
the next edit of that lane deletes them.

### Keeping the database small

- **Packed history (CD-58).** Every change is written to `update_log`.
  After 1,000 changes, 10 minutes after the first new one, or when the room
  closes, the relay writes the whole document with its history to R2
  (`doc/<project>/<doc>/<seq>`, through the edge's internal routes), reads it
  back, opens it in a fresh document and checks it holds every change, and
  only then records it in `snapshots`, under the room's lease. Two
  generations stay, as Ardour keeps a .bak: the new snapshot, the one before
  it and every row after that one; older snapshots and rows go in the same
  transaction. A room (and a version preview in the api) opens the newest
  snapshot plus the rows after it; when that snapshot won't open, it opens
  the one before plus its rows, logs "FELL BACK", and the room packs a good
  one at once (`services/common/src/history.rs`). 1,200 small edits are
  about 290 KB as rows and 17 KB packed.
- **Versions** are positions in that history: `versions.vv` is the version
  vector at the version (CD-69). The relay sets it for auto versions; named
  versions from the api get it when the history is packed (both take the same
  advisory lock). A preview loads the snapshot and checks out at `vv`.
  Packing also thins auto versions older than 30 days to the last one per day
  (CD-74); named and restore versions stay.
- **Plug-in settings** are stored in R2 by SHA-256 (`fx/<project>/<hash>`,
  `PUT|GET /v1/projects/{id}/fx-states/{hash}`), and a slot keeps only the
  hash (`sh`). Offline, or without the bucket (local dev), the blob goes
  inline (`state`) as before; older projects keep theirs until the next save.
- Without `MEDIA_EDGE_URL` (local dev, CI) nothing is packed and settings stay
  inline.

## Engine

The arranger engine (`daw_arrange`) is native C++ (no WebAssembly or AudioWorklet
since 2026-11-30): it runs in the Togeda app and renders the
project at 48 kHz from a snapshot the main thread sends after each change.
The snapshot goes over as one block of bytes (ENG-123, layout in
`native/include/daw/snapshot_io.h`): `Engine.fill` writes tracks, sends,
lanes, gain lines and clips with `web/src/arrange/snapshot.ts`, and one
`daw_project_load` call reads them; the engine skips bytes equal to the last
ones it played (unless a source or a live drag changed since). Fill runs
inside `model.reading()`, so the tempo map and song settings are read once,
not once per clip. `web/scripts/snapshot-bench.mjs` times it (2,000 clips:
about 6 ms per edit, was 24 ms).
Warped clips are rendered ahead in a worker (`web/src/arrange/warp.ts`,
Signalsmith Stretch); Complex warps also stream live from the app's warp workers
while that render is made. Tracks with plug-ins send their audio to Togeda
Bridge and play its processed audio a few blocks later, aligned to the
sample. Rendering ahead for Bridge is bounded per quantum: each lane renders
its steady share, and the cue at Play or a locate (and catching up when a
lane runs short) comes out of one shared budget of track-frames
(`BridgeStreams::kCatchUp`), so a plug-in on Main no longer renders 0.5 s of
the whole mix in one 2.67 ms quantum. A loop change starts a lane's stream
again only when the audio already sent can't follow it.

(The page's disk streamer was removed with the Wasm engine, 2026-11-30: the Togeda app plays long files from disk, see bridge.md.)

## Audio pipeline

1. Drop a file: the media worker hashes it (SHA-256, CD-76), keeps the
   original in OPFS, decodes it at the device rate into the OPFS cache and
   builds peaks. The clip can play at once, offline too.
2. `POST /v1/blobs/check` answers `have` (the user already proved they have
   these bytes) or `upload` with a session. Bytes go to the media edge at
   `staging/<upload>`: one PUT up to 16 MiB, else 8 MiB parts, resumable
   after a reload. `POST /v1/blobs/{hash}/complete` queues verification.
3. media-jobs streams the staged copy, checks the hash, runs `daw-media` for
   format and peaks (`peaks-v1`), copies the original to its content key,
   and notifies; the relay sends a `BLOB` frame to every room that uses the
   hash. The 160 kbps Opus proxy (`opus-v1`) only helps other computers load
   fast, so it is made only for a file of a shared project (another member
   or a share link that's on; `project_shared` in db/migrations/0017):
   with the peaks when the project is already shared, else when it becomes
   shared (`queue_proxies` fills `proxy_jobs`, and media-jobs reads the
   original back through the edge). `blobs.proxy` says it was made.
4. Cold open: peaks for visible clips, then proxies, then originals, nearest
   the playhead first, 6 at a time, with 1-hour per-hash tokens. A file with
   no proxy yet loads its original, and asks for the proxy again (5 s, then
   less often, for about 6 minutes) while the original is still coming: the
   first collaborator usually opens right after the share that queued it.
   A stored proxy's meta takes the source's rate and length from its header,
   so it plays (and draws its waveform) until the original replaces it.
5. Scratch recording: the app's engine copies one input channel into a
   ring; the take is shifted by the calibrated (or estimated) latency,
   stored as 24-bit FLAC and uploaded like a dropped file.
6. Picture copies (video design B): Share Copy makes a copy of the linked
   video in `web/src/arrange/video-worker.ts` (WebCodecs decode, scaled to at
   most 720 lines, H.264 with mp4-muxer, every frame at its own time), hashes
   it and uploads it like audio with `kind: "video"` (blob kind `video`,
   migration 0008). media-jobs checks the hash and the ftyp box and makes no
   peaks or proxy. The project names it in `videoCopy`; collaborators
   download it once and keep it in OPFS (`picture/<project>/<hash>.mp4`).

