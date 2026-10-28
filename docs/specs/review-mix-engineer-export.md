# Export review: what a mix/mastering engineer needs from the MVP

2026-10-26. Reviewer: mix/mastering engineer (15+ years, receiving end of the handoff). This review is read-only: no spec was edited.
Context: MVP mixer is volume, pan, mute, solo and meters only, with no effects, one tempo, no warping and no automation (README MVP notes).

## 1. MUST for MVP

1. **Stems as WAV, 24-bit integer by default, 32-bit float as an option, at the project rate (44.1/48 kHz).** Every DAW opens these. Stems must never be lossy or 16-bit.
2. **Mono stays mono, stereo stays stereo.** A track whose clips are all mono becomes a 1-channel file. A mono vocal sent as fake stereo costs me time and forces me to guess the pan law.
3. **Stem mode is one toggle: "For mixing" (default: pre-fader, pre-pan, unity gain) or "As heard" (post-fader, post-pan, always stereo).** I mix from raw tracks, and the as-heard stems add up to the rough mix. The spec says post-fader but never says whether pan is before or after.
4. **Every stem and the reference mix start at the same zero (bar 1) and are exactly the same length, to the sample.** I drop everything at 0 and it lines up. Same start and same length are not negotiable.
5. **Edits are printed exactly as played.** That means trims, splits, loops, clip gain, fades and overlaps, with digital zero wherever no clip plays. I can't rebuild the client's arrangement.
6. **No processing on stems: no master chain, no limiter, no normalising, and no dither at 24/32-bit.** I can't undo anything printed into a stem. TPDF dither is used only when writing 16-bit (ENG-87 already does this).
7. **No silent clipping.** Clip gain of +24 dB plus a +6 dB fader can push a 24-bit file past 0 dBFS. Check the peaks, name the file that goes over, and offer 32-bit float or gain-down. A clipped stem must never ship without a warning.
8. **Put a reference mix inside the stems ZIP** as "00 Reference Mix.wav", with the same start, length and format as the stems. It tells me what the client is hearing and what they expect.
9. **Add a "Mix for mastering" preset:** 24-bit WAV (or 32-bit float) at the project rate, limiter off, no normalising, no dither and no gain changes. Warn when true peak goes above -1 dBTP or when there are overs. I like peaks around -6 to -3 dBFS, so warn but don't enforce.
10. **The mix follows shared mute and ignores local solo (PUX-152). Stems ignore mute and solo, and the checklist decides which tracks go out.** Tracks muted or left out are still listed in the info sheet, because muted alt takes often matter.
11. **Stem file names follow "NN Track Name.wav".** NN is the track order, zero-padded. Unsafe characters are replaced and duplicate names get a number. Sorting by file name should give the session order, and five files called "Audio" break an import.
12. **ZIP and mix names carry the project, version, BPM and format.** Examples: "Song - v3 Final vox - 120bpm - 48k24 - stems.zip" and "Song - v3 Final vox - mix.wav". I juggle versions from many clients.
13. **Every ZIP holds a plain-text "Session info.txt" (not a PDF).** It lists:
    - project, version name and time, who exported it
    - BPM, time signature, key (if typed), sample rate, bit depth, stem mode, pan law (-3 dB)
    - the track list: file, mono or stereo, fader dB, pan, muted or left out, peak dBFS
    - markers with bar and time
    - open comments with bar, time and author
    - the mix's integrated LUFS, true peak and LRA
    - a free-text "Notes for the engineer" field from the export dialog
14. **Loudness is written down, not just shown in a toast:** integrated LUFS, true peak and LRA (ENG-92). I use these to sanity-check a 2-track at a glance.
15. **Delivery is one ZIP downloaded to disk (ENG-125).** The other route is to invite the engineer as a viewer with "Show export to viewers" on (PUX-33), so they can export the files themselves.
16. **Re-delivery is predictable.** Each export is tied to a version, with the same file names and the same zero. Unchanged tracks come out bit-identical (ENG-90), so I can swap in only the changed files.
17. **Missing audio blocks export (PUX-154).** If the user picks "Export without them", the info sheet lists the gaps, so I never find a silent hole halfway through a mix.

## 2. NICE later

- Project rates of 88.2/96 kHz, and keeping each source's rate on export.
- BWF bext timestamp and iXML, AAF/OMF, and DAWproject session export.
- "Only tracks changed since version X", with a changelog in the info sheet.
- A hosted download link with expiry, a "Send to engineer" button, and a way for the engineer to upload the master back.
- Stem groups or buses (drums, vocals). Once effects exist: printing with effects, pre/post-insert choice, and wet/dry stems.
- A PDF info sheet, key detection, and a tempo map once tempo changes exist.
- Loudness previews per streaming platform, max short-term loudness, and mastering limiter presets.
- MP3 (Q22), a 16-bit/44.1 CD master with a dither choice, DDP, ISRC and metadata.
- Split-mono L/R files. Also a source note per track, e.g. "from the Exporter plug-in (Ableton), effects printed".

## 3. Spec conflicts or fixes

Requirements checked: README MVP notes (and reconciliation note 24), PUX-33, PUX-69, PUX-80, PUX-120, PUX-150 to PUX-156, ENG-29, ENG-32, ENG-33, ENG-50, ENG-86 to ENG-93, ENG-94, ENG-125.

- **PUX-151 / ENG-89:** "post-fader with track effects", "Include master effects" and "master chain on each stem" describe effects the MVP doesn't have. Drop the option. State whether stems are pre- or post-pan, and make the "For mixing" mode (pre-fader, pre-pan) the default.
- **PUX-120 / ENG-50 / PUX-152 (README note 24, CD-15):** the master limiter is on by default at -1 dBTP. That contradicts "no effects in MVP" and would squash the 2-track for mastering. Cut it from the MVP, or default it to off, and never apply it to stems.
- **PUX-150 / ENG-87:** the format matrix is too wide for the job. Lead with three presets: Stems for mixing, Mix for mastering, Rough mix to share (FLAC/Opus). Hide 16-bit and Opus for stems, and keep the full picker under "Advanced".
- **PUX-150 / ENG-88:** "Include tail" does nothing without effects, because the end is the last clip end. Keep the engine behaviour but take the option out of the MVP dialog.
- **PUX-156:** names carry no version or BPM. There is no rule for naming each stem file and no handling of duplicate track names.
- **PUX-80 / ENG-89:** mono or stereo output per stem is not defined. Tracks split from multichannel files are mono and must export as mono.
- **ENG-33 / PUX-69:** a 4 ms declick fade goes on "every clip edge". Confirm it skips untouched source starts and ends, so a kick on sample 0 at bar 1 is not softened. Fade only edges that were edited.
- **ENG-87 / PUX-155:** exporting at "the other" rate resamples every stem, and sources above 48 kHz are always resampled. Default to the project rate and record any resampling in the info sheet.
- **ENG-94:** the -3 dB pan law only affects as-heard stems. Write it in the info sheet.
- **PUX-153 / ENG-92:** loudness only appears as a one-line toast; also write it into the info sheet. Make "no normalization" permanent for stems and mastering mixes, not just v1.
- **PUX-151 "Start at range start":** acceptable only if every file in the ZIP shares that start, and the info sheet states the start bar and time.
- **Missing entirely:** the info sheet, the reference mix inside the stems ZIP, over/clip detection, and an AC that the mix and stems are the same length. Proposed ACs:
  - (a) a 24-bit stem that peaks at +2 dBFS triggers a warning that names the file;
  - (b) stems plus the reference mix placed at 0 in Pro Tools, Logic and Reaper all have the same length in samples;
  - (c) a track of only mono clips exports as a 1-channel WAV.
