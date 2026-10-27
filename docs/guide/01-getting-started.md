# Getting started

## Sign in

Open **https://studio.togeda.app** and choose **Continue with Google**, or type
your email and choose **Email Me a Sign-in Link**.

The first time, Togeda opens a project of your own called **Demo Song**, with
a short song already in it, so you can press Space and start playing with it
straight away. After that, studio.togeda.app opens the project you had open
last.

## Your projects

Choose **‹ Projects** above the project name, or the **Projects** section at
the top of the browser on the left. It lists **My Projects**, **Shared with
Me** and **Trash**.

![The Projects section](images/projects.png)

- Click a project to open it. **New Project** starts an empty one.
- Right-click a project to open it in a new tab, rename it, move it to
  Trash (it stays there for 30 days; right-click it there to **Restore**),
  or leave a project someone shared with you.
- **Sign Out** is in the same place.

## The project window

- **Toolbar** (top): **‹ Projects** shows your other projects; transport, tempo, time
  signature, loop and Snap; who else is here; **Audio**; **Track View**,
  **Mixer**, **Comments**, **History**, **Share**, **Export…** and **Import…**.
  In a narrow window the buttons on the right move into a **More** menu.
- **Browser** (left): Projects, Project Audio, Recordings, My Library,
  Plug-ins and Places. Drag anything from here onto a track.
- **Arrangement** (middle): tracks and clips on a timeline. Press **Tab** for
  [Session View](04-session-view.md).
- **Detail View** (bottom): **Clip View** for the selected clip, **Track View**
  for the selected track's plug-ins. **Shift+Tab** switches between them,
  **Option+D** or its **Hide** button hides it. Drag the bar on its top edge
  to make it taller or shorter.
- **Info bar** (bottom edge): says what the thing under the pointer does, and
  whether your changes are saved. Press **?** to hide or show it.

Messages appear at the bottom of the window. One that says something went
wrong stays until you choose **OK**. Undo and Redo say what they undid, such
as "Undo: Bass moved".

Togeda remembers where you were: a reload brings back the same view, zoom and
scroll.

## Add audio

- Drag audio files (WAV, AIFF, FLAC, MP3, OGG, M4A) from your desktop onto a
  track or onto empty space, or use **Import…** in the toolbar.
- Drag from the browser on the left: files already in the project, **My
  Library** (audio from all your projects, no upload again), or **Places**
  (folders on your computer).
- An empty project offers **Load Demo Song** if you want the demo again.

Big files show how far they are while they come in. Files play at once, even
before they finish uploading. Short loops come in
warped to the project tempo; see [Warping](05-warping.md).

You can also open a song from another DAW: **Import…** takes a `.dawproject`
file from Bitwig Studio, Cubase, Studio One and others. Audio, fades, sends,
volume and pan come across; VST3, AU and CLAP plug-ins come across with their
settings and play through Togeda Bridge. MIDI and the other DAW's own devices
are left out, and a short report lists what was skipped.

## Share

Choose **Share** to invite people by email or to turn on a link. Each person,
and the link, can be **Can view**, **Can comment** or **Can edit**. Changes
by anyone show up for everyone straight away, with their name on their cursor.
**Reset Link** makes the old link stop working.

![The Share sheet](images/share.png)

People who can view can still play the song, solo tracks and export.
