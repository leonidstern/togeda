# Browser DAW specs: overview

2026-10-26. Owner: Leo. Brief: `brief.md`. Four specs: product-ux, engine-media and collab-data at v0.2, reconciled against each other on 2026-10-26; jams at v0.2 after its critique.

**Roadmap change 2026-10-26.** The product is now jam-first (brief update of 10:31, awaiting Leo's confirmation; treated as the working plan). R1 is upload a jam, edit together, jam-to-song tools, mixer, comments and versions, export, and the exporter plug-in. In-browser recording, MIDI (piano roll, synth, drum sampler), clip grid, warping, voice chat, AI stem separation and partial Ableton/Reaper/DAWproject import move to R2. Jam upload is staged (proposed, question 1): R1 brings jams in through the exporter plug-in and a jam template on O11 Session's per-player outputs, with no change to O11 Session; capture inside O11 Session (lossless own tracks, consent, chat, interval map) follows in R1.5. The other three specs were not rewritten; only requirements that contradicted `jams.md` were adjusted (see the roadmap note at the top of each).

**MVP scope, Leo 2026-10-26 11:20 ("i want focus on first mvp maybe without this"):** the first MVP has NO jam capture: no O11 Session changes, no room studios, no consent flow. Sections 2 and 3 (capture and jam upload) and JAM-101's O11 jam template are post-MVP. The MVP keeps the exporter plug-in (section 5), file drag-in, and the jam-to-song editing tools (section 4) as general arrangement tools for any uploaded audio. Leo's 11:19 rule above stays the design for when jam capture comes.


**MVP mixer, Leo 2026-10-26 11:23 ("dont need our effects for now"):** no built-in effects in the first MVP. The mixer is volume, pan, mute, solo and meters only. EQ, compressor, reverb and delay (and the device panel and presets) move to a later release; tracks sent by the exporter plug-in arrive already processed by the desktop DAW. The R32 performance bar is therefore measured without effects for the MVP.


**MVP export, 2026-10-26 (mix engineer review, `review-mix-engineer-export.md`; Leo's go 19:58):** no master limiter: new projects have none and nothing is ever applied to stems or the mix. Two presets: "Stems for mixing" (one ZIP: 24-bit WAV by default or 32-bit float, project rate, every file from bar 1 and the same length to the sample, a track whose clips all read one channel exports mono, "00 Reference Mix.wav" and a plain-text "Session info.txt") and "Mix for mastering" (one stereo WAV, warns above -1 dBTP but never limits). Stem mode "For mixing" (pre-fader, pre-pan, unity; default) or "As heard" (post-fader, post-pan, stereo). No normalising, no dither at 24/32-bit, no "Include tail" (no effects). A 24-bit file that would clip names itself and offers 32-bit float or turning that file down. Built in browser-daw `web/src/arrange/export.ts` and `engine/src/export.cpp`. FLAC/Opus "Rough mix to share", ZIP64 and streaming to disk (ENG-125) come later.

**MVP decisions, Leo 2026-10-26 11:46:** (1) Takes are in the MVP as a first-class object: several takes per part (uploaded or exported), labelled by who played or sent them, quick audition, one chosen per section; the data model's clip `takes` (CD-11) is the basis. (2) Live co-editing cursors stay in the MVP ("seems fun"), despite the simulated producer panel calling them unneeded. (3) A test with 6-9 real songs before building the editor is a maybe. (4) Leo 11:47: a simple in-browser scratch recording IS in the MVP: one mono take over playback, on a laptop or phone, saved as a new take; no effects or monitoring tricks; latency calibration as in the recording sections. Fuller recording (loop takes, multi-input) stays in the second release.

## What each spec covers

- **product-ux.md** (`PUX-n`): what users see and do. Screens, sharing and roles, presence, offline states, arrangement, recording and calibration, MIDI, mixer, comments, versions, export, shortcuts, error states, browser matrix, speed targets, R2 and V2 outlines.
- **engine-media.md** (`ENG-n`): C++/Wasm audio engine, media workers and Skia renderer. Threads, render-ahead, devices, import and decode, recording, export, CPU and memory budgets, first spike.
- **collab-data.md** (`CD-n`): Loro data model, conflict rules, undo, presence, sync relay, offline, versions, audio blob storage, permissions, backend, costs, R2 DAWproject and voice signalling.
- **automation.md** (`AUT-n`, v0.1, 2026-10-26): automation lanes for volume, pan, master and plug-in parameters (bridge), points with straight lines, range edits, Read/Off, Touch recording; data model, engine, bridge events and UI. Replaces PUX-126 and CD-12. Leo 22:29: volume, pan and master automation are in the MVP, plug-in lanes ship with the bridge; automation stays on the timeline when clips move.
- **jams.md** (`JAM-n`): jams from O11 Session to a shared project. Capture in O11 Session (R1.5: consent, own tracks, jam map, Live and Intervals alignment), upload and conform, mapping onto the data model, jam-to-song tools (interval lane, highlights, trim silence, sections, fades, timing), the exporter plug-in and jam template (R1), R2 stem separation and DAW-file import. Its Review log answers `critique-jams.md`.

## Key decisions

1. Pass mark is "R32": 32 tracks with built-in effects, zero dropouts for 30 minutes on a 2020 Windows i5 laptop, in 7 browser/OS pairs (ENG-62, ENG-65).
2. Playback is personal, the project is shared. One local-only list in three places: PUX 1.1 = CD-20 = ENG-117.
3. Engine renders tracks 11-85 ms ahead in workers. Edits are heard after that lookahead; faders are instant; at most 4 live monitored tracks (ENG-17, ENG-20).
4. Each project is two Loro docs (project, comments). A Rust relay writes every update to Postgres before it forwards or acks it. Undo is per user (CD-7, CD-54, CD-39).
5. Conflicts never show a dialog. Whole values win; deletes are soft with a one-click Restore; overlapping clips play by creation order `ct` (CD-22 to CD-28, PUX-54).
6. Audio is stored once by SHA-256 and needs proof of possession. Cold open loads peaks, then Opus proxies, then originals. Takes upload as 24-bit FLAC (CD-80, CD-84, ENG-128, PUX-103).
7. Project rate is shared (48 kHz default). Playback runs at each device's rate. Export renders at the export rate, so any two users' exports are bit-identical (PUX-155, ENG-87).
8. R1 has one tempo and no warping (PUX-72). Automation: volume, pan and master lanes with Touch recording are in the MVP, plug-in lanes with the bridge (`automation.md`, Leo 2026-10-26 22:29; replaces PUX-126).
9. Fader and knob drags travel as presence. Only the release value is saved (CD-31, ENG-113).
10. The renderer uses WebGL2 in R1. WebGPU stays behind a flag (ENG-101).
11. Jams reach R1 through the exporter plug-in and a jam template on O11 Session's per-player outputs; capture inside O11 Session is R1.5 (JAM-101, JAM Q1).
12. Consent gates the upload, not the recording. Every player records locally; after Stop each says Yes or No (or a standing Always / Never), and nothing leaves a machine without a Yes (JAM-2, JAM-11).
13. Each player's own lossless track is the master copy. The server renders an as-heard reference from the recorder's unchanged received audio, then conforms own tracks onto it by interval GUID and swaps only the clip's `blob`, so edits survive (JAM-18, JAM-19, JAM-46).
14. Jam and exporter projects keep audio at its time in seconds when the tempo changes (`meta.keepTime`; JAM-50, CD-8, PUX-72).
15. Jam tools are one commit in the project doc and never touch the comments doc; chat imports off by default, as clip-anchored comments (JAM-54, JAM-76).

## Open questions for Leo

One list for all four specs, jam questions first.

1. **[Partly answered by Leo 11:19: a jam lands only if players connected their O11 room to a room studio in the online DAW and chose to record. Capture lives in the O11 Session plug-in. Leo 11:20: not in the first MVP at all; jam capture is post-MVP.]** **Jam upload, staging and home:** R1 brings jams in through the exporter plug-in plus a jam template on O11 Session's 8 per-player outputs (no O11 change; no chat, no lossless remote audio, no per-player consent). Capture in O11 Session follows in R1.5 and lives in the O11 Session plug-in (recommended: it has the per-player streams, GUIDs and consent), not in the exporter. OK? (JAM Q1, JAM-101)
2. **How a jam lands:** as heard by the recorder, or as played (each player's interval n together)? And a jam with tempo changes: one project at the main tempo, or one per tempo section? (JAM Q2, Q3)
3. **Storage and pricing:** a 3-hour, 8-player jam is about 14-18 GB of own tracks, against a proposed 20 GB free plan. Does each uploader pay for their own track (recommended), does the free plan keep lossless for 30 days then Opus, or does it upload 16-bit FLAC? Is 20 GB right? (JAM Q11, PUX Q18, Q6, CD Q18)
4. **Withdrawal and legal:** a player who withdraws is purged from history within 30 days. OK under GDPR, together with deleted users' edits kept in history and a copyright policy for public links? (JAM Q8, CD Q15, Q16)
5. **O11 protocol:** are message numbers `0x0A`, `0x88` and caps bit 18 free in your other clients? Should older clients be able to consent with `!consent yes`, unverified? (JAM Q7, Q4)
6. **Exporter licence:** JUCE Starter (free up to $20,000 yearly revenue) or Indie ($40 a month or $800), by the company's revenue? (JAM Q6)
7. **Highlight tuning:** can your band rate 20 real jams so we can tune and freeze the highlight weights? (JAM Q9)
8. **Tempo change in other projects:** jam and exporter projects keep audio at its time in seconds. In other projects, should audio clips keep their bar position or their time in seconds? (PUX Q23)
9. **[Superseded 2026-10-26: Leo asked for an automation spec, `automation.md`; its Q1 and Q2 replace this question.]** **Automation:** R1 has none. Is mixing good enough for "common scenarios" without it? (PUX Q5)
10. **Offline by default:** should every project I open be available offline automatically, or only the ones I mark? If Safari still deletes offline data after 7 days, do we add a "Download unsynced changes" backup? (PUX Q24, CD Q21, PUX Q13)
11. **Licences and content:** are MIT-0, CC0 and Unlicense code (dr_libs, miniaudio) and SIL OFL fonts acceptable? Who records or licenses the R2 drum kit samples? (ENG Q1, Q8, Q4)
12. **Collaborator cap:** 8 editors or commenters plus 50 viewers per project. OK? (PUX Q1, CD Q1)
13. **[Answered by Leo 16:14: Supabase (Postgres + auth: Google, email magic link), Railway (relay, API, media-jobs containers), Cloudflare R2 (audio), Cloudflare Pages or Railway (web app with COOP/COEP). Supabase Realtime is NOT used for sync.]** **Hosting:** which provider, first region (EU or US) and email provider? (CD Q13, Q12)
14. **Scope:** leave MP3 export out of v1, since no permissive encoder exists (PUX Q22)? Add "Listen together" or "solo for everyone" (PUX Q2, Q3), or Apple sign-in (PUX Q9)?
15. **Product name,** also used in the plug-in texts ("Upload to {DAW}"). (PUX Q20, JAM Q15)

Removed from the earlier list: O11 stems and BWF (answered by JAM-32), and MIDI file and DAWproject import in R1 (moved to R2 by the roadmap change).

## Reconciliation log

Each fix is the smallest edit. No requirement ID changed. New IDs: ENG-127, ENG-128, ENG-129, CD-126.

1. `dawrender` input: CD-93 and CD Depends on now match ENG-98. It reads an engine snapshot made by a native Rust converter, not a Loro snapshot.
2. Stale change requests: these are done but were still listed as requests. Marked as done in CD-28, CD-31, CD-85, CD-120, CD Depends on and PUX Depends on.
3. Take encoding: the spec said the recorder worker encodes FLAC, but it has no encoder. ENG-80 now says a media worker does it (FLAC and SHA-256 are in `media.wasm`, ENG-7; CD-85 agrees), and ENG-122 adds the writes to `originals/`.
4. Recording placeholder rate: ENG-80 now emits every 250 ms, matching CD-45's 4 Hz `rec` field (it was 500 ms).
5. Loop takes: ENG-80 and ENG-126 now say the engine's `passes` is stored as the clip's `takes` (CD-11).
6. Opus proxies: CD-84 and PUX-211 needed proxy playback, but the engine had none. New ENG-128 adds it, and ENG-52's cache now holds proxies.
7. Play start: PUX-213 needs play within 100 ms, but no engine requirement covered it. New ENG-127 adds one, plus spike item 11.
8. Voice audio path: CD-120 said engine-media owns it, but nothing was there. New ENG-129 adds it, with ENG Q18 and spike item 12.
9. Tempo map: ENG-26 had it in R2. PUX Q4 and CD-12 say "later". ENG-26 now says "later".
10. Files with more than 2 channels: PUX-80 makes one mono track per channel, but there was no data field for that. Added CD-11 `ch` and the source channel in ENG-31 and in the ENG-52 cache key.
11. Clip fades: CD-11 now gives the units (source frames) and the shape values ("lin", "eqp") from ENG-31.
12. Parameter values: ENG-39 stored presets normalized; CD-10 now stores real units under stable IDs, and ENG-39 matches.
13. Peaks: ENG-59 now counts source frames, so peaks built on the server and on clients at any device rate are identical (CD-81).
14. File size limit: ENG-57 now says 2,000,000,000 bytes, as CD-78 does (it said 2 GB, which could be read as GiB).
15. Ogg Vorbis: ENG-54 can add it only together with PUX-80 and CD-79, so the three format lists stay equal.
16. Engine heap: the ahead rings grow from 2 MB to 16 MB to cover CD-16's 256-track limit. The ENG-68 total now adds up to 768 MB.
17. Recovered takes: ENG-75 adds a take header with the start tick, so PUX-102 can place the recovered take.
18. Phase invert: ENG-94 had it, but there is no CD field or PUX control for it. It is now marked off in v1.
19. Renderer views: ENG-103 adds markers (PUX-77), others' playheads (PUX-44) and recording placeholders (PUX-88).
20. Colours: PUX-40 said "always unique". It now says colours repeat after 12 users (CD-48), since CD-60 allows 58 present users.
21. Presence load: the ENG-108 and CD-47 tests now run at CD-60's maximum of 58 users, not only 8 or 10.
22. Engine local inputs: ENG-117 now includes the input device and calibration result that ENG-76 needs.
23. Piano-roll cursors: CD-45 adds the clip ID, so PUX-41 can show cursors only in the same clip.
24. New-project limiter: reversed for the MVP (mix engineer review): no effects, so no master limiter in genesis (CD-15, JAM-50) or on the master strip (PUX-120), and exports never limit (PUX-152). ENG-50 returns with the effects release, off by default.
25. Launch quantize (R2): it had no stored value. Now a shared `meta.launchQ` (CD-8), also listed in PUX 1.1.
26. Offline audio: nothing said when local originals may be deleted. New CD-126 covers it, CD-68 clears the cache first, PUX-13 adds a toggle, and the default is PUX Q24.
27. Upload test: CD-77 expected 10 s on a 50 Mbit/s link, which the 10 Mbit/s-up reference link cannot meet. The test is now 60 s on the reference link and 15 s at 50 Mbit/s up.
28. Upload failure text: CD-79 now uses PUX's "Upload failed".
29. Viewer export: CD-87 said the API checks it. Export runs in the client, so it now only hides the button, as PUX-33 says. CD-109 audit entries for exports are client-reported.
30. V2 renders: CD-93 implied server renders. Native plug-ins only run on the user's machine, so the client renders (PUX-241). Gap logged as ENG Q19.
31. Tempo change: PUX-72 and ENG-32 now state the current default (clips keep their bar position). The choice is PUX Q23.
32. Meters: PUX-125 said meters fall back over 1.5 s. It now matches ENG-95: 1.5 s hold, then a 20 dB/s fall.
33. Restore lock: CD asked for UX text. PUX-143 adds "{name} is restoring a version".
34. Opus export: PUX-150 offered 44.1 kHz for Opus, but ENG-87 always renders Opus at 48 kHz.
35. Export speed: PUX-153's 60 s target now holds with the transport stopped; while playing, export runs at least in real time (ENG-86).
36. Browser check: PUX-161 now requires WebGL2. WebGPU is only a flag in R1 (ENG-101).
37. Overload: PUX-181 said 80% for 3 s. It now uses ENG-66's trigger: 80% for 2 s, low ring margin, or any late block.
38. Voice role: PUX 3.1 adds a row matching CD-118: commenter or above, signed in.
39. DAWproject preview: PUX-232 said built-in devices become placeholders. It now matches CD-114, where EQ and compressor map to DAWproject devices.
40. Error states: PUX section 15 adds rows for six engine codes, a headset mic, the project limit, export space, and offline storage full (CD-68).
41. Browser matrix: PUX section 16 adds the six rows that ENG section 1 asked for.
