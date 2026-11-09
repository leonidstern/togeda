# Warping

**Any loop, any tempo.** Warping makes audio follow the project's tempo. A
90 BPM loop plays in time in a 120 BPM project, and follows when you change
the tempo. Loops come in warped. Warp a whole song or stem with one click,
with a warp marker on every bar, so a live performance stays on the grid.

## Loops and songs

- **Loops** up to 30 seconds come in warped. Togeda guesses their tempo from
  the file name, the file's own tempo tag or the loop's length. It prefers
  tempos near 120, so a beat that could be 60 or 120 BPM comes in at 120.
  A tempo Togeda finds is a whole number; a loop made at 87.5 BPM shows 88
  and gets a warp marker at each end, so it still lasts exactly its bars. A
  tempo in the file name or tag, or one you type, keeps its decimals.
  Steady sounds without hits (a tone, noise, a held pad) have no tempo to
  find, so they come in at their own speed.
- **Longer files** (whole songs, stems) come in at their own speed, and Clip
  View says so. Press **Warp** on one, or choose **Auto-Warp** in Clip View
  (or right-click its waveform). Togeda finds the tempo and the bars, puts a
  warp marker on every bar, so a band that speeds up or slows down stays on
  the grid. A clip already in time stays where it is; otherwise it moves so
  its first downbeat sits on a bar line. If the beats it hears are twice or
  half the project's tempo (a kick read as 200 BPM in a 100 BPM project), it takes
  the one nearer the project's tempo, and the tempo it finds is a whole number.
  One **Cmd+Z** undoes it. If the file has no steady beat, Togeda says so and
  Warp comes on at a guessed tempo; set **Seg. BPM** or add markers by hand.

## Clip View

![Warp settings in Clip View](images/warping.png)

- **Warp** turns warping on or off for the clip.
- The pop-up next to Warp picks the mode: **Complex** keeps the pitch (best
  for full mixes and vocals), **Re-Pitch** changes pitch with speed like a
  record, **Beats** cuts the audio at each hit (best for drums).
- **Seg. BPM** is the tempo of the clip's audio. **×2** and **÷2** fix a guess
  that is twice or half the real tempo.
- **Transpose** shifts pitch in semitones; **Formants** keeps voices natural
  when transposed.
- **Auto-Warp** (in the Beats row) finds the clip's tempo and bars again.
- If a clip can't be stretched to the project tempo, a line under Speed says
  so and the clip plays at its own speed.
- To look closer, **Cmd+scroll** or pinch over the waveform zooms at the
  pointer, and scroll moves along. Dragging down on the bar numbers zooms in
  and dragging up zooms out (as in Live); dragging sideways moves along.
  Double-click the bar numbers to see the whole clip again. A click on them
  still moves the playhead.

## Warp markers

Warp markers pin a moment in the audio to a beat. Double-click the waveform in
Clip View to add one (it snaps to a nearby hit, shown as a gray tick), drag it
to move the audio there, and double-click it to delete it. **Remove All**
clears them.

To put a marker on every hit and move each onto the grid at once, on one
track or several in phase, use [Quantize Audio](05-arrangement.md#quantize-audio)
with **Warp Markers**.

Changes are heard at once. While Togeda renders a cleaner version in the
background, it plays a live stretch (in Re-Pitch and Beats this sounds like
Complex for a moment), then switches to the clean version when you stop or
jump.
