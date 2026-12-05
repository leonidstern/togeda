# Export

**Deliver exactly what the next person needs.** Stems that line up from the
same start, a mix for mastering, the picture with your mix for the editor,
or an AAF for Pro Tools and the video editor.
Choose 48 or 44.1 kHz and 24-bit, 16-bit with dither or 32-bit float. Print
your plug-ins, or leave them out.

**See every file before you export.** **Export** in the toolbar opens the
Export window. Or press **Cmd+Option+B**, Bounce Mix in Pro Tools
(**Cmd+Shift+E** with Live keys, **Cmd+B** with Logic keys). The settings
are on the left. On the right are the files you'll get, with their names,
mono or stereo, and the plug-ins in each. The window opens with the choices
you made last time in this project: what, range, tail, format and the tracks
you left out.

![Export](images/export.png)

**All from the keyboard.** **Tab** goes through every control in the window
in reading order, the segments, ticks and buttons too, with a ring on the
one you're on. **Space** or **Return** presses it.

**Originals, not quick copies.** When a file in the export still plays from
its [quick copy](02-working-together.md#quick-copies), the window says so.
**Export When Ready** waits for the originals and then exports by itself.
**Export with Quick Copies** exports now and names those files in
`Session info.txt`.

![Export waits for the originals](images/export-quick-copies.png)

### In the Togeda app

**Straight into your project.** In the Togeda app a mix and stems (and on a
Mac a video, **For the Editor** or **To Share**) are made by the app itself, with its own copies of your
plug-ins, and saved in the project's **Bounced Files** folder. Nothing to
download, nothing to save. Stems get a folder of their own with
`Session info.txt` beside them, and a new export never replaces an old one
(it adds " 2"). **Show in Finder** (**Show in File Explorer** on Windows)
opens the folder. The files are the same,
sample for sample, whichever way they're made.

What the window still makes itself, such as an AAF, an M4A
copy or a print through outboard gear, goes into **Bounced Files** too, with
**Show in Finder**, instead of a download. A **To Share** video works with any
picture you linked in the app, wherever the file is.

![An export made in the Togeda app](images/export-in-app.png)

**Export**, at the top left, gives these choices. **Video** shows only when
the project has a picture.

- **Stems**: a folder in **Bounced Files** with a WAV per track, all from the same start and the
  same length, mono tracks as mono files (a track with plug-ins or an
  instrument is stereo), plus the reference mix and
  `Session info.txt` (with the project's
  [Notes](02-working-together.md#notes)). **For Mixing**
  stems are pre-fader and pre-pan at unity gain, for an engineer. **As
  Heard** stems are post-fader and add up to the mix. A muted or inactive
  track, and every track inside a muted or inactive group, gets no stem and
  its plug-ins aren't printed, so the stems hold only what you hear. The
  other stems keep their numbers. Untick tracks you don't
  want, or use **All**, **None** or **Selected Tracks** (the selected track
  and the tracks of the selected clips).
- **Mix**: one stereo WAV, for mastering. Togeda adds no limiter and no
  normalizing (a limiter on Main is printed like any plug-in), and dither
  only for 16-bit.
- **Video**: one `.mov` for the editor, with your picture and the Main mix
  ([Video](#video)).
- **AAF**: one `.aaf` file for Pro Tools, Media Composer, Premiere Pro and
  DaVinci Resolve, with the audio inside it ([AAF](#aaf)).

**Range** (stems and mix): **Whole Project** from bar 1 to the end of the last
clip, the **Loop**, the **Selection** (a range, or from the first selected
clip to the end of the last), or **Bars** you type in. The line under it says
which bars and how long. The file names and `Session info.txt` say which bars.

**Tail** (when plug-ins are printed): reverbs and delays ring out past the
end. **Until Silent** (the default) keeps going until every printed plug-in
has fallen silent, up to 10 seconds; **2 s** adds two seconds; **None** stops
at the end. Every file gets the same tail, so they still line up. On a Loop,
Selection or Bars export the tail rings out over silence: the bars after the
range aren't in the files. With plug-ins left out nothing rings on, so there
is no tail.

**Format**: **24-bit** WAV (no dither, for mixing and mastering),
**16-bit** WAV (with triangular dither, for CD and players that need it) or
**32-bit Float** WAV (keeps anything above 0 dB). If a file would clip in 24-
or 16-bit, Togeda says which and offers to turn just those down or switch to
32-bit float for that export only.

**Rate**: **48 kHz**, the project rate, or **44.1 kHz** for CD and music
services that ask for it. 44.1 kHz is resampled from 48 kHz with a
linear-phase filter, flat to 20 kHz and with no delay, so the files still line
up. Loudness and peaks are measured on the files as saved, and
`Session info.txt` says the rate, the bit depth and whether there is dither.

**Copy**: tick **M4A of the mix** for a small AAC file (256 kbps) for
listening on a phone. A Mix export saves it next to the WAV; stems put it in their folder as `00 Reference Mix.m4a`. Where
the computer can't make AAC files, the box is grayed out and says so.

**Time stamp**: every WAV carries a BWF time stamp at its first sample,
counted from the project's Start Timecode (see [Start timecode and time
stamps](04-picture.md#start-timecode-and-time-stamps)). In Pro Tools,
**Spot to Original Time Stamp** puts the files where they were in the project,
also when you export from bar 9 rather than bar 1.

**Tempo in the file**: when the tempo holds over the whole range, every WAV
also carries it, with its beats and time signature (an ACID chunk, and a note
in iXML). Drop a stem into Ableton Live, Logic or another Togeda project and
it plays at its tempo, no warping by hand. When the tempo changes in the range
the files carry none, and the export says so.

**As long as it takes.** A WAV over 4 GB, such as a long film mix at 96 kHz or
a night of stems, is written as RF64 (BW64), which Pro Tools, Logic, Nuendo,
Reaper and every broadcast tool read. Shorter files stay plain WAV.

**File name**: Togeda names the file from the project, the bars, the tempo
and the format. Type your own name to use that instead.

**Plug-ins** (stems and mix, when the project has any on):

![Plug-ins: Printed or Left Out](images/export-plugins.png)

- **Printed**: the Togeda app runs every plug-in offline, faster than real
  time, and prints them into the files. Each stem has its own track's
  plug-ins, and a return's stem has the return's; only the reference mix and
  a Mix export have Main's. Plug-in latency is compensated, so every file
  still lines up from the same start. Printed needs the Togeda app connected
  with the same plug-ins installed; without it the choice is grayed out and
  the window says so. Togeda keeps each print, so the next export, Commit
  Track or Render with Plug-in reprints only the tracks you changed. A
  track whose audio, plug-ins and settings are the same comes back at
  once, the same to the bit.
- **Left Out**: the files are dry, as if every plug-in were off.

`Session info.txt` says which one you chose, the tail, and lists the
plug-ins. To carry the plug-ins themselves and their settings to Bitwig
Studio, Cubase or Studio One, ask Claude for a DAWproject file (**Ask Agent…**):
tracks, clips, sends, plug-in settings, automation and sections.

**Checked before it starts.** Before an export, Commit Track or Render with
Plug-in begins, Togeda checks what would stop it and tells you in one line:
a plug-in that stopped working or didn't load ("Big Verb stopped working.
Reload it or turn it off."), audio not in the project's folder yet, a folder
it can't write to, or too little room on the disk for the files ("Not enough
room on the disk: it needs about 1.2 GB, 340 MB is free."). If a plug-in
stops answering while it prints, the export ends after 30 seconds and names
it; its card says **Stopped working** with **Reload**. If the disk fills up
while it writes, the export stops at once and says so, and no half-written
file is left in Bounced Files.

The window remembers your choices for each project on this computer, except
the bars, the name and the tracks.

Anyone who can view a project can export it.

## AAF

**Hand off to Pro Tools.** Send your tracks to a post house's Pro Tools, or
back to the editor, as an AAF. Choose **AAF** under **Export** and press **Export**.

![Export as AAF](images/aaf-export.png)

- **What goes in:** every audio track with its clips where they sit (takes as
  their comp), clip gain and gain lines, fades and crossfades, muted clips,
  each track's volume and pan with their automation, and the markers. A
  warped clip goes as it plays here, rendered at the project's tempo.
- **The audio is inside** the `.aaf`, at 48 kHz 24-bit, one mono file per
  channel, as Pro Tools keeps it. A stereo clip comes in as a stereo clip.
  Pro Tools copies the audio into the session's Audio Files when you import
  it (**File > Import > Session Data**).
- **Timecode:** with a picture track, the sequence starts at the picture's
  timecode at the project's start, so it lands on the editor's frames. Without
  one it starts at 00:00:00:00.
- **What stays here:** plug-ins, sends and returns, Output routing and
  Main. Each track goes dry, at its volume and pan. AAF has no track mute,
  so a muted track's clips go muted.
- Some apps can't open AAF files over 2 GB. Togeda says so when a file is
  bigger.

## Video

**Your mix, married to the picture.** Export the picture with your mix in
it. **For** picks who it's for:

- **For the Editor**: a .mov they drop into their timeline, as Pro Tools'
  Bounce with **Same as Source** video.
- **To Share**: a smaller .mp4 that plays anywhere, for a director or client.

![Export Video for the editor, with the loudness of the mix at the end](videos/deliver.mp4)

### For the Editor

**Drops straight into their timeline.**

![Export Video](images/export-video.png)

- **The picture is copied as it is**, frame for frame, not re-encoded: any
  codec your file has (H.264, ProRes, DNxHR) at full quality, with its
  timecode track. So it starts at the same timecode in the editor's timeline.
  It takes about as long as copying the file.
- **The sound is the Main mix** as stereo PCM at 48 kHz, **24-bit** or
  **16-bit** (with dither), from the picture's first frame to its last. The
  video's own sound is left out. Plug-ins are printed or left out as in a Mix
  export.
- **The whole picture**: a copied picture can only be cut on a keyframe. So
  the file is always the whole cut, wherever it starts in the project.
- It needs your original: in the Togeda app for Mac, the file in the
  project's **Picture** folder (**Import Video…**, **Video from Link…** and
  agents put it there). The shared 720p copy isn't enough, and the window
  says so. The .mov is saved in **Bounced Files**, named after the project
  and the picture.
- **Loudness**: hit broadcast specs. Pick a target: **−24** (ATSC A/85, US
  broadcast), **−23** (EBU R128, European broadcast), **−16** (Apple), **−14**
  (YouTube and streaming) or **Off**. After the export, Togeda shows the
  integrated loudness, true peak and loudness range, and how far the mix is
  from the target. If it's louder, **Turn Down 11.6 dB and Export Again** lowers it by exactly
  that much. Togeda never turns it up or limits it.

![A mix 11.6 dB over the −24 LUFS target, turned down and exported again](videos/loudness.mp4)

### To Share

**A small file that plays anywhere.**

![Export Video To Share](images/export-video-share.png)

- **The picture is made on your computer**: H.264 at **1080p** or **720p**,
  never bigger than the picture you have. That's about 8 Mbps at 1080p and 4
  Mbps at 720p, or less when your picture uses less, so the copy is never
  much bigger than the file it comes from. It works from your linked original or the shared 720p copy,
  so collaborators without the original can make it too. A 20-minute cut
  takes several minutes. The bar shows how far along it is, and **Cancel**
  stops it.
- **The sound is the Main mix** as AAC at 256 kbps. The video's own sound is
  left out.
- **Range**: the **Whole Picture**, the **Loop** (when Loop Playback has a
  loop) or the **Selection**, in whole frames of the picture. The window shows the first and last timecode.
- **Burn in timecode**, on by default, draws each frame's timecode in white
  on a dark box, so reviewers can name the exact frame. It looks the way you
  set your picture window's [timecode
  overlay](04-picture.md#timecode-overlay).
- **Loudness** works as for the editor.
- Firefox can't make AAC, so it offers **For the Editor** only. Chrome, Edge
  and Safari make both.
- **In the Mac app**, when the original is in the project folder's
  **Picture** (Import Video…, Video from Link…, Make Playable Copy… and
  agents put it there), the Mac's own video encoder makes it and saves it in
  **Bounced Files**.
- **A cut list** exports **To Share** only, at **Its Own Size**, the whole
  list. The Mac draws its shots and layers and keeps each stretch, so the
  next export after a small change takes seconds.
