# Warping

Warping makes audio follow the project's tempo, so a loop at 90 BPM plays in
time in a 120 BPM song, and changes speed when you change the tempo.

## Loops and songs

- **Loops** up to 30 seconds come in warped. Togeda guesses their tempo from
  the file name, the file's own tempo tag or the loop's length.
- **Longer files** (whole songs, stems) come in unwarped. Select the clip and
  choose **Auto-Warp** in Clip View (or right-click its waveform): Togeda
  finds the tempo and the bars, puts a warp marker on every bar and lines the
  first downbeat up with a bar line. One **Cmd+Z** undoes it.

## Clip View

![Warp settings in Clip View](images/warping.png)

- **Warp** turns warping on or off for the clip.
- The pop-up next to Warp picks the mode: **Complex** keeps the pitch (best for full mixes and vocals),
  **Re-Pitch** changes pitch with speed like a record, **Beats** cuts the
  audio at each hit (best for drums).
- **Seg. BPM** is the tempo of the clip's audio. **×2** and **÷2** fix a guess
  that is twice or half the real tempo.
- **Transpose** shifts pitch in semitones; **Formants** keeps voices natural
  when transposed.

## Warp markers

Warp markers pin a moment in the audio to a beat. Double-click the waveform in
Clip View to add one (it snaps to a nearby hit, shown as a grey tick), drag it
to move the audio there, and double-click it to delete it. **Remove all**
clears them.

You hear changes at once. In Complex mode Togeda plays a live stretch while it
makes a cleaner version in the background, then switches to it.
