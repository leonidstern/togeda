# Working to picture

**Score and mix to picture.** Put the cut on a picture track at the top of
the project. The picture plays in sync with the sound, the ruler and toolbar
show timecode, and the editor's cuts show as yellow marks your edits snap
to.

The whole team works to the same picture. Spot clips to timecode, move by a
single frame, keep every cut the editor sends, and pull guide audio from the
video. The video file stays on your computer. Share a smaller copy, and
collaborators see the picture too.

![Reel 1 plays: the picture window, the picture track and the timecode move together](videos/picture.mp4)

## Add a video

**Drop in the cut and start.** Click **+ Video** above the track headers and choose an **.mp4**, **.mov**,
**.m4v**, **.webm** or **.mkv** file. Togeda reads its frame rate, size, length and start
timecode from the file's timecode track. With none, it starts at 00:00:00:00.
You can also use an animation or a web page as the picture: see [Animation and code as the
picture](#animation-and-code-as-the-picture).

![A picture track with its window](images/picture-track.png)

The video file stays on your computer. Only its name, size, frame rate,
start timecode and cut marks go into the project, so a 4 GB cut costs the
project nothing. To let your collaborators see it too, share a smaller copy
from the track's menu. See [Sharing the picture](#sharing-the-picture).
Nothing uploads unless you choose **Share Copy**.

The picture has to be in a format your browser plays. H.264 plays
everywhere, and VP9 and AV1 in .webm and .mkv files too. ProRes plays only in Safari on a Mac. When
a file won't play, Togeda names its codec and says what to do. In the Togeda app for Mac, choose
**Make Playable Copy…**: Togeda makes an H.264 copy with the same frames and timecode in the
project's **Picture** folder and uses it. Elsewhere, ask the editor for an H.264 review export.

### Video from a link

**No download folder in between.** To use a cut the editor posted online, choose **File** ›
**Import** › **Video from Link…** (or **New Cut from Link…** in the track's menu) and paste the
address of the video file. Togeda downloads it once, and everyone in the project can download it
from the same link: Togeda asks each of them first, naming who added it and the site. In the Togeda
app the link is in **File** › **Import** and **File** › **Picture**.

- The Togeda app for Mac downloads from any https link into the project's **Picture** folder.
- A browser downloads only from sites that let other sites read their files. When a site
  doesn't, Togeda says so: download the file and choose **+ Video**.
- The link has to be the file itself (it ends in .mp4, .mov or .m4v in the Togeda app, and
  .webm or .mkv too in a browser). YouTube and Vimeo
  play videos but don't hand out the file, so Togeda says so instead. A Dropbox share link works.

## Sharing the picture

**Everyone sees the same picture.** Adding a video uploads nothing. To let collaborators see the picture, choose
**Share Picture Copy…** in the track's menu (in the Togeda app, **File** › **Picture**). The project
has to be online first: **Share** › **Put Online and Share**.

![Share the Picture with Collaborators?](images/share-picture.png)

**Share Copy** makes a copy of the picture at up to 720 lines on your
computer and uploads it. That's about 180 MB for 20 minutes. Everyone in the
project then sees the picture without hunting for the file. The copy keeps every frame,
the frame rate and the start timecode, so spotting and sync stay
frame-accurate. Your original stays on your computer. In the Togeda app on
a Mac, the app makes the copy with the Mac's own video encoder, so it's
quick and works for any picture the Mac plays.

- **Not Now** uploads nothing. Stop sharing later with **Stop Sharing the
  Picture…** in the track's menu.
- A collaborator downloads the copy once. The browser keeps it, so the next
  time the project opens the picture is there at once. The track says who
  shared it, such as **720p copy from Ana**.
- **Link Your Original…** swaps the copy for your own file, at full quality.
- Making the copy needs a browser that can read the file's picture. H.264
  works in every current browser. ProRes can't be shared this way yet.

![A collaborator playing the shared copy](images/picture-copy.png)

## Linking your own file

**Full quality, from your own drive.** Each person can also link the same file on their own computer:

- A video an agent attached to a project on your Mac is linked already: the
  agent puts it in the project's folder, in **Picture**, and Togeda plays it
  from there.
- In the Togeda app on a Mac, the video you pick with **Link Video…** or **Add
  Video…** stays where it is. The app remembers it, so it can make **To Share**
  and read the picture without a copy in the project's folder.
- The picture track says **Link Video…** until you do. Choose your copy of
  the file. If its name or size differs from the project's video, Togeda asks
  before using it, since frames may not line up.
- In Chrome and Edge, Togeda remembers the file. After a restart it may ask
  you to **Allow** it again with one click.
- Safari and Firefox can't keep a link to a file, so Togeda keeps a copy of
  the video in the browser's own storage, and it is there the next time you
  open the project. The copy takes as much disk space as the video. If there
  isn't room, Togeda says so, and you link the file again next time.

**Unlink on This Computer** forgets your copy, and the copy kept in Safari or
Firefox, without changing the project.
**Delete Picture Track** deletes the picture for everyone.

## The picture track

**Your picture, right in the timeline.** The picture track's header sits on
the same grid as every track's, at a track's height. The top line is
**Picture** with the cut playing (click it to pick another cut) and the chat
button. Under it the file, like a track's Output: click it for the track's
menu. The third line says the frame rate, the size and where the picture
starts, or what needs you (a late play, a 2-pop off). On the right are four
boxes, where a track has its number, S, volume and pan:

![The picture track's header](images/picture-header.png)

- **Show** shows or hides the picture window (**Option+V**).
- **Lock** holds the picture for everyone. **Spot Video**, the frame rate,
  new cuts, removing the track and an **Undo** that would move the picture
  all wait until someone presses **Lock** again. Lock the picture once it's
  spotted, so a stray click can't move it.
- **+0 f** is your offset in frames. Drag it, or double-click it and
  type. See [Offset for you](#offset-for-you).
- **Sync** stays gray while the picture plays in time. When your computer
  can't keep up, it turns red and shows the frames, such as **−2 f** when
  the picture is two frames behind the sound, or **+** when it runs ahead.

**Know when sync slips.** If the picture dropped frames or fell out of sync
during a play, the header's third line turns orange until the next play, as
Pro Tools' dropped frames counter does: **4 frames dropped at
01:00:12:04**. The picture window says it in full on the picture, at the
edge away from the timecode, so the picture never moves. Click either to go
where it started. Closing other tabs and apps, a smaller picture window,
or a shared copy instead of a 4K original usually helps.

**Click the header to see it all.** A click on the picture track's header
picks it, as a click picks a track: the header lights up, and the Track View
at the bottom shows the picture's cards, the way it shows a track's plug-ins:

- **Picture**: the picture itself when it's docked there, else **Show Here**.
- **Timing**: **Frame Rate**, **Start Timecode**, your offset, **Sync** and
  the 2-pop check.
- **Cut**: the cut playing, its cut marks with their timecodes (click one to
  go there), **Add New Cut…** and **Conform…**.
- **Display**: **Timecode Burn-in**, **Keep on Top**, **Lock Picture**, and
  **Float** or **Dock Here**.
- **Share**: **Share Picture Copy…**, **Spot Video…** and the guide audio.

Clicking a track's header picks that track again.

Under the header:

- **Filmstrip**: frames from the video along the timeline, edge to edge,
  over the bar lines. Click the row to move the playhead there.
- **Cut marks**: short yellow ticks at the top and bottom of the picture track where the picture cuts. Togeda finds them once,
  on the computer of the first editor who links the file, and shares them.
  With Snap on, clips you drag snap to a cut when they come within a few
  pixels of it. While you drag a clip, the picture window shows the frame
  at the clip's dragged edge, so you can line a sound up with what you see.
  It goes back to the playhead's frame when you let go.
  **Option+Shift+.** and **Option+Shift+,** move the playhead to the next
  or previous cut mark, and to the picture's first and last frames, as Tab
  does on a video track in Pro Tools. **Sections from Cut Marks** in **File** ›
  **Picture** adds a section at each cut, named **Shot 1**, **Shot 2**…
  With time selected, only the cuts in it. One **Cmd+Z** takes them out.
- **Sync** in the picture window's title bar reads **In Sync**, **Out of
  Sync by N Frames**, or **Before the Picture** / **After the Picture** when
  the playhead is outside the video. There the picture window and the
  pop-out go black, with one line in the middle, such as **After the picture ·
  it ends at 01:00:24:12**. **Out of Sync** means frames are drawn late while
  your Mac is busy; the picture's place doesn't move, and it catches up by
  itself.

## Cuts of the picture

**Keep up with every recut.** Editors send new cuts: v12, then v13. Click the cut next to **Picture**
(**v12**) and choose **Add New Cut…** to link the new file. It plays for
everyone from then on. The previous cut stays in the list with its own cut
marks and shared copy, so you can go back to it to compare. The list names
each cut from its file name (**v13** from Ep3_v13.mp4), or **Cut 1**, **Cut
2** when the name has no version.

![Reel 1 v4 from the editor: Add New Cut…, Conform, and v3 stays in the list](videos/cut.mp4)

Your audio stays where it is when you switch cuts. Togeda remembers which
file you linked for each cut, so in Chrome and Edge switching back needs no
linking.

### Conform to a new cut

**Your sound follows the picture, in one step.** When the editor recuts, the sound has to follow the picture. After **Add New
Cut…**, Togeda compares the new cut with the one before, frame by frame, and
lists what changed: where the picture comes earlier or later, new picture,
shots that moved and picture taken out. It works even when the new cut is
regraded, recompressed or has a new burn-in. No EDL needed.

![Conform to v2: what changed from v1](images/picture-conform.png)

**Conform** moves every clip, automation point, section and comment with the
picture it was on, for every track:

- Picture taken out takes its sound with it.
- New picture gets silence on every track, ready for new sound.
- A shot that moved takes its sound along.

One **Cmd+Z** puts everything back. **Not Now** leaves the session as it is.
**Compare with Earlier Cut and Conform…** in the track's menu opens the list
again later. When nothing changed, Togeda just says so.

Togeda needs both cuts' frames on your computer. The cut before was read when
its cut marks were found, and the new one is read when you link it. Comparing a long film
takes about as long as finding its cut marks.

## Guide audio

**Hear the editor's temp mix.** **Add Guide Audio** in the picture track's
menu (or **Add** on the Track View's Share card) puts the video's own sound, the temp mix or production sound, on a new track
at the top of the project. It starts on the picture's first frame. It's an
ordinary track: mute it, lower it or delete it when you're done with it. **Spot Video…** moves
it with the picture, and it stays on the picture when the tempo changes,
also after you switch to a new cut.

The sound comes from your linked file. Shared copies have no sound, so link
your original first. AAC, Opus and the uncompressed
sound in an editor's .mov (16, 24 and 32-bit, and float) all work, however
long the film.

**Any file your Mac plays.** In the Togeda app on a Mac, the app reads the
picture itself with the Mac's own decoders: cut marks, the frames Add New Cut
compares, and the guide audio. So an editor's ProRes .mov, HEVC and any sound
the Mac plays work too, and a long film is read in a fraction of the time. The
guide audio goes straight into the project's **Audio Files**.

## The editor's tracks (AAF)

**Start from the editor's timeline.** Ask the editor for an AAF of the sequence with the audio embedded, and drop
the `.aaf` onto the timeline or choose it with **Import…**. Premiere Pro
(**Embed Audio**), Media Composer (**Embed Media**), DaVinci Resolve and Pro
Tools all write one. Each of the editor's audio tracks comes in as a track
of its own, with its clips where the editor cut them.

![The editor's AAF comes in: dialog, music and effects under the picture](videos/aaf.mp4)

- **Lined up by timecode.** With a picture track, the sequence lands on the
  picture's frames: a sequence starting at 01:00:01:00 starts on the picture's
  01:00:01:00, wherever the picture starts in the project. Without one, it
  plays from the project's start. Add the video afterwards with its first
  frame at the sequence's start timecode.
- **Spotted.** The clips keep their time when the tempo changes, as the
  picture does (see [Spot](#spot)).
- **What comes across:** clip gain and gain keyframes, fades, crossfades
  (with the audio under them), muted clips, track levels and markers. A
  stereo clip the editor keeps as two mono files comes in as one stereo clip.
- **What doesn't:** clip and track pan, track volume automation and the
  editor's audio effects. The report after the import lists what was left
  out.
- **Linked audio.** In the Togeda app, an AAF that only points to its audio
  files brings them in from where it says they are on your Mac (the editor's
  media drive, say), or from the project's Audio Files by name. The report
  lists any it couldn't find: put them there and import again.

One **Cmd+Z** removes the whole import.

To send your tracks back to the editor, or on to the mix stage's Pro Tools,
use **Export > AAF** (see [AAF](09-export.md#aaf)).

## Timecode

**Frame-accurate, at every rate.**

- The middle of the toolbar shows the playhead's timecode in yellow. The
  frame rate is the rate line of the picture track's header: click it and
  pick another rate if the file's rate is wrong (or **Frame Rate** in the
  track's menu). It changes for everyone. The rates are 23.976, 24, 25, 29.97, 29.97 Drop, 30, 50, 59.94,
  59.94 Drop and 60 fps. Drop-frame rates count with semicolons.
- The ruler marks each whole minute of the picture's timecode with a thin
  tick; the toolbar reads the timecode itself.
- **Go to Position…** (**Option+G**) moves the playhead to the timecode you
  type.
- **Set Picture Timecode…**, in **File** › **Picture**, fixes a video with
  no timecode track (it reads 00:00:00:00) or the wrong one, as Pro Tools'
  **Current Timecode Position** does. Put the playhead on a frame, read its
  timecode off the burn-in and type it. Every frame is labeled from it.
  Nothing moves, and the ruler, the toolbar and exports follow.
- **Shift+,** and **Shift+.** (the **<** and **>** keys, next to the
  **,** and **.** that step by a bar) move the playhead one frame. With clips
  selected they move the clips one frame instead.
- The **Frame** grid in the Snap pop-up snaps to frames.

## Spot

**Land every hit on the frame.** Spot puts a clip on an exact frame, as in
Pro Tools.

1. Select a clip and press **Option+P** (or **Spot Clip…**).
2. Type the **Start** timecode, or press **Use Playhead**.
3. Optionally set a **Sync point**: the moment in the clip that should land
   on the start, such as a door's impact rather than the clip's first
   sample. Put the playhead on that moment and press the sync point's **Use
   Playhead** to set it to the sample. Or type frames with hundredths
   (**00:00:00:12.40**) or milliseconds (**520 ms**).

![The door slam spotted to 01:00:02:12](videos/spot.mp4)

A spotted clip stays on its frame when the tempo changes, as the picture
does, even on a track that follows the bars. So you can try another tempo
for the score without moving the effects you spotted.

In a project with a picture, audio tracks are **Time** tracks and sections
are locked to their time, unless you choose otherwise. A tempo change moves
nothing off the picture, and cue points on hits stay on them. To keep a
music track on the grid, set it to **Bars**: right-click its header and
choose **Timebase**. See [Timebase](05-arrangement.md#timebase-bars-or-time).

**Spot Video…** in the track's menu moves the picture instead: type where
its first frame plays, as a bar (**9.1.1**) or a time (**0:16**).

## Head and tail pops

**Sync checks, ready for the dub stage.** **Add Head and Tail Pops…** in
**File** › **Picture** adds the 2-pop and the tail pop: one frame of 1 kHz
tone at −20 dBFS, two seconds before the first frame of action (FFOA) and
two seconds after the last (LFOA).

- They go on a track of their own, **Pops**, spotted so a tempo change
  can't move them, with sections at **FFOA** and **LFOA**.
- Togeda suggests the hour after the leader (01:00:00:00) and the picture's
  last frame. Type others if the reel starts or ends elsewhere.
- They play in every export, so the next room can check sync.

Then Togeda checks the 2-pop against the picture. The leader's 2 flash is
one white frame. The line under the picture's name says **2-pop in sync with the
picture's flash**, or how far off it is, such as **2-pop 2 frames late: the
flash is at 00:59:58:00**. Click the line, or choose **Check 2-Pop Sync**, to
check again after a change.

## Start timecode and time stamps

**Everything lands where it was recorded.** The project's **Start
Timecode** is the timecode at bar 1, as Pro Tools' Session Start. With a
picture, the picture sets it, and Spot Video moves it; the picture track's
header shows it on its third line, and **Start Timecode…** in the track's
menu changes it. Without one, set it and its frame rate with
**File** › **Set Start Timecode…**. Until then it's 00:00:00:00. It's the
same for everyone in the project.

Time stamps count from it:

- WAVs with a time stamp land at their time when you add them. See [Files
  with a time stamp](01-getting-started.md#files-with-a-time-stamp).
- **Spot to Original Time Stamp**, in the **Clip** menu, puts the selected
  clips back at their files' time stamps, as in Pro Tools. Clips whose files have no time stamp stay where they are.
- Every WAV Togeda makes carries a time stamp at its first sample:
  [exports](09-export.md), Commit Track, Render with Plug-in, Consolidate
  and **Save to Computer…**. In Pro Tools, **Spot to Original Time Stamp**,
  or dragging them in with **Spot** mode, puts them in the same place.

![The boom and lav WAVs from the shoot land at their time stamps under the picture](videos/stamps.mp4)

## The picture window

**Watch it your way: floating, docked or full screen.** Click **Show** on
the picture track, or press **Option+V**, to show or hide the picture. In its
title bar:

- **Dock** puts the picture in the Detail View at the bottom, next to the
  clip or track, or first in the picture's own Track View. **Float** takes
  it out again.
- **Window** opens the picture's menu (also on a right-click on the
  picture):
  - **Quarter Size**, **Half Size**, **Actual Size** and **Double Size** of
    the video's own pixels.
  - **Enter Full Screen** fills this screen. **Esc** goes back.
  - **Add Comment Here…** on a right-click starts a comment on that spot of the frame, and
    **Ask Agent Here…** asks an agent about it. **Pin a Spot** is the same as **Pin**.
  - **Timecode Overlay** turns the timecode over the picture on or off, and
    **Overlay Style** sets how it looks (below).
  - **Keep Picture on Top** keeps the window over other apps' windows too.
  - **Set Offset…** sets your offset (below).
  - **Dock in Detail View** or **Float Picture Window**, and **Hide Picture
    Window**.
- **Pin** comments on a spot of the frame (below).
- Drag the title bar to move the window. Drag any edge or corner to size it: the picture keeps its
  shape and the opposite edge stays put. It stays under the toolbar and left of the Comments or
  History panel, so it never covers the comment you're writing. Double-click the title bar to fill
  the screen with it, and again to go back.

![The picture window's menu, with the timecode at the top and the bar position under it](images/picture-overlay.png)

### Pins on the picture

**Point at the problem, not just the time.** Click **Pin** in the picture window's title bar, then
click a spot on the picture or drag a box over it: a logo cut off, a face, a boom in shot. Write
your comment as usual. It goes on that frame and that spot.

![A pin on the picture, and its comment with the frame](images/picture-pin.png)

- The pin shows on its frame. While its comment is open it stays, faded, on the rest of the shot,
  and goes at the next cut. While the project plays it's just its number.
- Click a pin, or its marker in the ruler, to open its comment: the playhead goes to the pinned frame
  (while playing it stays). Drag your own pin or its edges to move or size it.
- The comment card shows the frame with the pin on it, and the ruler pin has a small box.
- Reviewers pin too, on the review page: **Pin** above the picture, then a click or a drag over a box. Agents read the spot with `togeda comments`, and
  `togeda comments --frames` saves each pinned frame with its box drawn on it.
- **Export Comments** adds the box to the .csv (**Picture X**, **Y**, **Width**, **Height**, in parts of
  the picture).
- **Esc** cancels a pin you haven't placed yet.

### Timecode overlay

**Timecode on the picture, the way you like it.** The overlay is yours to
set, only for you: on or off, at the top or the bottom, small, medium or
large (it grows with the window), on no box or a light, dark or black box,
and with the bar position under it if you like. It reads the project's
picture timecode, the same as the toolbar (01:00:00:00 at the picture's first
frame), not the file's own count. The pop-out window uses the same, and so does **Burn in timecode**
when you export a video to share.

## Animation and code as the picture

**Score the motion graphics while they're made.** An animated **.svg** or an **.html** page can be
the picture: title sequences, lyric videos, UI animations, generative visuals. Choose it with
**+ Video** (or **Import Video…** in the Togeda app) like a video file. In the Togeda app it plays
in a web page of its own, out of sight, that Togeda sets to each frame.

![An animated SVG as the picture](images/picture-code.png)

- Togeda holds the clock. Every animation on the page (SVG animation, CSS animations and
  transitions, Web Animations) is paused and set to the playhead's frame, so it plays in
  sync, scrubs and loops like a video.
- A page that draws for itself (canvas, WebGL) reads `togeda.time` or calls `togeda.onFrame(t =>
  …)`.
- The page says its length, size, frame rate and cuts with `<meta name="togeda:duration"
  content="12">`, `togeda:size` (1920x1080), `togeda:fps` and `togeda:cuts` (seconds), or
  `data-duration`, `data-cuts` and the like on the `<svg>` or `<html>` element. A script can set
  `togeda.cuts` and `togeda.duration`. Cuts become cut marks.
- The animation is in the project, so everyone sees it without sharing a copy. It can be up to 2 MB
  of text, with pictures and fonts inside it as data: URLs.
- Save the file and the picture updates on the same frame (Chrome and Edge). An edit that reaches the
  project (an agent's, a collaborator's) shows on the same frame everywhere. An
  agent updates it with `togeda picture title.svg --attach`. **Update from File…** in the track's
  menu reads it again.
- It plays in a sealed frame: it can't reach Togeda, your account or the internet.
- Pop-out windows and the filmstrip show videos only.

### A cut list as the picture

**Edit picture as fast as you edit code.** A **.cut** file is the picture as a list: shots from the
videos in the project's Picture folder, and titles, shapes, logos and effects over them. Togeda plays
it live from the files, so a change shows on the same frame, with no render. In the Togeda app on a
Mac the picture window draws it with the Mac's own player and graphics. It's made for agents:
Claude cuts the picture while it scores it, and you watch it play.

- **Shots:** a file's in and out, crossfades, fit or fill, a slow zoom, speed. A small copy of each
  video (in Picture/Proxies) keeps play and scrubbing light.
- **Layers:** text that comes in by letter, word or line; boxes; shapes that draw on; PNG and JPEG
  logos; blur, glow, color grade, LUTs and vignette; blend modes, masks and track mattes; keys with
  easing on place, size, rotation, opacity and draw-on.
- **Motion from the music:** a layer can follow the mix's loudness or its low, mid or high band,
  and keys can sit on bars and beats.
- **Export** renders once on the Mac and keeps each stretch, so the next export renders only what
  changed. A LUT shows in exports and stills.

- **Cut to the music:** cuts, titles and keys snap to bars, beats or the score plan's cues, and a
  shot can fill exactly the bars you give it.
- **Point at it:** pin a spot of the frame ("smaller", "later") and Claude knows which title, shape
  or shot is there.
- **Raw footage:** Claude finds the shots in long videos (where each starts, a still, how bright and
  how much moves) and picks from them.

To export one: **Export › Video**, **To Share**, in the Togeda app on a Mac. Each stretch it draws is
kept in Picture/Render Cache, so exporting again after a small change takes seconds.

To make one: ask Claude, or run `togeda video <project> add film.mov` and the commands in
`togeda help video`.

## Offset for you

**Match your screen.** Some screens and TVs show the picture slightly late.
Move the picture by a number of frames, on your computer only, with the
**+0 f** box on the picture track, **Set Offset…** in the picture window's
**Window** menu, **Offset** in the picture's Track View, or
**Offset for You…** in **File** › **Picture**. Positive shows it later,
negative earlier. Only the picture you see moves. The filmstrip, cut marks,
timecode and your edits stay on the same frames as everyone else's.

## The track's menu

**Every picture tool in reach.** Click the file name on the picture track, or right-click the row.

![The picture track's menu](images/picture-menu.png)

It holds what you use while you work: **Show** or **Hide Picture Window**,
**Float** or **Dock**, **Go to Next** and **Previous Cut Mark**, **Picture
Cut** (the cuts, with **Add New Cut…**; see [Cuts of the
picture](#cuts-of-the-picture)), **Compare with Earlier Cut and
Conform…**, **Spot Video…**, **Lock Picture**, **Start Timecode…**, **Add Guide Audio**
(or the guide's name once it's there), **Share Picture Copy…** and
**Delete Picture Track**.

The setup you do once is in **File** › **Picture** in the menu bar: **Set Picture Timecode…**, **Offset for You…**, **Frame
Rate**, **Sections from Cut Marks**, **Add Head and Tail Pops…**, **Check
2-Pop Sync**, **Add Guide Audio from Video**, **Replace with New Cut…** (**Update from File…**
for an animation), **New Cut from Link…**, **Make Playable Copy…** (the Togeda app for Mac) and
**Unlink on This Computer**.

To send the picture and the mix to a director or client, see [Sending for
review](02-working-together.md#sending-for-review). To give the editor the
picture with your mix in it, choose **Export… › Video** ([Export
Video](09-export.md#video)).
