# Warping

**Any loop, any tempo.** Warping makes audio follow the project's tempo. A
90 BPM loop plays in time in a 120 BPM project, and follows when you change
the tempo. Loops come in warped. Warp a whole song or stem with one click,
with a warp marker on every bar, so a live performance stays on the grid.

## Loops and songs

**Drop it in, it's in time.**

- **Loops** up to 30 seconds come in warped. Togeda guesses their tempo from
  the file name, the file's own tempo tag or the loop's length. It prefers
  tempos near 120, so a beat that could be 60 or 120 BPM comes in at 120.
  A tempo Togeda finds is a whole number. A loop made at 87.5 BPM shows 88
  and gets a warp marker at each end, so it still lasts exactly its bars. A
  tempo in the file name or tag, or one you type, keeps its decimals.
  Steady sounds without hits, such as a tone, noise or a held pad, have no
  tempo to find, so they come in at their own speed.
- **Longer files**, such as whole songs and stems, come in at their own
  speed, and Clip View says so. Press **Warp** on one, or choose
  **Auto-Warp** in Clip View or the waveform's right-click menu.
- **Auto-Warp** finds the tempo and the bars, and puts a warp marker on
  every bar, so a band that speeds up or slows down stays on the grid. A
  clip already in time stays where it is. Otherwise it moves so its first
  downbeat sits on a bar line. If the beats it hears are twice or half the
  project's tempo, such as a kick read as 200 BPM in a 100 BPM project, it
  takes the one nearer the project's. One **Cmd+Z** undoes it.
- If the file has no steady beat, Togeda says so, and Warp comes on at a
  guessed tempo. Set **Seg. BPM** or add markers by hand.

## Clip View

**Every warp setting in one place.**

![Warp settings in Clip View](images/warping.png)

- Every number here drags, as in the toolbar: press it and drag up or down,
  Shift for fine. Start and Length move by the bar, beat or sixteenth under
  your press. A drag is one Undo step, and a double-click types the value.
  The number boxes in Export, Quantize and Fades drag the same way.
- **Warp** turns warping on or off for the clip.
- The pop-up next to Warp picks the mode. **Complex** keeps the pitch, best
  for full mixes and vocals. **Re-Pitch** changes pitch with speed, like a
  record. **Beats** cuts the audio at each hit, best for drums.
- **Seg. BPM** is the tempo of the clip's audio. **×2** and **÷2** fix a guess
  that is twice or half the real tempo.
- **Transpose** shifts pitch in semitones. **Formants** keeps voices natural
  when transposed.
- **Auto-Warp** (in the Beats row) finds the clip's tempo and bars again.
- If a clip can't be stretched to the project tempo, a line under Speed says
  so, and the clip plays at its own speed.
- To look closer, **Cmd+scroll** or pinch over the waveform. Or drag down on
  the bar numbers to zoom in, up to zoom out, and sideways to move along, as
  in Live. Double-click them to see the whole clip again. A click on them
  still moves the playhead.

## Warp markers

**Put every hit where you want it.** Warp markers pin a moment in the audio
to a beat.

- Double-click the waveform in Clip View to add one. It snaps to a nearby
  hit, shown as a gray tick.
- Press on a gray tick to make a marker there and drag it at once, as Live's
  hit markers do. **Cmd+I** adds one where the selected time starts.
- Drag a marker to move the audio there. It snaps to the grid; hold
  **Cmd** to move it freely.
- **Shift**-drag a marker to slide the audio under it: the marker keeps its
  beat and the audio around it stretches to follow.
- Double-click a marker to delete it, or right-click and choose
  **Delete Warp Marker**. **Clear Warp Markers** in the same menu removes
  them all.

To put a marker on every hit and move each onto the grid at once, on one
track or several in phase, use [Quantize Audio](05-arrangement.md#quantize-audio)
with **Warp Markers**.

**Hear changes at once.** While Togeda renders a cleaner version in the
background, it plays a live stretch. In Re-Pitch and Beats this sounds like
Complex for a moment. It switches to the clean version when you stop or
jump.
