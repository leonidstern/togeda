# Export

**Export…** in the toolbar (**Cmd+Shift+E**) gives three choices.

![Export](images/export.png)

- **Stems**: one ZIP with a WAV per track, all from the same start and the
  same length, mono tracks as mono files, plus the reference mix and
  `Session info.txt` (with your **Notes for the engineer**). **For Mixing** stems are pre-fader and pre-pan at unity
  gain, for an engineer. **As Heard** stems are post-fader and add up to the
  mix. Untick tracks you don't want.
- **Mix**: one stereo WAV, for mastering, of the whole song or the part you
  choose under **Range**. Togeda adds no limiter, no normalizing and no
  dither (a limiter on Main is printed like any plug-in).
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

**Plug-ins** (stems and mix, when the project has any on):

![Plug-ins: Printed or Left Out](images/export-plugins.png)

- **Printed**: Togeda Bridge runs every plug-in offline, faster than real
  time, and the files have them in. Each stem has its own track's plug-ins,
  and a return's stem has the return's; only the reference mix and a Mix
  export have Main's. Plug-in latency is taken out, so every file
  still lines up from the same start. Printed needs Togeda Bridge connected
  with the same plug-ins installed; without it the choice is greyed out and
  the window says so.
- **Left Out**: the files are dry, as if every plug-in were off.

`Session info.txt` says which one you chose and lists the plug-ins. To carry
the plug-ins themselves and their settings to another DAW, use DAWproject.

Anyone who can view a project can export it.
