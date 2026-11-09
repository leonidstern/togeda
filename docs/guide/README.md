# Togeda user guide

Togeda is a digital audio workstation (DAW) built for several people to
work in one project at the same time, on music and on sound for picture. It
works on your computer first: on a Mac, the **Togeda app** needs no account
and no internet to make music, and keeps your projects on your Mac. Share a
project and it goes online, where your collaborators arrange, warp, mix and
export with you, each on their own computer. Togeda also runs in any browser
at **https://studio.togeda.app** ([Get Togeda](01-getting-started.md#get-togeda)).
Your own plug-ins and MIDI controllers run in the Togeda app on a Mac, or
through **Togeda Bridge** on Windows.

![Ben moves the Bass clip on his screen; Anna sees his named cursor and the move as it happens](videos/together.mp4)

## On your Mac first, online when you share

- **Your projects stay on your Mac** until you share them: no account, no
  upload, and no internet needed. Versions, Trash and presets work offline.
- **A folder per project**, like a Pro Tools session: the project file
  (`.togeda`, with its history, comments and plug-in settings), Audio Files,
  Bounced Files and Backups in **Music › Togeda**. Double-click a `.togeda`
  to open it on another Mac.
- **Share › Put Online and Share** signs you in with Google and puts the
  project online with its history. From then on every change goes up, and
  the project opens on any computer you sign in on.
- **Online projects keep working offline**: your changes wait on your
  computer and go up when you're back. Audio you add plays straight away and
  uploads once; **My Library** keeps it for your next project.
- **Plays on your Mac**: your plug-ins are ready in the window, each in its
  own process, and the Audio menu's **Playback Engine** can play the project
  natively through Core Audio.

See [Getting started](01-getting-started.md#on-your-computer-first-online-when-you-share)
and [Togeda on your Mac](03-togeda-bridge.md#togeda-on-your-mac).

## Work together in real time

Everyone in a project works in it at once. Edits appear for
everyone as they are made and merge, so two people can work on the same
track.

- **Live presence**: each person's name on their cursor and playhead, and
  who else is here in the toolbar.
- **Comments**: pinned to a moment and a track, with replies and **Resolve**.
- **History**: your undo steps, newest on top, to click back to; versions
  saved automatically as you work, named versions on demand, and **Restore
  This Version** for everyone.

See [Working together](02-working-together.md).

## Share projects, albums and tracks

Share as much or as little as each person needs: a whole project, a mix to
listen to, an album of mixes, or just a few tracks.

- **A project**: **Share › Put Online and Share** takes a project from your
  Mac online. Then invite people by email as **Can comment** or **Can
  edit**, or turn on a project link that lets anyone with it listen, comment
  or edit. Pasted into Messages, Slack or WhatsApp, the link shows a picture
  of the arrangement. See [Share](01-getting-started.md#share).
- **A mix for review**: **Share › Review** sends one version to a director,
  client or artist: their own link, with the picture and the mix (or,
  without a picture, a cover, the waveform and the project's sections), and
  comments pinned to a time. No account needed, and it works on a phone.
  Their comments land in your project. See [Sending for
  review](02-working-together.md#sending-for-review).
- **An album**: group projects into an album in **Projects**, then **Send
  Album for Review…** gives each reviewer one link that plays the newest mix
  of every project in order, with the gaps you set and a cover. Reviewers
  comment on each song and on the whole album; a project with no mix yet
  gets one with **Send Mix…**. **Invite People…** on the album invites
  someone to every project on it at once. See [Sending an album for
  review](02-working-together.md#sending-an-album-for-review).
- **Tracks**: **Save as New Project…** makes a project of only the tracks
  you select (or only the selected bars), with the returns they send to and,
  if you like, their comments, so you can hand the drummer just the drums.
  **Import Tracks…** (**Option+Shift+I**) brings tracks from another project
  with their clips, takes, plug-in settings and automation, at their time or
  at the insert line. **Bring Back Tracks…** takes only the tracks you want
  from an earlier version. None of them upload the audio again. See [Tracks
  from another project](02-working-together.md#tracks-from-another-project).
- **The sound itself**: **Commit Track** prints a track's plug-ins into
  audio for collaborators who don't own them, and **Export** writes stems,
  a mix, a `.dawproject` or an `.aaf` for people working in another DAW.

![Anna sends the Night Drive EP album to Priya: one link for both projects' mixes, in order](videos/album.mp4)

![Anna saves the Drums and Bass as a new project of their own, and it opens with only those two tracks](videos/tracks.mp4)

## Your plug-ins

Your **Audio Units** (Mac), **VST3** and **CLAP** plug-ins run in the
**Togeda app** on a Mac, and through **Togeda Bridge**, a small free app, on
Windows. Browsers can't load plug-ins, so in a browser the app runs them
next to it: their audio runs through Togeda, their windows open on your
desktop. The app also brings in your MIDI controllers, prints plug-ins into
exports and runs **Commit Track**. See [Togeda Bridge](03-togeda-bridge.md).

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

1. [Getting started](01-getting-started.md): getting Togeda, projects on your Mac and online, signing in, the project window, updates, adding audio, sharing
2. [Working together](02-working-together.md): live editing, roles, comments, sending for review, albums, versions, tracks between projects, Project Audio, Session app jams
3. [Togeda Bridge](03-togeda-bridge.md): Togeda on your Mac, Togeda Bridge on Windows, pairing a browser, your plug-ins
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
