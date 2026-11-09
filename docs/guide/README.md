# Togeda user guide

Togeda is a digital audio workstation (DAW) in the browser, built for several
people to work in one project at the same time. Open **https://studio.togeda.app** and continue
with Google to join the waitlist or, if you have access, to sign in ([Sign in](01-getting-started.md#sign-in)).
Arrange, warp, mix and export with your collaborators, each on their own
computer. Your own plug-ins and MIDI controllers run through **Togeda
Bridge**, a small free app for Mac and Windows.

![Ben moves the Bass clip on his screen; Anna sees his named cursor and the move as it happens](videos/together.mp4)

## Work together in real time

Everyone in a project works in it at once. Edits appear for
everyone as they are made and merge, so two people can work on the same
track.

- **Live presence**: each person's name on their cursor and playhead, and
  who else is here in the toolbar.
- **Comments**: pinned to a moment and a track, with replies and **Resolve**.
- **History**: your undo steps, newest on top, to click back to; versions
  saved automatically as you work, named versions on demand, **Restore
  This Version** for everyone, and **Bring Back Tracks…** for only the tracks
  you want from a version.
- **Tracks from another project**: **Import Tracks…** (**Option+Shift+I**)
  and **Save as New Project…** from selected tracks, with no upload.
- **Roles and links**: invite people as **Can comment** or **Can edit**, or
  turn on a project link that lets anyone with it listen, comment or edit.
- **Send for review**: a director, client or artist gets their own link to
  one version, with the picture and the mix (or, without a picture, its cover
  and sections), and comments pinned to a time. No account needed, and it works
  on a phone. An **album** sends the mixes of several projects on one
  link, played in order.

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
Track**. On a Mac it comes inside the **Togeda app**, which also opens
Togeda in its own window and keeps working offline. See [Togeda
Bridge](03-togeda-bridge.md).

## Working to picture

For TV, film and post. Put the cut on a picture track at the top of the project
and work in timecode, frame by frame.

- **Picture track** in sync with the sound, with a filmstrip and the cut
  marks edits snap to.
- **Timecode** in the toolbar and the ruler, from 23.976 to 60 fps,
  drop-frame included, with **Go to Position** and one-frame nudges.
- **Spot** a clip to a timecode, with a sync point.
- **Cuts of the picture**: link v13 when the editor sends it, and keep v12
  to compare.
- **Guide audio** from the video's own sound, and a **shared copy** of the
  picture so every collaborator sees it.
- **The editor's tracks** from an AAF, lined up with the picture by
  timecode, and your tracks back out as an AAF for Pro Tools or the editor.

See [Working to picture](04-picture.md).

## Files in and out

Bring in what the session, the shoot or the editor gives you, and send each
person what they need.

**In**

- **Audio**: WAV, AIFF, FLAC, MP3, OGG and M4A. WAVs with a BWF time stamp
  land at their time.
- **Picture**: .mp4, .mov or .m4v.
- **Projects**: `.dawproject` from Bitwig Studio, Cubase or Studio One, and
  the editor's `.aaf` from Premiere Pro, Media Composer, Resolve or Pro Tools.

**Out**

- **Stems**: a WAV per track, all from the same start, with a reference mix
  and `Session info.txt`. **Mix**: one WAV, plus an M4A copy if you like.
  24-bit, 16-bit with dither or 32-bit float, at 48 or 44.1 kHz. Every WAV
  carries a BWF time stamp.
- **Video**: a `.mov` with your mix for the editor, or an `.mp4` to share.
- **Projects**: `.dawproject` with plug-ins and automation, and `.aaf` for
  Pro Tools and the editor.
- **Comments**: markers for Pro Tools, Cubase or Logic (`.mid`), or a
  spreadsheet (`.csv`).

See [Add audio](01-getting-started.md#add-audio), [Export](09-export.md) and
[Comments](02-working-together.md#comments).

## Small tools that save time

- **Your keys**: Pro Tools, Live, Logic, Cubase, Studio One or REAPER
  shortcuts ([Key sets](11-shortcuts.md#key-sets-pro-tools-live-logic-cubase-studio-one-or-reaper)).
- **Strip Silence** (**Cmd+U**), **Quantize Audio** (Beat Detective), and
  **Tab** to the next hit.
- **Delete Time** and **Insert Silence** across the whole project, and
  **Option-drag** a section in the Sections list to copy it with its music.
- **Repeat**, **Paste to Fill Selection** and **Consolidate**.
- **Render with Plug-in** onto a clip (Clip FX), with earlier versions kept.
- **Spot** to a timecode, **Spot to Original Time Stamp**, and **Go to
  Position** (**Option+G**).
- **Measure Loudness** of a range, a clip or the project: LUFS, true peak and
  loudness range.
- **Duplicate Track**, **Make Inactive**, **Protect Track**, **Find Track**
  (**Cmd+Option+F**) and **Center Playhead** (**Option+C**).

## In this guide

1. [Getting started](01-getting-started.md): the waitlist and signing in, the demo project, projects, the project window, updates, adding audio, sharing
2. [Working together](02-working-together.md): live editing, roles, comments, sending for review, albums, versions, Project Audio, Session app jams
3. [Togeda Bridge](03-togeda-bridge.md): install it, pair it, use your plug-ins
4. [Working to picture](04-picture.md): a video on a picture track, timecode, cut marks, cuts, guide audio, the editor's AAF, Spot
5. [Arrangement View](05-arrangement.md): clips, ranges, crossfades, clip gain, tracks, inserts, takes
6. [Session View](06-session-view.md): the clip grid, scenes and launching
7. [Warping](07-warping.md): fitting audio to the project's tempo
8. [Mixing](08-mixing.md): mixer, checks on Main, automation, sends and returns, routing, plug-in racks, Commit Track
9. [Export](09-export.md): stems, a mix, a video, a project for another DAW, or an AAF for Pro Tools
10. [MIDI controllers](10-midi-controllers.md): map knobs, faders and buttons on your controller
11. [Keyboard shortcuts](11-shortcuts.md)

Shortcuts are written for Mac. On Windows, read **Ctrl** for **Cmd** and
**Alt** for **Option**.
