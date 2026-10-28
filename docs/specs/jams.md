# Browser DAW: Jams spec

Version 0.2, 2026-10-26. Revised after `critique-jams.md` (see the Review log at the end). Written after the brief's update "the product is a home for jams" (2026-10-26 10:31), which is still awaiting Leo's confirmation; this spec treats it as the working plan. Sibling specs: `product-ux.md` (`PUX-n`), `engine-media.md` (`ENG-n`), `collab-data.md` (`CD-n`). Requirement IDs here are `JAM-n`. Each has an acceptance criterion (AC). "R1" is the first release, "R1.5" a proposed follow-up before the second release (Q1), "R2" the second release, "V2" version 2. Machine A, the reference link and R32 are as defined in PUX and ENG-1. **[O11]** marks work in the O11 Session plug-in or its `o11proto` library, which today does not record jams (o11proto `ENGINE.md` lists "recording to disk" as out of scope; only the `o11jam` test client can write what it hears to one WAV). "(unverified)" marks a fact not checked against a primary source in this pass.


**Leo's rule, 2026-10-26 11:19 (overrides anything below that conflicts):** "jam lands only if players connected to their room studios in online daw and want to record it." An O11 room can be linked to a *room studio* in the online DAW. A jam is recorded and uploaded only for players who have connected their O11 Session plug-in to that studio and switched Record on. Nothing is captured by default; players who are not connected are neither recorded nor uploaded. This answers the consent part of JAM-2/JAM-11 (opt-in before recording, not only before upload) and puts capture in the O11 Session plug-in. Still open (Q1): whether this ships in R1 and replaces the exporter-template stopgap (JAM-101); recommended yes.


**MVP scope, Leo 2026-10-26 11:20 ("i want focus on first mvp maybe without this"):** the first MVP has NO jam capture: no O11 Session changes, no room studios, no consent flow. Sections 2 and 3 (capture and jam upload) and JAM-101's O11 jam template are post-MVP. The MVP keeps the exporter plug-in (section 5), file drag-in, and the jam-to-song editing tools (section 4) as general arrangement tools for any uploaded audio. Leo's 11:19 rule above stays the design for when jam capture comes.

## Summary

A jam is played in O11 Session, each player in their own DAW. Delivery is staged (Q1). **R1** ships the exporter plug-in (section 5) and a jam template: O11 Session's 8 per-player outputs feed DAW tracks that each carry the exporter, so a jam reaches a project with no change to O11 Session (JAM-101). **R1.5** adds capture inside O11 Session (sections 2 and 3). When one player presses Record, every player's plug-in records their own input losslessly on their own machine. The recorder also writes a jam map and keeps every received interval or Live packet unchanged. Consent gates the upload, not the recording: after Stop each player says whether their part may be uploaded, and nothing leaves a player's machine without their yes. The server renders an as-heard reference from the recorder's files and creates the project at once. It then conforms each player's own track onto it by interval GUID and swaps it in without disturbing edits. Jam-to-song tools (R1) are one commit each: interval lane, highlight finder (energy, activity, repetition), trim silence, split at intervals, insert or delete sections, section fades, and timing tightening. Jam and exporter projects keep audio at its time in seconds when the tempo changes. R2 adds server-side AI stem separation for mixed recordings and partial import of Ableton, Reaper and DAWproject files.

---

## 1. Terms and principles

- JAM-1. Terms. **Room**: an O11 Session room (one host plug-in is the server). **Player**: a user in the room. **Player key**: a random 64-bit ID the plug-in picks when it first joins a jam and keeps for that jam (across leave and rejoin); it is never reused across jams. **Name**: the user name with everything from the first `@` removed (anonymous names end in `@<ip>`, PROTOCOL.md 4.2). **Recorder**: the player whose plug-in writes the jam map (JAM-10). **Own track**: a player's own input, recorded on their machine. **Reference copy**: a remote player's audio as the recorder heard it, rendered by the server (JAM-18, JAM-24). **Jam map**: the recorder's timeline files (`jam.json` and `jam.bin`, JAM-31). **As heard**: placed where the recorder heard it. **As played**: each player's interval *n* placed in the same interval slot.
  - AC: the glossary appears in the plug-in help, and the import summary uses these words. Two anonymous players named "anna" give two tracks, and no uploaded file contains an IPv4 address.
- JAM-2. Consent first. Nothing leaves a player's machine without that player's yes for this jam (JAM-11): no audio, name or chat line reaches our servers. Recording is local; uploading needs consent.
  - AC: in a 3-player jam where B says No, the upload holds no file, track or chat line authored by B and no metadata naming B.
- JAM-3. The jam's timeline is the first recorder's clock. Every placement is in that recorder's frames at its sample rate. A handover segment (JAM-10) is mapped onto them on import.
  - AC: all files of one jam share one frame origin after import (frame 0 = Record pressed).
- JAM-4. Best copy. A player's own track is the bytes their DAW fed the plug-in, as 24-bit FLAC; float input above 0 dBFS clips and is counted (JAM-17). Remote audio is what the room sent: Opus, or 16-bit dithered FLAC (ENGINE.md 6.4). The project always ends up with the best copy that consent allows (JAM-46).
  - AC: after all own tracks arrive, no clip references a reference copy of a player who uploaded an own track.
- JAM-5. Tools commit results. Analysis (features, highlight scores, silence detection) runs once, and each tool writes its result as one commit. Other clients receive the result and never recompute it, so no Wasm/native identity is needed.
  - AC: CI runs each tool on 10 golden jams natively; the resulting edits equal the expected files.

## 2. Jam capture in O11 Session (R1.5, proposed; Q1)

### 2.1 Starting, consent and who records

- JAM-10. [O11] Record button in the room panel. Pressing it sends `!rec on`; the server picks a random 128-bit jam ID and tells every player. One recording per room at a time; a second `!rec on` gets `[server] Anna is already recording this jam`. Any player with the vote privilege may start or stop (`!rec off`). Handover: if the recorder leaves or is gone for 10 s, the server makes the next player with bit 18 who has not chosen Never (join order) the recorder of a new segment with the same jam ID. Import joins the segments through the new recorder's own GUIDs, which the old recorder heard (JAM-17). Recording ends on `!rec off`, after 6 hours (JAM-36), or when no player with bit 18 is left.
  - AC: two players press Record within 100 ms, and exactly one jam ID exists. Killing the recorder's DAW 20 minutes in: recording continues under B, and the import is one project on one timeline.
- JAM-11. [O11] Consent. While recording runs, every O11 Session player sees a "Rec" badge and nothing to click. After Stop, the plug-in asks: "Upload your part of this jam to {DAW}? Others in the jam can then edit it. Others' microphones may have picked up your sound. Yes / No". Signed-in players also get the same choice as a browser notification. Setting: "Recordings in rooms I join: Ask (default) / Always allow / Never". With Never, nobody records that player, the recorder included. Pressing Record counts as Yes for the recorder (the tooltip says so). A Yes is accepted until 7 days after Stop; no answer by then counts as No. A No deletes the player's own track and the recorder's copies of them (JAM-37); a No after upload is a withdrawal (JAM-44).
  - AC: B ignores the prompt during the jam and says Yes 10 minutes after Stop; B's full part from frame 0 is uploaded. C has Never set: no file on any machine holds C's audio.
- JAM-12. [O11] Protocol (numbers proposed, to confirm against PROTOCOL.md section 3, Q7): client caps bit 18 (`0x40000`) "can record jams"; SERVER_JAM (`0x0A`): u8 version 1, u8 state (0 off, 1 recording), 16-byte jam ID, u8 segment, string recorder name, then records {u64 player key, string name, u8 consent 0 unanswered / 1 yes / 2 no / 3 never}; full state each time, sent within 100 ms of any change to clients with bit 18. CLIENT_JAM_CONSENT (`0x88`): u8 version 1, 16-byte jam ID, u64 player key, u8 consent, string consent token (JAM-13, may be empty). `!rec` follows the rules of `!live` (PROTOCOL.md 15.3): never broadcast, answered with `[server]` lines.
  - AC: protocol tests in o11proto for parsing, a stale jam ID, a handover, and a client without bit 18.
- JAM-13. Signed consent. A player signed in to {DAW} from the plug-in (device-code sign-in in the browser, shared with JAM-96) gets a consent token from `POST /v1/jams/{jamId}/consent` (user ID, jam ID, player key, 30-day expiry, server-signed). It travels in CLIENT_JAM_CONSENT while in the room, or goes straight to the API after Stop. The API admits that user to the project only with a valid token (JAM-55). A player who is not signed in can still say Yes in the plug-in; they are then a named, unverified player with no account link.
  - AC: a forged or other-jam token is refused at import, and the track still imports as "unverified".
- JAM-14. Players without bit 18 (older O11 Session, other NINJAM clients) cannot consent and are never recorded or uploaded. When recording starts, the server sends everyone the chat line `[server] Anna is recording this jam for {DAW}. Only players who agree in O11 Session are uploaded.`
  - AC: a JamTaba client in the room sees the line; its audio is absent from every file.
- JAM-15. Servers without the extension (public NINJAM servers) cannot record: the Record button is disabled with the tooltip "This server can't record jams. Host the room in O11 Session to record."
  - AC: tested against o11proto's server with the extension off.
- JAM-16. Every player with bit 18 who has not chosen Never records their own track (JAM-17, JAM-23). Only the recorder writes the jam map and keeps received audio.
  - AC: in a 4-player test, 4 own tracks and 1 map exist.

### 2.2 Intervals mode

- JAM-17. [O11] Own track. From frame 0 (or join) to stop (or leave), the plug-in taps local channel 0's source exactly as captured for upload (ENGINE.md 5.3: before volume) on the audio thread into a lock-free ring. A writer thread encodes 24-bit FLAC at the host rate, mono or stereo as the channel. It records continuously, also while not transmitting; JAM-41 places only what was sent. For each uploaded interval the engine reports its GUID, the own-track frame of its first sample, the sender's `loopCount` (ENGINE.md 4.4) and the OS clock in UTC ms (new engine hook at the upload loop's boundary, ENGINE.md 6.3). `own.json` also holds the input and output latency where the host reports them (unverified per host, JAM-100) and the number of samples clipped above 0 dBFS; the plug-in warns "Your input clipped 312 times".
  - AC: for 100 intervals, the own-track samples at each logged frame equal the samples that went into that GUID's encoder.
- JAM-18. [O11] Received audio. For each remote player who has not chosen Never, the recorder stores every received interval's bytes unchanged, by GUID (Opus packets or FLAC frames, as NINJAM's own archive does, PROTOCOL.md 7.5), in `ref/<key>.o11i`. It logs where it played each one (recorder frame, frames played, crossfade) in `jam.bin`. The recorder neither decodes nor re-encodes, and no Ogg writer is needed (the plug-in has none, plugin README). media-jobs renders the reference copy at the recorder's rate from these bytes, following ENGINE.md 8.1 to 8.3.
  - AC: the server-rendered reference copy nulls below −60 dBFS against a test-build tap of what the recorder played (before volume); muting a player in the plug-in does not change it.
- JAM-19. Alignment. A GUID heard at recorder frame *f* is the same audio as the sender's own-track frames logged for that GUID (JAM-17). So in the files, the own track lands on the reference copy sample-exactly at equal rates, and within one sample after rate conversion. On the timeline, clip starts are ticks (CD-4), so placements hold within half a tick (JAM-51).
  - AC: a click track sent by B at 48 kHz, recorder at 48 kHz: the conformed own track's clicks match the reference copy's within 0 frames; recorder at 44.1 kHz: within 1 frame. In the project, the clips' starts are within half a tick of their logged frames.
- JAM-20. As heard vs as played. Import places as heard (default, Q2). The wire carries no interval number (DOWNLOAD_BEGIN, PROTOCOL.md 7.4), and the slip is not a constant one interval: a late interval plays one interval later (ENGINE.md 8.7), a third queued download replaces the newest (PROTOCOL.md 7.5), and Sync moves boundaries. So media-jobs computes the as-played slot of every GUID from the sender's `loopCount` in `own.json` (JAM-17), and stores per player the offsets in `derived/<jamId>/asplayed-v1`. A player with a reference copy only gets a uniform −1 interval.
  - AC: a golden jam with one late and one replaced interval comes out correct as played on every interval (JAM-75).
- JAM-21. Interval boundaries, BPM and BPI. The map logs every recorder interval boundary (frame, BPM, BPI, interval index) and every CONFIG_CHANGE with the frame where the recorder applied it (ENGINE.md 4.3: at the next boundary). Boundaries moved by Sync (`setIntervalEnd`, ENGINE.md 4.5) are logged as they happened.
  - AC: a jam with changes 120→100 BPM and BPI 8→16 logs boundaries whose lengths equal `trunc(bpi × 60 / bpm × rate)` except where Sync moved them, which are flagged.
- JAM-22. Gaps and estimates. A silent interval (zero GUID), a missing or undecodable interval, or late data (ENGINE.md 8.7) is logged with frame, player and kind; the reference copy holds what was heard. The conform uses the sender's audio for every GUID it sent. A GUID the recorder heard goes at its frame. A GUID the recorder never heard (loss, the recorder's reconnect, a replaced download) goes at that sender's last heard slot plus the intervals in between by `loopCount`, within one tempo section and one connection. Such clips are flagged "placed by estimate" in the import summary.
  - AC: cut the recorder's network for 30 s: the conformed own tracks have no gap, and the estimated intervals are flagged.

### 2.3 Live mode

- JAM-23. [O11] Own track in Live: the same tap as JAM-17 (Live's signal is the same source, ENGINE.md 16.5). The plug-in logs anchors (stream ID, sequence, own-track frame of that block's first sample) at each stream start and every 100 ms, in `own.bin` (16 bytes each).
  - AC: anchors exist for every stream; the block at each anchor decodes to audio that correlates ≥ 0.95 with the own track at the logged frame.
- JAM-24. [O11] Received audio in Live: the recorder stores each player's received Opus packets unchanged with their sequence numbers in `ref/<key>.o11l`. In `jam.bin` it logs the sink's playout: anchors (stream, sequence, recorder frame; 16 bytes each) at each stream start, every 100 ms, and at every speed step, skip, rebuffer and host gap (ENGINE.md 16.6). Every 1 s it also logs each player's `heard` delay and `rtt` from `live counters`. media-jobs renders the reference copy from packets and anchors, with Opus loss concealment for lost packets.
  - AC: a 10-minute Live test with 2% loss has an anchor at least every 105 ms per stream; the rendered reference correlates ≥ 0.95 with a test-build tap in every 50 ms window.
- JAM-25. Live alignment. The listener's playout speed varies by up to ±0.5 % (5,000 ppm; ENGINE.md 16.6), and sinks skip audio. The conform places the own track in segments between consecutive anchors, each at its anchor's recorder frame. It refines each segment by cross-correlating it against the reference copy (±5 ms search, 50 ms windows) and joins segments with 5 ms equal-power crossfades.
  - AC: a click every 250 ms sent over Live with ±0.5 % injected speed change and one injected 300 ms host gap: every conformed click lies within 1 ms of the reference copy's click, and a sustained sine shows no click above −60 dBFS at segment joins.
- JAM-26. Mode switches. Switching Live↔Intervals is logged (frame, new mode). Reference copies are continuous across the switch (the plug-in's 20 ms crossfade is what was heard). The map's interval lane has no boundaries during Live stretches.
  - AC: a jam with one Live stretch shows interval lines before and after it only.

### 2.4 Players, chat and events

- JAM-27. Joins and leaves (JOIN, PART and USERINFO, PROTOCOL.md 6.2, 9.2) are logged with frame and player key. A player who leaves and rejoins keeps one key and one track; their own track becomes a second file for the second presence.
  - AC: leave and rejoin gives one track with two runs.
- JAM-28. Chat. The recorder logs public `MSG` lines (ENGINE.md section 10; the plug-in editor has no chat view, but `chatlog` shows them), `TOPIC`, and `[voting system]` and `[server]` lines with frame and sender key. `PRIVMSG` is never logged. Lines of players who have not said Yes are never uploaded.
  - AC: a private message never appears in `jam.json`; a No player's lines never reach the server.
- JAM-29. Votes and settings changes (BPM, BPI, codec, Live) are logged as events, not chat.
  - AC: a BPM vote produces one event with the new value and voter.

### 2.5 Files and the jam map

- JAM-30. Folder per jam: `<O11 Session data>/Jams/<date> <time> <jamId8>/` holding `jam.json` and `jam.bin` (recorder, one pair per segment), `own-<n>.flac`, `own.json` and `own.bin` (every recording player), and `ref/<key>.o11i|.o11l` (recorder). Every file is split into parts at 1.8 GB or 1.5 hours, whichever comes first, and at a host rate change, so it stays under CD-78's limits (2,000,000,000 bytes, 3 hours).
  - AC: a 5-hour jam at 96 kHz writes parts all under 1.8 GB and 1.5 hours; a rate change mid-jam starts a new part.
- JAM-31. `jam.json` (UTF-8, versioned, ≤ 1 MB): `version`, `jamId`, `segment`, `recorder` (key), `rate`, `startedAt` (UTC ms), `stoppedAt`, `server` (host name only, never an IP), `players` [{key, name, consent, token, firstFrame}], `tempo` [{frame, bpm, bpi}], `modes` [{frame, mode}], `events`, `chat` [{frame, key, text}], `files` [{name, sha256, frames, rate, channels}]. `jam.bin` (little-endian fixed records, layout in the schema doc): `intervals` {index, frame, len, moved}, `plays` {key, guid, frame, len} (Intervals), `anchors` {key, stream, seq, frame} (Live), `gaps` {key, frame, kind}, `live` {key, frame, heardMs, rttMs}. `own.json` holds `jamId`, `key`, `rate`, `latency` {in, out}, `clipped`; `own.bin` holds `guids` {guid, loopCount, utcMs, frame, len} and `anchors` {stream, seq, frame}. Rows of players who have not said Yes carry only their key; names, chat and audio of those players are not uploaded, and the server deletes their rows when the consent window closes (JAM-11).
  - AC: JSON schema and binary layout in the repo; o11proto and media-jobs validate golden files against them.
- JAM-32. No BWF in jam files: FLAC has no `bext` chunk, and the map carries more than one time reference can (answers ENG Q14). The plug-in can also "Save as WAV stems" (JAM-38).
  - AC: ENG Q14 closed with a pointer here.
- JAM-33. Crash safety. The writer flushes every 1 s; a crash loses at most 1 s. On next load, unfinished FLAC files are repaired (STREAMINFO rewritten) and `jam.json` is closed with `stoppedAt` = last flushed frame.
  - AC: kill the DAW 60 s into a jam: the repaired files decode to ≥ 59 s, and the jam uploads.
- JAM-34. Real-time safety. The audio thread only copies into preallocated rings (16 s per stream); FLAC encoding runs on the writer thread, and received bytes are stored from the network thread. Ring overflow stops that stream's recording with "Recording stopped for Anna: the computer was too busy", never silently.
  - AC: o11proto's allocation checker passes with recording on; a 1-hour 8-player test on machine A has zero overflows.

### 2.6 Local storage limits

- JAM-35. Sizes (estimates, Q11): own track as 24-bit FLAC, stereo at 48 kHz, about 0.6 to 0.75 GB per hour (noisy live inputs compress less), about double at 96 kHz; mono about half. Received audio at the room bitrate: Opus at the default 128 kbps is about 0.06 GB per hour per player. A recorder in an 8-player 1-hour jam writes about 0.75 + 7 × 0.06 ≈ 1.2 GB.
  - AC: measured on 3 real jams at 48 and 96 kHz, and the numbers updated here.
- JAM-36. Record refuses to start with less than 2 GB free ("Need 2 GB free to record"). Recording stops cleanly at 1 GB free ("Recording stopped: disk almost full") or after 6 hours.
  - AC: quota-limited volume test.
- JAM-37. Deletion. A player's No deletes their own track at once and tells the recorder to delete its copies of them. If a player has not answered when the consent window closes, the same happens. The Jams folder is capped at 20 GB by default (setting). Over the cap, the oldest jams whose upload the server has fully verified are deleted first. Jams not fully uploaded are never deleted automatically; the plug-in shows "3 jams not uploaded (4.2 GB)".
  - AC: a 21 GB folder loses only verified jams, oldest first; after B says No, no file on any machine holds B's audio.
- JAM-38. [O11] "Save as WAV stems": one 24-bit BWF WAV per player not set to Never, as heard, best copy available locally, all starting at frame 0 with `bext` time reference 0, for use in any DAW.
  - AC: the stems dropped at bar 1 in Ableton line up within 1 frame.

### 2.7 New O11 Session work

- JAM-40. [O11] Work list (none of it exists today):

| Area | Work |
|---|---|
| Protocol and server | caps bit 18, SERVER_JAM, CLIENT_JAM_CONSENT, `!rec`, recorder handover, server lines (JAM-10 to JAM-15) |
| Engine (o11proto) | GUID, `loopCount` and own-track frame per uploaded interval; received-bytes hook per remote channel with played frames; Live packet hook and playout anchors; event and chat hooks (JAM-17 to JAM-29) |
| Plug-in | Record button, Rec badge, consent after Stop and the standing setting, writer thread (FLAC writer, raw byte stores, binary sidecars), crash repair, jams list with sizes, storage limits and deletion, WAV stems (JAM-30 to JAM-38) |
| Accounts and upload | device-code sign-in, keychain storage, consent token, resumable uploader that pauses in a room (JAM-13, JAM-42, JAM-43) |
| Tests | e2e: 3 engines record a tone-and-click jam; conform checks of JAM-19, JAM-22 and JAM-25; handover |

  The plug-in is GPL in builds (Ableton Link) and uses JUCE; the DAW backend only receives files over HTTPS, so no code moves between the two. AC: each row has an issue and a test before R1.5 beta.

## 3. Upload to a new online project

Section 3 (JAM-41 to JAM-48) is R1.5 with O11 capture. Section 3.1 also serves exporter and template projects in R1.

- JAM-41. Placement rule (used by media-jobs, JAM-45). For each consenting player, a clip covers each maximal run of played audio (Intervals: consecutive non-silent GUIDs; Live: consecutive anchors) between join/leave and gaps longer than 2 intervals or 8 s, and is split at file part edges. Runs shorter than 1 s are dropped. The recorder's own track is moved earlier by its logged input plus output latency (JAM-17), so it sits where the recorder heard itself.
  - AC: a golden jam with 2 leaves and one long silence yields exactly the expected clips.
- JAM-42. [O11] Upload from the plug-in, after Stop or later from the jams list. The recorder sends `POST /v1/jams` with `jam.json` and `jam.bin` (signed in required); the API answers with the project ID and upload sessions per file (CD-78: staging, 8 MiB parts, 4 in parallel, resumable for 7 days). Order: map, received audio of Yes players, then the recorder's own track; a late Yes uploads that player's received audio the next time the recorder's plug-in runs. Progress is stored in the jam folder, so upload resumes after a DAW restart or network loss. While the plug-in is in a room, uploading pauses ("Upload paused while you're in a room. Upload now (may cause dropouts)"); the jams list shows an ETA.
  - AC: kill the DAW at 50% of a 600 MB file; reopen; upload resumes from the last part. With default settings, a pending upload during a 30-minute Live session adds zero dropouts to `live counters`.
- JAM-43. [O11] Each other consenting, signed-in player's plug-in offers "Upload my part" (automatic by default, setting "Upload automatically") and sends `own.json`, `own.bin` and own-track files to `POST /v1/jams/{jamId}/own`, with the same room pause. It may start before the recorder's upload ends.
  - AC: B's own track uploaded before the recorder's map is held and conformed when the map arrives.
- JAM-44. Withdrawal. A player who says No before their data is uploaded has it deleted locally (JAM-37). After upload, a player can withdraw at any time from the project or their account. The API removes their tracks, chat comments and blobs from the project in one server commit and purges them from history within 30 days (Q8). The dialog says "Copies people already exported or downloaded can't be recalled."
  - AC: B withdraws after upload; within 10 s B's tracks and comments are gone for everyone; after the purge, a version preview older than the withdrawal no longer plays B.
- JAM-45. Project creation (media-jobs, new job `jam-import`, Rust): validates `jam.json` (schema, ≤ 1 MB) and `jam.bin` (≤ 64 MB, ≤ 64 players), creates a project from a jam genesis (JAM-50), and commits it from the server peer with origin `sys:` (CD-41). Limits are sized from the worst case: 6 hours, 0.75 s intervals (BPI 2 at 160 BPM), 8 players, which gives 28,800 intervals, 201,600 plays and about 1.5 million anchors. Reference copies are rendered first (JAM-18, JAM-24); until then clips play as "Waiting for audio from {name}" (PUX-52), with `pending` refs held by the uploader's session (CD-80).
  - AC: the project opens within 5 s of the map upload, with clips hatched until their files verify. A golden 3-hour, 8-player jam imports, conforms and splits without a limit error.
- JAM-46. Conform and swap. When a player's own track verifies (CD-79), media-jobs renders a **conformed own track**: 24-bit FLAC at the project rate, the same length as that player's reference copy and split at the same 1.5-hour part edges. Own-track audio is placed per JAM-19, JAM-22 or JAM-25, with silence where the player sent nothing. It is server-made from verified inputs, so its ref is `verified` (CD-80). One `sys:` commit then sets `blob` on every clip of that player that points at the reference hash. Only the `blob` key changes, so trims, splits, moves, fades and gains users made meanwhile stay valid. Others see the toast "Anna's full-quality audio arrived".
  - AC: B splits and trims a reference clip, then the own track arrives: the edits remain, and the null test of each clip against the conformed file at the same source frames passes at −120 dBFS.
- JAM-47. Upload time. A 1-hour 4-player jam on the reference link (10 Mbit/s up): received audio (≈ 0.2 GB) is uploaded and the whole jam is playable for everyone within 4 minutes of pressing Upload. Each own track (≈ 0.7 GB) arrives within 10 more minutes on that player's link. On a 1 Mbit/s uplink an own track takes about 95 minutes per hour of jam, and the ETA says so.
  - AC: timed test on both links.
- JAM-48. Name: the room topic if set, else "Jam {date} {time}"; editable later.
  - AC: a room with topic "Tuesday blues" makes a project "Tuesday blues".

### 3.1 Mapping onto the collab-data model

- JAM-50. Jam genesis (instead of CD-15's): master track (no limiter in the MVP), one audio track per consenting player in join order (`name` = player name, `color` = join index mod 32), no MIDI track. `meta.rate` = the recorder's rate if 44.1 or 48 kHz, else 48 kHz. `meta.keepTime` = true (CD-8): a tempo change keeps every audio clip's time in seconds and rewrites its start tick in the same commit (PUX-72), whatever PUX Q23 decides for other projects. Exporter and template projects (JAM-97, JAM-101) use this genesis too.
  - AC: a 5-player jam with one refusal creates 4 audio tracks plus master. Changing a jam project's tempo leaves every clip's start in seconds unchanged (within half a tick).
- JAM-51. Tempo. `meta.bpm` = the BPM of the longest tempo section; `meta.sig` = 2/4 for BPI 2, else 4/4. Clip starts use that one tempo: `s` = round(frame × bpm × 960 / (60 × rate)); lengths are in source frames (CD-11), so audio plays at its true time and only the grid differs in other sections. Rounding moves a clip by at most half a tick (0.26 ms at 120 BPM), which is accepted. R1 has one tempo (CD-33); tempo maps are later (CD-12).
  - AC: a jam with 10 min at 120 and 2 min at 100 BPM imports at 120; a click at 100 BPM in the second section plays at its recorded times within half a tick.
- JAM-52. Jam root (new root, CD-8): `jam` (Map) with `id`, `mode` ("intervals", "live", "mixed", "template"), `recorder` (name), `startedAt`, `sections` (atomic: `[[startTick, bpm, bpi, firstIndex], …]`), `bounds` (atomic: int array of interval start ticks, at most 30,000), `players` (atomic: `[[key, name, trackId, verified, ioMs, rttMs], …]`), `highlights` (atomic, JAM-72). Interval lines are drawn from `bounds`, never stored as markers (a 6-hour jam can have 28,800, over CD-16's 1,000 markers).
  - AC: schema test; a 28,800-interval jam imports with 0 markers used by intervals.
- JAM-53. Markers (`markers` root): one per tempo or BPI change ("100 BPM, 16 beats"), mode switch ("Live", "Intervals"), and join or leave ("Anna joined"). At most 200 jam markers; past that, joins and leaves are dropped first.
  - AC: a 50-join jam keeps all tempo and mode markers.
- JAM-54. Chat → comments doc. The upload dialog's "Import chat" is off by default (Q10 closed): O11 Session has no chat view, so chat is rare and often banter. When it is on, each chat line from a consenting player becomes one comment with a clip anchor (`{k:"clip"}`, CD-19) on the sender's clip at that time, so it follows that clip through section tools. A line with no clip under it gets a time anchor. `author` is a system user "Jam chat", the body is "{name}: {text}", and the comments are written in the genesis commit (CD-90 checks client updates only). At most 1,000 lines; beyond that, the last 1,000 are kept and the summary says how many were dropped. Server and vote lines become no comments.
  - AC: a chat line at 2:00 shows as a pin on the sender's clip at 2:00; after inserting a duplicate section before it, the pin has moved with the clip.
- JAM-55. Members. Recorder = owner. Players with a valid consent token (JAM-13) become editors directly (no email) and get a notification "Anna uploaded a jam you played in" (CD-125). A late Yes joins the same way. Consenting players without an account are listed in the import summary with "Invite by email" (role picker, editor default, CD-88). Non-consenting players get nothing.
  - AC: 3 signed-in consenting players see the project in "Shared with me" within 10 s of creation.
- JAM-56. Import summary (shown once to the owner, then in Project settings): players and their state (own track arrived, reference only, unverified, waiting for consent), dropouts and "placed by estimate" intervals per player, clipped samples, logged latency, chat lines imported, and the placement (as heard).
  - AC: every field matches the map of a golden jam.

## 4. Jam-to-song tools (R1)

All tools are editor-only and act on the project doc only. Each is exactly one commit and one undo step (CD-39). They never write the comments doc: clip-anchored comments follow their clips (CD-19), time-anchored comments stay put, and a tool that moves time says "3 comments not moved". Analysis runs in media-jobs or a media worker and never blocks editing.

- JAM-70. Interval lane. A ruler lane under the bar ruler draws `jam.bounds` with interval numbers every 4th line (every line when zoomed in enough for 24 px). Click a number: time selection = that interval; Shift+click extends. Command palette "Go to interval n". Snap gets a local value "Interval" (CD-20). Projects without a `jam` root use 4-bar units for the tools below.
  - AC: clicking interval 12 selects exactly `bounds[11]` to `bounds[12]`.
- JAM-71. Split at intervals: splits selected clips (or all clips in the time selection) at every interval line inside. If the result would exceed CD-16's 20,000 clips, it refuses with "Too many clips: select fewer intervals".
  - AC: a 16-interval clip becomes 16 clips that play back sample-identical (PUX-66); splitting all of a 3-hour 8-player jam at 2 s intervals is refused with that text.
- JAM-72. Highlight finder ("Find highlights", per project). Units are intervals (or 4-bar units). Per source blob, media-jobs builds `feat-v1` once, natively only: source downmixed to mono at 22,050 Hz, 4096-point Hann frames, hop 2048; per frame the mean square and a 12-bin chroma (bins 65 Hz to 2,093 Hz, magnitudes, L2-normalized); and a 16th-note onset envelope at the jam tempo. The client that presses the button ranks in a worker and commits the list to `jam.highlights`, so everyone sees the same result. For each unit *u*, using only unmuted, non-deleted clips with their clip gain and track volume:
  - energy *E(u)* = 10·log10 of the sum over tracks of mean square × linear gain², floor −100;
  - activity *A(u)* = number of tracks whose own level in *u* is above −45 dBFS;
  - repetition *R(u)* = mean of the two largest cosine similarities between the feature vector of *u* (energy-weighted chroma sum, then the onset envelope, each L2-normalized and concatenated) and those of *u*−2, *u*−1, *u*+1, *u*+2 (existing ones only);
  - score *S(u)* = 0.5·z(*E*) + 0.3·z(*R*) + 0.2·z(*A*), z = (x − mean) / std over the jam (0 when std is 0). Weights and thresholds are tuned on 20 real jams before they are frozen (Q9).
  A highlight is a window of *w* = max(4, ceil(30 s / unit length)) consecutive units; windows are ranked by mean *S*; the top 5 that do not overlap are kept, ties to the earlier one. AC: (a) a golden jam of 8 quiet random units, 8 loud repeated 4-chord units and 8 loud random units: highlight 1 is exactly the repeated block; (b) the committed list equals the native reference ranking; (c) a 1-hour 8-track jam ranks in under 2 s on machine A once `feat-v1` is cached.
- JAM-73. Highlights panel: list of up to 5 ranges from `jam.highlights` with interval numbers, length and score. Click selects the range and sets my loop region (local, PUX-76). "Mark" adds markers "Highlight 1 start/end". "Crop to this" runs JAM-78 on it.
  - AC: each action on a golden jam gives the expected selection or markers.
- JAM-74. Trim silence: on selected clips (or all jam tracks), find stretches where the 50 ms RMS (hop 10 ms) of the clip's source stays below the threshold (−50 dBFS default; −40 or −60) for at least the minimum length (2 s default; or "Whole intervals only"). Split at each stretch, delete it, keep 50 ms before audio returns and 200 ms after it fades, 10 ms fades on new edges.
  - AC: a clip with three 5 s silences becomes 4 clips; no click above −60 dBFS at new edges.
- JAM-75. Place as played / Place as heard: moves the clips of the selected tracks by the per-interval offsets in `asplayed-v1` (JAM-20), splitting a clip where the offset changes inside it. Reference-only players move by one interval.
  - AC: the JAM-20 test.
- JAM-76. Insert duplicate of a section (Cmd+Shift+D, PUX-170 spike): with a time selection, copies every clip part inside it to right after it and moves everything after the selection's end right by its length, on all tracks; markers and `jam.bounds` after that point move too. "Repeat ×N" (2-8) repeats it.
  - AC: duplicating intervals 5-8 of a 16-interval jam gives 20 intervals of music with the old 9-16 now at 13-20. One Cmd+Z restores everything; the gesture made one commit in the project doc and none in the comments doc.
- JAM-77. Delete section: removes the time selection on all tracks and closes the gap (same rules as JAM-76 in reverse).
  - AC: deleting intervals 3-4 leaves 14 intervals, sample-identical to the original elsewhere.
- JAM-78. Crop to selection: delete everything outside the time selection and move the selection to bar 1.
  - AC: crop of highlight 1 leaves only its clips, starting at bar 1.
- JAM-79. Section fades: "Fade in over selection" and "Fade out over selection" set equal-power fades on every clip part in the selection so the level goes from 0 to full (or full to 0) across it, splitting clips at the selection edges first.
  - AC: a 1-interval fade-out on 4 tracks ends in digital silence at the selection end on all 4.
- JAM-80. Fades and clip tools otherwise follow PUX-64 to PUX-71. Concurrent use follows CD-22 (one `span` wins whole). Time-shifting tools (JAM-75 to JAM-78, JAM-81) rewrite each affected clip's `span` in one commit; a concurrent move of one of those clips by another user may leave it misplaced, accepted as rare (as CD-34).
  - AC: scripted concurrency test reproduces this outcome and no clip is lost.
- JAM-81. Tighten timing. In Live, every remote player sits late by about their round trip, since they played along with delayed audio and were heard with delay again. Every player also sits late by their own input plus output latency. The tool shows, per track, the logged shift (`jam.players` `ioMs`, plus `rttMs` for Live stretches), with an editable ms field (0 where nothing was logged), and applies them in one commit.
  - AC: 3 synthetic Live players at 15, 30 and 45 ms round trip land their clicks within 2 ms of each other after Tighten; one Cmd+Z undoes it.

## 5. Exporter plug-in for desktop DAWs (R1)

A separate plug-in, not part of O11 Session (Leo: the exporter is "not in session plugin"). Working name "{DAW} Send".

- JAM-90. Formats and build: VST3 (macOS, Windows), AU (macOS), CLAP (macOS, Windows), from one JUCE 9 code base (released July 2026 per KVR; unverified here). CLAP is built natively if JUCE 9 supports it, else through clap-juce-extensions (MIT). A closed binary needs a JUCE licence: Starter (free up to $20,000 yearly revenue) or Indie ($40 a month or $800, up to $300,000), chosen by the company's revenue (Q6); budget Indie.
  - AC: pluginval passes at strictness 5 for VST3 and AU; clap-validator passes for CLAP.
- JAM-91. One instance per track, plus one required on the master for export capture. Inserts run before the fader and pan in most hosts (Cubase and Nuendo have post-fader slots; per host in JAM-100), so the capture is pre-fader, and the instance says so: "Captures before your fader. Put a gain device before {DAW} Send to keep your levels." An insert also sees audio before the host's delay compensation for that track. So media-jobs aligns each track to the master capture by cross-correlation (±100 ms search), applies the result as a source-frame offset, and lists the offsets in the import summary. The instance shows: name (from the host where it passes one, JAM-94, else "Track N", editable), colour, capture state, and a session code. Instances in one host process join one session automatically. Instances in sandboxed processes join through a session file in the user's temp folder, keyed by the session code.
  - AC: in Bitwig with per-plug-in sandboxing on, 8 instances find one session (Bitwig sandboxing behaviour unverified). A track behind a plug-in with 1,024 samples of latency lands within 1 frame of its true position in the files.
- JAM-92. Export capture. The user presses "Capture next export" on any instance, then exports or bounces in the DAW. Each instance writes every block it gets with the host's position (`timeInSamples`, PPQ position, BPM, time signature, playing flag) through a 16 s ring to one shared writer thread per process, which appends 32-bit float WAV parts of at most 1.8 GB. The capture starts at the first block with the playing flag set. It ends 2 s after the last block, or when playing stops. When the ring is 75% full, `process()` waits for the writer if the host reports offline rendering, or if blocks arrive faster than 1.5 times real time over 1 s by wall clock (an export, even where Ableton keeps VST3's mode at `kRealtime`). If the ring still overflows, the capture is marked broken with "The export ran faster than your disk. Export again or use Capture while playing."
  - AC: 32 instances on a 4-minute song in Reaper, and a 32-track export at full speed in Ableton Live 12, each on machine A's SSD: 32 files and zero broken captures.
- JAM-93. Capture while playing: the same, in real time, between Start and Stop in the plug-in (or the next transport play-stop), up to 6 hours.
  - AC: a real-time capture and an export capture of the same song null below −90 dBFS per track when the song has no random elements.
- JAM-94. What hosts pass (checked 2026-10-26 in forum threads, not vendor docs; to be tested per host in the spike, JAM-100):
  - Transport position and tempo: passed in all formats while playing (VST3 `ProcessContext`, AU host callbacks, CLAP transport events), including during export, since hosts play the song to render it (unverified per host).
  - Offline flag: VST3 has `kOffline` processing mode set through `setupProcessing`; Ableton Live does not set it for VST3 during export (JUCE forum, reports from 2021 to July 2024, unresolved). AU has an offline-render property, set by Logic only in some cases (unverified). CLAP has a `render` extension (realtime or offline); host support unverified. So the exporter also detects exports by wall clock (JAM-92) and finds the song by the playing flag and PPQ position.
  - Track name and colour: VST3 `IInfoListener` (JUCE `updateTrackProperties`), CLAP `track-info` extension (exists; fields and host support unverified), AU has no standard track-name property (unverified). JUCE forum 2017: Logic reported it with a JUCE patch, Reaper and Nuendo did not at the time. Fallback: the instance's name field.
  - Insert point: before or after the fader and pan, and whether post-fader slots exist (JAM-91).
  - Audio device input and output latency: whether a plug-in can read it at all (needed by JAM-17; unverified, likely not in VST3).
  - Hosts may skip processing for plug-ins on silent, muted or frozen tracks, or suspend plug-ins that receive no audio (a Cubase option, unverified); a track that is not processed during the export produces a shorter file, which is placed by its first block's position and padded with silence.
  - Hosts may render in several passes (stem exports, pre-roll for loops; unverified per host): for each instance only the last pass that covers the song range is kept.
  AC: the spike fills a table per host (Ableton Live 12, Logic Pro, Reaper 7, Bitwig 5, Cubase 14, Studio One 7, FL Studio 2025) with each row above as measured.
- JAM-95. Placement. All instances of one session share the host's sample timeline, so each file's start is its first block's `timeInSamples`; tick = PPQ × 960 at that block, rounded (CD-4). Tracks starting at the same block get the same tick and stay sample-aligned to each other. A tempo change during the capture is recorded as events; the project takes the tempo at the song start (R1 one tempo, JAM-51) and adds markers at changes.
  - AC: a click on every track at bar 9 lands within 1 frame across tracks in the files, and within half a tick of bar 9 in the project, in every host of JAM-94.
- JAM-96. Sign-in and upload. Device-code sign-in shared with O11 Session (a code shown in the plug-in, confirmed in the browser), token in the OS keychain. After capture, the plug-in encodes each file to 24-bit FLAC and offers "New project" or "Add to project…" (my projects where I am editor). Upload uses `POST /v1/imports` with a manifest {session, host, rate, tracks [{instanceId, name, colour, files, startTick, startSample, master}], tempo, sig, jam {bpi} or null} and CD-78 resumable upload.
  - AC: kill the DAW mid-upload; the next start of any instance resumes it.
- JAM-97. Landing. New project: genesis per JAM-50 (with `meta.keepTime`) with one audio track per instance in host order where known, else by name; the master capture is used for alignment (JAM-91) and not added as a track. `meta.bpm`, `meta.sig` and `meta.rate` (44.1 or 48 kHz; other rates are converted by media-jobs) come from the host. Existing project: tracks are matched by instance ID from earlier sends; "Replace last send" (default) soft-deletes that send's clips and adds the new ones in one server commit; "Add as new tracks" appends. If the project tempo differs from the host tempo, the dialog asks "Place by bar (stretches nothing, may drift) or by time?"
  - AC: sending the same session twice with "Replace" leaves one set of clips; history shows both.
- JAM-98. CPU and memory: capture costs at most 0.5% of one core per instance on machine A at 48 kHz/128 frames; memory per instance at most 8 MB plus its ring.
  - AC: 32 instances in Reaper on machine A.
- JAM-99. The exporter never sends audio anywhere but our API, and only after the user presses Upload.
  - AC: a network capture during export shows no traffic until Upload.
- JAM-100. Spike (week 1 of the exporter): measure JAM-94's table, block sizes and threads during export, multi-pass behaviour, silent-track skipping, the insert point and device latency in the seven hosts.
  - AC: the table is filled in and this section updated.
- JAM-101. Jam template (R1). Works with O11 Session as it is today. O11 Session's per-player outputs ("Player 1" to "Player 8", README "Per-player outputs") each feed a DAW audio track carrying {DAW} Send, as do the player's own input track and the master. The user captures while playing (JAM-93), or records the tracks in the DAW and captures an export (JAM-92). The upload dialog's "This is a jam" option asks for BPI (optional) and draws interval lines every BPI beats from bar 1 into a `jam` root with mode "template". Interval starts fall on those beats when O11 Session leads Link with quantum = BPI (plugin README; unverified per host). The option also requires ticking "Everyone in these tracks agreed to the upload". The template path has no chat, no lossless remote audio and no per-player consent; those come with R1.5. Templates and a short guide ship for Ableton Live 12, Reaper 7 and Bitwig 5.
  - AC: a 4-player Intervals jam reaches a project through the exporter with one track per player and interval lines that match the room's boundaries within half a tick.

## 6. Second release (outline only)

- JAM-120. AI stem separation, server-side, for mixed recordings only (a phone recording of a rehearsal, an old NINJAM archive, a mixdown). Per-player jam tracks never need it. Output: 4 tracks (vocals, drums, bass, other) added under the original, which is muted. No AC yet.
- JAM-121. Model licence (checked 2026-10-26): Demucs code is MIT; its pretrained weights are disputed: the Hugging Face card for HTDemucs says MIT, while the author earlier wrote in Demucs issues that the weights are for research only under MUSDB terms (Hugging Face discussion, unanswered). Open-Unmix UMX-HQ weights are MIT per their card, trained on MUSDB18-HQ. Spleeter is MIT for code and models (Deezer newsroom; not re-read this pass). All MUSDB-trained weights carry the dataset-terms question, so legal review picks the model (Q13). No AC yet.
- JAM-122. Separation runs as a media-jobs GPU job, results stored as normal blobs; cost per hour of audio and queue time to be estimated before R2 planning. No AC yet.
- JAM-123. Partial import of Ableton `.als` (gzipped XML, undocumented), Reaper `.rpp` (plain text) and DAWproject (MIT, XML in ZIP): tracks, audio and MIDI clips, tempo, warp markers, mixer levels; devices become named placeholders. Media must be found next to the file or uploaded with it. CD-116's ZIP and XML limits apply; parsers run in a worker and are fuzzed. No AC yet.

---

## Depends on

From `collab-data.md`:
- Resumable staged upload, verification and blob refs (CD-78, CD-79, CD-80); `sys:` server commits excluded from undo (CD-41); limits (CD-16); comments doc and anchors (CD-18, CD-19); notifications (CD-125); members and invites (CD-88).
- Done in this review: CD-8 adds `meta.keepTime` and `jam.highlights`. Done earlier: CD-8 `jam` root, CD-15 jam genesis, CD-80 server-made tracks verified.
- Change requests: CD-81 adds `derived/<hex>/feat-v1` (JAM-72) and `derived/<jamId>/asplayed-v1` (JAM-20); CD-94 adds `POST /v1/jams`, `POST /v1/jams/{id}/own`, `POST /v1/jams/{id}/consent`, `POST /v1/imports`; media-jobs adds `jam-import`, reference render, conform and alignment jobs (JAM-18, JAM-24, JAM-45, JAM-46, JAM-91).

From `engine-media.md`:
- Source-frame clip lengths and rate conversion (ENG-31, ENG-36); FLAC and Opus decode (ENG-54); native build for media-jobs (ENG-97). Change request: `feat-v1` feature builder in the native `media` library (JAM-72); no Wasm build needed.

From `product-ux.md`:
- Clip editing (PUX-64 to PUX-71), "Waiting for audio" (PUX-52), sharing (PUX-34), notifications (PUX-132). Done in this review: PUX-72 keeps audio time in seconds in `meta.keepTime` projects, so PUX Q23 no longer blocks jams. New UI: interval lane, highlights panel, Tighten timing, import summary, jam tools in menus and palette, upload dialog texts.

From `o11proto` and the O11 Session plug-in: JAM-40 (R1.5 only; R1 needs no O11 change).

## Open questions

- Q1. Staging (home answered by Leo 11:19: capture lives in O11 Session behind "connect to room studio" + Record): does it ship in R1 and replace the stopgap? Original text: R1 ships the exporter and the jam template (JAM-101) with no O11 change; O11 capture (sections 2 and 3) follows in R1.5, inside O11 Session (recommended: it has the per-player streams, GUIDs and consent) rather than in the exporter. Leo said only that the exporter is not in the session plug-in.
- Q2. Default placement: as heard by the recorder (JAM-20, one real listener's mix) or as played (each player's interval *n* together, JAM-75)?
- Q3. Jams with tempo changes: one project at the main tempo (JAM-51) or one project per tempo section?
- Q4. Should older O11 Session and other NINJAM clients be able to consent through a chat command (`!consent yes`), unverified?
- Q5. Closed: the Live speed range is ±0.5 % (ENGINE.md 16.6); JAM-24 and JAM-25 use it.
- Q6. Exporter licence: JUCE Starter or Indie, by the company's revenue (JAM-90). O11 Session's own release stays GPL through Link.
- Q7. Message numbers `0x0A`, `0x88` and caps bit 18 (JAM-12): confirm they are free in PROTOCOL.md and in Leo's other clients.
- Q8. Withdrawal after upload (JAM-44): purge from history within 30 days, against CD-27 and CD Q16 (GDPR).
- Q9. Highlight weights 0.5/0.3/0.2 and the −45 dBFS activity threshold (JAM-72) are guesses; tune them on 20 real jams rated by Leo's band, then freeze.
- Q10. Closed: chat import is off by default (JAM-54).
- Q11. Storage: a 3-hour, 8-player jam is about 14-18 GB of own tracks, against the proposed 20 GB free plan (CD Q18). Options: each uploader pays for their own track (recommended); the free plan keeps lossless audio for 30 days, then Opus; or the free plan uploads 16-bit FLAC. Rates to be measured (JAM-35).
- Q12. Closed: o11proto's optional session archive (PROTOCOL.md 7.3) is not used; recording is client-side.
- Q13. Stem model choice after legal review (JAM-121).
- Q14. Every "(unverified)" host fact in JAM-94, to be settled by the JAM-100 spike.
- Q15. Product name for the plug-in texts ("Upload to {DAW}"); same as PUX Q20.

## Sources checked 2026-10-26

- Ableton Live and the VST3 offline flag: [JUCE forum, "Ableton VST3 isNonRealtime() not set"](https://forum.juce.com/t/ableton-vst3-isnonrealtime-not-set/46912) (2021 to July 2024, no fix).
- Track name in plug-ins: [JUCE forum, track name/colour from host](https://forum.juce.com/t/anyway-for-a-juce-plugin-to-detect-get-track-name-color-from-host-daw/17504?page=2) (2017).
- CLAP `render` and `track-info` extensions: [CLAP docs index](https://docsearch.algolia.com/mcp/docs/repo/free-audio/clap).
- JUCE 9 and CLAP: [KVR, JUCE 9 now available](https://www.kvraudio.com/news/juce-9-now-available-67802) (21 July 2026); [JUCE roadmap Q3 2024](https://juce.com/?p=1627). Licence tiers: [JUCE 8 EULA](https://juce.com/legal/juce-8-licence/). Taken from the critique, not re-read.
- Inserts before the fader: [Music Guy Mixing, pre-fader and post-fader](https://www.musicguymixing.com/pre-fader-post-fader/); other hosts to confirm in JAM-100.
- Demucs weights licence: [Hugging Face, "Is the license: mit on these weights intentional?"](https://huggingface.co/adefossez/HTDemucs/discussions/1).
- Open-Unmix UMX-HQ weights: [Hugging Face model card](https://huggingface.co/edgetools/umx-hq).
- Spleeter: [Deezer newsroom](https://newsroom-deezer.com/2020/02/releasing-spleeter-deezer-research-source-separation-engine/) (redirected; not read).
- O11 Session facts: `/home/user/o11-session/README.md`, `plugin/README.md` (no Ogg, no chat view, 8 player outputs, Link quantum = BPI, `live counters`), `o11proto/PROTOCOL.md` (4.2 anonymous names, 7.4 DOWNLOAD_BEGIN, 7.5 queue of two), `o11proto/ENGINE.md` (4.4 `loopCount`, 6.4 FLAC 16-bit dither, 8.7 dropouts, 16.6 speed ±0.5 %).

## Review log

Review of `critique-jams.md` (20 items), 2026-10-26. 18 accepted, 2 partly accepted, 0 rejected outright.

1. Accepted. Consent now gates the upload, not the recording: everyone records locally, the prompt comes after Stop (plug-in and browser), the standing setting is Ask / Always allow / Never, Yes is accepted for 7 days, and a No deletes local files (JAM-2, JAM-11, JAM-37).
2. Accepted. Placement by estimate from `loopCount` for GUIDs the recorder never heard (JAM-22), and recorder handover within one jam ID (JAM-10). UTC time is logged as a cross-check only; the plug-in cannot discipline the OS clock.
3. Accepted. `senderIndex` is removed; as-played slots come from each sender's `loopCount` (JAM-20); JAM-75 is "Place as played".
4. Accepted. The speed range is ±0.5 %; anchors every 100 ms and at every speed step, skip, rebuffer and host gap, in binary sidecars; cross-correlation refinement; Q5 closed (JAM-24, JAM-25).
5. Accepted. Latency is logged; the recorder's own track is compensated at import (JAM-41), and the new Tighten timing tool handles the rest (JAM-81). Host-reported device latency is unverified and goes into the spike (JAM-94).
6. Accepted. Pre-fader wording, a master instance is required, and cross-correlation alignment is applied as a source-frame offset (JAM-91).
7. Accepted. Faster-than-real-time detection by wall clock, and one writer per process; an Ableton AC is added (JAM-92). The "device clock" test is dropped: plug-ins cannot see the device clock.
8. Accepted. Limits are sized for 6 hours, 0.75 s intervals and 8 players; binary sidecar; parts at 1.8 GB or 1.5 hours; conformed output split the same way; JAM-71 refuses past CD-16 (JAM-30, JAM-31, JAM-45, JAM-46, JAM-52, JAM-71).
9. Accepted as an open question with options and a recommendation (Q11). Size estimates corrected, with measurement at 48 and 96 kHz (JAM-35).
10. Accepted. Uploads pause while in a room, with "Upload now" and an ETA; received audio goes first; a 1 Mbit/s case is added (JAM-42, JAM-43, JAM-47). The 25% bandwidth cap was not taken: pausing is simpler and testable.
11. Accepted. Chat uses clip anchors, and section tools never write the comments doc (JAM-54, section 4 intro, JAM-76 AC).
12. Accepted. Jam and exporter projects set `meta.keepTime`. CD-8 and PUX-72 were edited (JAM-50).
13. Partly accepted. ACs now test file alignment (frames) and timeline alignment (half a tick) separately (JAM-19, JAM-51, JAM-95). Rejected: the sub-tick `sf` offset, because half a tick (0.26 ms at 120 BPM) is below audible timing and tracks of one export round identically.
14. Accepted. The recorder stores received bytes unchanged, and the server renders reference copies; no Ogg and no re-encode; 16-bit FLAC wording fixed; new part on a rate change; clipped samples counted (JAM-4, JAM-17, JAM-18, JAM-24, JAM-30).
15. Accepted. R1 is now the exporter plus the jam template (JAM-101), and O11 capture moves to R1.5 behind Q1.
16. Accepted. JUCE 9, CLAP native if available, Starter or Indie licence (JAM-90, Q6).
17. Accepted. The player key is a random per-jam ID (per jam, not per install, so jams cannot be linked); `@` and what follows are stripped from names (JAM-1, JAM-12).
18. Partly accepted. Features are built only in media-jobs, and the ranking is committed to `jam.highlights`, so the Wasm/native identity requirement is gone (JAM-5, JAM-72). Rejected: dropping repetition from R1, because the brief names "energy and repetition"; the weights are tuned before freezing (Q9).
19. Accepted. "Import chat" is off by default and uses clip anchors; Q10 closed (JAM-54).
20. Accepted. The JAM-2 AC is reworded, the consent text warns about microphone bleed, JAM-11 points to JAM-44, and the withdrawal dialog says copies can't be recalled.

Edits to other specs (IDs unchanged): `collab-data.md` CD-8 adds `meta.keepTime` and `jam.highlights`; `product-ux.md` PUX-72 keeps audio time in seconds in `keepTime` projects.
