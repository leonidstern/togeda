# How the code is laid out

| Path | What | Language |
|---|---|---|
| `native/` | All the C++ in one CMake tree, a library per folder (see [bridge.md](bridge.md)): `rt` the audio engine, `media`, `io`, `plugin_host`, `services`, `wire`, `base`, `capi` (the GPUI app's C interface), `helpers`, `tools`, `tests` | C++20, Objective-C++, CMake |
| `native/media`, `native/tools/daw_media.cpp` | Media library (decode, SHA-256, peaks, Opus proxies, FLAC takes, latency calibration): in the Togeda app's media connection, `daw-media` for media-jobs | C++20; dr_libs (MIT-0), libopus and libFLAC (BSD) |
| `crates/` | The native Mac editor and its tools: the GPUI editor, the project reader and writer, the Rust `togeda` command line, the engine and Swift shell glue; one Cargo workspace at the root, see [native.md](native.md) | Rust, Swift |
| `services/api` | REST API, runs `db/migrations` at start-up; a project's docs (`docs.rs`) | Rust |
| `services/media-jobs` | Upload verification, peaks, Opus proxies (runs `daw-media`); daily storage cleanup (trash after 30 days, unused blobs, stale uploads) | Rust |
| `services/common` | Shared start-up code (logging, `/healthz`, shutdown), sign-in, the docs' history and packing (`history.rs`) and comment rules (`comments.rs`) | Rust |
| `web/` | The pages browsers open: listen, review, album, waitlist, sign-in (React with React Aria, styled with Tailwind 4; colours in `src/theme.css`) | TypeScript, Vite |
| `edge/media/` | The only door to R2: token-checked downloads (CD-83), uploads to staging (CD-78), internal routes for media-jobs and the api | TypeScript, Cloudflare Worker |
| `edge/pages/` | Pages Functions for the web app: a pasted `/p/…` or `/r/…` link gets preview tags (project name, who shared it, the card the sharer's page drew, `web/src/shareCard.ts`) from the api (`services/api/src/links.rs`) | TypeScript, Cloudflare Pages Functions |
| `web/src/arrange/` | What the listen and review pages read of a project: `model.ts` (the shared document), `collab.ts` (comments), `ui/` (the Chat panel, menus, toasts) | TypeScript |
| `web/src/media/` | The listen and review pages' media client: the mix stream, voice notes and their uploads | TypeScript |
| `web/src/arrange/dawproject/` | DAWproject (.dawproject) import, and export for `togeda export --dawproject` (not in the page since 2026-12-01): reader, writer, plug-in presets, import report; stretched clips render with Signalsmith Stretch (MIT, vendored in `native/third_party/signalsmith`) | TypeScript, C++ |
| `web/src/arrange/aaf/` | AAF import and export (Premiere Pro, Media Composer, Resolve, Pro Tools): compound file and AAF object reader and writer (the object model and MetaDictionary from pyaaf2's model, MIT), the sequence as a plan, embedded audio as WAV, placement by timecode; export writes the project as a sequence with mono 24-bit WAVs inside | TypeScript |
| `db/migrations/` | Postgres schema, in schema `daw` | SQL |
| `web/src/app.ts (deleted with the web editor)` | The page inside the Togeda window: the Mac menu bar | TypeScript |
| `deploy/` | Staging setup and Railway service configs | |
| `docs/guide/` | The user guide, published at https://togeda.app/docs by `docs/site/build.mjs` | Markdown |


The native Mac app (editor, engine, Swift shell, helpers) is described in [native.md](native.md).

Specs live in [docs/specs](../specs/README.md);
requirement IDs such as CD-54 or ENG-87 in code comments point there.

## The listen page

A project link (`/p/<id>`) is served by `arrange.html`, which loads `listen/boot.ts` and then the listen view,
`listen/main.tsx` (page `listen/App.tsx`, bar and stage `listen/Listen.tsx`, the mix's `<audio>` in
`listen/player.ts`). The web editor, its timeline (CanvasKit), engine client and bridge client are deleted
(2026-12-02): making happens in the Togeda app. The view shares the model, `collab.ts`, `ui/Collab.tsx` and
`listen/docs.ts` (Loro over api calls) with the review pages; the comments' panel reads `LISTEN` from `listen/player.ts` for a
version's Listen.

## Sharing: a project's docs over api calls

A project is two Loro documents (CRDT): the project and its comments. Since
2026-12-03 there is no relay and nobody else edits a project (Leo: sharing is
for listening and reviewing). The owner's Mac sends the project doc; anyone
who may comment sends their comments; everyone reads both by asking now and
then (`services/api/src/docs.rs`, Rust client `crates/sync/src/docs.rs`, page
`web/src/listen/docs.ts`):

- `POST /v1/projects/{id}/docs/{project|comments}/updates`: one Loro update
  (at most 1 MB; bigger histories go in pieces). The project doc only from
  its owner, the comments doc from anyone who comments, under the comment
  rules (CD-90, `services/common/src/comments.rs`). It must start where the
  server's copy ends (else 409 `{error: "missing", vv}`: send from there),
  a peer belongs to the first user who sent it (CD-55), and it is written to
  `update_log` under the project's advisory lock before the answer
  `{seq, vv}`.
- `GET …/updates?after=<seq>`: the rows after a seq (304 when none,
  `{reset: true}` when they were packed away), or `?vv=<hex>`: what a doc at
  that version vector lacks, with the server's version vector.
- `GET /v1/projects/{id}/snapshot` says its seq in `X-Seq`, where a page's
  asking starts.

The Mac app (`crates/app/src/push.rs`) sends the owner's project as it is
saved: after each Save (`EditDoc::saves_done`), after Put Online, a named
version or Send for Review, and when the window closes, always only up to the
last Save (`EditDoc::saved_song_vv`, `sync::docs::push_upto`), never unsaved
edits; its own comments
within 2 s; and asks for both docs every 15 s in front, 60 s behind. The
status line says "Online copy up to date", "Sending…" or "Offline". The listen
page asks every 15 s while in front and sends its comments within half a
second. Docs stay open in the api's memory for a while and are caught up from
the rows after their seq before each use. Plug-in slots, racks, Session View
slots and warp markers are stored as flat keys, so edits from two of the
owner's Macs merge.

Delete Time and Insert Silence don't rewrite positions: they add to a root
counter `dt:<id>` per clip, section and automation point, and a position is
the stored value plus that counter (`model.ts` shifts). Two at once both apply,
and a move made meanwhile stores its place less the counter, so it keeps both.
A Touch or Latch pass and Write to Selection also write their range to
`autoWr`; points someone else wrote in it at the same time stay hidden until
the next edit of that lane deletes them.

### Keeping the database small

- **Packed history (CD-58).** Every change is written to `update_log`.
  Once 1,000 rows are past the newest snapshot, the api (on a task of its own,
  `common::history::pack`) writes the whole document with its history to R2
  (`doc/<project>/<doc>/<seq>`, through the edge's internal routes), reads it
  back, opens it in a fresh document and checks it holds every change, and
  only then records it in `snapshots`, under the project's advisory lock
  (nothing happens when another pack recorded a newer one meanwhile). Two
  generations stay, as Ardour keeps a .bak: the new snapshot, the one before
  it and every row after that one; older snapshots and rows go in the same
  transaction. The api opens the newest snapshot plus the rows after it;
  when that snapshot won't open, it opens the one before plus its rows and
  logs "FELL BACK", and the next pack writes a good one
  (`services/common/src/history.rs`). 1,200 small edits are
  about 290 KB as rows and 17 KB packed.
- **Versions** are positions in that history: `versions.vv` is the version
  vector at the version (CD-69). A named version gets it from the open
  document under the project's lock (a version saved offline brings its own);
  versions from before that get it when the history is packed. A preview loads
  the snapshot and checks out at `vv`. There are no server auto versions since
  2026-12-03 (Leo, pick 1a: the app keeps its own); packing still thins old
  ones to the last one per day after 30 days (CD-74).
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
lanes, gain lines and clips with `crates/snapshot`, and one
`daw_project_load` call reads them; the engine skips bytes equal to the last
ones it played (unless a source or a live drag changed since). Fill runs
inside `model.reading()`, so the tempo map and song settings are read once,
not once per clip (2,000 clips: about 6 ms per edit, was 24 ms).
Warped clips are rendered ahead in a worker (`crates/snapshot/src/warp.rs`,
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
   and marks the blob ready; the app and pages see it at their next
   `/v1/blobs/status`. The 160 kbps Opus proxy (`opus-v1`) only helps other computers load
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
   video in `web/src/arrange/video-worker.ts (deleted with the web editor)` (WebCodecs decode, scaled to at
   most 720 lines, H.264 with mp4-muxer, every frame at its own time), hashes
   it and uploads it like audio with `kind: "video"` (blob kind `video`,
   migration 0008). media-jobs checks the hash and the ftyp box and makes no
   peaks or proxy. The project names it in `videoCopy`; collaborators
   download it once and keep it in OPFS (`picture/<project>/<hash>.mp4`).

