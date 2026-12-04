# Critic: engineer / producer (Pro Tools, Logic, Live)

Today's real problems, from the shots: the audio Clip View spends 804 px on fields before any waveform, the roll has two rows of chrome plus a pop-out panel, velocity stalks don't say which chord note they belong to, and the lane bar moves when the lane is sized. Both proposals fix the first two. Neither fixes the third.

## 1. Proposal by proposal

### Identity

1. **Frame (head, strip, well, lane): keep.** One layout for MIDI and audio is what Live 12 does. Merge head and strip into one row at 140 px height.
2. **Strip that follows the hand: change.** Five slots that all swap means clip Start and Length vanish the moment I select a note. Take adaptive 5's split instead. Five slots are also too few for audio (Start, End, Gain, Fade In, Fade Out, Shape, Transpose).
3. **Inside out (near-black well, color ink, white selection): keep.** Best contrast for notes, and it matches the cards. It reverses the 2026-12-03 "roll grid as the arrangement's" pick, so it needs Leo's word. Give velocity-as-strength a floor of about 45 %, or a velocity-20 ghost note disappears.
4. **Thread: keep the inverted name bar, drop 4 px against 2 px.** Nobody reads a 2 px difference. The inverted bar alone answers "which clip is open".
5. **Scale edge on keys, rows by scale, Fold in the corner: keep.** This is Live 12's scale highlight. Keep black and white key shading on the keys themselves.
6. **Lane as display: keep the readout, drop the 6 px edge meter.** Too small to edit or read.
7. **One brace: change.** Clip start, clip end and the loop are three things. Live keeps a start marker separate from the loop brace so a clip can start before or inside its loop. Reuse the brace drawing and keep the S/E flags. Dimming outside the loop to 40 % is good.
8. **Warp and Clip FX as folding blocks: change.** A folded Warp hides whether warp is on, the mode and Seg. BPM, which I glance at constantly. Fold Clip FX only. Warp belongs in the row.
9. **Header values in black, edge meter: drop.** Today's header already has a meter on its edge, and black boxes bring back the "black lines" Leo removed with H6.
10. **Parts table: keep.** No new controls is right.

"Set" moving to a right-click and Lock for Agents moving to the menu are both fine.

### Adaptive

1. **Frame, row with two halves: keep.** Same as identity 1, with the better row.
2. **Height tiers: change.** Applying on release is right. Don't auto-fold at Short: Fold changing by itself looks like notes went missing. Shrink the rows and show Fold lit if it is used.
3. **Drums as one roll with pad names: keep, with one change.** Hits drawn one step wide misrepresent sliced kits, where notes are as long as their slices. Draw true lengths when the pad's notes differ.
4. **Lane bar at the foot, dots on lanes with data, auto tab for a moved CC, readout: keep.** Best single item on either page.
5. **Two halves (left the clip, right the selection): keep.** Drop 5b.
6. **Audio: full-width wave, one task at a time: change.** Fields per task are fine, overlays per task are not. Fades, gain line and warp markers must all show at once, as in Live and Pro Tools. Grabbing one may swap the fields, but never hide the other overlays.
7. **Header height tiers and status slot: keep.** The status sentence replacing the plug-in line is cheap and useful.
8. **Clips by zoom: change.** With no name bar under 40 px, or on short tracks, there is nothing to grab: the name bar is the move zone. Keep a 4 to 6 px grab strip.
9. **Agent review with Was marks: keep.** A dashed ghost of the old note is the one new thing here no other DAW has. Make Before/After audible from that spot.
10. **Directions: A keep; B and C drop.** C costs 260 px for an alignment that breaks at any other zoom.

## 2. What both missed

1. **Which stalk is which note.** Stacked chord velocities overlap. Live and Logic let you drag velocity on the note itself; show the value on the note while dragging.
2. **The roll's own grid.** Grid value, triplet, Snap and Draw mode state are visible nowhere in either mock. Live shows the grid bottom right.
3. **Other clips' notes.** Ghost notes from the track's neighbors or other selected MIDI clips (Live 12 multi-clip, Logic, Bitwig layers).
4. **Playhead, follow and zoom link** between the roll and the arrangement, plus Zoom to Clip and Zoom to Selection in the frame.
5. **Position in timecode.** With a picture, Start and End need timecode, Spot and the original time stamp. Post users type timecode, not bars.
6. **Automation mode on the header** (Read, Touch, Latch) and an Inactive or frozen state that reads at a glance.
7. **Timeline clip state marks.** A clip gain dB badge (Pro Tools), warped, Time Lock, alias and muted, with a rule for which survive at small widths.
8. **Typing flow.** Tab between slots, units per field (bars or ms), relative entry (+10), and what "Mixed" does when typed over.

## 3. Direction to ship

**Adaptive A (the row) drawn with identity A's ink (the well).** They don't conflict: one is layout, the other is color. The row gives the most notes and waveform on a 14-inch laptop and is what Live 12 users already know. The well gives contrast and matches the cards. Identity B keeps the weaker contrast; identity C's colored head and tinted well fight the track colors.

## 4. Top 8 for a lean system

1. One frame, one 20 px row: left half the clip, right half the selection (identity 1, adaptive 1 and 5).
2. Near-black well, track-color ink, white selection (identity 3).
3. Audio: full-width waveform, all overlays always on, fields by task (adaptive 6, changed).
4. Lane bar pinned at the foot, with dots, readout and CC auto tab (adaptive 4).
5. Drum roll with pad names, rows folded to pads (adaptive 3, changed).
6. Agent Was marks with Before/After in place (adaptive 9).
7. Scale rows and Fold in the corner (identity 5).
8. Open clip's inverted name bar, and outside the loop dimmed (identity 4 and 7, both trimmed).

Add before any of it ships: velocity on the note, and grid state in the roll.
