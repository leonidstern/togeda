# Export

**Export…** in the toolbar (**Cmd+Shift+E**) gives three choices.

![Export](images/export.png)

- **Stems for Mixing**: one ZIP with a WAV per track, all from bar 1 and the
  same length, mono tracks as mono files, plus the reference mix and
  `Session info.txt` (with your **Notes for the engineer**). **For Mixing** stems are pre-fader and pre-pan at unity
  gain, for an engineer. **As Heard** stems are post-fader and add up to the
  mix. Untick tracks you don't want.
- **Mix for Mastering**: one stereo WAV of the whole song. No limiter, no
  normalising, no dither.
- **DAW Project**: one `.dawproject` file for Bitwig Studio, Cubase, Studio
  One and others: tracks, clips with their audio and warp mode, Session View
  scenes and clips, sends, plug-ins with their settings (Main's too), volume,
  pan and plug-in automation, and markers.

Formats: **24-bit WAV** or **32-bit Float WAV**, at 48 kHz. If a file would
clip in 24-bit, Togeda says which and offers to turn just those down or
switch to 32-bit float.

Plug-ins are not rendered into WAV exports yet, so stems and the mix are dry.
The Export window lists the tracks this affects, and `Session info.txt` names
them too. Use DAW Project to carry your plug-in settings to another DAW.

Anyone who can view a project can export it.
