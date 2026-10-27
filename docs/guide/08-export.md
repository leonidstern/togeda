# Export

**Export…** in the toolbar (**Cmd+Shift+E**) gives three choices.

![Export](images/export.png)

- **Stems**: one ZIP with a WAV per track, all from the same start and the
  same length, mono tracks as mono files, plus the reference mix and
  `Session info.txt` (with your **Notes for the engineer**). **For Mixing** stems are pre-fader and pre-pan at unity
  gain, for an engineer. **As Heard** stems are post-fader and add up to the
  mix. Untick tracks you don't want.
- **Mix**: one stereo WAV, for mastering, of the whole song or the part you
  choose under **Range**. No limiter, no
  normalizing, no dither.
- **DAWproject**: one `.dawproject` file for Bitwig Studio, Cubase, Studio
  One and others: tracks, clips with their audio and warp mode, Session View
  scenes and clips, sends, plug-ins with their settings (Main's too), volume,
  pan and plug-in automation, and sections (as markers).

**Range** (stems and mix): **Whole Song** from bar 1, the **Loop**, or the
**Selection** (from the first selected clip to the end of the last). The file
names and `Session info.txt` say which bars.

Formats: **24-bit WAV** or **32-bit Float WAV**, at 48 kHz. If a file would
clip in 24-bit, Togeda says which and offers to turn just those down or
switch to 32-bit float.

Plug-ins are not rendered into WAV exports yet, so stems and the mix are dry.
The Export window lists the tracks this affects, and `Session info.txt` names
them too. Use DAWproject to carry your plug-in settings to another DAW.

Anyone who can view a project can export it.
