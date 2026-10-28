# Browser DAW: Product and UX spec

Version 0.2, 2026-10-26. Revised after `critique-product-ux.md`. Companion specs: `engine-media.md` (IDs `ENG-n`) and `collab-data.md` (IDs `CD-n`).

**Roadmap change 2026-10-26.** The product is now jam-first (brief update of 10:31, awaiting Leo's confirmation; treated as the working plan). In-browser recording and MIDI (piano roll, synth, drum sampler) move to the second release. The new `jams.md` (IDs `JAM-n`) adds jam upload, jam-to-song tools and the exporter plug-in to the first release. Sections here are not rewritten; only requirements that contradicted `jams.md` were adjusted, with their IDs unchanged: PUX-11, PUX-20, PUX-21, PUX-60, PUX-163, PUX-164, the headings of sections 7.2, 7.3 and 8 (now R2), the empty-project text in section 15, and a line under section 19.

**MVP mixer, Leo 2026-10-26 11:23 ("dont need our effects for now"):** no built-in effects in the first MVP. The mixer is volume, pan, mute, solo and meters only. EQ, compressor, reverb and delay (and the device panel and presets) move to a later release; tracks sent by the exporter plug-in arrive already processed by the desktop DAW. The R32 performance bar is therefore measured without effects for the MVP.


**MVP decisions, Leo 2026-10-26 11:46:** (1) Takes are in the MVP as a first-class object: several takes per part (uploaded or exported), labelled by who played or sent them, quick audition, one chosen per section; the data model's clip `takes` (CD-11) is the basis. (2) Live co-editing cursors stay in the MVP ("seems fun"), despite the simulated producer panel calling them unneeded. (3) A test with 6-9 real songs before building the editor is a maybe. (4) Leo 11:47: a simple in-browser scratch recording IS in the MVP: one mono take over playback, on a laptop or phone, saved as a new take; no effects or monitoring tricks; latency calibration as in the recording sections. Fuller recording (loop takes, multi-input) stays in the second release.


## Summary

The DAW is a browser app where two to eight people make a track together, with a screen that looks and works like Ableton Live and feels as fast as Figma. A project is a link. Anyone with edit rights can open it and see the others' cursors, selections and edits live. Every edit is saved on the device first and the app always shows which changes have not reached the server yet. Playback is local: each person has their own transport and hears the shared project on their own machine. Release 1 covers the arrangement view, audio import and recording with one-click latency calibration, MIDI with a piano roll, one synth and a drum sampler, a mixer with four built-in effects, timeline comments, version restore and export. Release 2 adds the Session clip grid, warping, sends, voice chat and DAWproject export. This spec defines what users see and do, and how we test it. It does not define how the engine, renderer or sync work.

Conventions: "Cmd" means Cmd on Mac and Ctrl on Windows. "Alt" means Option on Mac. "Editor" means owner or editor. Requirement IDs are `PUX-n`. Each has an acceptance criterion (AC). "R1" is the first release, "R2" the second release (rest of v1), "R1.x" a later R1 update, "V2" version 2. "Machine A" and "machine B" are the reference laptops in ENG-1 (A, the 2020 Windows i5, is the floor). "R32" is the 32-track benchmark project in ENG-62. "Reference link" means 50 Mbit/s down, 10 Mbit/s up, 50 ms RTT, 0% loss.

---

## 1. Principles

- PUX-1. Every edit is in local storage within 1 s. AC: make an edit, kill the browser process 1.5 s later, reopen: the edit is there in 100 of 100 runs.
- PUX-2. No save button. Cmd+S shows a "Saved" toast (or the unsynced count, PUX-7) and does nothing else. AC: Cmd+S never opens the browser "Save page" dialog in any supported browser.
- PUX-3. Playback is personal. Play, stop, loop, playhead, solo and Session clip launches are local to each user and never change what others hear. AC: user A presses play; user B's transport does not move.
- PUX-4. The project is shared. Section 1.1 lists exactly what is shared and what is local. AC: a shared change by A appears for B within 500 ms p95 on the reference link (CD-53).
- PUX-5. Ableton muscle memory where the browser allows it. Layout, names and shortcuts follow Live unless the browser takes the key (section 14). AC: 4 of 5 Live users move, split, duplicate and loop a clip in their first session without help.
- PUX-6. Undo is per user. Cmd+Z undoes only my own edits, never a collaborator's (Loro UndoManager, verified in CD section 4). Undo history clears on reload (CD-43). AC: A moves clip X, B moves clip Y, A presses Cmd+Z: only X moves back.
- PUX-7. Unsynced work is always visible. Local storage is a cache, not a backup: browsers can delete it (Safari deletes script-written storage after 7 days without a visit). So:
  - The top bar shows "N changes only on this device" whenever any edit has no server ack (CD-54).
  - Each project card shows "Last synced {time}", or "N changes only on this device" when that is true.
  - Closing the tab while any edit is unacked or any upload is pending shows the browser's leave warning.
  - Sync is retried on every tab focus and visibility change, besides the normal backoff (CD-65).
  - In Safari, if `persist()` is refused, show once: "Safari can delete offline changes after 7 days without a visit. Go online to back them up."
  AC: in Safari, go offline, make 5 edits, close the tab: the leave warning shows; reopen: the top bar and card read "5 changes only on this device"; go online: both clear after ack.
- PUX-8. Remote edits reach my playback on commit. A collaborator's clip drag changes what I hear only when they drop it, using the engine's normal fades. Fader and knob drags are heard live (CD-49). AC: A drags a clip for 5 s while B plays it; B hears it unchanged until the drop, then the new position with no click above -60 dBFS.

### 1.1 Shared and local state

| Where it lives | What |
|---|---|
| Shared, project doc | tracks and their order, names, colours; clips, notes, fades, clip gain; devices and parameters; volume, pan, mute; tempo, time signature, markers; project rate (PUX-155); R2: scenes, slots, sends, warp, global launch quantize (PUX-221) |
| Shared, comments doc | comments, replies, resolve state (CD-7) |
| Local per user, per device (CD-20) | solo; arm; track input channel; monitoring; metronome; count-in; snap value and snap on/off; zoom and scroll; track height; fold; loop region and loop on/off; playhead; Session launches; open panels and panel sizes; computer-keyboard MIDI mode; MIDI input device; audio devices; latency calibration; freeze (PUX-127) |
| Presence, never stored (CD-44) | cursors, selections, playheads, visible range, live fader/knob drags, growing recording placeholders |

- PUX-9. The table is the contract. Anything not listed is decided in review before it is built. AC: A arms track 3 and picks input 2; B sees neither change, and B's F9 records nothing on track 3.

## 2. Screens and layout

### 2.1 Project list (home)

- PUX-10. Home shows my projects and projects shared with me as a grid of cards: name, last edited time, sync line (PUX-7), collaborator avatars (max 4 + "+N"). AC: a project shared with me appears in "Shared with me" within 10 s of the invite.
- PUX-11. "New project" creates a project at 120 BPM, 4/4, project rate 48 kHz, with one audio track (plus one MIDI track from R2, when MIDI ships), and opens it. Jam uploads create their own tracks (JAM-50). AC: editable within 3 s of the click on a warm cache.
- PUX-12. Card menu: rename, duplicate, share, move to trash. Trash keeps projects 30 days (CD-95). AC: a trashed project can be restored for 30 days and is gone after.
- PUX-13. Projects available offline carry an "Available offline" mark, toggled from the card menu and from "Manage offline projects" (PUX-56). Marked projects keep all their audio on the device (CD-64, CD-126). Which projects are marked by default is Q24. AC: with network off, marked projects open and play; unmarked ones show "Not available offline".

### 2.2 Project window

Layout (Ableton style):

```
+------------------------------------------------------------+
| Top bar: transport | tempo | sig | snap | CPU | sync | people|
+--------+-----------------------------------+---------------+
|Browser | Arrangement (or Session in R2)    | Comments /    |
|        | track headers | timeline + clips  | History       |
+--------+-----------------------------------+---------------+
| Bottom: Device panel (track chain) OR Clip editor           |
+------------------------------------------------------------+
```

- PUX-20. Top bar shows: play, stop, record (R2), loop toggle, metronome toggle, count-in (R2), position (bars.beats.sixteenths or min:sec, click to switch), tempo, time signature, snap value, CPU meter, sync status (PUX-50), presence avatars, Share button. AC: all items visible without overflow at 1280 x 590 CSS px.
- PUX-21. The browser panel (left, Alt+B, PUX-170 applies) lists: Audio effects, Samples (bundled), Project audio, Uploads (my audio); Instruments and Drum kits from R2. Drag any item onto a track or empty space. AC: dragging the reverb onto a track adds it to the track's chain (R2: dragging the synth onto empty space creates a MIDI track with that synth).
- PUX-22. The bottom panel shows the selected track's device chain, or the clip editor when a clip is double-clicked. Shift+Tab toggles. AC: double-clicking a MIDI clip opens the piano roll in under 150 ms.
- PUX-23. The mixer is a view, not a window. Alt+M toggles mixer strips at the bottom of the arrangement; a full-height mixer is on the View menu. AC: mixer and arrangement stay in sync while both are visible.
- PUX-24. The right panel holds Comments or Version history (one at a time), closed by default. AC: opening it never shrinks the arrangement below 600 px wide; below that it overlays.
- PUX-25. Panels resize by dragging their edge; sizes are local (section 1.1). AC: resize, reload, size is kept; a collaborator's layout is unchanged.
- PUX-26. Minimum supported viewport: 1024 x 540 CSS px. Editing never switches to read-only because of window size. Below 720 px height the bottom panel collapses to a tab bar and opens over the arrangement. Below 1024 x 540, side panels close and a banner says "Small window: some panels are hidden". AC: at 1280 x 590 CSS px (machine A at 150% scaling with taskbar and browser chrome), browser panel, arrangement and bottom panel are usable and PUX-20 holds; at 900 x 500, clips can still be moved and split.
- PUX-27. Dark theme only in R1. AC: passes the contrast rules in PUX-203.

### 2.3 Command palette

- PUX-28. Cmd+K opens a command palette with every menu action, searchable by name, showing its shortcut. AC: typing "split" offers "Split clip  Cmd+E"; Enter runs it.

## 3. Sharing and permissions

### 3.1 Roles

| Can... | Owner | Editor | Commenter | Viewer |
|---|---|---|---|---|
| Play, solo, loop | yes | yes | yes | yes |
| See cursors and presence | yes | yes | yes | yes |
| Add and reply to comments | yes | yes | yes | no |
| Resolve comments | any | any | own only | no |
| Edit tracks, clips, mixer | yes | yes | no | no |
| Upload or record audio | yes | yes | no | no |
| Restore a version | yes | yes | no | no |
| Export mixdown/stems | yes | yes | yes | only if "Show export to viewers" is on |
| Join voice chat (R2) | yes | yes | yes | no (signed-in commenter or above, CD-118) |
| Invite and change roles | yes | invite up to editor | no | no |
| Change link sharing, delete project | yes | no | no | no |

- PUX-30. Each project has exactly one owner. Ownership transfer is R1.x (section 21). AC: the API refuses a second owner.
- PUX-31. The server enforces the table per document: project doc writes need editor or owner; comments doc writes need commenter or above, with per-comment rules (CD-7, CD-87, CD-90). AC: a viewer's edit and a commenter's crafted project-doc update, both sent via devtools, are rejected and never reach other clients.
- PUX-32. Controls a role cannot use are shown disabled with the tooltip "You can view this project. Ask {owner} for edit access" and a "Request access" button. AC: the owner gets the request in-app and by email and grants it in one click.
- PUX-33. "Show export to viewers" is an owner setting, off by default. It only hides the button: viewers stream the audio to play it. AC: setting off, a viewer sees no Export item.

### 3.2 Share dialog

- PUX-34. Share dialog: invite by email with a role picker; people and roles; link sharing: Off (default), Anyone with the link can view, can comment, or can edit; "Copy link"; "Reset link". Footer text: "People who had access may keep a copy of what they already opened." AC: switching link sharing from "edit" to "off" stops the link for non-members within 10 s, including open sessions (they see PUX-37).
- PUX-35. Signed-out users: view links open without sign-in; comment and edit links require sign-in, then return to the same project and position. AC: a signed-out user on a "can edit" link lands back in the project with edit rights.
- PUX-36. Role changes apply live. A downgraded user's unsynced edits become a private copy they can "Save as new project" (CD-67). AC: downgrade B to viewer while B is offline with 5 edits; on reconnect B is offered the copy, and the shared project does not contain the 5 edits.
- PUX-37. Removed users see "You no longer have access to this project" and the project closes. On the next open of the app, that project's local data is deleted. AC: removal takes effect within 10 s for an online user; after the next app open, OPFS and IndexedDB hold no data for that project.

## 4. Presence and cursors

- PUX-40. Avatars of everyone present show in the top bar, ordered by join time, max 5 then "+N". Each user gets a colour from a 12-colour palette, unique among present users up to 12; beyond 12 (viewers included, CD-60) colours repeat in join order (CD-48). AC: 6 users show 5 avatars + "+1"; no two present users share a colour.
- PUX-41. Live cursors: a collaborator's pointer shows in their colour with a name label when we are in the same view (arrangement; piano roll of the same clip; mixer; device panel of the same track) and the pointer is inside my visible range. AC: cursor updates arrive at 20/s or more with under 200 ms delay on the reference link.
- PUX-42. Selections show as an outline in the selector's colour plus a name tag on the clip, note group, track header or device. AC: B selects a clip; A sees the outline within 300 ms.
- PUX-43. A parameter dragged by someone else shows a ring in their colour and their initials. Both can move it; last release wins (CD-31). AC: A and B drag one fader at once; all clients show the same value within 500 ms of the last release.
- PUX-44. Each collaborator's playhead shows as a thin line in their colour on the ruler only. View menu toggle "Show others' playheads". AC: toggle hides and shows them.
- PUX-46. Idle: no input for 60 s fades the avatar to 50%; tab hidden or 5 min idle shows "Away" and hides the cursor. AC: verified with 60 s and 5 min timers.
- PUX-47. If something I am dragging is deleted by someone else, the drag cancels with the toast "{name} deleted this clip". AC: no ghost clip remains after the drop.
- PUX-48. Viewers' cursors show to editors with an eye icon. AC: a viewer's cursor has the eye icon.
- PUX-49. Avatars are served from our own origin with a CORP header (proxied or copied to blob storage), because cross-origin isolation blocks third-party images. AC: avatars load in all four browsers with COOP/COEP on.

## 5. Sync status and offline

- PUX-50. Sync status in the top bar, one of: "Saved" (green dot; every change acked), "Syncing N changes", "N changes only on this device" (offline or failing), "Uploading audio N%", "Sync problem" (red, click for detail). AC: each state is reachable in a test harness and shows the right text.
- PUX-51. Going offline shows a non-blocking banner for 5 s: "You're offline. Keep working; we'll sync when you're back." AC: network off, 50 edits, network on: all 50 reach a collaborator.
- PUX-52. Offline import works. The clip plays locally with an "Upload pending" badge. Collaborators see a hatched clip "Waiting for audio from {name}". AC: when the importer reconnects, the badge clears and collaborators hear the clip without reload.
- PUX-54. Reconnect never shows a merge dialog. If my offline edits touched items someone else deleted, the edits are kept with the hidden items (CD-24) and I get one toast: "3 of your offline edits were on items {name} deleted." with Restore and Dismiss. Restore brings those items back with my edits for everyone, as one undo step, labelled "Restored by {me}". Dismiss leaves them hidden; they stay in version history. AC: B deletes clip X; A adds 20 notes to X offline and reconnects; A presses Restore; A and B both see X with the 20 notes.
- PUX-55. Same project in two tabs on one device: the newer tab takes over (CD-63). The older tab stops audio and shows a blocking overlay "Open in another tab. Use here?" that accepts no edits. "Use here" takes control back. AC: only one tab plays and edits at a time; after "Use here", the tab shows the other tab's edits within 1 s.
- PUX-56. Call `navigator.storage.persist()` after the first project is created. At 80% of quota show "Storage almost full" with a link to "Manage offline projects". AC: banner shows in a quota-limited test profile.

## 6. Arrangement view (R1)

### 6.1 Tracks

- PUX-60. Track types in R1: audio and one master; MIDI tracks from R2. Add with the + button, the browser, the context menu, or shortcuts (section 14). AC: R32 can be built and played (performance per ENG-65).
- PUX-61. Track header: name (double-click to rename), colour, arm, mute, solo, volume, pan, input (audio) or MIDI input (MIDI). Arm, solo and input are local (section 1.1). AC: every control works with mouse and keyboard.
- PUX-62. Reorder tracks by dragging headers; multi-select with Shift/Cmd; Delete key deletes. AC: a reorder by A appears for B in the same order.
- PUX-63. Track height: small, medium, large, via Alt+drag or View menu. Local. AC: changing height does not change B's view.

### 6.2 Clips

- PUX-64. Move: drag; Alt+drag copies; Shift+drag disables snap; dragging to another track of the same type moves it there. AC: moves snap to the grid unless Shift is held.
- PUX-65. Trim: drag either edge. Audio clips cannot extend past their source. AC: trimming left reveals no audio before sample 0.
- PUX-66. Split: Cmd+E splits selected clips at the playhead or at the time-selection edges. AC: the two clips play back sample-identical to the original.
- PUX-67. Loop: clip loop toggle in the clip editor; with loop on, dragging the right edge repeats the clip. AC: a 1-bar loop dragged to 8 bars plays 8 identical repeats.
- PUX-68. Duplicate: Cmd+D places a copy right after the selection. AC: duplicating a 4-bar selection fills bars 5-8.
- PUX-69. Fades: audio clips have fade-in and fade-out handles at the top corners; default 4 ms edge fades. AC: splitting a sine wave mid-cycle produces no click above -60 dBFS.
- PUX-70. Clip gain on audio clips (-inf to +24 dB), drawn into the waveform. AC: a gain change redraws the waveform within 100 ms.
- PUX-71. Overlaps. My own drop or move onto another clip on the same track trims (or splits) the clip underneath, as one undo step (Live behaviour). Overlaps created by two people at once are kept; the more recently created clip plays and draws on top (CD-28). AC: dropping a 2-bar clip on the middle of a 4-bar clip leaves bar 1 and bar 4 of the old clip; a concurrent-overlap test plays the same clip on all clients.

### 6.3 Time, tempo, grid

- PUX-72. One project tempo (20-999 BPM) and one time signature in R1. Audio is not warped in R1 (ENG-32), so when anyone changes tempo in a project that has audio clips, ask first: "Audio clips won't stretch to the new tempo. Change anyway?" with "Don't ask again in this project". In projects with `meta.keepTime` (jam and exporter projects, jams.md JAM-50, CD-8), audio clips always keep their time in seconds. Elsewhere, until Q23 is answered, audio clips keep their bar position, so they move in seconds and stems with staggered starts drift apart (ENG-32). AC: tempo change by A updates B's grid and playback within 500 ms; the question shows when audio clips exist; Cmd+Z restores the old tempo for everyone.
- PUX-73. "Set tempo from clip" in the context menu of audio clips under 30 s: proposes the BPM that makes the clip 1, 2, 4 or 8 bars long in the project signature, picking the result between 70 and 180 BPM; the user confirms. AC: a 3.2 s loop proposes 150 BPM (2 bars of 4/4).
- PUX-74. Snap grid: adaptive (follows zoom) or fixed (1 bar to 1/32, triplets). Alt+1 narrows, Alt+2 widens, Alt+3 triplets, Alt+4 snap on/off. AC: per PUX-170.
- PUX-75. Zoom: Cmd+= / Cmd+-, pinch on trackpad, Z zooms to selection, X zooms back. Wheel scrolls; Shift+wheel scrolls horizontally. AC: per PUX-212.
- PUX-76. Loop region (bar on the ruler), set by dragging on the ruler or pressing L with a time selection. Local (PUX-3). AC: A's loop does not change B's loop.
- PUX-77. Locators: named markers on the ruler, shared. AC: a marker added by A shows for B.

## 7. Audio in (R1)

### 7.1 Import

- PUX-80. Drag audio files from the desktop onto a track, empty space (creates tracks) or the browser; also File > Import audio. Formats: WAV, AIFF, MP3, FLAC, Ogg Opus (ENG-54). Multi-file drops create one track per file. A file with more than 2 channels creates one mono track per channel. Files with a BWF time reference (ENG-55) are placed at their recorded time ("Place at recorded time, bar X", selected by default); others at the drop position. AC: 8 BWF stems recorded at bar 17 land on bar 17, sample-aligned; a 6-channel WAV makes 6 mono tracks.
- PUX-81. The clip appears at once with a "Decoding" placeholder, then its waveform. AC: a 4-minute 24-bit WAV shows its waveform within 2 s of drop on machine A (ENG-56, ENG-59).
- PUX-82. Upload runs in the background with per-file progress in the sync status. While hashing, the clip shows "Checking…". Files already used in a project I can open are not uploaded again (CD-80). AC: re-dropping such a file completes in 1 s or less for 50 MB and 10 s or less for 1 GB on machine A.
- PUX-83. Unsupported or broken files show a toast naming the file and the reason ("Not a supported audio file (WAV, AIFF, MP3, FLAC, Opus)", "File is damaged"). Other files in the drop still import. AC: 3 good + 1 broken file give 3 tracks and one toast.
- PUX-84. Max file size: 2 GB or 3 hours (ENG-57, CD-78). Over the limit: "File too large (max 2 GB or 3 hours)". AC: a 2.1 GB file is rejected with that message.

### 7.2 Recording (R2, moved from R1 on 2026-10-26)

- PUX-85. Audio settings dialog (menu and command palette): input device, output device (where the browser allows, section 16), device sample rate (read-only) next to the project rate, latency info, calibration result, "Calibrate". AC: changing input device takes effect without reload.
- PUX-86. Per-track input: channel 1, 2, or 1+2 (stereo). Arm button; Cmd+click arms several. AC: two tracks armed on channels 1 and 2 record two separate mono clips.
- PUX-87. Record: F9, R or the record button records on armed tracks from the playhead, with optional 1-bar count-in. Space stops. AC: a recorded clip starts at the playhead position after the latency offset.
- PUX-88. While recording, my clip grows live with a waveform. Collaborators see a red "Recording" placeholder grow on their timeline (presence, not the project doc), which nobody can select or edit. The real clip appears when recording stops; its audio plays for others when the upload finishes. AC: B sees the placeholder within 1 s of A starting; B cannot select it.
- PUX-89. Browser voice processing is always off for music input (echo cancellation, noise suppression, auto gain). AC: a recorded sine tone shows no gain pumping or gating.
- PUX-90. Monitoring is off by default. Turning it on shows once: "You'll hear yourself about {N} ms late. Use your interface's direct monitoring for playing along." AC: the dialog shows the measured or estimated number.
- PUX-91. Mic permission: on first arm, explain why before the browser prompt. If denied, show per-browser steps to re-enable. AC: deny, follow the steps, arm works without reload in Chrome.
- PUX-92. Recording never stops because of a network drop. AC: pull the network mid-take; the take continues and is saved locally.
- PUX-93. Storage full while recording: stop the take cleanly, keep what was recorded, show "Recording stopped: storage full". AC: tested with a quota-limited profile.
- PUX-101. Loop recording. Audio: all passes go into one file; the clip plays the last complete pass; the clip context menu "Take 4 of 4" switches to an earlier pass. MIDI: notes from every pass merge into one clip (overdub). No comping lanes (out of v1). AC: 4 passes of a 2-bar audio loop give one 2-bar clip playing pass 4, and "Take 2" plays pass 2; 3 MIDI passes with different notes give one clip holding all of them.
- PUX-102. Crash recovery. After a tab crash during recording, the next open shows "Recovered take from {time}: Keep / Discard" (ENG-75). AC: kill the tab 60 s into a take; on reopen a clip of at least 59 s is offered and lands at the bar where recording started.
- PUX-103. Recorded takes upload as 24-bit FLAC. The FLAC is the shared original and its hash is the clip's hash. AC: a 4-minute stereo take uploads at 50% or less of its 32-bit float WAV size.

### 7.3 Latency calibration (R2, with recording)

Goal: recorded audio lands on the grid without the user knowing what latency is.

- PUX-94. On first arm (or from Audio settings), offer "Calibrate (10 s)". Two modes:
  - Cable loopback (best): a cable from an interface output to an input. A picture shows the setup.
  - Acoustic: speakers to mic, in a quiet room. Tip: "Turn off voice isolation or audio enhancements in your system settings."
  AC: both modes reachable from the dialog.
- PUX-95. The test uses the engine's method (ENG-77): a 2 s rising sweep played three times. A warning comes first: "Turn your speakers down. This plays a loud sweep." AC: the whole test takes 10 s or less.
- PUX-96. The result shows round-trip latency in ms and samples. Success needs the engine's correlation check to pass in all 3 runs, with a spread of 0.5 ms or less (cable) or 2 ms or less (acoustic). Otherwise "Couldn't measure reliably" with tips (raise input gain, check cable, quieter room) and Retry. AC: after a cable calibration, a recorded click lands within ±1 ms of the grid.
- PUX-97. The result is stored on this machine only, per (input device, output device, sample rate, browser) (ENG-77). AC: recalibrating on machine A does not change machine B; switching 44.1 to 48 kHz asks for a new calibration.
- PUX-98. Skip uses the browser's reported latency (ENG-76) and marks recordings "Estimated timing". AC: Audio settings shows "Estimated" until calibration succeeds.
- PUX-99. When the input or output device changes, the app asks once to recalibrate (dismissible). AC: plugging in a new interface shows the prompt.
- PUX-100. Each recorded clip stores the offset it used (ENG-80 `latency_applied`). AC: clip properties show the value. Re-aligning old clips after recalibration is Q7.

## 8. MIDI (R2, moved from R1 on 2026-10-26)

- PUX-110. Piano roll in the bottom panel: draw (B toggles pencil), select, move, resize, delete notes; velocity lane; Cmd+U quantize; Cmd+A select all; Alt+drag copy; arrows nudge by grid, Shift+up/down an octave. AC: each action works with mouse and keyboard and undoes as one step.
- PUX-111. Fold (used pitches only) and scale highlight (root + scale). AC: fold on a drum clip shows only rows with notes.
- PUX-112. Two users can edit the same clip at once; notes being edited by another user show their outline (PUX-42). AC: A and B add notes to the same clip simultaneously; both sets remain.
- PUX-113. MIDI input: Web MIDI where available (section 16). Devices in Audio settings; armed MIDI tracks receive all inputs by default. AC: a USB keyboard appears in the list within 2 s of plugging in, without reload.
- PUX-114. Computer keyboard as MIDI: M toggles (Live layout). White keys A S D F G H J K L ;, black keys W E T Y U O P, Z/X octave, C/V velocity. While on, those keys play MIDI and override their normal actions; all other keys keep theirs. A top-bar badge reads "Keys play notes". Works in every browser. AC: in Safari, M then A plays C3 on the armed track; with the mode on, Z does not zoom and B still toggles draw.
- PUX-115. MIDI recording to clips, optional quantize on record (off by default). AC: recorded notes land within 2 ms of the played time after the latency offset.
- PUX-116. Built-in synth (ENG-38) with a front panel: oscillators, filter, envelopes, LFO, glide. 12 presets across bass, keys, pad, lead, pluck. AC: every preset loads in under 200 ms.
- PUX-117. Drum sampler: 16 pads (4 x 4), each with sample, gain, pan, tune, start/end, amp envelope (ADSR), one-shot or gate, reverse, choke group (ENG-40). Drag audio from the browser or desktop onto a pad. 1 bundled kit (ENG-43; licence is ENG Q4). AC: drag a WAV onto a pad and hear it on the next hit.
- PUX-118. The drum clip editor shows pad names instead of piano keys. AC: rows read "Kick", "Snare", etc.

## 9. Mixer and devices (R1)

- PUX-120. Strip per track: name, meter (peak + RMS, clip light), volume fader (-inf to +6 dB), pan, mute, solo, arm. Master strip: meter and volume. No master limiter in the MVP (README "MVP export"); when ENG-50 returns with effects it is off by default. AC: double-click or Alt+click resets a fader to 0 dB; a new project's master has no limiter.
- PUX-121. Mute is shared. Solo is local (PUX-3), shown in my colour; others' solos are not shown. AC: A solos track 3; B still hears all tracks.
- PUX-122. Built-in devices: EQ (7 filters: low cut, low shelf, 3 bells, high shelf, high cut; live curve; ENG-46), Compressor (gain reduction meter), Reverb, Delay (tempo sync). 3 presets each. AC: drag each onto a track; it sounds and shows its UI in under 200 ms.
- PUX-123. Device chain: drag to reorder, on/off, delete, collapse. Max 8 devices per track. AC: a 9th drop shows "Up to 8 devices per track".
- PUX-124. Every parameter: drag, Shift+drag fine, double-click to reset, type a value when focused. Hover shows the value with units. AC: all four methods tested on one knob per device.
- PUX-125. Meters update at the display refresh rate; the peak holds 1.5 s, then falls at 20 dB/s (ENG-95). The clip light holds until clicked. AC: a -0.1 dBFS peak does not light it; +0.1 dBFS does.
- PUX-126. **Replaced 2026-10-26 by `automation.md`** (lanes, Read/Off, Touch recording; volume, pan and master in the MVP, plug-in lanes with the bridge, Leo 22:29). Old text: Automation is out of R1 (not in the roadmap). Q5.
- PUX-127. Freeze track (ENG-67), track context menu. Freeze is local to my device: it renders the track and plays the render, to save CPU. Others are not affected. If anyone edits a frozen track, my freeze drops and a toast says "Track 3 unfrozen: {name} edited it". AC: freezing an R32 synth track lowers the CPU meter; B's edit to it unfreezes it on A's machine within 1 s.

## 10. Comments (R1)

- PUX-130. Add a comment: press C or the comment tool, then click a point or drag a range. Clicking a clip anchors to the clip (moves with it); clicking an empty lane anchors to the musical position and optional track (CD-19). AC: move an anchored clip; its comment moves with it.
- PUX-131. Comments show as numbered pins on the ruler and a small marker on the track. Hover previews; click opens the thread in the right panel. AC: 100 comments on screen keep PUX-212.
- PUX-132. Threads: replies, @mentions of project members, edit/delete own messages, resolve/reopen. AC: an @mention sends an in-app notification and an email (unless the user turned email off).
- PUX-133. Comments panel filters: open/resolved, mine, mentions. Clicking a comment moves the view and playhead to it. AC: clicking a comment at bar 33, then Space, starts playback at bar 33.
- PUX-134. If the anchored clip is deleted, the comment keeps its last position and shows "Clip deleted". AC: deleting clips never removes comments.
- PUX-135. Comments work offline and sync later. AC: PUX-51 test with comments.

## 11. Version history (R1)

- PUX-140. Version history panel (right panel, Alt+H) lists versions newest first, auto and named. An auto version is cut after 2 min with no edits by anyone, or every 30 min of continuous editing (CD-70). Each shows time, author avatars and a summary ("Leo, Maya: 14 edits on Bass, Drums"). AC: an hour of steady editing produces at least 2 versions.
- PUX-141. Name a version: "Save version" (menu, palette, Cmd+Alt+S if PUX-170 passes) with a name and optional note. AC: named versions show bold and can be filtered.
- PUX-142. Preview: click a version to open it read-only in place, with the banner "Viewing {time}. Restore / Copy to new project / Back". Playback works in preview. AC: a 32-track version is playable in under 5 s once its audio is cached.
- PUX-143. Restore makes a new current version equal to the old one. Everyone online gets the toast "{name} restored the version from {time}". The restorer can undo it. Only one restore runs at a time (CD-72): a second user sees "{name} is restoring a version. Try again in a moment." AC: after a restore, history lists both the pre-restore and restored states.
- PUX-144. "Copy to new project" makes a separate project from any version, owned by me. AC: the copy uses the same audio without re-uploading.
- PUX-145. Retention (CD-74): named and restore versions forever; auto versions all for 30 days, then the last one per day. AC: a 40-day-old project lists all auto versions from the last 30 days and one per day before.

## 12. Export (R1)

- PUX-150 (MVP, 2026-10-26). File > Export (Cmd+Shift+E) leads with two presets: "Stems for mixing" and "Mix for mastering", each 24-bit WAV (default) or 32-bit float at the project rate, whole song from bar 1. No limiter, no normalising, no dither at 24/32-bit; 16-bit, FLAC, Opus and "Include tail" are hidden until effects and "Rough mix to share" return. A 24-bit file that would clip is named with its peak, with "Export as 32-bit Float", "Turn Down and Export" (only that file, noted in Session info.txt) and "Save Clipped". "Mix for mastering" warns when true peak is above -1 dBTP but never enforces it. AC: a 24-bit stem that peaks at +2 dBFS triggers a warning that names the file.
- PUX-150 (full, later): Mixdown or Stems; range: whole song (bar 1 to last clip end) or loop region; "Include tail" (default on: until silent, max 10 s, ENG-88); format WAV 16-bit, 24-bit or 32-bit float, FLAC 16 or 24-bit, or Ogg Opus 96-320 kbps (ENG-87); sample rate: project rate by default, or the other of 44.1/48 kHz (Opus is always 48 kHz, ENG-87, so the picker hides for Opus). MP3 is Q22. AC: every combination produces a file that opens in Audacity; a song ending in a 5 s reverb exports with 5 s of tail.
- PUX-151 (MVP, 2026-10-26). Stems: one ZIP. Stem mode "For mixing" (default: pre-fader, pre-pan, unity gain) or "As heard" (post-fader, post-pan, master fader, always stereo). A track whose clips all read one channel exports as a 1-channel file; otherwise stereo. Every stem and "00 Reference Mix.wav" start at bar 1 and have exactly the same length (bar 1 to the last clip end of the project). The ZIP holds "Session info.txt" (plain text): project, version, time and exporter, BPM, time signature, key, rate, bit depth, stem mode, pan law, the track list (file, mono or stereo, fader, pan, muted or left out, peak dBFS), markers, open comments, the mix's integrated LUFS, true peak and LRA, notes for the engineer, and warnings (clipping, turned-down files, missing audio). A track checklist picks stems; muted tracks start unticked but are always listed. AC: stems plus the reference mix placed at 0 have the same length in samples; a track of only mono clips exports as a 1-channel WAV; as-heard stems of the unmuted tracks sum to the mix.
- PUX-151 (full, later): Stems: one file per track, post-fader with track effects, "Include master effects" off by default (ENG-89). All stems start at bar 1 by default, option "Start at range start". Same length, one ZIP. A track checklist picks stems; muted tracks start unticked. AC: stems summed with master effects off null against the mixdown with master effects off below -90 dBFS; stems dropped into Ableton at bar 1 line up.
- PUX-152. Mixdown ignores everyone's local solo and respects shared mute. No limiter is applied (MVP). AC: A solos track 3 and exports; A's file equals B's export of the same version.
- PUX-153. Export runs in the background with progress and Cancel; editing and playback continue. When done, one line shows loudness and true peak (ENG-92), e.g. "-9.8 LUFS, true peak -1.0 dBTP". AC: R32 (4 minutes) exports in 60 s or less on machine A with the transport stopped, and at least in real time (4 minutes or less) while R32 plays (ENG-86); Cancel stops within 200 ms.
- PUX-154. Missing audio (not yet uploaded) blocks export with the list "Waiting for audio from Maya (2 clips)" and the option "Export without them". AC: the dialog lists the exact clips.
- PUX-155. Project rate: 44.1 or 48 kHz, shared, set at creation (default 48 kHz), editable in Project settings. Playback runs at each device's own rate (ENG-3); Audio settings shows "Your device runs at 44.1 kHz. Exports use 48 kHz." Export renders at the chosen export rate whoever exports. AC: A (device at 44.1 kHz) and B (48 kHz) export the same version at 48 kHz; the files null below -90 dBFS.
- PUX-156 (MVP, 2026-10-26). Names: "{project} - {version} - {bpm}bpm - {rate}{depth} - stems.zip" (e.g. "Song - v3 Final vox - 120bpm - 48k24 - stems.zip") and "{project} - {version} - mix.wav"; the version part is left out when exporting the current state. Stems are "NN Track Name.wav" (NN = track order, zero-padded; unsafe characters become "_"; duplicate names get " 2", " 3"), the mix inside the ZIP is "00 Reference Mix.wav". AC: sorting the ZIP by name gives the session order; five tracks called "Audio" give five distinct files.

## 13. Onboarding and first run

- PUX-160. Sign-in by full-page redirect (Google and email magic link proposed, Q9). No pop-up sign-in, since cross-origin isolation blocks pop-up communication. AC: sign-in works in all four browsers with COOP/COEP on.
- PUX-161. Browser check before the first project: AudioWorklet, cross-origin isolation with SharedArrayBuffer, Wasm SIMD128, Wasm threads and bulk memory (ENG-5), WebGL2 (required in R1; WebGPU is optional, ENG-101). If any is missing, show the unsupported page. AC: a browser missing any one of these gets the page, not the engine error.
- PUX-162. Audio unlock: the first project open shows "Click to start audio"; never again in that tab. AC: no silent playback without explanation in any browser.
- PUX-163. First run (each step skippable, under 60 s total): 1) "Can you hear this?" with output picker; 2) R2 only: "Do you record audio?" Yes goes to input picker and calibration (7.3); 3) "Start with the demo or an empty project?". AC: new users reach an editable project in under 60 s in a usability test.
- PUX-164. Demo project: 16 bars, 5 tracks (drums, bass, keys, pad on the built-in synth and kit, plus one audio track holding a bounced phrase we own), built-in devices only. It is a copy the user owns. Ships in R2 with MIDI, and only once the kit licence (ENG Q4) is settled; until then step 3 offers the empty project only. AC: the demo opens and plays in under 5 s on a warm cache.
- PUX-166. Invite landing: project name, owner, my role and "Open project". If the role needs sign-in, sign in first (PUX-35). AC: from email click to open project in 3 clicks or fewer.
- PUX-167. Help menu: shortcut sheet (Cmd+/) and a feedback form with an optional diagnostic bundle (browser, devices, latency, dropout count). AC: diagnostics attach only after the user ticks the box.

## 14. Shortcuts

Keys browsers or macOS take before the page, or that we cannot rely on: Cmd+T, Cmd+N, Cmd+W, Cmd+Q, Cmd+Shift+T, Cmd+Shift+N, Cmd+L, Cmd+R, Cmd+Shift+R, Cmd+1 to Cmd+9 (tab switching), Cmd+, (browser settings), Cmd+Alt+B (bookmarks), and on Mac Cmd+Alt+H (Hide Others) and Cmd+Alt+M (Minimize All). We bind none of them. F-keys on Mac laptops need Fn.

- PUX-170. Week-1 spike: an automated test sends every key in the table in Chrome, Edge, Firefox and Safari on Mac and Windows (7 pairs), with focus in the canvas, and checks the action. Keys that fail are replaced before the table is final. Every action is also in a menu and the command palette, so a lost key never blocks a task. AC: the test passes for every key in the final table.
- PUX-171. Shortcuts are off while a text field has focus. AC: typing "e" in a track name does not split a clip.

| Action | Shortcut | Note |
|---|---|---|
| Play / stop | Space | from start marker (Live) |
| Continue from stop point | Shift+Space | |
| Record | F9 or R | |
| Loop on/off; set loop from selection | L | Live's Cmd+L is taken |
| Metronome | O | |
| Split | Cmd+E | |
| Duplicate | Cmd+D | |
| Delete | Delete / Backspace | |
| Undo / redo | Cmd+Z / Cmd+Shift+Z | per user |
| New audio / MIDI track | Cmd+Alt+T / Cmd+Alt+Shift+T | spike |
| Narrow / widen grid | Alt+1 / Alt+2 | Live's Cmd+1/2 switch tabs |
| Triplet grid / snap on-off | Alt+3 / Alt+4 | |
| Zoom in / out | Cmd+= / Cmd+- | must override page zoom; spike |
| Zoom to selection / back | Z / X | |
| Draw mode | B | |
| Quantize | Cmd+U | |
| Computer MIDI keyboard | M | see PUX-114 |
| Comment tool | C | |
| Mixer / browser / history | Alt+M / Alt+B / Alt+H | spike (Firefox on Windows uses Alt+B and Alt+H for menus) |
| Clip editor / device panel | Shift+Tab | |
| Export | Cmd+Shift+E | spike |
| Save version | Cmd+Alt+S | spike |
| Command palette | Cmd+K | |
| Shortcut sheet | Cmd+/ | |
| Session / Arrangement (R2) | Tab | |

Audio settings has no shortcut (menu and palette only). Custom shortcuts: Q10.

## 15. Empty, error and offline states

Each state has a short message, one main action, and never a raw error code alone.

| State | What the user sees | Main action |
|---|---|---|
| No projects | "Make your first track" | New project |
| Empty project | "Drag audio here or upload a jam" (R2: "or add a MIDI track") | Add track |
| Empty clip editor | "Double-click a clip to edit it" | none |
| No comments | "Press C to comment on a moment" | none |
| Unsupported browser | Missing features and supported browsers | Copy link |
| Not cross-origin isolated (our bug) | "Something's wrong on our side" + report | Reload |
| Audio device disconnected | Transport stops, "Audio device disconnected" | Pick device |
| Mic permission denied | Steps for this browser | Retry |
| Heavy load or dropouts | CPU meter orange, "Heavy load" or "N dropouts" | Freeze a track (PUX-127) |
| Offline | Banner (PUX-51), "N changes only on this device" | none |
| Project not cached offline | "Not available offline" | Back |
| Audio not uploaded yet | Hatched clip, "Waiting for audio from {name}" | Ping {name} |
| Audio missing (blob lost) | Red clip, "Audio file missing" | Replace file |
| Upload failed | Auto-retry with backoff for 24 h, then "Upload failed" | Retry |
| Access removed | PUX-37 | Back to home |
| Server unreachable on load | "Can't reach the server. Your local copy is open." | Keep working |
| Storage full | At 80%: PUX-56. Full while online: "Sync problem: storage full", editing continues. Full while offline: editing pauses, "Storage full. Free space to keep editing" (CD-68) | Manage storage |
| WebGPU not available | Nothing; silent fallback to WebGL2 | none |
| Version too new | "This project needs a newer version. Reload." | Reload |
| Recovered take | PUX-102 | Keep |
| Too many live tracks (`ENG_LIVE_LIMIT`) | "Up to 4 tracks can monitor or play live input at once." The 5th track gets no live input (ENG-17) | none |
| High output latency (`ENG_HIGH_OUTPUT_LATENCY`) | "Your output adds {N} ms (often Bluetooth). Use wired headphones to record." | Audio settings |
| Feedback (`ENG_FEEDBACK`) | Monitoring turns off, "Feedback detected. Monitoring is off." | Turn monitoring on |
| Recording overflow (`ENG_RECORD_OVERFLOW`) | "Part of the take was lost: the computer was too busy." Take is kept | Report |
| Low memory (`ENG_LOW_MEMORY`) | "Low memory: large projects may stutter. Close other tabs." | none |
| Sampler full (`ENG_SAMPLER_FULL`) | "Sample too long (max 30 s per pad, 64 MB per kit)" | none |
| Headset mic (input and output are one Bluetooth headset, ENG Depends on) | "Using this headset's mic lowers playback quality. Use a separate mic." | Pick input |
| Project limit (CD-16) | "Projects can have up to 256 tracks" (or the limit hit) | none |
| Not enough space to export (ENG-125) | "Export needs {size} free" | Manage storage |

- PUX-180. Every row has a test that triggers it and checks text and action. AC: one passing test per row.
- PUX-181. When the engine raises `ENG_OVERLOAD` (load over 80% for 2 s, low ring margin for 2 s, or any late block; ENG-66), the CPU meter turns orange with "Heavy load" and names the 3 costliest tracks in its tooltip. Dropouts are counted per session. AC: an overload test shows both.
- PUX-182. Errors never block saving locally. AC: with the server returning 500 for all calls, edits persist after reload.

## 16. Browser support matrix

Supported: current and previous major version of Chrome, Edge, Firefox and Safari, desktop only, macOS 13+ and Windows 10/11 (Safari on Mac only; ENG-2). Chromebooks and Linux: not tested, not blocked. Phones and tablets: no editing (Q11).

| Feature | Chrome / Edge | Firefox | Safari (Mac) | Source |
|---|---|---|---|---|
| Core engine (Wasm Audio Worklets with shared memory) | expected yes | unverified | unverified | ENG Q9, Q13: first spike |
| R32 with no dropouts | to measure | to measure | to measure | ENG-62 in 7 pairs |
| Output device selection (`setSinkId`) | yes (110+) | no: system output | no: system output | caniuse, 2026-10-26 |
| Web MIDI | yes | yes (108+), extra permission step | no: computer keyboard (PUX-114) | caniuse, 2026-10-26 |
| WebGPU renderer | yes (113+; Windows needs D3D12) | Windows 141+; Apple Silicon on macOS 26 (145+) | macOS 26 (Safari 26) only | web.dev, 2026-10-26 |
| WebGL2 fallback | yes | yes | yes | known |
| `outputLatency` | yes (102+) | yes (70+) | yes (18.4+) | caniuse, 2026-10-26 |
| Save export to a chosen folder | yes | no: normal download | no: normal download | caniuse, 2026-10-26 |
| More than 2 input channels | unverified | unverified | unverified | Q12 |
| WebCodecs `AudioDecoder` (only if ENG Q2 adds M4A) | 94+ | 130+ | Safari 26+ | ENG section 1, verify |
| WebGL2 in OffscreenCanvas (renderer worker, ENG-102) | yes | yes | 17+ | ENG section 1, verify |
| `getOutputTimestamp` (playhead sync, ENG-28) | yes | yes | yes | ENG section 1, verify |
| `latencyHint` honoured | yes | no: ignored | unverified | ENG-15, verify |
| Shared read-only OPFS sync handles | 121+ | no | no | ENG-122, verify |
| `COEP: credentialless` | yes | yes | no: not usable, so we use `require-corp` | ENG Depends on, verify |
| Local data kept long term | large quota | large quota | deleted after 7 days without a visit; `persist()` mainly for Home Screen apps | WebKit storage policy posts (2020, 2023); PUX-7 |

- PUX-190. Gaps show in the UI where they matter: in Safari and Firefox the output picker reads "Uses your system output. Change it in system settings." AC: text present in those browsers.
- PUX-191. Firefox Web MIDI: on first MIDI use, an explainer shows before the browser's permission step. AC: the explainer appears before the prompt. Exact Firefox flow: Q19.
- PUX-192. The full R1 acceptance suite runs on all 7 browser/OS pairs. AC: the CI matrix covers 7 pairs.
- PUX-193. Per-browser capacity is stated, not hidden. Once the spike measures it, each browser gets a track budget for R32-style tracks. Past it, the CPU meter tooltip says "This browser handles about {N} tracks with effects. Freeze tracks or use {best browser}." AC: the numbers in the tooltip match the release benchmark for that browser.

## 17. Accessibility basics

Most of the app is drawn on a canvas, so screen readers need a parallel accessible layer. R1 aims for keyboard access everywhere and screen-reader access for the shell and mixer.

- PUX-200. Every action is reachable by keyboard (shortcut, menu or palette). AC: "import, split, mix, export" completed without a mouse.
- PUX-201. Arrow keys move between tracks and clips; Enter opens the clip editor; the focused item has a 2 px focus ring. AC: focus ring visible on every focusable item.
- PUX-202. Menus, dialogs, share, comments, history, track headers and mixer strips are DOM controls with labels and values ("Bass volume, -6 dB"). A live region announces selection changes ("Clip Bass 1, track 3, bars 9 to 17"). AC: VoiceOver (Safari) and NVDA (Chrome) read these controls correctly. Clip-level screen-reader editing is Q14.
- PUX-203. Contrast: text 4.5:1, UI lines and meters 3:1. User colours are never the only cue: cursors and selections carry a name tag. Minimum text 11 px. AC: automated contrast check passes.
- PUX-205. "Reduce motion": no animated transitions, cursor smoothing off. AC: the OS setting removes animations.

## 18. Speed targets (Figma-like feel)

- PUX-210. Input to pixel under 50 ms for drag, trim, fader, knob. AC: 240 fps camera on machine A.
- PUX-211. Open project: warm cache, playable in under 3 s. Cold (reference project: 32 tracks, 500 MB audio) on the reference link: arrangement with every visible waveform in under 5 s, first 8 bars playable within 10 s. Waveform peaks are stored on the server and fetched before audio (CD-81, CD-84). AC: measured on machine A.
- PUX-212. Scroll and zoom at 60 fps: frame interval p95 16.7 ms or less with R32 at 1920 x 1080, device pixel ratio 2 (ENG-104). AC: 10 s scripted scroll and zoom.
- PUX-213. Play starts within 100 ms of pressing Space. AC: keydown to first sound at the output, measured on a loopback rig on machine A in Chrome.

---

## 19. Release 2 (rest of v1)

Also in R2 since 2026-10-26: recording (sections 7.2, 7.3), MIDI (section 8), AI stem separation and partial import of Ableton, Reaper and DAWproject files (jams.md section 6).

### 19.1 Session view

- PUX-220. Tab toggles Session and Arrangement. Session shows tracks as columns, clip slots as cells, scenes as rows with a launch column. AC: the same tracks appear in both views.
- PUX-221. Click a clip's play button to launch it; global launch quantize (default 1 bar). Scene launch plays a row. Launching is local (PUX-3). AC: A launches a scene; B hears no change.
- PUX-222. Slot contents are shared and sync like arrangement edits; cursors and selections show in the grid. AC: PUX-42 in the grid.
- PUX-223. "Record to arrangement": while recording, my launches are written to the arrangement. AC: launching 3 scenes over 12 bars produces matching arrangement clips.
- PUX-224. "Back to Arrangement" lights when Session clips override the arrangement (Live behaviour). AC: clicking it restores arrangement playback.

### 19.2 Warping

- PUX-225. Warp on/off per audio clip. On import, detect tempo for loops under 30 s and offer "Match project tempo". AC: a 90 BPM loop in a 120 BPM project plays in time with the metronome.
- PUX-226. Warp markers: double-click the waveform to add, drag to move; transients show as faint markers. AC: dragging a marker changes timing only between its neighbours.
- PUX-227. Modes Stretch and Repitch (ENG-81). Mode names and options: Q15.

### 19.3 Sends

- PUX-228. Return tracks: 2 by default (A: Reverb, B: Delay), up to 4 (ENG-24). Each strip gets a send knob per return with pre/post. AC: with the master limiter off, a send at 0 dB to an empty return, track at 0 dB, raises the master level by 6 dB.

### 19.4 Voice chat

- PUX-229. Voice button in the top bar. Joining starts muted. Push-to-talk (hold `) or open mic. Speaking users show a ring on their avatar. AC: join to first heard word under 2 s; mic muted on join.
- PUX-230. Voice uses the browser's echo cancellation; music recording (PUX-89) never does. Voice volume is separate from project volume. "Headphones recommended" shows on first join. AC: a take recorded during voice chat has no voice-processing artefacts.
- PUX-231. Voice is never recorded or stored. AC: privacy review confirms no voice audio leaves the peer connections (TURN relay excepted, CD-117).

### 19.5 DAWproject export

- PUX-232. File > Export > DAWproject. A preview lists what carries over (tracks, clips, notes, volume, pan, mute, tempo, audio) and what does not (EQ and compressor map to DAWproject's built-in devices where parameters match; synth, drums, reverb, delay and limiter become named placeholders; comments; CD-114). Option "Also include rendered stems". AC: export opens in Bitwig Studio with all clips at the right positions.
- PUX-233. DAWproject import is not in R2 per the brief. Q16.

## 20. Version 2: desktop connector (UX outline)

- PUX-240. When a project uses a native plug-in, the browser shows "Connect your desktop helper" with Mac and Windows downloads and a status dot (connected, not running, not installed). AC: status updates within 2 s of starting or quitting the helper.
- PUX-241. Collaborators without the plug-in hear the auto-rendered copy; the device shows "Rendered by {name}, {time}" and is read-only for them. AC: B without the plug-in hears the render; its controls are disabled with that label.
- PUX-242. Plug-in windows open as native windows from the helper, not in the tab. AC: closing the tab closes the plug-in windows.

## 21. R1.x candidates (cut from R1)

Not in the roadmap; build after R1 if time allows: light theme; UI scale 80-150%; follow a collaborator's view; emoji reactions; ownership transfer (CD-92 can wait); coach marks; "What's new"; tap tempo; more synth, kit and effect presets; phone review player (Q11).

---

## Depends on

From `engine-media.md`:
- Calibration per ENG-77 with a pass/fail spread across the 3 runs (PUX-96); `latency_applied` per clip (PUX-100).
- Performance: R32 per ENG-62 to ENG-65; CPU load and dropout counter for PUX-181; per-browser track budget measured in the first spike (PUX-193); play start under 100 ms (PUX-213); export in 60 s on machine A (ENG-86).
- Change requests, all now in engine-media v0.2: export renders at the export rate (ENG-87, PUX-155); overlaps by `ct` per CD-28 (ENG-34, PUX-71); loop recording (ENG-126, PUX-101); 24-bit FLAC takes (ENG-80, PUX-103); local freeze (ENG-67, PUX-127); play start under 100 ms (ENG-127, PUX-213).
- Engine messages to show: section 15 rows for `ENG_LIVE_LIMIT`, `ENG_HIGH_OUTPUT_LATENCY`, `ENG_FEEDBACK`, `ENG_RECORD_OVERFLOW`, `ENG_LOW_MEMORY`, `ENG_SAMPLER_FULL`, headset mic and export space.
- Media: formats per ENG-54 and BWF placement per ENG-55 (does O11 Session write BWF? ENG Q14).
- Devices: synth, sampler, EQ, compressor, reverb, delay, limiter (ENG-38 to ENG-50); 12 synth presets, 3 per effect, 1 kit (ENG Q4 licence).

From `collab-data.md`:
- Edit propagation under 500 ms p95 (CD-53); presence at 20 Hz or more (CD-46).
- All in collab-data v0.2: local-only list matches section 1.1 (CD-20); presence `rec` field (CD-45, PUX-88); unsynced count and last-synced time on home (CD-61); Restore of hidden edits (CD-66, PUX-54); separate comments doc (CD-7, CD-90); genesis with one audio and one MIDI track and the master limiter (CD-15, PUX-11, PUX-120); server peaks and Opus proxies (CD-81, CD-84, PUX-211); format probe for WAV, AIFF, MP3, FLAC, Opus (CD-79); local data deletion (CD-123, PUX-37); avatar proxy (CD-93, PUX-49); local audio retention for offline projects (CD-126, PUX-13); restore lock (CD-72, PUX-143).

## Open questions

- Q1. Max live collaborators: collab-data proposes 8 editors/commenters with presence and 50 viewers (CD-60). Confirm after the load test.
- Q2. Solo is local (PUX-121). Do we also want "solo for everyone" for "listen to this" moments?
- Q3. A "listen together" mode (shared transport) for reviews: R1, or R2 with voice chat?
- Q4. Tempo and time-signature changes: not in the roadmap. Later?
- Q5. Automation lanes: not in the roadmap. Is mixing usable for "common scenarios" without them? (CD schema is ready, ENG Q10.)
- Q6. Storage quota per user or plan (per-file limit now set by PUX-84).
- Q7. Ship "re-align clips recorded with an old calibration" in R1?
- Q9. Sign-in providers: Google + email magic link proposed. Apple sign-in?
- Q10. Custom shortcuts and a "Live-exact" key map.
- Q11. Phones: a read-only player with comments for review. Proposed R1.x.
- Q12. Do Chrome, Firefox and Safari expose more than 2 input channels from a multi-channel interface? Affects PUX-86 for band recording (ENG Q6).
- Q13. Safari: measure how often offline data is evicted in practice, with and without `persist()`. Policy facts are in section 16.
- Q14. Screen-reader editing of clips and notes: scope and cost.
- Q15. Warp mode names and options.
- Q16. DAWproject import: wanted in v1?
- Q18. Pricing or plan limits that change any UX here.
- Q19. Exact Firefox Web MIDI permission flow in current versions.
- Q20. Product name.
- Q21. MIDI file import (ENG-58) in R1? Not in the roadmap; proposed yes, notes and track names only, tempo map ignored.
- Q22. MP3 export: no permissive encoder known (ENG Q3). WAV, FLAC and Opus until answered.
- Q23. Tempo change with unwarped audio in R1 (PUX-72, ENG-32): do audio clips keep their bar position (they move in seconds; stems with staggered starts drift apart, bad for imported O11 Session stems) or keep their time in seconds (the change rewrites every audio clip's start tick in the same commit; the engine supports both)? Current default: bar position.
- Q24. "Available offline" default (PUX-13, CD-126): mark every project I open automatically (always works offline, uses more disk), or only projects I mark (less disk, but an unmarked project's audio may be removed and then not play offline)?
- Closed in v0.2: Q8 (retention, now PUX-145 per CD-74), Q17 (viewer export, now PUX-33).

## Review log

1. accepted (partly): PUX-7 adds "N changes only on this device", last-synced time on cards, leave warning for any unacked edit, Safari notice and retry on focus; PUX-53 removed; rejected sub-point (d) because after site data is cleared the app has no record of the lost edits to report.
2. accepted: section 16 core row now "unverified, ENG Q9/Q13 spike" plus an R32 row; new PUX-193 states per-browser track budgets.
3. accepted: PUX-26 minimum 1024 x 540, panels collapse, never read-only; AC at 1280 x 590 CSS px.
4. accepted: MP3 export removed; WAV, FLAC and Opus per ENG-87; MP3 is Q22.
5. accepted: new section 1.1 table of shared, local and presence state; PUX-9 AC on arm and input.
6. accepted (modified): offline edits on deleted items are kept and a one-click Restore brings them back for everyone (PUX-54); not automatic, so a deliberate delete is not silently undone.
7. accepted: PUX-155 defines a shared project rate (default 48 kHz); export renders at it; AC that A's and B's exports null.
8. accepted: PUX-80 BWF placement by default, ENG-54 formats, multichannel to mono tracks; MIDI file import is Q21.
9. accepted: PUX-72 asks before tempo changes with audio present; PUX-73 "Set tempo from clip" in the context menu, not a pop-up on import.
10. accepted: PUX-95/96 use the ENG-77 sweep method and spread thresholds; key adds sample rate (PUX-97); acoustic tip about OS voice processing.
11. accepted: overlap rule split into local trim vs concurrent keep (CD-28); 7-filter EQ; 1 kit; 4 returns; pad ADSR per ENG-40; ENG-34 vs CD-28 mismatch flagged.
12. accepted (partly): stems start at bar 1, tail option, mixdown ignores solo and respects mute and limiter, AC 60 s; rejected adding a custom range to the engine, cut "custom" instead (loop region covers it).
13. accepted: reserved list extended; panels Alt+M/B/H, grid Alt+1-4, loop L, export Cmd+Shift+E, settings menu-only, R for record; PUX-170 is a week-1 spike; PUX-114 states MIDI-mode precedence and badge.
14. accepted: PUX-31 enforces per document using collab-data's separate comments doc (CD-7, CD-90), with the crafted-update AC.
15. accepted: PUX-101 loop recording (audio passes in one file, MIDI overdub), PUX-102 recovered take, PUX-88 placeholder is not editable.
16. accepted: PUX-211 cold open uses server peaks (CD-81, CD-84); AC waveforms under 5 s, first 8 bars in 10 s (CD-84 value, not 15 s).
17. accepted: cut light theme, UI scale, follow, reactions, ownership transfer, coach marks, What's new, tap tempo to section 21; presets cut to 12/1/3; demo now needs only the kit licence; Request access kept because collab-data already builds it.
18. accepted: PUX-49 serves avatars from our origin with CORP.
19. accepted: PUX-103 uploads takes as 24-bit FLAC, hashed as uploaded.
20. accepted: ACs rewritten for PUX-1 (1.5 s, 100 runs), PUX-4 (reference link, p95), PUX-41 (same view defined), PUX-100, PUX-145, PUX-191, PUX-212 (p95 16.7 ms per ENG-104), PUX-213 (loopback rig).
21. accepted: PUX-82 AC per size (50 MB ≤1 s, 1 GB ≤10 s) with "Checking…"; PUX-84 aligned to 2 GB or 3 hours.
22. accepted: PUX-8 applies remote clip edits on drop; fader/knob drags heard live per CD-49.
23. accepted (partly): PUX-161 checks ENG-5 Wasm features; rejected mirroring edits into the older tab because a blocking "Use here?" overlay (CD-63) avoids two live editors more cheaply.
24. accepted: PUX-127 local freeze; master limiter on the master strip (PUX-120); loudness line after export (PUX-153).
25. accepted: setting renamed "Show export to viewers" (PUX-33), share dialog notice (PUX-34), local data deleted after removal (PUX-37).

Reconciliation pass, 2026-10-26: cross-spec fixes are listed in README.md (Reconciliation log).
