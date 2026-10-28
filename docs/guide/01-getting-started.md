# Getting started

## Sign in

Open **https://studio.togeda.app** and choose **Continue with Google**. Google
is the only way to sign in.

The first time, Togeda opens a project of your own called **Demo Song**, with
a short song already in it, so you can press Space and start playing with it
straight away. After that, studio.togeda.app opens the project you had open
last.

## Your projects

Choose **‹ Projects** above the project name, or the **Projects** section at
the top of the browser on the left. It lists **My Projects**, **Shared with
Me** and **Trash**.

![The Projects section](images/projects.png)

- Click a project to open it. **New Project** starts an empty one, with one
  track (**Audio 1**) to drop audio on.
- Double-click the project name in the toolbar to rename it.
- Right-click a project to open it in a new tab, rename it, move it to
  Trash (it stays there for 30 days; right-click it there to **Restore**),
  or leave a project someone shared with you.
- **Sign Out** is in the same place.

## The project window

- **Toolbar** (top): **‹ Projects** shows your other projects; transport, tempo, time
  signature, loop and Snap; who else is here; **Audio**; **Track View** (the
  selected track's plug-ins), **Comments**, **History**, **Share**, **Export…**
  and **Import…**. In a narrow window the buttons on the right move into a
  **More** menu.
- **Browser** (left): Projects, Project Audio, Recordings, My Library,
  Plug-ins and Places. Drag anything from here onto a track.
- **Arrangement** (middle): tracks and clips on a timeline. Press **Tab** for
  [Session View](04-session-view.md).
- **Detail View** (bottom): **Clip View** for the selected clip (with
  **Clip FX** to render a plug-in onto it, **Option+R**), **Track View**
  for the selected track's plug-ins. **Shift+Tab** switches between Clip and Track View,
  **Option+D** or its **Hide** button hides it. Drag the bar on its top edge
  to make it taller or shorter.
- **Info bar** (bottom edge): says what the thing under the pointer does, and
  whether your changes are saved. Press **?** to hide or show it.

Messages appear at the bottom of the window. One that says something went
wrong stays until you choose **OK**. Undo and Redo say what they undid, such
as "Undo: Bass moved".

Togeda remembers where you were: a reload brings back the same view, zoom and
scroll.

## When Togeda updates

When a new version of Togeda comes out while a project is open, a bar under
the toolbar says **New version is ready**. Choose **Reload** when it suits
you: the project opens again where you were, with all your changes. Togeda
never reloads by itself, so playback and an export are never cut off; if one
is running, Reload asks first.

![The update bar](images/update-bar.png)

Now and then an update changes how Togeda talks to its servers. Then the bar
adds **Reload to keep working**: the page can't save changes until you
reload. Nothing is lost, as your changes wait on your computer and
are sent after the reload.

## Add audio

- Drag audio files (WAV, AIFF, FLAC, MP3, OGG, M4A) from your desktop onto a
  track or onto empty space, or use **Import…** in the toolbar.
- Drag from the browser on the left: files already in the project, **My
  Library** (audio from all your projects, no upload again), or **Places**
  (folders on your computer).
- An empty project offers **Load Demo Song** if you want the demo again.

Big files show how far they are while they come in. Several files come in one
at a time, each on its own track, and the message at the bottom counts them
("Importing 2 of 5"). Files play at once, even before they finish uploading. Short loops come in
warped to the project tempo; see [Warping](05-warping.md).

You can also open a song from another DAW: **Import…** takes a `.dawproject`
file from Bitwig Studio, Cubase, Studio One and others. Audio, fades, warping
(with its mode), sends, volume and pan come across, and so do clip launcher
scenes, which land in [Session View](04-session-view.md). A group track comes
in as a track that its tracks play into with **Audio To**, keeping its own
volume, pan and plug-ins. VST3, AU and CLAP plug-ins come across with their
settings, Main's too, and play through Togeda Bridge. MIDI and the other DAW's
own devices are left out, and a short report lists what was skipped.

## Share

Choose **Share** to invite people by email or to turn on a link. A person
you invite **Can edit** or **Can comment**. Changes by anyone show up for
everyone straight away, with their name on their cursor.

People outside the project, such as a director or a client, get **Can
review**: their own link to one version of the mix, with the picture, and
no account needed. See [Sending for review](07-working-together.md#sending-for-review).

The link can be off, or let anyone with it view, comment or edit. People who
open a view link can still play the song, solo tracks and export. **Reset
Link** makes the old link stop working.

![The Share sheet](images/share.png)
