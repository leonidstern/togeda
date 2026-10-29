# Working to picture

For music to picture, sound for TV and film, and post. Put the cut you're
scoring or mixing on a picture track at the top of the song. The picture
plays in sync with the sound, the ruler and the toolbar show timecode, and
the picture's cuts show as yellow marks that edits snap to.

The whole team works to the same picture. Spot clips to timecode, move by a
single frame, keep every cut the editor sends, and pull the editor's guide
audio from the video. The video file stays on your computer; a smaller copy
can be shared so collaborators see the picture without hunting for the
file.

![Reel 1 plays: the picture window, the picture track and the timecode move together](videos/picture.mp4)

## Add a video

Click **Add Video…** above the track headers and choose an **.mp4**, **.mov**
or **.m4v** file. Togeda reads its frame rate, size, length and start
timecode (from the file's timecode track; 00:00:00:00 when it has none).

![A picture track with its window](images/picture-track.png)

The video file stays on your computer. Only its name, size, frame rate,
start timecode and cut marks go into the project, so a 4 GB cut costs the
project nothing. To let your collaborators see it too, share a smaller copy
from the track's menu ([Sharing the picture](#sharing-the-picture)). Nothing
uploads unless you choose **Share Copy**.

The picture has to be in a format your browser plays. H.264 plays
everywhere. ProRes plays only in Safari on a Mac; if your browser can't play
the file, ask the editor for an H.264 review export.

## Sharing the picture

Adding a video uploads nothing. To let collaborators see the picture, choose
**Share Picture Copy…** in the track's menu.

![Share the Picture with Collaborators?](images/share-picture.png)

**Share Copy** makes a copy of the picture at up to 720 lines (about 180 MB
for 20 minutes) on your computer and uploads it. Everyone in the project
then sees the picture without finding the file. The copy keeps every frame,
the frame rate and the start timecode, so spotting and sync stay
frame-accurate. Your original stays on your computer.

- **Not Now** uploads nothing. Stop sharing later with **Stop Sharing the
  Picture…** in the track's menu.
- A collaborator without the file sees **Ask Ana to Share** on the picture
  track. You then see who asked, with **Share…** and **Not Now**.
- A collaborator downloads the copy once. The browser keeps it, so the next
  time the project opens the picture is there at once. The track says who
  shared it, such as **720p copy from Ana**.
- **Link Your Original…** swaps the copy for your own file, at full quality.
- Making the copy needs a browser that can read the file's picture. H.264
  works in every current browser; ProRes can't be shared this way yet.

![A collaborator playing the shared copy](images/picture-copy.png)

## Linking your own file

Each person can also link the same file on their own computer:

- The picture track says **Link Video…** until you do. Choose your copy of
  the file. If its name or size differs from the project's video, Togeda asks
  before using it, since frames may not line up.
- In Chrome and Edge, Togeda remembers the file. After a restart it may ask
  you to **Allow** it again with one click.
- Safari and Firefox can't keep a link to a file, so Togeda keeps a copy of
  the video in the browser's own storage, and it is there the next time you
  open the project. The copy takes as much disk space as the video. If there
  isn't room, Togeda says so, and you link the file again next time.

**Unlink on This Computer** forgets your copy (and the copy kept in Safari or
Firefox) without changing the project.
**Remove Picture Track** removes the picture for everyone.

## The picture track

The picture track's header is laid out like a track's: the name with the
cut playing, then a line each for the file, its frame rate and size, where it
starts, and the guide audio. On the right, where a track has its number and
**S** over volume and pan, are four boxes:

![The picture track's header](images/picture-header.png)

- **Show** shows or hides the picture window (**Option+V**).
- **Lock** holds the picture for everyone: **Spot Video**, the frame rate,
  new cuts and removing the track wait until someone presses **Lock** again,
  and so does an **Undo** that would move the picture. Lock the picture once
  it is spotted, so a stray click can't move it.
- **+0 f** is your offset in frames ([Offset for you](#offset-for-you)).
  Drag or scroll it, or click it and type.
- **Sync** stays gray while the picture plays in time. When your computer
  can't keep up it turns red and shows the frames, such as **−2 f** when the
  picture is two frames behind the sound (**+** when it runs ahead).

Under the header:

- **Filmstrip**: frames from the video along the timeline. Click the row to
  move the playhead there.
- **Cut marks**: yellow lines where the picture cuts. Togeda finds them once,
  on the computer of the first editor who links the file, and shares them.
  With Snap on, clips you drag snap to a cut when they come within a few
  pixels of it. While you drag a clip, the picture window shows the frame
  at the clip's dragged edge, so you can line a sound up with what you see;
  it goes back to the playhead's frame when you let go.
- **Sync** in the picture window's title bar reads **In Sync**, **Out of
  Sync by N Frames**, or **Before the Picture** / **After the Picture** when
  the playhead is outside the video. There the picture window and the
  pop-out go black, with one line in the middle, such as **After the picture ·
  it ends at 01:00:24:12**.

## Cuts of the picture

Editors send new cuts: v12, then v13. Click the cut next to **Picture**
(**v12**) and choose **Add New Cut…** to link the new file. It plays for
everyone from then on. The previous cut stays in the list with its own cut
marks and shared copy, so you can go back to it to compare. The list names
each cut from its file name (**v13** from Ep3_v13.mp4), or **Cut 1**, **Cut
2** when the name has no version.

![Reel 1 v4 from the editor: Add New Cut…, and v3 stays in the list](videos/cut.mp4)

Your audio stays where it is when you switch cuts. Togeda remembers which
file you linked for each cut, so in Chrome and Edge switching back needs no
linking.

## Guide audio

**+ Guide Audio** under the picture's name puts the video's own sound (the
editor's temp mix or production sound) on a new track at the top of the
song, starting on the picture's first frame. It is an ordinary track: mute
it, lower it or delete it when you no longer need it. **Spot Video…** moves
it with the picture, and it stays on the picture when the tempo changes,
also after you switch to a new cut.

The sound comes from your linked file, so link your original first if you
play a shared copy (copies have no sound). AAC, Opus and the uncompressed
sound in an editor's .mov (16, 24 and 32-bit, and float) all work, however
long the film.

## The editor's tracks (AAF)

Ask the editor for an AAF of the sequence with the audio embedded, and drop
the `.aaf` onto the timeline or choose it with **Import…**. Premiere Pro
(**Embed Audio**), Media Composer (**Embed Media**), DaVinci Resolve and Pro
Tools all write one. Each of the editor's audio tracks comes in as a track
of its own, with its clips where the editor cut them.

![The editor's AAF comes in: dialog, music and effects under the picture](videos/aaf.mp4)

- **Lined up by timecode.** With a picture track, the sequence lands on the
  picture's frames: a sequence starting at 01:00:01:00 starts on the picture's
  01:00:01:00, wherever the picture starts in the song. Without one, it plays
  from the song's start; add the video afterwards with its first frame at the
  sequence's start timecode.
- **Spotted.** The clips keep their time when the tempo changes, as the
  picture does (see [Spot](#spot)).
- **What comes across:** clip gain and gain keyframes, fades, crossfades
  (with the audio under them), muted clips, track levels and markers. A
  stereo clip the editor keeps as two mono files comes in as one stereo clip.
- **What doesn't:** clip and track pan, track volume automation and the
  editor's audio effects. The report after the import lists what was left
  out.
- **Linked audio.** An AAF that only points to its audio files brings in no
  clips yet; the report says which. Ask for it again with the audio
  embedded.

One **Cmd+Z** removes the whole import.

To send your tracks back to the editor, or on to the mix stage's Pro Tools,
use **Export > AAF** (see [AAF](09-export.md#aaf)).

## Timecode

- The middle of the toolbar shows the playhead's timecode in yellow, and
  its right side the frame rate. Pick another rate there if the file's rate
  is wrong; it changes for everyone. The rates are 23.976, 24, 25, 29.97, 29.97 Drop, 30, 50, 59.94,
  59.94 Drop and 60 fps. Drop-frame rates count with semicolons.
- The bottom row of the ruler shows timecode under the bar numbers.
- **Go to Position…** (**Option+G**) moves the playhead to the timecode you
  type.
- **Shift+,** and **Shift+.** (the **<** and **>** keys, next to the
  **,** and **.** that step by a bar) move the playhead one frame. With clips
  selected they move the clips one frame instead.
- The **Frame** grid in the Snap pop-up snaps to frames.

## Spot

Spot puts a clip on an exact frame, as in Pro Tools.

1. Select a clip and press **Option+P** (or **Spot Clip…**).
2. Type the **Start** timecode, or press **Use Playhead**.
3. Optionally set a **Sync point**: how far into the clip the moment is that
   should land on the start, such as a door's impact rather than the clip's
   first sample. Put the playhead on that moment in the clip and press the
   sync point's **Use Playhead** to set it to the sample, or type frames with
   hundredths (**00:00:00:12.40**) or milliseconds (**520 ms**).

![The door slam spotted to 01:00:02:12](videos/spot.mp4)

A spotted clip stays on its frame when the tempo changes, as the picture
does, even on a track that follows the bars. So you can try another tempo
for the score without moving the effects you spotted.

In a project with a picture, audio tracks are **Time** tracks and sections
are locked to their time unless you choose otherwise, so a tempo change
moves nothing off the picture, and cue points you put on hits stay on them.
Set a music track to **Bars** (right-click its header, **Timebase**) to keep
it on the grid; see [Timebase](05-arrangement.md#timebase-bars-or-time).

**Spot Video…** in the track's menu moves the picture instead: type where
its first frame plays, as a bar (**9.1.1**) or a time (**0:16**).

## Start timecode and time stamps

The song's **Start Timecode** is the timecode at bar 1, as Pro Tools'
Session Start. With a picture, the picture sets it (Spot Video moves it).
Without one, set it in **Project Settings…** (right-click the open project
in **Projects** on the left), with its frame rate; it is 00:00:00:00 until
you do. It is the same for everyone in the project.

![Project Settings](images/project-settings.png)

Time stamps count from it:

- WAVs with a time stamp land at their time when you add them
  ([Files with a time stamp](01-getting-started.md#files-with-a-time-stamp)).
- **Spot to Original Time Stamp** in a clip's right-click menu puts the
  selected clips back at the time their files were stamped with, as in Pro
  Tools. Clips whose files have no time stamp stay where they are.
- Every WAV Togeda makes carries a time stamp at its first sample: exports
  ([Export](09-export.md)), Commit Track, Render with Plug-in, Consolidate
  and **Save to Computer…**. In Pro Tools, **Spot to Original Time Stamp**
  (or dragging them in with **Spot** mode) puts them in the same place.

![The boom and lav WAVs from the shoot land at their time stamps under the picture](videos/stamps.mp4)

## The picture window

Click **Show** on the picture track (or press **Option+V**) to show or
hide the picture. In its title bar:

- **Dock** puts the picture in the Detail View at the bottom, next to the
  clip or track. **Float** takes it out again.
- **Pop Out** opens the picture in its own browser window, to put it on a
  second screen. It shows the timecode too.
- Drag the title bar to move the window, and its bottom-right corner to
  resize it.

## Offset for you

Some screens and TVs show the picture slightly late. The **+0 f** box on the
picture track, **Set Offset…** in the picture window, or **Offset for You…**
in the track's menu moves the picture by a number of frames on your computer
only: positive shows it later, negative earlier. Only the picture you see
moves: the filmstrip, cut marks, timecode and your edits stay on the same
frames as everyone else's.

## The track's menu

Click the file name on the picture track, or right-click the row.

![The picture track's menu](images/picture-menu.png)

**Replace with New Cut…** does the same as **Add New Cut…** in the cut list
([Cuts of the picture](#cuts-of-the-picture)). **Lock Picture** and **Add
Guide Audio from Video** are here too.

To send the picture and the mix to a director or client, see [Sending for
review](02-working-together.md#sending-for-review). To give the editor the
picture with your mix in it, choose **Export… › Video** ([Export
Video](09-export.md#video)).
