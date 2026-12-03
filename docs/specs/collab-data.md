# Browser DAW: Collaboration and data spec

Version 0.2, 2026-10-26. Revised after `critique-collab-data.md` (review log at the end). Sibling specs: `product-ux.md` (IDs `PUX-n`) and `engine-media.md` (IDs `ENG-n`). Requirement IDs here are `CD-n`; IDs from v0.1 keep their numbers, new ones start at CD-122. "R1" is the first release, "R2" the second release (rest of v1), "R1.x" a later R1 update, "V2" version 2. Each requirement has an acceptance test ("AC").

**Roadmap change 2026-10-26.** The product is now jam-first (brief update of 10:31, awaiting Leo's confirmation; treated as the working plan). In-browser recording and MIDI (piano roll, synth, drum sampler) move to the second release. The new `jams.md` (IDs `JAM-n`) adds jam upload, jam-to-song tools and the exporter plug-in to the first release. Sections here are not rewritten; only requirements that contradicted `jams.md` were adjusted, with their IDs unchanged: CD-8 (new `jam` root), CD-15 (genesis without a MIDI track in R1), CD-80 (server-made conformed jam tracks count as verified) and CD-85 (recorded takes are R2).

**MVP decisions, Leo 2026-10-26 11:46:** (1) Takes are in the MVP as a first-class object: several takes per part (uploaded or exported), labelled by who played or sent them, quick audition, one chosen per section; the data model's clip `takes` (CD-11) is the basis. (2) Live co-editing cursors stay in the MVP ("seems fun"), despite the simulated producer panel calling them unneeded. (3) A test with 6-9 real songs before building the editor is a maybe. (4) Leo 11:47: a simple in-browser scratch recording IS in the MVP: one mono take over playback, on a laptop or phone, saved as a new take; no effects or monitoring tricks; latency calibration as in the recording sections. Fuller recording (loop takes, multi-input) stays in the second release.



**Hosting, Leo 2026-10-26 16:14 (answers Q13):** Postgres and auth on Supabase (its auth replaces our own auth service, CD-93 item 2); relay, api and media-jobs as containers on Railway (one instance each at first; room leases still apply when scaled); audio blobs on Cloudflare R2; web app on Cloudflare Pages or Railway with COOP/COEP. Supabase Realtime and Supabase Storage are not used.

## Summary

Each project is two Loro CRDT documents: a project doc (tracks, devices, clips, notes, tempo, markers) and a small comments doc. Every client keeps a copy of both in IndexedDB and edits locally first. A Service Worker caches the app, so a project opens and plays with no network. Clients sync through one relay room per project: a Rust service with native Loro that checks permissions, writes each update to Postgres, and only then forwards it and acks it. Loro peer IDs are bound to users, so offline edits sync after reloads and history shows who did what. Concurrent edits merge without dialogs; for each kind of edit we state who wins. Undo is per user (Loro UndoManager). Presence travels on the same WebSocket and is never stored. Audio is stored once under its SHA-256 hash; a project may only reference a hash its users have proved they hold. Cold open loads a small shallow snapshot, waveform peaks, then compressed Opus proxies, then originals. The server keeps full history; versions are pointers into it. A 32-track reference project costs about one US cent a month to store. R2 adds sends, scenes, DAWproject export and voice-chat signalling.

---

## 1. Principles and terms

- CD-1. Local first. Every edit is written to the local doc and to IndexedDB before any network work. AC: with the network blocked, 50 edits survive two tab reloads and then all 50 reach a collaborator (PUX-51).
- CD-2. Star topology. Clients talk only to the relay, never to each other (R2 voice is the one exception). AC: a network capture of a 3-user session shows only connections to our domains (plus TURN/STUN once voice is on).
- CD-3. The server is the authority for permissions and durability, not for content. It never rewrites a client's edit; it accepts or rejects whole updates. AC: a fuzz test of 10,000 accepted updates shows that the server doc equals the union of the clients' updates.
- CD-4. Units match ENG-25: positions and lengths in ticks at 960 PPQ (integers), source positions in source frames (integers), gain in dB (float, -inf stored as -200), pan -1.0 to +1.0, tempo in BPM. AC: the schema validator rejects a float tick or a pan of 1.2.
- CD-5. IDs. Every object we create (clip, note, marker, comment) gets a random 96-bit ID, written as 16 base64url characters. Tracks and devices use Loro Tree node IDs. IDs are never reused, except that a restore (CD-72) re-creates a purged object under its old ID. AC: 10 million generated IDs, no duplicate.
- CD-6. The Loro doc lives on the main thread in R1, next to the model bridge (ENG-110) and the UndoManager. During editing and playback no Loro task may run over 16 ms on machine A; reconnect imports run in slices of about 8 ms (CD-65). The cold-open import (CD-52) happens before the project is interactive and has its own target. AC: a performance trace of a 2,000-update reconnect during playback shows no Loro task over 16 ms. If it fails, move Loro to a worker (Q3).

## 2. Project data model (Loro schema)

### 2.1 Two documents

- CD-7. Each project has a project doc (editors write) and a comments doc (commenters and editors write). They sync on the same connection but are separate Loro docs. AC: a commenter's update to the project doc is rejected; to the comments doc it is accepted.
- CD-8. Only these root containers exist in the project doc. Clients ignore unknown roots. Loro finds root containers by name, so a later release can add a root without a migration conflict. AC: a doc with an extra root `xyz` loads without error in an older client.

| Root | Loro type | Contents |
|---|---|---|
| `meta` | Map | `schema` (int), `ppq` (960), `createdAt` (ms), `masterId` (tree ID), `rate` (44100 or 48000, default 48000, PUX-11, PUX-155), `bpm` (20-999, PUX-72), `sig` (`[numerator, denominator]`), `keepTime` (bool, true in jam and exporter projects: a tempo change keeps audio clips' time in seconds, jams.md JAM-50, PUX-72); R2: `launchQ` (global launch quantize, default 1 bar, PUX-221, ENG-30) |
| `structure` | Tree | Ordered track nodes at the top level; device nodes as children of their track |
| `clips` | Map of Map | `clipId → clip` (flat; the clip says which track it is on) |
| `markers` | Map of Map | `markerId → {tick, name, color}` (PUX-77) |
| `scenes` | MovableList | R2: ordered scene IDs |
| `sceneData` | Map of Map | R2: `sceneId → {name, color}` |
| `slots` | Map | R2: `"trackId/sceneId" → clipId` |
| `jam` | Map | jam projects only (jams.md JAM-52): `id`, `mode`, `recorder`, `startedAt`, `sections`, `bounds`, `players`, `highlights` |

- CD-9. Track node data (Map): `kind` ("audio", "midi", "master"; R2 "return"), `name` (max 64 chars), `color` (palette index 0-31), `volumeDb`, `pan`, `mute` (shared), `deleted` (null or `{by, at}`). R2 sends are flat keys `send:<returnId> → [db, pre]`, not a nested container (CD-14). AC: schema test lists exactly these keys.
- CD-10. Device node data (Map): `type` ("eq", "comp", "reverb", "delay", "synth", "drums", "limiter" on master only; V2 "plugin"), `typeVersion` (int), `on` (bool), `preset` (string or null), `params` (Map `paramId → number`, in the parameter's own unit such as dB, Hz, ms or %, never normalized; ENG-39), `deleted`. Drum devices also have `samples` (Map `pad index → hash`, ENG-40). V2 plug-in state is a blob hash in `state`. AC: every device in engine-media section 9 round-trips through the schema with no loss.
- CD-11. Clip (Map): `kind` ("audio" or "midi"), `span` (one atomic value), `name`, `color`, `mute`, `gainDb`, `ct` (creation order, CD-28), `deleted`, plus kind-specific keys. AC: schema test.
  - Audio `span`: `{t: trackId, s: startTick, o: sourceOffsetFrames, n: lengthFrames}` (ENG-31, ENG-32: in R1 the tick length is derived). Audio keys: `blob` (hash), `ch` (null for all channels, else the source channel index; set for files with more than 2 channels, PUX-80, ENG-31), `fades` `[inLen, outLen (source frames), inShape, outShape ("lin" or "eqp", ENG-31)]`, `loop` `[on, startFrame, endFrame]`, `takes` (loop-recorded clips only: array of pass start frames in the source) and `take` (index into `takes`, PUX-101). The model bridge gives the engine source offset `takes[take] + o`. R2 warp: `warp` `[mode, pitch, formants]` and flat keys `wm:<frame> → tick` for warp markers.
  - MIDI `span`: `{t: trackId, s: startTick, o: contentOffsetTicks, l: lengthTicks}`. MIDI keys: `loop` `[on, startTick, endTick]`, `notes` (Map `noteId → [start, length, pitch, velocity, flags]`), `cc` (Map `"pb"|"cc1"|"cc64" → Map tick → value`, ENG-35).
  - R2 session clip `span`: `{t: trackId, sc: sceneId, o, l or n}`.
- CD-12. **Replaced 2026-10-26 by `automation.md` AUT-10 to AUT-12** (root `autoPts`, track keys `auto:<target>`). Old text: Later, not R1 (PUX-126, PUX-72): automation lanes and a tempo or time-signature map, each as a new root. Their points get their own IDs (`pointId → [tick, value, curve]`), so two users moving one point leave one point. No AC in R1.
- CD-13. Values that must change together are one atomic value under one Map key: clip `span`, note, fades, loop, takes, warp settings. Fields that people change independently get their own key. AC: concurrent left-trim by A and move by B on one clip never produces a clip with A's offset and B's start (CD-22 test).
- CD-14. Nested containers are created only together with a new object (new clip, new device). Fields added to existing objects in any later schema are flat keys or atomic values, never new containers, and migrations never add containers to existing objects. Reason: two concurrent creations of a child container at one Map key leave one of them invisible, and an offline older client keeps creating objects without the new container. AC: a lint flags `setContainer` outside object constructors.
- CD-15. Genesis. The server creates every new project doc from a fixed genesis peer: master track (no limiter in the MVP; README "MVP export"), one audio track (PUX-11; a MIDI track joins genesis in R2), `meta` with 120 BPM, 4/4, 48 kHz. Jam and exporter projects use the jam genesis instead (jams.md JAM-50). AC: two users who open a brand-new project at the same second see one master and one audio track.
- CD-16. Size limits, enforced by the client and checked by the server: 256 tracks, 8 devices per track and on master (PUX-123, ENG-51), 20,000 clips, 50,000 notes per clip, 1,000 markers, project doc snapshot 64 MB. AC: an update that would cross a limit is rejected with `limit_exceeded` and the client shows "Sync problem".
- CD-17. Schema versions. `meta.schema` is an integer. A client refuses new edits on a doc whose schema is newer than it knows and shows "This project needs a newer version. Reload." It still sends the changes it had already queued. Within the product's life, changes are additive: new keys with defaults, never renamed or retyped keys. AC: an old client with 5 queued edits opens a newer doc; the 5 edits reach the server, then the client is read-only and shows the message.

### 2.2 Comments doc

- CD-18. Comments doc root: `comments` (Map `commentId → comment`). Comment (Map): `author` (user ID), `at` (ms), `body` (max 4,000 chars), `mentions` (user IDs), `anchor`, `resolved` (null or `{by, at}`), `editedAt`, `deleted`, `replies` (Map `replyId → {author, at, body, mentions, deleted}`). AC: schema test.
- CD-19. Anchors: `{k: "clip", clip: clipId, dt: ticks from clip start}` or `{k: "time", s: startTick, e: endTick or null, track: trackId or null}`. A clip anchor follows the clip's `span`. A soft-deleted clip keeps its last `span`, so the comment stays put (PUX-134). Before the server purges a clip (CD-27), it rewrites its comments to time anchors. AC: delete a clip with a comment, purge it; the comment stays at the same bar.

### 2.3 Local-only data

- CD-20. Not in any CRDT, stored per user per device in IndexedDB, exactly the PUX section 1.1 list: solo, arm, track input channel, monitoring, metronome, count-in, snap value and on/off, zoom and scroll, track height, fold, loop region and on/off, playhead, Session launches, open panels and sizes, computer-keyboard MIDI mode, MIDI input device, audio devices, latency calibration (ENG-77), freeze (PUX-127). AC: A solos, folds a track, changes snap and moves the loop region; B sees none of it.

### 2.4 Migrations

- CD-21. When a room loads a doc with an older schema, the server applies the migration as one commit from its own peer, then bumps `meta.schema`. Migrations are idempotent, and the server re-runs them after importing any update from a client that joined with an older schema. Clients never migrate. AC: (a) two R1 clients and one R2 client open an R1 project at once: exactly one set of return tracks; (b) an R1 client creates 3 tracks offline after the R2 migration and syncs: all 3 accept sends.

## 3. Conflict rules for concurrent edits

General rule: Loro Map keys are last-writer-wins by Lamport timestamp, ties broken by peer ID; every client gets the same result. Keys are designed (CD-13) so a "win" is always a whole meaningful value. No merge dialogs (PUX-54).

- CD-22. Two people move or trim the same clip: one `span` wins whole. The other user sees the clip jump to the winning place within 500 ms. AC: 100 runs with random delivery order; all clients end with the same `span`, equal to one of the two inputs.
- CD-23. Two people edit different fields of one clip (A renames, B moves): both apply. AC: scripted test.
- CD-24. Delete vs edit on a clip: delete is a soft delete (`deleted = {by, at}`), so B's concurrent edit is kept in the hidden clip. If A undoes the delete, or B uses Restore (CD-66), the clip comes back with B's edits. AC: A deletes clip X while B (offline) adds 5 notes to X; after sync X is hidden; A undoes; X shows with B's 5 notes.
- CD-25. Delete vs edit on a track: same soft delete. Clips whose `span.t` is a deleted track are hidden, including clips B moved there concurrently. Undo of the track delete restores the track, its devices and all clips including B's. AC: scripted test of that sequence.
- CD-26. Deleting a track soft-deletes its clips in the same commit: one undo step, one change for others. AC: one commit; one undo restores everything.
- CD-27. Purge. Once a week the server permanently removes objects soft-deleted more than 30 days ago (one server commit). History still holds them. AC: a clip deleted 31 days ago is gone from the live doc and present in a 32-day-old version preview.
- CD-28. Overlapping clips on one track from concurrent edits are both kept. In the overlap, the clip with the larger `ct` (then the larger clip ID) plays and draws on top, in the engine and the renderer alike (ENG-34). A client sets `ct` = max(its clock in ms, highest `ct` on that track + 1), so a fast clock cannot keep winning against clips made after it was seen. My own drop on another clip trims it per PUX-71. AC: (a) A and B record on the same track at once; both clips exist; all clients play and draw the same one on top; (b) A's clock is 1 hour fast; B drops a clip over A's after seeing it; B's clip is on top everywhere.
- CD-29. Two people move the same track or device (Loro Tree move): one move wins; the tree never forms a cycle. Concurrent inserts at one position are both kept in a stable order. AC: 1,000 random concurrent moves; all clients converge and no device appears twice.
- CD-30. A device moved to another track while someone edits its parameters: the edit follows the device. AC: scripted test.
- CD-31. Parameters, mute, volume, pan: last writer wins. During a drag, values go to the local engine and to others as presence (CD-49); only the release value is committed, as one commit (ENG-113 does this). AC: A and B drag one fader at once; after both release, all clients show the same value within 500 ms (PUX-43); a 5 s drag adds exactly one undo step.
- CD-32. Notes: each note is one atomic value, so two people editing one note end with one whole version. Different notes never conflict. AC: 1,000 random note edits on two peers converge.
- CD-33. Tempo and time signature (R1: one value each in `meta`): last writer wins. AC: A sets 100 BPM and B sets 140 BPM at once; all clients show the same one.
- CD-34. Split during move: A splits clip X while B moves X. B's move or A's shortened `span` wins whole for X (CD-22); A's new right-hand clip Y keeps the position A gave it. Accepted as rare. AC: scripted test reproduces this outcome.
- CD-35. R2 Session slots: `slots` key `trackId/sceneId` is last-writer-wins. If two clips land in one slot, the loser's author's client moves its clip to the next empty slot below (only the author does this, so it happens once). AC: A and B drop clips into one empty slot at once; both clips end up visible in two slots.
- CD-36. Comments: replies never conflict (different keys). Resolve vs reply at once: both apply; the thread is resolved and holds the reply. AC: scripted test.
- CD-37. Render-time invariants. After every import the client checks for: clip on an unknown or deleted track, device whose track is deleted, slot pointing at a deleted clip. Each is hidden, never auto-repaired (except CD-35). AC: a corrupted-doc test set loads with no crash and hides exactly the broken objects.
- CD-38. Convergence test in CI: 5 simulated peers in native Loro, random edits from the full edit set, random delivery order and delays, random offline periods and reloads. After full delivery all docs have equal state hashes and pass CD-37. AC: 10,000 runs per CI build, zero failures.

## 4. Undo per user

Verified (loro.dev undo docs, 2026-10-26; confirmed by the critique): Loro's UndoManager undoes local operations only, has `maxUndoSteps` (default 100), `mergeInterval` (default 1000 ms), `excludeOriginPrefixes`, and `onPush`/`onPop` hooks. Its stacks clear if the peer ID changes.

- CD-39. One UndoManager per open doc per tab, `maxUndoSteps` 200, `mergeInterval` 0. One user gesture (drag, nudge, paste, dialog OK) is exactly one Loro commit, so one undo step. AC: drag a clip across 10 bars, Cmd+Z once, the clip is back.
- CD-40. Undo never touches collaborators' edits (PUX-6). AC: A moves clip X, B moves clip Y, A presses Cmd+Z: only X moves back.
- CD-41. Server commits (genesis, migration, purge) use origin `sys:` and are excluded from undo. A restore (CD-72) and a Restore of hidden items (CD-66) are normal user commits and undoable. AC: after a restore, Cmd+Z returns to the pre-restore state.
- CD-42. Selection is saved with each undo step (`onPush`) and restored on undo (`onPop`). AC: undo of a note move reselects those notes.
- CD-43. Undo stacks live in memory and clear on reload or tab takeover (PUX-55). AC: reload, Cmd+Z does nothing. Persisting them is Q4.
- Target rule, verify in the first spike (Q5): when my undo would revert a field a collaborator changed after my edit, undo skips that field and shows "Maya changed this since; nothing undone". If Loro cannot do this, R1 keeps Loro's default.

## 5. Presence and cursors

> Superseded 2026-12-03 (Leo: sharing is for listening and reviewing, nobody else edits a project): no presence,
> cursors or follow. CD-44 to CD-49 are history.

- CD-44. Presence uses Loro's EphemeralStore (exists in loro-crdt 1.5.9; behaviour under load unverified). One entry per connected tab. Nothing in presence is written to the CRDT. AC: after a 10-minute session with cursors moving, history contains no presence data.
- CD-45. Presence entry (msgpack, under 300 bytes typical): `user`, `peer`, `colorIdx` (0-11), `role`, `area`, `cursor`, `sel` (up to 64 object IDs, else `{count, first}`), `view` (`[startTick, endTick, topTrackId]`), `playhead` (`[tick, playing]`), `drag` (`{target, value}`), `rec` (`[{track, startTick, lenTicks}]` while recording, sent at 4 Hz, PUX-88), `idle` ("active", "idle", "away"). `cursor` depends on `area`: "arr" `[tick, trackId]`; "piano" `[clipId, tick, pitch]` (the clip ID lets PUX-41 show cursors only in the same clip); "mixer" `[trackId, y 0-1]`; "device" `[deviceId, paramId or null]`; "session" `[trackId, sceneId]`. AC: (a) cursors and selections land on the same object for a collaborator at another zoom level or mixer width; (b) B sees A's recording placeholder within 1 s of A starting (PUX-88).
- CD-46. Send rate: only changed fields, at most 30 updates per second, a heartbeat at least every 10 s. Entries expire 30 s after their last update. AC: cursor updates arrive at 20 or more per second with under 200 ms delay on a 50 ms RTT link (PUX-41); a killed tab's cursor disappears within 30 s.
- CD-47. The relay forwards presence at once without storing it, and drops presence from a connection over 60 messages per second. AC: 8 users at 30 Hz: forwarding delay p95 under 20 ms; with the CD-60 maximum (8 editors plus 50 viewers, all moving cursors) p95 under 50 ms.
- CD-48. Colours: on join the relay gives each user the lowest free index in the 12-colour palette, preferring that user's index from last time in this project; unique among present users (PUX-40). Over 12 users, colours repeat in join order. AC: 12 users join, 12 distinct colours; a rejoining user gets the same colour if free.
- CD-49. Drag previews (`drag`): receivers apply the value to their engine as a temporary value and drop it on release or after 1 s without update. AC: B hears A's fader move while A drags; after release, the committed value applies (ENG-112).

## 6. Sync protocol and relay

> Superseded 2026-12-03: the relay is gone. A project's two docs go over plain api calls (services/api/src/docs.rs,
> docs/dev/architecture.md "Sharing"): the owner sends the project doc, commenters send comments, everyone polls.
> CD-50 to CD-60 are history; CD-54 (written before acked), CD-55 (a peer belongs to its first user), CD-56 (an update
> starts where the server's copy ends) and CD-58 (packed history) still hold in the api.

- CD-50. Transport: one WebSocket per tab to `wss://sync.<domain>/v1`, binary frames, several docs per connection. Wire framing follows loro-protocol (MIT; 256 KiB max message, fragments for larger updates; its servers are described as minimal), with our own relay and auth in Rust. If the framing proves unfit in the first spike, we keep the message types on our own framing (Q6). AC: protocol conformance tests pass against our relay.
- CD-51. Message types:

| Message | Direction | Content |
|---|---|---|
| `join` | C→S | doc ID, version vector, protocol and schema version, own peer IDs with unacked changes |
| `joined` | S→C | role, colour, server version vector, missing updates (or "fetch snapshot over HTTP" if over 4 MB) |
| `update` | both | Loro update bytes, client sequence number |
| `ack` | S→C | sequence number, after the durable write |
| `reject` | S→C | sequence number, reason: `forbidden`, `forbidden_blob`, `limit_exceeded`, `bad_peer`, `missing_deps`, `invalid` |
| `presence` | both | EphemeralStore bytes |
| `role` | S→C | new role, or `revoked` |
| `blob` | S→C | blob state change (pending, uploading %, ready, failed) |
| `restore` | both | request or release the restore lock; reply `granted` or `busy` with holder name (CD-72) |
| `notify` | S→C | new notification (CD-125) |
| `voice.*` | both | R2 signalling (section 15) |
| `ping`/`pong` | both | every 20 s |

- CD-52. Cold open: the client fetches a shallow snapshot over HTTPS (`GET /v1/projects/{id}/snapshot`, brotli, cacheable by version), imports it, then joins with its version vector and gets only newer updates. The shallow root is the newest compacted snapshot that is at least 24 hours old, so normal concurrent edits always import (CD-75). AC: cold open of the reference project (CD-98) transfers and imports the doc in under 2 s on 50 Mbit/s on machine A.
- CD-53. Edits: the client commits locally, then at most every 50 ms sends `update` with its own changes only: it exports from a version vector that includes everything received from the server plus its own acked changes. The relay validates (CD-56), appends to Postgres (CD-54), imports, forwards to the other clients, then acks. AC: edit visible on another client in under 500 ms p95 on a 50 ms RTT link (PUX-4); relay processing including the write p95 under 30 ms.
- CD-54. Durability: no update is acked before it is in Postgres (synchronous commit). (Changed 2026-10-29, Leo's pick 2 of the performance check: the relay forwards an update before its write, so a room is no longer held to one commit at a time; the sender keeps it until the ack.) Originally: no update is forwarded or acked before it is in Postgres. The relay batches writes from all rooms on a node into one transaction at most every 10 ms (group commit). The status bar shows "Saved" only when every local change has an ack (PUX-50). AC: (a) kill the relay right after an ack; on restart the update is there; (b) kill the relay between receive and forward 1,000 times; no client ever holds another user's change that the server lacks.
- CD-55. Peer binding. Each browser profile uses one Loro peer ID per (user, project), stored in IndexedDB with the doc and used only by the tab holding the lock (CD-63). A peer ID is never reused without the local doc that holds its last counter: if local data is gone, or the tab had to steal the lock, it picks a fresh random 64-bit peer ID. The server binds an unknown peer to the signed-in user the first time it sees it, and rejects (`bad_peer`) any update with changes from a peer bound to another user. It reads the authoring peers with `decodeImportBlobMeta` (start and end version vectors; exists in loro-crdt 1.5.9). AC: (a) go offline, make 50 edits, reload twice, reconnect: all 50 reach a collaborator; (b) an update carrying another user's peer ID is rejected; (c) 3 users opening a project 10 times a day for 180 days add at most 3 peers per device.
- CD-56. Server validation: role (CD-87), size limits (CD-16), peer binding (CD-55), blob references (CD-80), comment rules (CD-90), and dependencies: an update whose changes depend on operations the server lacks is rejected with `missing_deps` (the client resends from the server's version vector) and raises an alert (CD-97). Invalid updates are rejected whole and never forwarded. AC: a viewer update via devtools is rejected and reaches no other client (PUX-31).
- CD-57. One room per project lives on one relay node, chosen by consistent hashing over the node list in Postgres. A node owns a room only through a lease row `(project, node, epoch)`; taking a room bumps the epoch, and every update write and compaction is conditional on the current epoch. A room holds both docs in memory, unloads after 5 minutes with no connections, and loads from snapshot plus update log. AC: (a) 3-node test: killing the owning node moves the room in under 10 s with no lost acked update; (b) partition test with two nodes believing they own one room: no acked update is lost.
- CD-58. Compaction: after 1,000 updates or 10 minutes with changes, the room writes a full Loro snapshot with history to object storage, reads it back, then deletes only update rows with sequence numbers at or below what the snapshot contains, under the current epoch. AC: the update log never exceeds 1,000 rows per project in a 1-hour soak test.
- CD-59. Capacity target per relay node (4 vCPU, 8 GB): 300 loaded rooms, 2,000 connections; room memory about 3x the doc snapshot. Estimates until load-tested (Q8). AC: load test report at the target with p95 forward delay under 50 ms, and Postgres commits per second and p95 commit time per node.
- CD-60. Max live collaborators per project: 8 editors or commenters with presence, 50 viewers. Viewers over 50 get the doc but no presence. AC: the 51st viewer receives updates; no 51st cursor appears. Final numbers after Q8.

## 7. Local persistence, offline and reconnect

- CD-61. IndexedDB store per project: `snapshot`, `updates` (append log of local and remote updates), `acked` (server version vector), `meta` (peer ID, role, last open, last synced time, unacked change count). The home page reads `meta` without loading the doc (PUX-7, PUX-10). Each commit is appended within 250 ms and never later than 1 s. AC: edit, kill the browser process 1 s later, reopen: the edit is there and the card shows "1 change only on this device".
- CD-62. Local compaction: when the log passes 500 entries or 5 MB, write a new snapshot and clear the log in one IndexedDB transaction. AC: a crash during compaction leaves the old or the new state, never neither (fault-injection test).
- CD-63. Multi-tab: one tab per project per browser profile holds the Web Lock `project:<id>`. A new tab asks the holder over BroadcastChannel; the holder flushes its pending writes, finishes or aborts compaction, stops audio, releases the lock and shows "Open in another tab. Use here?" (PUX-55). Only then does the new tab load IndexedDB. If no answer comes in 1 s, the new tab takes the lock with `steal: true` and a fresh peer ID (CD-55). "Use here" runs the same handshake the other way. AC: edit in tab 1 and open tab 2 within 100 ms, 500 times: no edit lost; after "Use here", the tab shows the other tab's edits within 1 s.
- CD-122. Offline app shell. A Service Worker precaches the app shell and `engine.wasm`, `render.wasm` and `media.wasm` for each release, and serves them with COOP `same-origin` and COEP `require-corp` intact. The previous release stays cached until the new one is fully cached. AC: in all four browsers, load once, go offline, quit the browser, reopen the project URL: `crossOriginIsolated === true` and the project plays. (Firefox and Safari unverified until tested, Q20.)
- CD-64. Offline: edits continue; status shows "N changes only on this device" (PUX-7). Projects marked "Available offline" (PUX-13) keep doc and all audio originals in IndexedDB/OPFS. AC: open a marked project with the network off after a browser restart; it plays.
- CD-126. Local audio retention. The engine never evicts `originals/` (ENG-52), so collab-data decides: an original is removed from OPFS only if the server holds it as verified (CD-79), it belongs to no project marked "Available offline", and storage use is over 80% of `navigator.storage.estimate()` after `cache/` eviction. Least recently opened project first. Which projects are marked by default is PUX Q24. AC: quota-limited profile with 3 projects, one marked: originals of the unmarked, least recent project go first; no unverified or marked original is ever removed.
- CD-65. Reconnect: backoff 1, 2, 4, 8, 16, 30 s with ±20% jitter, plus an immediate try on the `online` event, tab focus and visibility change (PUX-7). On `joined`, the client first claims any offline-imported blobs (CD-77), then sends its unacked changes in chunks of at most 256 KiB, and imports server updates in slices of about 8 ms (CD-6). AC: 2 hours offline with 2,000 edits on each of two clients; both converge within 30 s of reconnect.
- CD-66. Hidden-edit Restore (PUX-54). After a reconnect import, the client counts its own just-synced changes whose target is now hidden (CD-37) and shows the PUX-54 toast. Restore is one user commit that sets `deleted = null` on those targets and on their deleted parent tracks; Dismiss does nothing. AC: B deletes clip X; A adds 20 notes to X offline and reconnects; A presses Restore; A and B both see X with the 20 notes; A's Cmd+Z hides it again.
- CD-67. Role lost while offline (PUX-36): if the server rejects queued updates with `forbidden`, the client copies its local state into a separate local doc, offers "Save as new project" (audio reused by hash), then reloads the shared doc from the server. AC: PUX-36 test passes; the shared project does not contain the 5 edits.
- CD-68. Storage pressure: call `navigator.storage.persist()` after the first project is created (PUX-56). A quota failure first evicts `cache/` (ENG-52) and unmarked originals (CD-126) and retries. If a local write still fails for quota while online, the status shows "Sync problem: storage full" and editing continues, synced to the server. If it fails while offline, editing stops with "Storage full. Free space to keep editing" and the leave warning stays on (PUX-7). AC: quota-limited profile test, online and offline. Whether Safari honours `persist()` against its 7-day deletion is Q21.
- CD-123. Access removed (PUX-37): when the server reports `revoked`, the client closes the project and, on the next app open, deletes that project's IndexedDB and OPFS data except audio still used by other local projects. AC: PUX-37 test.

## 8. Versions: snapshots, preview and restore

- CD-69. The server keeps full Loro history for every project. Clients hold shallow docs (CD-52, CD-75). A version is a Postgres row: `id`, `project`, `frontiers`, `kind` (auto, named, restore), `name`, `note`, `authors`, `summary`, `createdAt`. No doc copy per version. AC: 1,000 versions add under 1 MB of Postgres data.
- CD-70. Auto versions are cut by the room after 2 minutes with no edits by anyone, or every 30 minutes of continuous editing (PUX-140). The summary counts commits per author and names the tracks touched. AC: an hour of steady editing produces at least 2 versions with correct author lists.
- CD-71. Preview: `GET /v1/projects/{id}/versions/{v}/snapshot` returns a state-only snapshot made by the server with a checkout at the version's frontiers, cached 24 hours. The client loads it into a separate read-only doc for the engine; the live doc is untouched. AC: a 32-track version is playable in under 5 s with audio cached (PUX-142).
- CD-72. Restore. The client asks the room for the restore lock (`restore` message); a second request gets "Maya is restoring a version". The client loads the version's state snapshot (CD-71), computes the difference from the live state over our schema, and commits it as one user commit "restore {version id}", then releases the lock (auto-release after 30 s). Purged objects come back under their old IDs. It is undoable (CD-41). Others see the PUX-143 toast. Loro's `revertTo` is not used, because a shallow client lacks the history it needs. AC: (a) after a restore the live state hash equals the version's, and history lists both states; (b) two restores sent at once: one succeeds, one gets `busy`.
- CD-73. Copy to new project: the server checks out the version, exports a state-only snapshot as the genesis of a new project owned by the requester, and copies the blob references (CD-80). AC: copy of a 500 MB project finishes in under 10 s and transfers no audio bytes (PUX-144).
- CD-74. Retention (PUX-145): named and restore versions kept forever; auto versions all kept 30 days, then thinned to the last one per day. Full history is kept while the project exists. AC: a 40-day-old project lists all auto versions from the last 30 days and one per day before.
- CD-75. Shallow docs. Loro syncs a shallow doc only with changes after its shallow root. When a long-offline client's changes reach the server, the server (full history) always imports them. If a client cannot import a forwarded change because it depends on history before its shallow root, it sends its own unacked changes, waits for their ack, then reloads a fresh shallow snapshot. AC: A opens with a shallow root of yesterday; B was offline for 30 days with 50 edits and reconnects; A ends with B's edits, with no lost local edit and no error shown. Loro's exact behaviour here is Q10.

## 9. Audio blobs: upload, access and streaming

- CD-76. Hash: SHA-256 of the file bytes as uploaded, computed incrementally in a media worker with a Wasm SHA-256 (WebCrypto `digest` is one-shot). Target: 500 MB hashed in under 5 s on machine A. AC: hash equals `sha256sum` for 20 test files.
- CD-77. Import order: hash, write the original to OPFS under the hash, claim the hash (`POST /blobs/check`, or at reconnect if offline, CD-65), create the clip with `blob` set, upload in the background. Collaborators see "Waiting for audio from {name}" until the blob is ready (PUX-52). AC: an offline import plays locally at once; collaborators hear it within 60 s of the importer reconnecting on the PUX reference link (50 MB file; upload alone is 40 s at 10 Mbit/s up), and within 15 s with 50 Mbit/s up.
- CD-78. Upload: `POST /v1/blobs/check {project, hashes[]}` answers per hash `have` or `upload` with an upload session. Uploads always go to `staging/<uploadId>`, never to a content key: one presigned PUT up to 16 MiB, else multipart with 8 MiB parts, 4 in parallel, resumable after a reload (part list kept 7 days). Max file 2,000,000,000 bytes or 3 hours (PUX-84, ENG-57). AC: (a) kill the tab at 50%, reopen, the upload resumes from the last part; (b) a PUT to a content key with upload credentials is refused; (c) a 2.1 GB file is refused.
- CD-79. Verification (media-jobs): read the staged object, check SHA-256, probe the format (WAV, AIFF, MP3, FLAC, Opus), copy it to the content key only if that key is empty, delete the staged object. Then build peaks and the Opus proxy (CD-84), mark the blob `ready` or `invalid`, and send `blob` messages to every room that references it. AC: a file whose bytes do not match its claimed hash never reaches the content key and the clip shows "Upload failed" (PUX section 15).
- CD-80. Blob access. Postgres `blob_refs(project, hash, state, first_seen)`, with state `pending` or `verified`. A project's ref becomes `verified` only when a user of that project uploads bytes that pass CD-79 (possession proven), when the hash is already verified in another project that user can open, when media-jobs made it from verified inputs (conformed jam tracks, jams.md JAM-46), or when it is on the allowlist of bundled audio (default kit). The relay rejects an update that adds a `blob` or `samples` hash unless the writer has a verified ref for it or an upload session for it (`forbidden_blob`). Downloads (CD-83) need a verified ref in a project the user can open. `have` (skip upload) is answered only when a verified ref exists for the requester; otherwise the client uploads and the server discards duplicate bytes after verification. AC: (a) user C, with no shared projects, uploading a file A stored gets `upload`, and storage keeps one copy; (b) a removed member's new project referencing an old hash gets `forbidden_blob`, or with an upload session but no bytes, a download returns 403.
- CD-81. Storage keys: `staging/<uploadId>`, `blobs/sha256/<first 2 hex>/<hex>` for originals, `derived/<hex>/peaks-v1` (ENG-59 format), `derived/<hex>/opus-v1` (proxy). AC: two projects using one file create one original and two `blob_refs` rows.
- CD-82. Garbage collection: a blob with no reference from any live project, trashed project, retained version or pending upload for 30 days is deleted with its derived files; staging objects older than 7 days are deleted. A daily job rebuilds references from live docs and retained versions. AC: delete a project, empty trash; after 30 days its unique blobs are gone and shared blobs remain.
- CD-83. Download. `media.<domain>` is an edge function in front of the bucket (a Cloudflare Worker if we use R2, because R2 presigned URLs do not work on custom domains). The client gets short-lived per-hash tokens from `POST /v1/blobs/tokens {project, hashes[]}` (HMAC of hash and expiry, valid 1 hour, issued per CD-80) and sends them in a header, never in the URL. URLs are `/<hex>`, `/<hex>/peaks-v1`, `/<hex>/opus-v1`, so the browser cache key is stable. Responses send CORS for the app origin with credentials off, `Cross-Origin-Resource-Policy: cross-origin`, `Accept-Ranges`, and `Cache-Control: private, max-age=31536000, immutable`. The edge checks the token before any edge cache. AC: (a) fetch from a worker, with ranges, works in all four browsers with COOP/COEP on (Q20); (b) a second session in the same browser fetches a blob from the browser cache; (c) a request without a valid token gets 403.
- CD-84. Cold-open streaming (PUX-211): first peaks for visible clips, then the Opus proxy (160 kbps stereo) of each blob, then originals, each ordered by distance from the playhead and visible range, 6 parallel whole-file requests. Playback starts on proxies and switches to an original on the next loop pass or clip boundary once it is decoded (requested change to ENG-52/ENG-116). Numbers: 8 bars at 120 BPM is 16 s; from 24 audio tracks that is about 8 MB of proxy (1.3 s at 50 Mbit/s) against about 110 MB of 24-bit originals (18 s). Export always uses originals. AC: reference project shows waveforms in under 5 s and the first 8 bars play within 10 s on 50 Mbit/s.
- CD-85. R2 (recording moved, 2026-10-26). Recorded takes: the media worker encodes the take to 24-bit FLAC, hashes the FLAC, and hands over that hash (PUX-103, ENG-80); upload follows CD-77. The clip enters the CRDT once, with the final hash. AC: PUX-103 test.
- CD-86. Upload status per blob: `pending`, `uploading` (percent), `ready`, `failed` (reason), plus `holder` (uploader's user ID) for "who has the missing audio" (PUX-52). AC: each state visible in a test harness.

## 10. Permissions and sharing links

- CD-87. Roles per PUX section 3.1: owner, editor, commenter, viewer. The relay enforces them per doc: project doc writes need editor or owner; comments doc writes need commenter or above; viewers write neither. Viewer export is a project setting that only hides the Export item (PUX-33); export runs in the client (ENG-86) and viewers can already stream the audio, so no server check exists. AC: PUX-31 test for every role and both docs.
- CD-88. Membership: Postgres `members(project, user, role)`. Email invites: random 128-bit token, stored hashed, valid 14 days, role up to the inviter's (editors invite up to editor). AC: an editor cannot create an owner invite.
- CD-89. Share link: one per project, setting `off` (default), `view`, `comment`, `edit`. 128-bit random token (22 base64url chars), stored as a SHA-256 hash. "Reset link" makes a new token and kills the old one. View links need no sign-in; comment and edit need sign-in (PUX-35). AC: a guessed token of the right length is rejected; reset invalidates the old link.
- CD-90. Comment rules, checked on every comments-doc update by importing into a temporary fork and inspecting the diff: new comments and replies carry the sender's user ID as `author`; only the author edits or deletes a body; commenters resolve only their own threads; editors and owners resolve any. AC: a commenter editing another user's comment body via devtools is rejected.
- CD-91. Live role change: on any role or link change the API notifies the relay, which sends `role` to affected connections within 2 s and stops their writes. Link set to `off` revokes link-only users within 10 s (PUX-34). AC: PUX-34 test.
- CD-92. R1.x (PUX-30): ownership transfer. The owner proposes, the target editor accepts within 14 days, the old owner becomes editor. R1 has one owner per project and the API refuses a second. AC (R1.x): API test.

## 11. Backend services and APIs

- CD-93. Services (Rust, because Loro is native Rust, except where noted):
  1. **web**: static app files and the Service Worker (CD-122), COOP `same-origin` and COEP `require-corp` on every response, hashed asset names, immutable caching, CDN in front. Avatars are served from our origin with CORP (PUX-49).
  2. **auth**: full-page redirect sign-in (PUX-160): Google OIDC and email magic link (PUX Q9). Session cookie `HttpOnly; Secure; SameSite=Lax`, 30-day rolling.
  3. **api**: REST for projects, members, links, versions, blobs, notifications.
  4. **relay**: WebSocket rooms (section 6).
  5. **media-jobs**: verification, peaks, Opus proxies with the native engine build; R2 server renders, if needed (CD-94), with `dawrender` (ENG-98), which reads an engine snapshot made from the Loro doc by a small native Rust converter (ENG-123). V2 plug-in renders are made by the client that has the plug-in (PUX-241), never on the server.
  6. **media edge**: token check in front of the bucket (CD-83).
  7. **mailer**: invites, access requests, @mentions, via a transactional email provider (Q12).
  8. **Postgres** (users, projects, members, links, versions, update log, room leases, blob refs, notifications, audit log) and **object storage** (S3-compatible; proposal Cloudflare R2 for zero egress fees).
  9. **TURN/STUN** (R2, coturn, section 15).
  AC: each service has a health endpoint and a runbook; staging runs all of them.
- CD-94. Main REST endpoints (JSON, under `/v1`, all need a session except link-view reads):

| Endpoint | Purpose |
|---|---|
| `POST /projects` | create (server builds genesis, CD-15) |
| `GET /projects?filter=mine\|shared\|trash` | home grid (PUX-10) |
| `PATCH /projects/{id}` | rename, trash, restore, settings |
| `POST /projects/{id}/duplicate` | copy current state (CD-73 path) |
| `GET /projects/{id}/snapshot` | shallow snapshot (CD-52) |
| `GET/POST/PATCH/DELETE /projects/{id}/members` | members and roles |
| `POST /projects/{id}/invites`, `POST /invites/{token}/accept` | email invites |
| `GET/PUT /projects/{id}/link`, `POST /projects/{id}/link/reset` | share link |
| `POST /projects/{id}/access-requests` | "Request access" (PUX-32) |
| `GET /projects/{id}/versions`, `POST .../versions`, `GET .../versions/{v}/snapshot`, `POST .../versions/{v}/copy` | history (section 8) |
| `POST /blobs/check`, `POST /blobs/{hash}/complete`, `POST /blobs/tokens` | audio (section 9) |
| `GET /notifications`, `PATCH /notifications/{id}` | inbox (CD-125) |
| `PATCH /me` | user settings, including `emailMentions` |
| `GET /turn-credentials` | R2 voice (CD-119) |
| `POST /dawproject/export` | R2 server-side export job if needed (section 14) |
| `POST /projects/{id}/transfer`, `POST /transfers/{id}/accept` | R1.x (CD-92) |

  AC: an OpenAPI file exists and contract tests cover every row.
- CD-125. Notifications (PUX-32, PUX-132): Postgres `notifications(user, kind, project, ref, createdAt, readAt)` for @mentions and access requests. Delivered live as `notify` over the user's open relay connections, listed by `GET /v1/notifications`, and emailed by the mailer unless `users.emailMentions` is off. AC: PUX-132 test, with email on and off; an access request reaches the owner in-app and by email (PUX-32).
- CD-95. Trash: trashed projects are read-only for 30 days, then deleted with their history; blobs follow CD-82. AC: PUX-12 test.
- CD-96. One region at launch (which one is Q13). Relay RTT from Europe and US east under 100 ms. AC: synthetic probe from both.
- CD-97. Observability: per room connections, updates/s, forward delay, ack delay, rejects by reason; alerts on any `missing_deps` or epoch conflict; per node Postgres commits/s and commit time; blob job metrics; client-reported sync errors. No document content in logs. AC: staging dashboard shows these.

## 12. Storage sizes and costs per project

Reference project (PUX-211): 32 tracks, 500 MB of original audio (about 29 minutes of 24-bit 48 kHz stereo in total), 300 clips, 20,000 notes, 6 months of editing by 3 people. Doc sizes are budgets until measured (Q14).

- CD-98. Size budget per reference project:

| Item | Size | Note |
|---|---|---|
| Original audio | 500 MB | as uploaded |
| Opus proxies | ~35 MB | 160 kbps vs 2,304 kbps originals |
| Server peaks | ~6 MB | ENG-59, all levels (estimate) |
| Server doc snapshot with full history | under 20 MB after 6 months | budget |
| Client shallow snapshot (cold-open download) | under 4 MB | budget, brotli |
| Comments doc | under 1 MB | 1,000 comments |
| Version rows | under 1 MB | Postgres |
| Local device (offline) | ~520 MB plus decode cache | decode cache per ENG-52, may be ~2x originals |

  AC: measured sizes of a synthetic reference project are within budget, or the budget is revised before R1 code freeze.
- CD-99. Storage cost per reference project per month at Cloudflare R2 list prices ($0.015 per GB-month, Class B $0.36 per million reads, zero egress; from a third-party pricing page on 2026-10-26, not from Cloudflare): 0.56 GB x $0.015 = $0.008. A cold open by 3 people is a few hundred reads, under $0.001. Total about $0.01 per month. AWS S3 Standard (about $0.023/GB-month, about $0.09/GB egress, from memory, unverified) would charge about $0.045 egress per cold open, which is why we propose R2. AC: monthly cost report per 1,000 projects in staging.
- CD-100. Compute and database (estimate): Postgres under 10 MB per project (update log compacted). One relay node at about $50-100/month serves 300 active rooms (CD-59). AC: cost per active project per month reported after beta month 1.
- CD-101. Withdrawn: per-user storage quota is Q18.

## 13. Security and abuse basics

- CD-102. HTTPS and WSS only, HSTS 1 year. The WebSocket handshake checks `Origin` and uses the session cookie; link-only viewers get a signed 15-minute room ticket from the API. AC: a WebSocket from another origin is refused.
- CD-103. CSRF: SameSite=Lax cookie plus a required header (`X-DAW: 1`) on all state-changing REST calls. AC: a cross-site form post is rejected.
- CD-104. CSP: `default-src 'self'`; scripts only from our origin plus `'wasm-unsafe-eval'`; `connect-src` our API, sync and media hosts; `frame-ancestors 'none'`. AC: a CSP evaluator shows no unsafe-inline scripts.
- CD-105. Comment bodies, track and clip names are plain text, rendered without HTML; links in comments get `rel="noopener noreferrer"`. AC: XSS test strings render as text.
- CD-106. Untrusted bytes: audio is parsed only in workers (client) and in media-jobs containers with no network, 2 GiB memory and 120 s CPU limits (server). Loro imports on the relay are size-capped (256 KiB per message, 64 MB per doc) and fuzzed in CI. AC: 1 hour of fuzzing per release, no crash.
- CD-107. Rate limits: per connection 100 messages/s and 2 MB/s; per user 60 REST writes/min, 1,000 blob checks/min, 20 GB uploads/day; per IP 10 magic-link emails/hour. Over the limit: `reject`, then disconnect for 30 s. AC: a load script trips each limit.
- CD-108. A malicious editor can damage a project but cannot erase history; any version can be restored and the audit log and peer binding (CD-55) show who did it. AC: a test editor's delete-all is fully restored from history.
- CD-109. Audit log (1 year): sign-ins, role changes, link changes, restores, exports (reported by the client, since export runs locally), project deletes. AC: each event type appears with user, time, IP.
- CD-110. Public links can share copyrighted audio: a report button on link-viewed projects feeds an admin queue; policy is Q15. AC: a report reaches the queue.
- CD-111. Account deletion: owned projects go to trash (30 days), memberships removed, user row anonymised ("Deleted user") so history and comments still render. Legal review is Q16. AC: the deleted user's name no longer appears in the UI.
- CD-112. Encryption at rest is the storage provider's. No end-to-end encryption in v1: the server must validate updates, compute version summaries and render audio. AC: documented in the privacy notice.

## 14. DAWproject export (R2)

DAWproject is MIT, XML in a ZIP (`project.xml`, `metadata.xml`, media). Element names come from the bitwig/dawproject README and examples (2026-10-26); those marked (unverified) are checked against the XSD before coding (Q19). Import is not in scope (PUX-233).

- CD-113. Time: arrangement times are written in beats (`timeUnit="beats"`), beats = ticks / 960, exact. AC: for every clip in the reference project, the XML start equals its tick start / 960.
- CD-114. Mapping:

| Ours | DAWproject | Notes |
|---|---|---|
| Track (audio, midi) | `Track` (`contentType`, `name`, `color`) + `Channel` | colour as hex from our palette |
| Master | `Channel role="master"` | |
| volumeDb, pan, mute | `Channel` `Volume`, `Pan`, `Mute` | units per XSD (unverified) |
| sends, return tracks | `Channel` sends, `role="effect"` (unverified) | |
| `meta.bpm`, `meta.sig` | `Transport/Tempo`, `Transport/TimeSignature` | |
| markers | `Arrangement/Markers` (unverified) | |
| MIDI clip | `Clip` (`time`, `duration`, `playStart`, loop) with `Notes/Note` (`time`, `duration`, `key`, `vel`, `rel`, `channel` 0) | velocity 1-127 → vel/127 |
| pitch bend, CC1, CC64 | clip-level automation points (unverified) | |
| audio clip | `Clip` with `Audio` and `File path="audio/<name>.<ext>"`, fades | original bytes; file named after the clip, not the hash (CD-80) |
| warp | `Warps` with `Warp time contentTime` | |
| EQ, compressor | built-in Equalizer and Compressor (element names unverified) | params mapped 1:1 where they exist |
| reverb, delay, synth, drums, limiter | generic `Device` with `deviceName`, `deviceRole`, `State` file with our JSON | named placeholder elsewhere (PUX-232) |
| scenes, slots | `Scenes` and clip slots | |
| comments | not exported | listed as lost in the export preview |

- CD-115. Export runs in the client (it has the doc and blobs). Audio is written with its original bytes; "Also include rendered stems" (PUX-232) adds engine-rendered WAVs. AC: export of the reference project opens in Bitwig Studio with all clips at the right positions.
- CD-116. Withdrawn: DAWproject import (PUX-233, PUX Q16). When it is scheduled it needs ZIP limits (4 GiB uncompressed, 5,000 entries, ratio 100:1) and an XML parser with external entities and DTDs off.

## 15. Voice chat signalling (R2)

- CD-117. WebRTC full mesh, audio only, up to 8 voice participants; each sends up to 7 Opus streams of 32 kbps, about 52 kbps each on the wire with IP, UDP, RTP and SRTP at 20 ms frames. Over 8 needs an SFU (Q17). Voice is never recorded or sent through our servers except via TURN (PUX-231). AC: 8-person call, each browser uploads under 450 kbps.
- CD-118. Signalling uses the relay connection: `voice.join`, `voice.leave`, `voice.offer`, `voice.answer`, `voice.ice` (addressed to one connection), `voice.state` (muted, push-to-talk). Speaking indicators go through presence. Voice needs sign-in and commenter or above, so anonymous link viewers cannot collect participants' IP addresses from ICE candidates. The relay keeps no record beyond counters. AC: (a) join to first heard word under 2 s on a 50 ms RTT link (PUX-229); (b) a link viewer's `voice.join` is refused.
- CD-119. ICE: our STUN plus TURN (coturn, BSD licence, version unverified) with credentials from `GET /v1/turn-credentials` (shared-secret TURN REST style, valid 1 hour). TURN over TLS on 443 for strict networks. AC: a call works between two clients behind symmetric NAT with UDP blocked.
- CD-120. Voice uses the browser's echo cancellation and noise suppression on an audio path separate from the engine (ENG-129). AC: PUX-230 test.
- CD-121. TURN cost estimate: if 20% of streams relay, an 8-person 1-hour call relays 8 x 7 x 0.2 x 52 kbps x 3,600 s ≈ 260 MB into TURN and the same out, about 520 MB of TURN traffic. Real relay share is unknown (Q17). AC: TURN bytes per call-hour reported in beta.

---

## Depends on

From `engine-media.md`:
- Units: ticks at 960 PPQ, source frames, dB, BPM (ENG-25, ENG-31, ENG-35). The schema uses them directly.
- Model bridge (ENG-110) consumes Loro events on the main thread (CD-6), applies presence `drag` values as temporary values (CD-49), and passes `takes[take] + o` as the source offset (CD-11).
- Media worker computes SHA-256 incrementally and writes originals to OPFS by hash (CD-76, CD-77). The native build makes ENG-59 peaks and Opus proxies server-side (CD-79).
- `dawrender` reads an engine snapshot (ENG-123) plus a folder of blobs named by hash (ENG-98); media-jobs converts the Loro doc first (CD-93).
- Device parameter IDs are stable strings per `typeVersion`, values in their own units (CD-10, ENG-39).
- Change requests, all now in engine-media v0.2: ENG-113 commits only the release value (CD-31); ENG-34 orders overlaps by `ct` then clip ID (CD-28, PUX-71); ENG-128 plays Opus proxies and switches to originals (CD-84; files arrive whole, no ranged decoding); ENG-80 hands over a 24-bit FLAC and its hash (CD-85, PUX-103).

From `product-ux.md`:
- Role table (PUX section 3.1), link settings (PUX-33, PUX-34), sync status texts and leave warning (PUX-7, PUX-50 to PUX-56), version list (PUX-140 to PUX-145), comment anchoring (PUX-130, PUX-134), local-only list (PUX section 1.1).
- One gesture equals one commit (CD-39): the UX layer groups each drag or dialog into one commit.
- "Maya is restoring a version" message (CD-72) and the voice role rule (CD-118) need UX text.

## Open questions

- Q1. Max live collaborators: 8 editors/commenters with presence and 50 viewers (CD-60). Confirm with PUX Q1 after the load test.
- Q3. Loro on the main thread (CD-6): are 8 ms import slices and a 4 MB shallow snapshot import fast enough on machine A? If not, move Loro and the bridge to a worker. First spike.
- Q4. Should undo history survive reload? Persisting UndoManager stacks is our own work.
- Q5. Can Loro's UndoManager skip fields a collaborator changed after my edit (section 4), or do we accept its default?
- Q6. Adopt loro-protocol framing or our own? Decide after a 1-week spike.
- Q7. Cost of fork-and-diff validation for comments-doc updates (CD-90). (Peer reading is answered by `decodeImportBlobMeta`.)
- Q8. Relay capacity per node, room memory and Postgres commit load (CD-54, CD-59): estimates until load-tested.
- Q9. Cost of computing and committing a restore diff on the reference project (CD-72), and whether Loro's diff APIs can do it across two docs.
- Q10. Shallow docs (CD-75): confirm in a spike that a shallow client fails cleanly on changes that depend on pre-root history, and that flush-then-reload recovers. Also measure history growth over 6 months of heavy editing.
- Q12. Email provider for invites, magic links and notifications.
- Q13. Hosting provider and first region (EU or US).
- Q14. Real doc sizes for the reference project (CD-98), measured with a synthetic generator.
- Q15. Copyright and abuse policy for public links: report flow, takedown, repeat infringers.
- Q16. Legal: is keeping deleted users' edits in history (anonymised) acceptable under GDPR? Retention of trashed project history.
- Q17. Voice: real TURN relay share and cost; SFU for more than 8 participants?
- Q18. Storage quotas and plan limits, tied to pricing (PUX Q18). Proposal: 20 GB of unique audio per owner on a free plan.
- Q19. DAWproject element names marked unverified in CD-114.
- Q20. Firefox and Safari: does a Service Worker serve the app with COOP/COEP intact (CD-122), and do ranged CORS fetches from workers to `media.<domain>` work under COEP `require-corp` (CD-83)? Not tested.
- Q21. Safari: does a persisted origin survive the 7-day deletion of script-written storage (PUX Q13)? If not, do we add "Download unsynced changes" as a file backup with a matching import?

Closed in v0.2: Q2 (automation is later, CD-12), Q11 (Opus proxies decided, CD-84).

## Review log

Critique `critique-collab-data.md`, 23 items.

1. accepted: peers bound to users, not connections; one peer per (user, project) per browser profile, reused only with its local doc, fresh after a lock steal; client exports only its own changes; `join` lists unacked peers; `decodeImportBlobMeta` (CD-55, CD-53, CD-51, CD-1 AC).
2. accepted: new CD-122 Service Worker app shell with COOP/COEP intact and the four-browser offline AC; Firefox/Safari added to Q20.
3. accepted: write to Postgres before forwarding and acking; `missing_deps` reject and alert; kill-between-steps fault AC (CD-53, CD-54, CD-56, CD-97).
4. accepted: BroadcastChannel handshake with flush and compaction stop before the new tab loads; steal only after 1 s and then with a fresh peer; "Use here" uses the same handshake (CD-63).
5. accepted (partly): offline quota failure now stops edits with a message (CD-68); Safari 7-day warnings already exist in PUX-7, so not duplicated; the "Download unsynced changes" file backup is not in the PUX design and moves to Q21 with the persist spike.
6. accepted (partly): the worst-case math holds, so Q11 is decided: media-jobs builds 160 kbps Opus proxies, playback starts on them, files are fetched whole so the decode cache needs no out-of-order ranges, engine change requested (CD-84, CD-79, CD-98); rejected the "uploader offline" point, because no fetch strategy can play audio that was never uploaded (PUX-52 covers it).
7. accepted (partly): clients load a shallow snapshot with a 24 h old root; flush-then-reload fallback (CD-75); 16 ms task cap and 8 ms slices during editing (CD-6); rejected the 16 ms cap for the cold-open import, which runs before the project is interactive and cannot be split.
8. accepted (modified): `blob_refs` gets `pending`/`verified` states; the relay rejects unknown hashes with `forbidden_blob`; only verified refs (proven possession or access) grant downloads, so an upload session without bytes gains nothing (CD-80, CD-56); DAWproject files no longer named by hash (CD-114).
9. accepted: uploads only to `staging/<uploadId>`; server-side copy to the content key if empty; never presign content keys (CD-78, CD-79, CD-81, CD-82).
10. accepted (modified): edge function on `media.<domain>` with per-hash tokens in a header and stable URLs; cache is `private` and the token is checked before any edge cache, so the critic's hash-only shared cache key cannot bypass auth; CORS stated as what makes COEP work (CD-83, CD-93).
11. accepted: room lease with epoch fencing; compaction deletes only rows covered by a read-back snapshot under the current epoch (CD-57, CD-58).
12. accepted: sends and R2 warp markers are flat keys; no late containers ever (CD-9, CD-11, CD-14); idempotent migration re-run after old-schema updates (CD-21); read-only client still sends queued edits (CD-17).
13. accepted: CD-31 rules; ENG-113 change requested; one-undo-step AC.
14. accepted: engine uses `ct` order (ENG-34 change requested); `ct` = max(clock, track max + 1); clock-skew AC (CD-28).
15. accepted: presence `rec` at 4 Hz (CD-45); `takes`/`take` on audio clips (CD-11); FLAC encoded before hashing, CD-79 accepts FLAC, AIFF, Opus (CD-85).
16. accepted: CD-66 now defines the Restore commit with the PUX-54 AC.
17. accepted (partly): restore lock via a `restore` message (CD-72, CD-51); rejected `revertTo`, because clients now hold shallow docs without the old history; restore applies a state diff from the version snapshot (Q9 narrowed).
18. accepted: 8 devices per track (CD-16); 2,000,000,000 bytes and 3 hours (CD-78); CD-20 copies the PUX 1.1 list; new CD-123 for PUX-37; also aligned genesis with PUX-11 and added the limiter device.
19. accepted: node-wide group commit every 10 ms; Postgres commits/s and commit time in the CD-59 AC and CD-97.
20. accepted: 52 kbps per stream on the wire, AC under 450 kbps; TURN math corrected (about 520 MB per call-hour at 20% relay); voice needs sign-in and commenter or above (CD-117, CD-118, CD-121).
21. accepted: DAWproject import withdrawn (CD-116) and mapping is export only; ownership transfer marked R1.x (CD-92); R1 has one tempo and one signature in `meta`; automation and tempo maps are later roots with point IDs, which also fixes the move bug (CD-8, CD-12, CD-33).
22. accepted (partly): CD-28 points to PUX-71; CD-101 withdrawn to Q18; CD-45 cursor defined per area; CD-12 AC gone with automation; rejected for CD-60 and CD-96, which already have concrete numbers and pass/fail tests; the open questions only might change the numbers later.
23. accepted: new CD-125 notifications table, endpoints, live `notify` delivery and `emailMentions` setting.

Reconciliation pass, 2026-10-26: cross-spec fixes are listed in README.md (Reconciliation log).
