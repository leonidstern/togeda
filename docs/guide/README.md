# Togeda user guide

Togeda is a music studio in the browser, built for several people to work in
one project at the same time. Open **https://studio.togeda.app** and sign in.
Arrange, warp, mix and export with your collaborators, each on their own
computer. Your own plug-ins and MIDI controllers run through **Togeda
Bridge**, a small free app for Mac and Windows.

![A project in Togeda](images/arrangement.png)

## Work together in real time

Everyone in a project works on the same song at once. Edits appear for
everyone as they are made and merge, so two people can work on the same
track.

- **Live presence**: each person's name on their cursor and playhead, and
  who else is here in the toolbar.
- **Comments**: pinned to a moment and a track, with replies and **Resolve**.
- **Version History**: versions saved automatically as you work, named
  versions on demand, and **Restore This Version** for everyone.
- **Roles and links**: invite people as **Can comment** or **Can edit**, or
  turn on a share link that lets anyone with it view, comment or edit.
- **Send for review**: a director or client gets their own link to one
  version, with the picture and the mix, comments pinned to a time, and
  **Approve** or **Request Changes**. No account needed, and it works on a
  phone.

See [Working together](02-working-together.md).

## A studio in the browser, stored online

The studio needs no installer. Projects and their audio are stored online, so
a project opens on any computer you sign in on. Audio you add is uploaded
once and plays straight away, before the upload finishes. **My Library**
keeps the audio from all your projects, ready to drag into the next one. If
the connection drops, your changes wait on your computer and are sent when
you are back.

## Your plug-ins through Togeda Bridge

Browsers can't load plug-ins. **Togeda Bridge** hosts your **Audio Units**
(Mac), **VST3** and **CLAP** plug-ins next to the browser: their audio runs
through Togeda, their windows open on your desktop. Bridge also brings in
your MIDI controllers, prints plug-ins into exports and runs **Commit
Track**. See [Togeda Bridge](03-togeda-bridge.md).

## Working to picture

For TV, film and post. Put the cut on a picture track at the top of the song
and work in timecode, frame by frame.

- **Picture track** in sync with the sound, with a filmstrip and the cut
  marks edits snap to.
- **Timecode** in the toolbar and the ruler, from 23.976 to 60 fps,
  drop-frame included, with **Go to Timecode** and one-frame nudges.
- **Spot** a clip to a timecode, with a sync point.
- **Cuts of the picture**: link v13 when the editor sends it, and keep v12
  to compare.
- **Guide audio** from the video's own sound, and a **shared copy** of the
  picture so every collaborator sees it.

See [Working to picture](04-picture.md).

## In this guide

1. [Getting started](01-getting-started.md): sign in, the demo song, projects, the project window, updates, adding audio, sharing
2. [Working together](02-working-together.md): live editing, roles, comments, sending for review, versions, Project Audio, Session app jams
3. [Togeda Bridge](03-togeda-bridge.md): install it, pair it, use your plug-ins
4. [Working to picture](04-picture.md): a video on a picture track, timecode, cut marks, cuts, guide audio, Spot
5. [Arrangement View](05-arrangement.md): clips, ranges, crossfades, clip gain, tracks, inserts, takes
6. [Session View](06-session-view.md): the clip grid, scenes and launching
7. [Warping](07-warping.md): fitting audio to the project's tempo
8. [Mixing](08-mixing.md): mixer, checks on Main, automation, sends and returns, routing, plug-in racks, Commit Track
9. [Export](09-export.md): stems, a mix, or a project for another DAW
10. [MIDI controllers](10-midi-controllers.md): map knobs, faders and buttons on your controller
11. [Keyboard shortcuts](11-shortcuts.md)

Shortcuts are written for Mac. On Windows, read **Ctrl** for **Cmd** and
**Alt** for **Option**.

## What you need

- A computer with Chrome or Edge (best), Safari or Firefox. Phones and
  tablets are not supported yet, except for opening a review link.
- An audio interface set to 48 kHz: Togeda plays and exports at 48 kHz.
- For your own plug-ins and MIDI controllers: [Togeda
  Bridge](03-togeda-bridge.md) on the same computer.

Not in Togeda yet: recording (it is built but hidden for now), MIDI tracks
and instruments, and video export.
