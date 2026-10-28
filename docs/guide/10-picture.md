# Working to picture

Put the cut you're scoring or mixing on a picture track at the top of the
song. The picture plays in sync with the sound, the ruler and the toolbar
show timecode, and the picture's cuts show as yellow marks that edits snap
to.

![A picture track with its window](images/picture-track.png)

## Add a video

Click **Add Video…** above the track headers and choose an **.mp4**, **.mov**
or **.m4v** file. Togeda reads its frame rate, size, length and start
timecode (from the file's timecode track; 00:00:00:00 when it has none).

The video file stays on your computer. Only its name, size, frame rate,
start timecode and cut marks go into the project, so a 4 GB cut costs the
project nothing. Togeda then asks whether to share a smaller copy with your
collaborators ([Sharing the picture](#sharing-the-picture)); nothing uploads
unless you choose **Share Copy**.

The picture has to be a kind your browser plays. H.264 plays everywhere;
ask the editor for an H.264 review export if your browser can't play the
file (ProRes plays only in Safari on a Mac).

## Sharing the picture

![Share the Picture with Collaborators?](images/share-picture.png)

**Share Copy** makes a copy of the picture at up to 720 lines (about 180 MB
for 20 minutes) on your computer and uploads it. Everyone in the project
then sees the picture without finding the file: the copy keeps every frame,
the frame rate and the start timecode, so spotting and sync stay
frame-accurate. Your original stays on your computer.

- **Not Now** uploads nothing. You can share later with **Share Picture
  Copy…** in the track's menu, and stop with **Stop Sharing the Picture…**.
- A collaborator without the file sees **Ask Ana to Share** on the picture
  track. You then see who asked, with **Share…** and **Not Now**.
- A collaborator downloads the copy once; the browser keeps it, so the next
  time the project opens the picture is there at once. The track says
  **270p copy** or **720p copy**.
- **Link Your Original…** swaps the copy for your own file, at full quality.
- Making the copy needs a browser that can read the file's picture. H.264
  works in every current browser; ProRes can't be shared this way yet.

![A collaborator playing the shared copy](images/picture-copy.png)

## Linking your own file

Each person can also link the same file on their own computer:

- The picture track says **Link Video…** until you do. Choose your copy of
  the file. If its name or size differ from the project's video, Togeda asks
  before using it, since frames may not line up.
- In Chrome and Edge Togeda remembers the file. After a restart it may ask
  you to **Allow** it again with one click.
- In Safari and Firefox, choose the file again each time you open the
  project.

**Unlink on This Computer** forgets your copy without changing the project.
**Remove Picture Track** removes the picture for everyone.

## The picture track

- **Filmstrip**: the row shows pictures from the video along the timeline.
  Click the row to move the playhead there.
- **Cut marks**: yellow lines where the picture cuts. Togeda finds them once,
  on the computer of the first editor who links the file, and shares them.
  With Snap on, clips you drag snap to a cut when they come within a few
  pixels of it.
- **Sync**: the dot next to the start timecode says **In Sync**, or **Out of
  Sync by N Frames** when your computer can't keep up, or **Before the
  Picture** / **After the Picture** when the playhead is outside the video.

## Timecode

- The toolbar shows the playhead's timecode in yellow, next to the frame
  rate. Pick another rate there if the file's rate is wrong; it changes for
  everyone. Drop-frame rates (29.97 DF, 59.94 DF) count with semicolons.
- The bottom row of the ruler shows timecode under the bar numbers.
- **Go to Timecode…** (**Option+G**) moves the playhead to the timecode you
  type.
- **Shift+,** and **Shift+.** (the **<** and **>** keys, next to the
  **,** and **.** that step by a bar) move the playhead one frame. With clips
  selected they move the clips one frame instead.
- The **Frame** grid in the Snap pop-up snaps to frames.

## The picture window

Click **Window** on the picture track (or press **Option+V**) to show or
hide the picture. In its title bar:

- **Dock** puts the picture in the Detail View at the bottom, next to the
  clip or track. **Float** takes it out again.
- **Pop Out** opens the picture in its own browser window, to put it on a
  second screen. It shows the timecode too.
- Drag the title bar to move the window, its bottom-right corner to resize
  it.

## Offset for you

Some screens and TVs show the picture a little late. **Set Offset…** in the
picture window (or **Offset for You…** in the track's menu) moves the
picture by a number of frames on your computer only: positive shows it
later, negative earlier. Your edits still land on the same frames for
everyone.

## Spot

Spot puts a clip on an exact frame, as in Pro Tools.

1. Select a clip and press **Option+P** (or **Spot Clip to Timecode…**).
2. Type the **Start** timecode, or press **Use Playhead**.
3. Optionally type a **Sync point**: how far into the clip the moment is that
   should land on the start, such as a door's impact rather than the clip's
   first sample.

![Spot](images/spot.png)

**Spot Video…** in the track's menu moves the picture instead: type where
its first frame plays, as a bar (**9.1.1**) or a time (**0:16**).

## The track's menu

Click **Menu** on the picture track, or right-click the row.

![The picture track's menu](images/picture-menu.png)

**Replace with New Cut…** links a new version of the video (for example
v13 after v12). The project keeps your audio where it is; the cut marks are
found again.

Not yet: importing the video's own sound, review links and video export.
They come next.
