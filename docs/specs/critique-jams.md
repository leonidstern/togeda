# Critique: jams.md v0.1

2026-10-26. Adversarial review of `jams.md` against `../brief.md` (final section), the sibling specs, and O11 Session's `README.md`, `plugin/README.md`, `o11proto/PROTOCOL.md` and `o11proto/ENGINE.md`. I wrote it as a weekly online jammer and a plug-in engineer. The spec was not edited.

20 items, most serious first: 2 blockers, 13 major, 5 minor.

---

**1. Blocker. JAM-2, JAM-11, JAM-16. Consent cannot work as written, and most players will end up excluded.**
- Problem: JAM-11 lets a player change No to Yes mid-jam and "includes their whole part from frame 0". But under JAM-2 and JAM-16, nobody records a non-consenting player: not their own plug-in, and not the recorder's reference copy. So that audio does not exist. The prompt also appears in the plug-in window. While people play, that window is usually closed or behind the DAW, and their hands are on instruments. The default is No, and an unanswered prompt counts as No. In a real jam most players never click, so most uploads will be missing players.
- Fix: Gate the upload, not the recording. Every client with bit 18 records its own track locally from Record. The recorder keeps reference copies of everyone locally. Ask for consent after Stop, in the plug-in and by browser notification for signed-in players. Add a standing setting: "Recordings in rooms I join: Ask / Always allow / Never". Rewrite JAM-2 as "nothing leaves a player's machine without their consent". Delete the local files of non-consenting players once the upload is sealed. New AC: B ignores the prompt during the jam, says Yes 10 minutes after Stop, and B's full part from frame 0 is uploaded.

**2. Blocker. JAM-10, JAM-22, JAM-46. The recorder is a single point of failure, and dropouts on the recorder's side do not heal.**
- Problem: An own track is placed only at the frames where the recorder heard each GUID. If the recorder missed a GUID (packet loss, its own reconnect, a slot-1 replacement under PROTOCOL 7.5), that GUID has no frame. The conform then writes silence, which contradicts JAM-22's AC ("the conformed own track has none [gaps]"). Also, "The recorder leaving stops the recording". In a 3-hour jam, one DAW crash or Wi-Fi drop on one machine ends the jam for everyone. Restarting creates a new jam ID and a second project.
- Fix:
  - Each own.json logs, for every GUID, the sender's interval count and a UTC time from an NTP-disciplined clock.
  - The conform places a GUID the recorder never heard at the last heard slot of that sender, plus the number of intervals in between. This holds within one tempo section. Such clips are flagged "placed by estimate".
  - When the recorder leaves, the server hands the recorder role to the next consenting player with bit 18. The jam ID stays the same, and the maps are merged on import.
  - ACs: cut the recorder's network for 30 s, and the conformed own tracks have no gap. Kill the recorder's DAW, and recording continues under B as one jam.

**3. Major. JAM-20, JAM-31 (`plays.senderIndex`), JAM-75. The recorder cannot know the sender's interval number, and the "one interval late" offset is not constant.**
- Problem: DOWNLOAD_BEGIN carries the GUID, fourcc, channel and user name, and no interval index (PROTOCOL 7.4). Interval counters are local to each client (ENGINE 4.4). The offset is also not always one interval:
  - A late interval plays one interval later (ENGINE 8.7).
  - A third queued download replaces the newest one, so an interval is dropped (PROTOCOL 7.5).
  - Sync's `setIntervalEnd` and the drift between audio interfaces move the boundaries.
  
  So a uniform "Shift by one interval" turns "as heard" into nonsense after the first slip.
- Fix: Remove `senderIndex` from the recorder's map. Derive each sender's interval number from their own.json at conform time. Make JAM-75 "Place as played": media-jobs computes the slot for each GUID. A uniform ±1 shift remains only as the fallback for players with a reference copy only. AC: a golden jam with one late interval and one replaced interval comes out correct as played on every interval.

**4. Major. JAM-25, Q5. Wrong fact: the Live speed range is documented, and the AC uses a figure 10 times too small.**
- Problem: ENGINE 16.6 limits Live playout speed to ±0.5 %, which is 5,000 ppm. The AC tests ±500 ppm. At 0.5 %, a 1 s conform segment drifts by 5 ms, so "within 1 ms" fails. Sinks also skip audio inside a segment: after a buffering burst, on host gaps of up to 0.5 s, and when a block is late for good. A 1 s anchor misses all of these.
- Fix:
  - Log an anchor at every speed-step change, skip, rebuffer and host gap, and at least every 100 ms. Store them in a binary sidecar (`anchors.bin`, 16 bytes each), not in JSON.
  - Refine the placement by cross-correlating the own track against the reference copy in 50 ms windows. Both files exist, so this is cheap on the server.
  - Close Q5 with ENGINE 16.6.
  - AC: ±0.5 % speed plus an injected 300 ms host gap, with every click within 1 ms.

**5. Major. JAM-20, JAM-23 to JAM-25. Live jams import out of time, and nothing tightens them.**
- Problem: In Live mode, "as heard" places every remote player late by their full delay. The plug-in itself reports this, for example "Live 28 ms". The recorder's own track is also late by the recorder's own output plus input latency, which is often 10-25 ms at a 256-sample buffer, because the plug-in captures input after the interface. Musically, B played in time with A delayed by d, so in A's timeline B sits about 2d late. The result is a flammy ensemble with players 20-60 ms apart. Drummers will hear it at once.
- Fix:
  - Log per player `heard` and `rtt` from the engine's `live` line, plus the recorder's input and output latency as the host reports them.
  - On import, move the recorder's own track earlier by its I/O round trip.
  - Add a "Tighten Live timing" tool: one commit that moves each remote track earlier by its logged round trip.
  - AC: 3 synthetic players at 15, 30 and 45 ms land their clicks within 2 ms after Tighten.

**6. Major. JAM-91, JAM-95. Wrong fact: "inserted last" is not post-fader, and the capture misses delay compensation.**
- Problem: In Ableton Live, Logic, Bitwig, Reaper (by default) and Pro Tools, insert plug-ins run before the channel fader and pan. Cubase and Nuendo have separate post-fader slots. So the user's fader moves, pan and volume automation do not carry over. Second, at its insert point the exporter sees audio before the host's delay compensation for that track. A track with a lookahead limiter or a linear-phase EQ upstream arrives late by that latency. JAM-95's AC ("within 1 frame in every host") therefore fails in ordinary sessions.
- Fix: Say "pre-fader capture" in the UI ("Put a Utility or gain device before {DAW} Send to keep your levels"). Require one instance on the master. Have media-jobs align each track to the master capture by cross-correlation (search ±100 ms) and report the offsets it found. AC: a track behind a plug-in with 1,024 samples of latency lands within 1 frame.

**7. Major. JAM-92, JAM-94. Fast exports in Ableton will break captures.**
- Problem: The spec admits that Ableton never sets the VST3 offline mode. That is confirmed: in the JUCE forum thread, the mode stays `kRealtime`, and the problem was still unresolved in July 2024. The spec then lets `process()` wait only when the offline flag is set. In Ableton a fast export overflows the 16 s ring, and the capture is "broken". Ableton is the main host for these users: O11 Session syncs to it through Link.
- Fix: Detect a faster-than-real-time render by wall clock. If the host delivers more than 1.5 times real time over 1 s, or the playing flag is set while the audio device clock is not advancing, treat the render as offline and allow the wait. Use one shared writer per process, with sequential appends. AC: an Ableton 12 export of 32 tracks at full speed on machine A, with zero broken captures.

**8. Major. JAM-30, JAM-45, JAM-46, JAM-52, JAM-71 against CD-16, CD-78 and ENG-57. Long jams hit every limit.**
- Problem: An 8-player jam at BPI 4 and 120 BPM (2 s intervals) runs into all of these:
  - Plays: 3 hours gives 7 × 5,400 = 37,800, over JAM-45's limit of 20,000 plays. Even 2 hours (25,200) is over.
  - Clips: "Split at intervals" across 3 hours gives 43,200, over CD-16's 20,000.
  - Conformed own track: a 3-hour stereo file at 24-bit and 48 kHz is about 1.9-2.3 GB, over 2,000,000,000 bytes, and the 3-hour limit is reached exactly. JAM-30 splits the source files at 2 hours, but JAM-46 still makes one conformed file "as long as the reference copy".
  - At a host rate of 96 kHz, even 2-hour parts go over 2 GB.
  - Within the 6-hour cap at BPI 2 and 160 BPM (0.75 s intervals), `bounds` reaches 28,800, over the limit of 20,000.
- Fix:
  - Size every limit from the worst case: 6 hours, 0.75 s intervals, 8 players.
  - Move `plays` and `anchors` into the binary sidecar.
  - Split the conform output at the same 2-hour part boundaries, and split clips at part edges.
  - Split source parts by bytes (1.8 GB), not by hours.
  - JAM-71 refuses with "Too many clips: select fewer intervals" when the result would exceed CD-16.
  - AC: a golden 3-hour, 8-player jam imports, conforms and splits without a limit error.

**9. Major. JAM-35, Q11, against CD Q18. One weekly jam fills the free plan.**
- Problem: A 3-hour, 8-player jam needs about 8 × 3 × 0.6-0.75 GB of own tracks (14-18 GB) plus 2.5 GB of reference copies. The proposed free plan is 20 GB per owner. JAM-4 then makes the FLAC copies mandatory. The JAM-35 estimates (0.6 GB per hour for stereo) are also at the low end: 24-bit FLAC of noisy live inputs often compresses to only 55-70 %.
- Fix: Decide before R1 how jam storage is counted:
  - each uploader pays for their own track, not the owner;
  - the free plan keeps lossless audio for 30 days, then falls back to Opus;
  - or the free plan uploads 16-bit FLAC.
  
  Measure the real rates on the 3 jams of JAM-35, at both 48 and 96 kHz.

**10. Major. JAM-43, JAM-47. Background uploads will ruin the next jam, and slow uplinks are ignored.**
- Problem: "Upload automatically" is on by default and starts after Stop. Jammers usually keep playing or open the next room. A full-rate FLAC upload saturates a home uplink, and Live's UDP stream (with its 10-20 ms buffer) or Intervals uploads then drop out. JAM-47 assumes a 10 Mbit/s uplink. On a common 1-2 Mbit/s ADSL or cable uplink, 0.6 GB takes 40-80 minutes per hour of jam.
- Fix: The uploader pauses while the plug-in is in a room, or caps itself at 25 % of the measured uplink, with a floor of 256 kbit/s. It shows an ETA, uploads reference copies first so the project is usable early, and resumes when the room is left. AC: an upload running during a Live session adds zero dropouts to the engine's `live counters`. Add a 1 Mbit/s case to JAM-47.

**11. Major. JAM-54, JAM-76, JAM-77 against CD-39 and CD-19. Section tools that move comments cannot be one undo step.**
- Problem: JAM-76 and JAM-77 move "time-anchored comments after that point". Comments live in a separate Loro doc with its own UndoManager (CD-7, CD-39). So a single gesture makes two commits and two undo steps. A failure or an offline client can leave the two docs out of step. Hundreds of imported chat pins make this worse.
- Fix: Import chat lines with a clip anchor (`{k:"clip"}`, CD-19) on the sender's clip at that time, so they follow `span` for free. Section tools never touch the comments doc. User comments with time anchors stay put, and the tool says "3 comments not moved". AC: Insert duplicate followed by one Cmd+Z restores everything, with one commit in the project doc and none in the comments doc.

**12. Major. JAM-51 against PUX-72 and Q23. With the shipped default, a jam falls apart on the first tempo edit.**
- Problem: O11 rooms run at integer BPM, and users will nudge the project tempo to fit the grid (to 118.6, say). Under the current default, clips keep their bar position. Every one of thousands of interval clips then moves in seconds, and the result is unlistenable. Undo exists, but the tempo dialog's "Don't ask again" will hide this. JAM-51 also already puts every section at a different tempo off the bar grid.
- Fix: Do not ship jam import until Q23 is decided. At a minimum, add a per-project rule that jam and exporter projects keep audio at its time in seconds: a `meta` flag, set by the jam genesis (JAM-50). AC: change the tempo of a jam project, and every clip's start in seconds is unchanged.

**13. Major. JAM-19, JAM-46, JAM-95 against CD-4 and CD-11. "Sample-exact" ACs are untestable at the project level.**
- Problem: A clip's start `s` is an integer tick at 960 PPQ. At 120 BPM and 48 kHz, one tick is 25 frames. At 60 BPM it is 50 frames. Rounding each clip start (JAM-51) gives errors of up to ±12.5 or ±25 frames between clips and between tracks. JAM-19's "0 frames" and JAM-95's "within 1 frame" can only hold inside the files, not in playback or export.
- Fix: Either add a sub-tick frame offset to the audio `span` (a CD-11 change request, for example `sf`, 0-49), or restate the ACs as "within half a tick (at most 0.26 ms at 120 BPM)". Test file alignment and timeline alignment separately.

**14. Major. JAM-4, JAM-17, JAM-18. Reference copies are re-encoded, rely on a dependency the plug-in lacks, and break at 44.1 kHz.**
- Problem:
  - Decoding remote Opus and re-encoding it at 256 kbps loses a generation and costs CPU on the recorder.
  - The plug-in build has no Ogg (plugin README: "there is no Ogg or Vorbis").
  - Opus runs only at 48 kHz, so a recorder at 44.1 kHz cannot keep JAM-3's "recorder frames".
  - The codec choice depends on "every interval arrived as Opus", which is unknown until Stop, and `!codec` can change mid-jam.
  - The FLAC room codec is 16-bit with TPDF dither (ENGINE 6.4), not lossless relative to the DAW, so JAM-4's wording is wrong.
  - Own tracks: float input above 0 dBFS clips silently when converted to 24-bit, and a host rate change mid-jam breaks a single FLAC file.
- Fix:
  - In Intervals mode, store each received interval's bytes unchanged, by GUID, as reference NINJAM clients do (PROTOCOL 7.5). Store them with the played-frame log, and have media-jobs render the reference copy on the server.
  - In Live mode, store the received Opus packets with their sequence numbers and the playout log.
  - For own tracks, start a new part on any rate change, count clipped samples in own.json, and warn.
  - This also makes the upload smaller (room bitrate instead of 256 kbps).

**15. Major. Section 2 and JAM-40: scope creep. R1 depends on a large rewrite of O11 Session when a cheaper path exists today.**
- Problem: JAM-40 adds protocol messages, engine hooks, consent, device-code sign-in, keychain storage, FLAC and Opus writers, crash repair, storage management and a resumable uploader. All of this goes into a GPL/JUCE VST3, on top of a separate exporter in three formats. The brief says the browser DAW "imports recorded stems". O11 Session already has 8 per-player outputs (README "Per-player outputs"). A player can record them in the DAW today, or put the exporter (section 5) on those tracks, and get as-heard stems with no change to O11.
- Fix: In R1, ship the exporter, plus a "jam template" guide: O11's per-player outputs feed tracks that each carry the exporter. Move JAM-10 to JAM-47 to R1.5, behind Q1. The exporter spike (JAM-100) de-risks hosts for both paths. AC for R1: a 4-player Intervals jam reaches a project through the exporter, with one track per player.

**16. Minor. JAM-90, Q6. Wrong or outdated licence and CLAP facts.**
- Problem: JUCE 8 cannot build CLAP natively. The JUCE team said in 2023 that CLAP was not a priority for JUCE 8, and the JUCE roadmap put CLAP authoring in JUCE 9. JUCE 9 shipped in July 2026; I could not confirm whether it builds CLAP. Q6 frames the choice as "buy or AGPL". In fact the JUCE Starter licence is free up to $20,000 of annual revenue or funding, and Indie costs $40 a month or $800 perpetual, up to $300,000.
- Fix: Build on JUCE 9. Check whether it builds CLAP natively, and use clap-juce-extensions only if it does not. Restate Q6 as "Starter or Indie, based on the company's revenue". Budget an Indie licence.

**17. Minor. JAM-1, JAM-31. Player keys collide, and IP addresses leak into the upload.**
- Problem: The key is the name up to `@`. Two anonymous players called "anna" from different IPs get the same key and merge into one track. The server rewrites anonymous names to `anna@1.2.3.x` (PROTOCOL 4.2), so `players[].name` uploads IP addresses, which are personal data. This contradicts the spirit of `server` ("never an IP").
- Fix: Use a random ID per install as the key, sent in CLIENT_JAM_CONSENT. Strip everything from `@` on from names before writing. AC: two anonymous "anna" players give two tracks, and jam.json contains no IPv4 pattern.

**18. Minor. JAM-5, JAM-72. The determinism demand is expensive, and the highlight maths is a guess.**
- Problem: Byte-identical floating-point features in Wasm and native code (FFT, `log10`, Hann `cos`, FMA contraction) need a custom maths library and pinned compiler flags. The weights and thresholds are guesses (Q9). Chroma and onset features are R1 scope that the brief only sketches ("energy and repetition").
- Fix: Compute `feat-v1` and the ranking only in media-jobs, store the result in the project, and have clients display it. Drop the Wasm/native identity requirement for the highlight finder. R1 ranks by energy and activity. Repetition comes after tuning on 20 real jams.

**19. Minor. JAM-28, JAM-54. Chat import is mostly empty, or noise.**
- Problem: The O11 Session editor has no chat view (plugin README: "with no chat"), so O11 players rarely type. Chat comes mainly from JamTaba and other NINJAM clients, which JAM-14 excludes. What is left is often banter (Q10), turned into up to 1,000 timeline pins.
- Fix: Default "Import chat" to off. When it is on, use clip anchors (item 11). Reconsider it for R1 at all.

**20. Minor. JAM-2 AC, JAM-11, JAM-44. Untestable or inconsistent withdrawal and privacy claims.**
- Problem:
  - "A byte search for B's name finds nothing" fails whenever others type B's name in chat.
  - B's sound reaches other players' microphones through speakers (acoustic bleed), so "left out entirely" is false for anyone not on headphones.
  - JAM-11 says an answer can change only "until the upload completes", but JAM-44 allows withdrawal later.
  - Once the project is shared, withdrawal cannot reach exports, downloads or other members' offline originals (CD-126).
- Fix: Change the AC to "no file, track or chat line authored by B, and no metadata naming B". Warn in the consent text: "Others' microphones may pick up your sound." Make JAM-11 point to JAM-44. Add to the withdrawal UI: "Copies people already exported or downloaded can't be recalled."

---

## Sources checked 2026-10-26

- Ableton and the VST3 offline mode: [JUCE forum, "Ableton VST3 isNonRealtime() not set"](https://forum.juce.com/t/ableton-vst3-isnonrealtime-not-set/46912). The mode stays `kRealtime`, and the last post (July 2024) has no fix.
- JUCE and CLAP: [JUCE forum, "FR: Support CLAP"](https://forum.juce.com/t/fr-support-clap-for-plugins-host-client/51860?page=2) (2023: not for JUCE 8); [JUCE roadmap Q3 2024](https://juce.com/?p=1627) (CLAP authoring planned for JUCE 9); [KVR, JUCE 9 now available](https://www.kvraudio.com/news/juce-9-now-available-67802) (21 July 2026, same licence terms).
- JUCE licence tiers: [JUCE 8 EULA](https://juce.com/legal/juce-8-licence/) (Starter free up to $20k; Indie up to $300k at $40 a month or $800; Pro).
- Inserts before the fader: [Music Guy Mixing, pre-fader and post-fader](https://www.musicguymixing.com/pre-fader-post-fader/) (Ableton: devices sit before the track fader). That other hosts behave the same way, and that Cubase has separate post-fader slots, is common knowledge and should be confirmed in the JAM-100 spike.
- O11 facts: PROTOCOL.md 4.2, 7.1-7.5 and 15; ENGINE.md 4.3-4.5, 5.3, 6.1-6.4, 8.1-8.7 and 16.5-16.6; plugin README (no Ogg, no chat view, VST3 only, 8 player outputs).
