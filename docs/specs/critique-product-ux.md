# Critique of product-ux.md (v0.1)

Reviewer stance: product designer who has shipped a collaborative creative tool, and a producer who uses Ableton daily. Adversarial on purpose. Read against `brief.md` and `engine-media.md` (`collab-data.md` does not exist yet, so every "Depends on collab-data" line is unbacked).

Count: 3 blocker, 14 major, 8 minor.

## Blockers

1. **Blocker. PUX-53, PUX-56, Q13. "Never lose work" fails in Safari, and in every browser when someone closes the tab with unsynced edits.**
   Problem: PUX-53 shows no leave warning when edits are saved locally but not yet synced. Edits saved only on this device are not safe:
   - Safari's tracking prevention deletes all script-writable storage (IndexedDB, OPFS) after 7 days of Safari use with no visit to the site.
   - WebKit grants `persist()` mainly to Home Screen web apps. Even granted, persistent mode only says an origin "might be excluded from eviction" (WebKit, "Updates to Storage Policy", 2023).
   - A user who edits offline on a train, closes the laptop and then opens the project on another machine will not see that work. From where they sit, it is lost.

   Fix:
   - (a) Warn on leave whenever any edit has not reached the server, not only when local writes are pending.
   - (b) Add a persistent top-bar state: "N changes only on this device". Show the last sync time on the project card.
   - (c) In Safari, after `persist()` is refused, show a one-time notice. Then treat local storage as a cache: retry sync on every focus and visibility change.
   - (d) New AC: edit offline in Safari, clear website data, reopen. The app says which edits were lost and when the last sync happened. This must never happen silently.

2. **Blocker. Section 16 matrix, row "Core editing and playback". The spec claims Firefox and Safari work as "verified as known". The engine spec says this is unverified.**
   Problem: `engine-media.md` Q9 lists Emscripten Wasm Audio Worklets with shared memory in Safari and Firefox as an untested "first spike". Its Q13 marks Safari's 1.5 GB shared memory and OPFS sync handles as unverified. The UX spec states the brief's core "works" bar (32 tracks, all four browsers) as a known fact. Every Safari and Firefox UX decision rests on it.
   Fix: Change the row to "unverified, spike S1". Add a requirement for what the user sees if a browser passes feature checks but cannot hold R32. For example, the CPU meter turns orange at a lower track count with "This browser handles about N tracks. Chrome handles 32." State the per-browser track count honestly once the spike has measured it.

3. **Blocker. PUX-26 (minimum 1024 x 640). The app goes read-only on the reference Windows laptop.**
   Problem: A 2020 Windows laptop with a 14-inch 1920x1080 panel uses 150% scaling by default. That gives 1280x720 CSS px. Subtract the taskbar (48) and the Chrome tab strip and toolbar (about 85), and the viewport is about 590 px tall. That is below 640, so the "read-only view" shows on the brief's own reference machine. Bookmarks bars and Windows 10 make it worse.
   Fix:
   - Minimum height 540 px.
   - Below the minimum, collapse panels (bottom panel becomes a tab, top bar becomes one row). Never switch to read-only.
   - New AC: at 1280 x 590 CSS px, with the browser panel, arrangement and bottom panel open, all PUX-20 items are visible.

## Major

4. **Major. PUX-150. MP3 export breaks the licence rule.**
   Problem: LAME is LGPL. `engine-media.md` Q3 found no permissive MP3 encoder and lists MP3 export as open. The engine offers WAV, FLAC and Ogg Opus, and the UX spec does not mention FLAC or Opus.
   Fix: R1 formats are WAV 16/24/32f and FLAC. Opus is optional. Move MP3 to an open question tied to engine Q3. The AC "every combination opens in Audacity" stays.

5. **Major. PUX-3, PUX-4, PUX-61, PUX-86, PUX-90. The shared-vs-local list leaves out the state that most needs to be local.**
   Problem: PUX-4 syncs "everything else". So arm, track input channel, monitoring, metronome, count-in, snap value, zoom and the computer-keyboard MIDI state would all sync.
   - The input selector names my audio interface's channels. On B's machine they are meaningless.
   - If arm syncs, A arming track 3 arms it on B's machine, and B's F9 records on it.

   Fix: Add a table listing every UI state as Shared, Local per user, or Local per device. Arm, input, monitoring, metronome, count-in, snap, zoom, scroll, track height, solo and loop must be local. Arm and input should be per device. AC: A arms track 3 and picks input 2. B sees neither change, and B's record button records nothing on track 3.

6. **Major. PUX-54. Offline work on deleted items silently disappears.**
   Problem: "3 of your offline edits applied to items that were deleted by others" means an hour of offline piano-roll work on a clip B deleted is gone. A toast with a link to history does not respect "never lose work".
   Fix: When reconnect finds offline edits under a deleted parent, restore the parent with those edits applied. Mark it "Restored: {me} edited this while {name} deleted it", and anyone can delete it again in one action. Alternatively, put the edited objects on a new "Recovered" track. AC: B deletes a clip, A adds 20 notes to it offline, A reconnects. Both see the clip with A's 20 notes and the restored label.

7. **Major. PUX-150 ("sample rate = project rate"). There is no project sample rate.**
   Problem: ENG-3 runs the engine at each device's context rate. ENG-52 caches decoded audio per (hash, rate). A on 44.1 kHz and B on 48 kHz hear and export different renders. The UX spec never says what "project rate" is, who sets it, or what happens when a device differs.
   Fix: Either add a project rate (shared, set at creation, default 48 kHz, with export resampling per ENG-87 and a notice "Your device runs at 44.1 kHz; playback is resampled"), or drop the term and let export offer 44.1 or 48. In both cases, add an AC that exports by A and B of the same version null below -90 dBFS.

8. **Major. PUX-80, PUX-83. Import does not cover the brief's main scenario: stems from O11 Session and other DAWs.**
   Problem:
   - PUX-80 places dropped stems "at the drop position". ENG-55 supports BWF `bext` time references, so jam stems can land on the right bar. The UX never offers this.
   - PUX-83's error "Not a WAV or MP3" rejects AIFF, FLAC and Opus, which ENG-54 imports.
   - Multichannel WAVs (ENG-54 splits them into mono clips) and MIDI file import (ENG-58) have no UX.

   Fix:
   - Multi-file drop with BWF data offers "Place at recorded time (bar X)" as the default.
   - List R1 formats to match ENG-54: WAV, AIFF, MP3, FLAC, Opus.
   - State that a multichannel file creates N mono tracks.
   - Decide whether MIDI file import is R1 (the roadmap does not list it).
   - AC: 8 BWF stems recorded at bar 17 land on bar 17, sample-aligned.

9. **Major. PUX-72. A tempo change silently breaks audio in R1.**
   Problem: Per ENG-32, R1 audio is not warped. A tempo change moves audio clip start points but not their contents, so every loop and stem drifts against MIDI and the grid. Real users change tempo in their first session. The AC only says "updates B's grid".
   Fix:
   - Before changing tempo in a project with audio clips, show: "Audio clips keep their speed until warping (R2). Change anyway?"
   - Offer "Set project tempo from this loop" on first import (length-based guess, user confirms).
   - AC: the warning shows for anyone who changes tempo in a project with audio, and undo restores the old tempo for everyone.

10. **Major. PUX-95 to PUX-97. The calibration flow contradicts ENG-77.**
    Problem:
    - PUX uses 8 clicks at -12 dBFS, 0.5 s apart, with a pass rule of "6 of 8 within 1 ms".
    - ENG uses three 2 s log chirps, cross-correlation and the median, and reports "no signal" on failure.
    - The storage key differs: PUX uses (input, output, browser, OS); ENG uses (input, output, sample rate, browser).
    - The "acoustic" mode with a laptop mic and speakers will be distorted by OS-level voice processing on some machines.

    Fix:
    - Adopt the engine's chirp method. Express pass and fail as the engine's correlation threshold plus spread across the 3 runs (≤0.5 ms cable, ≤2 ms acoustic).
    - Add sample rate to the key.
    - Keep PUX's screens and tips.
    - AC: both specs name the same signal and the same key.

11. **Major. PUX-71, PUX-117, PUX-122, PUX-228. Device and editing specs contradict the engine.**
    Problem:
    - Overlap: PUX-71 trims the clip underneath (Live). ENG-34 has "later-starting clip wins" at render time. These give different results after a move-back or undo.
    - EQ: PUX has 8 bands; ENG-46 has 6 bands plus low and high cut.
    - Drum kits: PUX wants 4 bundled kits; ENG-43 ships one, and its sample licence is open (ENG Q4).
    - Sends: PUX allows up to 8 returns; ENG-24 allows 4.
    - Drum pads: PUX gives each pad a single "decay"; ENG gives each pad an ADSR.

    Fix: Pick one value for each and write it in both specs. Suggested: overlap trims the underlying clip in the model (as in Live), so the engine never sees overlaps; 7-filter EQ as in ENG; 1 kit in R1 until Q4 is answered; 4 returns. AC: a cross-spec consistency check before v0.2.

12. **Major. PUX-151 to PUX-153. Export behaviour is underspecified and contradicts the engine.**
    Problem:
    - PUX stems start "at the range start". ENG-89 stems start at project time 0, so they line up in Ableton at bar 1.
    - PUX offers a "custom" range; ENG-88 has only whole song or loop.
    - No word on the reverb tail (ENG-88 adds up to 10 s).
    - No word on whether my local solo or the shared mute affects the mixdown (it must not depend on who exports).
    - No word on the master limiter, which is on by default (ENG-50).
    - The AC "4-min project in under 4 min" is 4x weaker than ENG-86 (60 s).

    Fix:
    - Stems start at bar 1 by default, with "start at range" as an option.
    - Add custom range to the engine.
    - Mixdown ignores local solo and respects shared mute. Stems include muted tracks only if they are ticked.
    - Show the tail in the dialog.
    - AC is 60 s for R32 on machine A.

13. **Major. Section 14 shortcuts. Several bindings are taken by macOS or the browser, and the MIDI-keyboard mode collides with tool keys.**
    Problem:
    - On Mac, Cmd+Alt+H is "Hide Others" and Cmd+Alt+M is "Minimize All" in every app's menu. Cmd+Alt+B is Safari's and Chrome's bookmarks shortcut. Cmd+, opens browser settings (used by PUX-85). Cmd+Shift+R is a hard reload in Chrome and Firefox. Cmd+1 to Cmd+4 switch tabs in all four browsers. None of these is in the reserved list.
    - F9 on a Mac is a media key unless Fn is held.
    - With computer-keyboard MIDI on (M), Z/X, C/V and B mean octave and velocity, not zoom, comment and draw. No precedence rule is given.

    Fix:
    - Add these keys to the "verify or avoid" list and run the PUX-170 test as a week-1 spike, before the table is final.
    - Pick fallbacks now: for example, Alt+M for mixer and Alt+B for browser, with plain-letter fallbacks when the canvas has focus. Export moves to Cmd+Shift+E. Settings moves to the menu only.
    - Add R as a record alternative to F9.
    - State that when MIDI-keyboard mode is on, letter keys go to MIDI. Show a top-bar badge "Keys play notes".

14. **Major. PUX-31, roles table. Server-side enforcement is assumed to be simple, but commenters write to the same CRDT.**
    Problem: A sync relay can easily reject all updates from viewers. But commenters must be allowed to write comments and nothing else. Loro updates are binary op batches, so the server would have to decode and check every op against containers, per role. Nothing in the brief plans for that.
    Fix: Put comments (and presence) in a separate Loro doc or channel per project, with its own ACL, so the server checks role per document, not per op. List this as a hard dependency for the collab-data spec. AC: a commenter's crafted update to the project doc is dropped by the server and never reaches peers.

15. **Major. Section 7.2 recording. Loop recording and crash recovery have no UX, and the engine says product-ux owns them.**
    Problem: ENG Q5 asks what happens when you record with the loop on. Every producer hits this in session one. ENG-75 offers recovery of a partial take after a tab crash, but the UX has no screen for it. PUX-88 does not say what B may do to A's growing "Recording" clip (move or delete it mid-take?).
    Fix:
    - Loop recording in R1: each pass becomes a separate clip stacked on a new lane, or only the last pass is kept and earlier passes are offered on Undo. Pick one and say it; take comping stays out.
    - Add a "Recovered take" dialog on load. AC: kill the tab 60 s into a take; on reopen, a ≥59 s clip is offered and lands at the right bar.
    - Others cannot edit or delete a clip while it is recording.

16. **Major. PUX-211 (cold open under 5 s). Collaborators get blank clips for minutes.**
    Problem: ENG-59 caches peaks only in local OPFS and never shares them. A collaborator opening a 500 MB project must download and decode everything before seeing a single waveform. At 50 Mbit/s that takes more than 80 s. "Shows the arrangement in under 5 s" is met by grey boxes. That is not Figma-like.
    Fix: Upload the overview peaks (about 0.8 MB per 4-minute file) as their own blob, keyed by the audio hash, alongside the audio. Cold open fetches peaks first. AC: cold open of R32 on 50 Mbit/s shows every waveform in under 5 s and plays the first 8 bars within 15 s.

17. **Major. Scope creep against "fewer features, works in common scenarios".**
    Problem: These are not in the roadmap and each costs real build and QA time:
    - follow mode (PUX-45)
    - light theme (PUX-27)
    - UI scale 80-150% (PUX-204)
    - emoji reactions (PUX-132)
    - ownership transfer with acceptance (PUX-30)
    - request-access emails (PUX-32)
    - coach marks plus a 6-track demo with a licensed vocal sample (PUX-164, PUX-165)
    - 30 synth presets, 4 kits and 20 effect presets
    - "What's new"
    - tap tempo
    - Q11's phone player

    Fix:
    - Cut from R1: light theme, UI scale, follow, reactions, transfer, coach marks.
    - Reduce content to 12 synth presets, 1 kit and 3 presets per effect.
    - Keep the demo only if its audio licence is settled.
    - Move what is cut to an "R1.x candidates" list.
    - Spend the time on items 1, 5, 6 and 16.

## Minor

18. **Minor. PUX-160, section 16. Cross-origin isolation breaks third-party images.**
    Problem: With `COEP: require-corp`, Google profile photos (and any external image without a CORP header) fail to load. That affects avatars in presence, cards and comments. `COEP: credentialless` is not available in Safari (unverified for 2026).
    Fix: Proxy avatars through our own origin with CORP set, or store them in our blob storage. AC: avatars load in all four browsers with isolation on.

19. **Minor. PUX-88, PUX-82. Recordings upload as 32-bit float WAV.**
    Problem: ENG-74 writes 32-bit float WAV, so a 4-minute stereo take is about 92 MB. A band uploading 8 stems on a 10 Mbit/s uplink waits about 10 minutes before others can hear them.
    Fix: Upload FLAC, which is lossless (libFLAC is BSD and already in ENG-9). Keep float locally. Hash the canonical decoded PCM or the uploaded file, but say which, so deduplication still works. AC: a 4-minute 24-bit take uploads at ≤50% of its float WAV size.

20. **Minor. Vague or untestable ACs.**
    - PUX-4: "normal connection" should read "50 ms RTT, 0% loss".
    - PUX-41: "when we show the same area" needs a definition (same view and overlapping range).
    - PUX-100: its AC is an open question.
    - PUX-145: "per the final rule".
    - PUX-191: "copy reviewed".
    - PUX-212: "no frame over 32 ms" allows 30 fps, so it does not test 60 fps. Use ENG-104 (p95 ≤ 16.7 ms frame interval, R32, DPR 2, 1920x1080).
    - PUX-213: "first audio output event" is not observable. Measure keydown to sound on a loopback rig.
    - PUX-1: killing exactly at 1 s tests a race. Kill at 1.5 s and run 100 times.

    Fix: Rewrite each with a number and a rig.

21. **Minor. PUX-82. The dedupe AC ignores hashing time.**
    Problem: SHA-256 of a 1 GB file in a browser worker takes seconds. "Re-drop completes in under 1 s" fails for large files.
    Fix: AC per size, for example ≤1 s for a 50 MB file and ≤10 s for 1 GB. Show "Checking…" while hashing. Also align the size limit: PUX-84 says 1 GB, ENG-57 says 2 GB or 3 hours.

22. **Minor. PUX-3, PUX-4. What B hears when A edits during B's playback is undefined.**
    Problem: Should B's playback change mid-bar when A moves a clip under B's playhead? Should a clip being dragged by A play at its old or new spot for B?
    Fix: Remote edits apply to B's playback at commit (on drop), not during A's drag, with the engine's normal fades. AC: A drags a clip for 5 s while B plays it. B hears it unchanged until A drops it, then switches with no click.

23. **Minor. PUX-161, PUX-55. The browser check and tab handling are incomplete.**
    Problem: PUX-161 does not check Wasm SIMD, threads or bulk memory, which ENG-5 requires. A browser without them reaches the engine error instead of the unsupported page. PUX-55 stops audio in the old tab but does not say whether its edits stay live (two tabs share one local store).
    Fix: Check everything ENG-5 lists. In PUX-55, the older tab becomes read-only and mirrors changes through BroadcastChannel and Web Locks. AC: edits in tab 2 appear in tab 1 within 200 ms.

24. **Minor. Section 15 "Audio dropouts" row, section 9. The UX points to features that do not exist.**
    Problem: The dropout row says "Freeze tips", but no requirement defines Freeze. ENG-67 has freeze, and it is the main relief when a weaker browser cannot hold 32 tracks. The master limiter (ENG-50, on by default) and the loudness report (ENG-92) also have no UX.
    Fix: Add a "Freeze track" requirement in R1, with track context menu and local render, shared as frozen audio or local only (decide). Show the master limiter on the master strip with its on/off state. Either drop the loudness report from R1 or give it one line in the export result.

25. **Minor. Roles table, PUX-33, PUX-36. Some access rules give a false sense of control.**
    Problem: Viewers stream every audio blob in order to play, so "export only if owner allows" protects nothing. Removing access cannot erase audio and project data already cached on that device for offline use.
    Fix:
    - Rename the setting to "Show export to viewers".
    - Say in the share dialog: "People who had access may keep a local copy."
    - On access removal, delete the local copy on next open.
    - AC: after removal and a reopen, OPFS and IndexedDB hold no data for that project.

## Facts checked

- Loro's UndoManager undoes only local operations ("it should only undo/redo local operations without affecting other collaborators' edits", loro.dev/docs/advanced/undo). The PUX-6 assumption holds. Collab-data should cite it, not leave it as "unverified".
- `outputLatency`: Chrome 102+, Firefox 70+, Safari 18.4+ (caniuse). The section 16 row is correct.
- Safari storage: `persist()` is granted mainly to Home Screen web apps. Persistent mode means an origin "might be excluded from eviction" (webkit.org, "Updates to Storage Policy"). Safari's tracking prevention also has a 7-day cap on script-writable storage (WebKit, 2020). This backs item 1.
- Firefox mic-to-context resampling: the current Web Platform Test expects a MediaStreamAudioSourceNode across sample rates to work. The old "different sample-rate not supported" error looks fixed, but this has not been tested on a real interface. Keep ENG Q6 open.
- Not checked: macOS menu key equivalents versus page `preventDefault` in each browser (item 13), and COEP `credentialless` in Safari (item 18). Both are flagged for a spike.
