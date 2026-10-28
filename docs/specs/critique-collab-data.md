# Critique: collab-data.md v0.1

Reviewer stance: CRDT multiplayer engineer and security reviewer, adversarial. Checked against brief.md, product-ux.md v0.2 and engine-media.md. Facts checked on the web on 2026-10-26 are listed at the end.

Count: 2 blocker, 13 major, 8 minor.

1. **Blocker: CD-55, CD-61, CD-65 (peer binding makes offline edits impossible to sync).**
   Problem: each tab gets a fresh peer ID per doc open. The server accepts only changes from peers "bound to this connection". Here is the failing case. A user edits offline, reloads the tab (or the browser crashes, or CD-63 hands over to a new tab), then reconnects. The unsynced changes carry the old peer ID, which this connection never registered. The server rejects them with `bad_peer` every time, so the work never syncs. CD-1's own AC (50 offline edits survive a reload) leads straight into this. A second problem: a plain "export since last sent version" also includes other users' changes the client got from the server, and those get `bad_peer` too.
   Fix:
   - Bind peers to the user, not the connection. `join` lists every local peer ID that has unacked changes.
   - The server binds an unknown peer to the signed-in user the first time it sees it. It rejects only peers already bound to a different user.
   - The client exports only its own peers' operations: export from a version vector that already includes every foreign peer.
   - The server reads the authors from `decodeImportBlobMeta` (`partialStart/EndVersionVector`). This exists in loro-crdt 1.5.9 and closes most of Q7.
   - Reuse one peer ID per (user, device, project), stored in IndexedDB and guarded by the CD-63 lock. Otherwise every tab open adds a peer forever: 3 users x 10 opens a day x 180 days is about 5,400 peers in every version vector.
   - AC: go offline, make 50 edits, reload twice, reconnect: all 50 reach a collaborator.

2. **Blocker: CD-64, PUX-13 (no offline app shell).**
   Problem: nothing in any spec caches the app itself. With the network off, a reload or a browser restart cannot load the JS and the Wasm (about 7 MB, ENG-8). So CD-64's AC ("open a marked project with the network off; it plays") cannot pass. The user's unsynced work is also unreachable until the network is back. A second trap: the page is only cross-origin isolated if the cached responses still carry COOP/COEP.
   Fix: add a requirement for a Service Worker that precaches the shell, `engine.wasm`, `render.wasm` and `media.wasm` per release, and serves them with COOP `same-origin` and COEP `require-corp` intact. Keep the previous release cached until the new one is fully cached.
   AC: in all four browsers, load once, go offline, quit the browser, reopen the project URL: `crossOriginIsolated === true` and the project plays.

3. **Major: CD-53 (forwarding before the durable write can split the project for good).**
   Problem: the relay forwards A's update, then writes it to Postgres. If the relay dies between those steps, B and C hold A's change but the server does not. Only A may resend it, because of peer binding. If A's local data is gone (storage cleared, Safari eviction, A never comes back), the server never gets it. B's and C's later edits depend on it, so on the server they stay pending forever. Everyone joining later sees a different project, and nothing reports it.
   Fix:
   - Write to Postgres first (group commit, about 1-3 ms), then forward, then ack.
   - Add a `reject` reason `missing_deps` and an alert in CD-97.
   - AC: kill the relay between receiving and forwarding 1,000 times in a fault test; no client ever holds an operation the server lacks.

4. **Major: CD-63 (tab takeover with `steal: true` can lose edits).**
   Problem: stealing the lock does not stop the older tab's writes that are already in flight (up to 250 ms, CD-61) or a compaction that is half done (CD-62). The new tab may load IndexedDB before those land, then compact and clear the log. PUX-55 v0.2 also requires the new tab to show the old tab's edits within 1 s, and has a "Use here" button that takes control back.
   Fix: the new tab asks over BroadcastChannel. The old tab flushes, finishes or aborts its compaction, releases the lock, and only then does the new tab load. Use `steal` only if there is no answer within 1 s.
   AC: in a script, edit in tab 1 and open tab 2 within 100 ms, 500 times; no edit is lost.

5. **Major: CD-68, PUX Q13 (local storage can still lose work).**
   Problem 1, quota: CD-68 keeps editing "in memory while online" when a write fails for quota, but says nothing for offline. Offline with storage full, closing the tab loses everything.
   Problem 2, Safari: Safari's tracking prevention deletes a site's script-writable storage after 7 days of Safari use without the user interacting with the site. WebKit's storage-policy post says persistent mode "might be excluded from eviction" and is silent on this 7-day rule. So `persist()` is not a proven guard. Concrete case: a user edits offline, then does not open the DAW for a week of Safari use. Their unsynced edits are wiped.
   Fix:
   - When a local write fails and the client is offline, stop edits with "Storage full. Free space to keep editing" and keep the PUX-53 leave warning.
   - Add "Download unsynced changes" (Loro update bytes as a file) to the sync menu, and add a matching import.
   - In Safari, show "N changes only on this device since {date}" on the home page whenever any project has changes older than 24 h with no ack.
   - Spike: does a persisted origin survive the 7-day rule?

6. **Major: CD-84, PUX-211 (the 10 s cold-open target is impossible with original files).**
   Problem: 8 bars at 120 BPM is 16 s of audio. 24-bit 48 kHz stereo is 288 kB/s, so that is 4.6 MB per audio track. For 20 to 24 audio tracks that is 92-110 MB, which takes 15-18 s at 50 Mbit/s before any overhead. It also fails whenever the uploader is offline.
   Second problem: CD-84 assumes the decode cache accepts 1 MiB ranges in any order. engine-media promises no such thing. ENG-52 decodes a whole file once, with sample-rate conversion, and MP3 needs frame sync.
   Fix: decide Q11 now. media-jobs makes a 128-160 kbps Opus proxy per blob, which is 16 s x 24 tracks x about 20 kB/s, about 8 MB, or about 1.3 s. Play proxies first and switch to originals when they are cached. Get engine-media to agree on switching (ENG-116).
   AC as written, with this fix.

7. **Major: CD-52, CD-98, CD-6 (cold-open snapshot is too big for its own targets).**
   Problem: CD-52's AC (doc in 2 s at 50 Mbit/s) allows at most 12.5 MB. CD-98 budgets "under 20 MB with history". A 20 MB import on the main thread also breaks the 50 ms rule in CD-6, and 50 ms is itself the whole PUX-210 input-to-pixel budget.
   Fix:
   - Cold open loads a shallow snapshot (current state plus recent history). Only the server keeps full history, for preview, restore and copy. Q10's worry only covers old local docs, and those can still sync with a server that has full history.
   - Cut the main-thread slice to 8 ms.
   - AC: cold-open doc transfer and import under 2 s, no main-thread task over 16 ms.

8. **Major: CD-80, CD-81, CD-83 (any editor can gain download access to any blob by writing its hash).**
   Problem: download rights come from "a project that references the hash". Any editor can put any hash into their own project doc. Hashes leak through DAWproject file names (`audio/<hash>.ext`, CD-114), devtools and old sessions. A removed member keeps every hash they saw, creates a new project that references them, and has download access forever. This undoes CD-80's no-leak design.
   Fix:
   - The relay checks each new `blob` and `samples` hash in an update. It accepts the hash only if:
     - it is already in this project's `blob_refs`, or
     - this user finished an upload session for it, or
     - it is referenced by another project the writer can open now, or
     - it is on a global allowlist of bundled audio.
   - Otherwise reject with `forbidden_blob`.
   - AC: a removed member's new project referencing an old hash gets `forbidden_blob`, and `GET /blobs/{hash}` returns 403.

9. **Major: CD-78, CD-81 (an upload can overwrite another user's audio).**
   Problem: the spec never says which key the presigned PUT or multipart upload writes to. If it is `blobs/sha256/<hash>`, anyone can overwrite a verified blob with other bytes before CD-79 runs. Every project using that audio is corrupted.
   Fix: upload only to `staging/<uploadId>`. Verify, then copy server-side to the content key only if it does not exist yet. Never presign the content key for writing.
   AC: a PUT to a content key with the upload credentials is refused.

10. **Major: CD-83, Q20 (the signed-URL design does not work on Cloudflare R2).**
    Problem: Cloudflare's docs say R2 presigned URLs "work with the S3 API domain ... and cannot be used with custom domains". So "signed URL on `media.<domain>`" fails. Hourly signatures also change the URL, so the `immutable` cache header never hits and every session downloads again. Also, CORS-mode `fetch` needs only CORS headers under COEP; CORP matters only for no-cors loads.
    Fix: put a Cloudflare Worker (or WAF HMAC token, Pro plan) on `media.<domain>`. It checks a short-lived token sent as a header or cookie, not in the URL, and the cache key is the hash only. Settle Q20 with a range-request test from a worker in Safari.

11. **Major: CD-57, CD-58 (relay failover has no fencing).**
    Problem: during a failover or network partition, two nodes can each hold the same room. One node's compaction deletes update rows the other has not folded into its snapshot. Updates that were already acked are lost.
    Fix:
    - Add a room lease row with an epoch number (fencing token).
    - Writes and compaction are conditional on the current epoch.
    - Compaction deletes only rows with sequence numbers at or below what the uploaded snapshot contains, and only after reading the snapshot back.
    - AC: a partition test with two live owners loses no acked update.

12. **Major: CD-14, CD-17, CD-21 (schema migration breaks for clients that were offline).**
    Problem: the server migrates once, when the room loads. Take an R1 client that was offline: it creates tracks without the `sends` container and syncs after the migration. Those tracks never get `sends`, and CD-14 forbids clients from adding it. So sends are impossible on those tracks. CD-17 also makes that client read-only on a newer schema, and says nothing about the edits it already queued.
    Fix:
    - Do not add nested containers late. Store sends as flat keys in the track data (`send.<returnId>` → `[db, pre]`), or use Loro's mergeable child containers (loro.dev Map tutorial). The mergeable option needs a version check.
    - The server re-runs its idempotent migration after importing any update from an older schema.
    - A read-only client still uploads changes it had already queued.
    - AC: an R1 client creates 3 tracks offline after the R2 migration; all 3 accept sends.

13. **Major: CD-31, CD-39 vs ENG-113 (live drags: the specs disagree).**
    Problem: ENG-113 writes the model every 50 ms during a knob drag. CD-31 commits only the release value. With `mergeInterval` 0, ENG-113's way turns one drag into dozens of undo steps and about 20 history entries a second.
    Fix: CD-31 rules. ENG-113 sends values to the local engine only, plus presence `drag`, and commits once on release. Update ENG-113 and its test.

14. **Major: CD-28 vs ENG-34 (overlap order: the specs disagree).**
    Problem: the engine plays the later-starting clip. CD-28 and PUX-71 draw the later-created (`ct`) clip on top. So users hear one clip while seeing another. Also, `ct` comes from the client's wall clock, so a laptop with its clock a day fast always wins.
    Fix:
    - The engine uses CD-28's order, and the model bridge passes the z-order.
    - Set `ct` = max(local clock, highest `ct` on that track + 1).
    - AC: two clients with clocks 1 hour apart; the newer drop is on top on all clients.

15. **Major: CD-45, CD-85, CD-11 (recording needs are missing).**
    Problem: PUX-88 v0.2 says the growing "Recording" placeholder travels by presence, but CD-45 has no field for it. PUX-101 needs "Take 4 of 4", but the clip schema has no take or pass data. PUX-103 makes 24-bit FLAC the shared original, but CD-85 does not say the hash is taken from the FLAC.
    Fix:
    - Add presence field `rec` = `[{track, startTick, lenTicks}]`, updated at 4 Hz.
    - Add audio clip key `takes` = `[passStartFrame...]` and `take` (int).
    - CD-85: encode to FLAC, then hash, then upload; CD-79 accepts FLAC.
    - AC: per PUX-88 and PUX-101.

16. **Minor: CD-66 vs PUX-54 v0.2 (the "Restore" button has no operation behind it).**
    Problem: PUX-54 now has a Restore button that brings deleted items back with my edits, for everyone, in one undo step. CD-66 only shows a toast that links to history.
    Fix: add the operation. One commit sets `deleted = null` on the hidden targets and on their deleted parent track.
    AC: the PUX-54 test.

17. **Minor: CD-72, Q9 (restore).**
    Facts: `revertTo(frontiers)` exists in loro-crdt 1.5.9 and "generates a series of operations". Q9 is mostly answered; cost still needs measuring.
    Problem: two users restoring at once merge into a state that matches neither version. Restoring purged objects also re-creates containers concurrently, which CD-14 forbids.
    Fix: the room grants one restore lock at a time. A second restore gets "Maya is restoring a version". Use `revertTo`.
    AC: two restores sent at once; one succeeds and one is refused.

18. **Minor: CD-16, CD-78, CD-20 (limits and lists contradict the sibling specs).**
    - Devices: 16 per track here, 8 in PUX-123 and ENG-51.
    - Max file: CD-78 says 2 GiB (2,147,483,648 bytes); ENG-57 and PUX-84 say 2 GB. A 2.1 GB file passes CD but fails their AC.
    - CD-20's local-only list lacks track input channel, metronome, count-in, snap, MIDI keyboard mode and freeze (PUX 1.1).
    - PUX-37 (delete a removed user's local data) has no CD requirement.
    Fix: 8 devices per track, 2,000,000,000 bytes, copy the PUX 1.1 list, add a CD requirement for PUX-37.

19. **Minor: CD-54, CD-59 (Postgres write load is not sized).**
    Problem: with a durable write per update every 50 ms per active editor, 2,000 connections could mean up to 40,000 synchronous commits a second into one Postgres.
    Fix: batch per room every 50 ms with group commit. Add Postgres commits/s and p95 commit time to the CD-59 load-test AC.

20. **Minor: CD-117, CD-118, CD-121 (voice numbers and privacy).**
    - The 300 kbps AC fails. IP, UDP, RTP and SRTP add about 20 kbps per 32 kbps Opus stream at 20 ms frames, so 7 streams need about 364 kbps.
    - The TURN estimate is wrong: 8 x 7 x 0.2 x 32 kbps x 3,600 s is about 161 MB, and about 320 MB through TURN (in plus out), not 130 MB.
    - "At least viewer" lets anonymous link viewers join voice and collect everyone's IP addresses from ICE candidates.
    Fix: AC "under 450 kbps"; correct the math; voice needs sign-in and commenter or above.

21. **Minor: scope creep beyond the roadmap.**
    - CD-116 and half of CD-114 define DAWproject import, but the roadmap and PUX-233 have export only.
    - CD-92 ownership transfer is moved to R1.x by PUX-30.
    - The `timesig` map, tempo shapes and automation lanes (CD-12, CD-33) serve features that PUX-72, PUX-126 and PUX-73 keep out of R1. They also carry a bug: "move is delete plus insert" makes two users moving one point leave two points.
    Fix: mark all of these "later", and keep R1 to one tempo value and one signature value.

22. **Minor: requirements that are vague or untestable.**
    - CD-28: "a local drop ... may trim it". Point to PUX-71's rule instead.
    - CD-101: AC "if a quota is adopted".
    - CD-60 and CD-96 depend on open questions.
    - CD-45: `cursor` is in ticks and tracks, which mean nothing in the mixer or device panel. Define cursor coordinates per area (strip index and y fraction; device ID and parameter ID).
    - CD-12's AC depends on engine-media Q10.
    Fix: give each a concrete rule or move it to Open questions.

23. **Minor: missing notification model (PUX-32, PUX-132).**
    Problem: @mentions and access requests need an in-app inbox. There is no table, endpoint or delivery path (live via relay, email via mailer). There is also no "email off" user preference.
    Fix: add a Postgres `notifications(user, kind, project, ref, readAt)` table, `GET/PATCH /v1/notifications`, live delivery over the user's open connections, and `users.emailMentions`.
    AC: PUX-132.

## Facts checked (2026-10-26)

- Loro UndoManager: undoes local ops only; defaults are 100 steps and 1000 ms merge interval; the stacks clear when the peer ID changes. Matches section 4. (loro.dev/docs/advanced/undo)
- loro-crdt 1.5.9 typings: `decodeImportBlobMeta` (with partial start/end version vectors), `revertTo(frontiers)` and an EphemeralStore class exist. (cdn.jsdelivr.net/npm/loro-crdt@1.5.9/web/loro_wasm.d.ts)
- Concurrent creation of a child container at one key makes two different children, and the Map slot goes to the last writer. Loro now offers mergeable child containers. (loro.dev/docs/tutorial/map)
- loro-protocol: 256 KiB per message, fragmentation, several rooms per connection. Its servers are described as "minimal". Matches CD-50. (github.com/loro-dev/protocol)
- R2 presigned URLs cannot be used with custom domains. (developers.cloudflare.com/r2/api/s3/presigned-urls/)
- Safari 17 storage: persistent mode "might be excluded from eviction"; quota up to 60% of disk per origin; nothing about the 7-day tracking-prevention rule. (webkit.org "Updates to Storage Policy")
