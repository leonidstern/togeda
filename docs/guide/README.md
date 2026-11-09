# Togeda user guide

Togeda is a DAW for working together. Several people can work in one
project at the same time, on music or on sound for picture.

Togeda works on your computer first. On a Mac, the **Togeda app** keeps your
projects on your Mac. You need no account and no internet to make music.
When you share a project, it goes online. Your collaborators can then
arrange, mix and export with you, each on their own computer.

Togeda also runs in a browser at **https://studio.togeda.app**. See [Get
Togeda](01-getting-started.md#get-togeda).

![Ben moves the Bass clip on his screen; Anna sees his named cursor and the move as it happens](videos/together.mp4)

## On your Mac first, online when you share

- **Projects stay on your Mac** until you share them. Versions, Trash and
  presets work offline too.
- **Each project has a folder** in **Music › Togeda**, like a Pro Tools
  session. It holds the project file (`.togeda`), Audio Files, Bounced Files
  and Backups. Double-click a `.togeda` file to open it on another Mac.
- **Share › Put Online and Share** puts a project online. You sign in with
  Google first. After that, every change goes online as you make it, and
  the project opens on any computer you sign in on.
- **Online projects keep working offline.** Your changes wait on your
  computer and go online when you are back.
- **Plug-ins run in the app.** Each plug-in runs in its own process. The
  Audio menu's **Playback Engine** can play the project through Core Audio.

See [Getting started](01-getting-started.md#on-your-computer-first-online-when-you-share)
and [Togeda on your Mac](03-togeda-bridge.md#togeda-on-your-mac).

## Work together in real time

Everyone in an online project works in it at the same time. Each change
shows up for everyone as it is made. Two people can work on the same track.

- **Presence:** each person's name is on their cursor and playhead. The
  toolbar shows who else is here.
- **Comments:** a comment is pinned to a moment and a track. People reply,
  and **Resolve** closes it.
- **History:** Togeda saves versions as you work. You can name a version,
  and **Restore This Version** brings it back for everyone.

See [Working together](02-working-together.md).

## Share projects, albums and tracks

You can share a whole project, a mix, an album of mixes, or only a few
tracks.

- **A project:** choose **Share › Put Online and Share**. Then invite people
  by email, as **Can comment** or **Can edit**. You can also turn on a
  project link. See [Share](01-getting-started.md#share).
- **A mix for review:** **Share › Review** sends one version to a client,
  director or artist. They get their own link and need no account. They
  can listen and comment on a phone, and their comments land in your
  project. See [Sending for review](02-working-together.md#sending-for-review).
- **An album:** an album is a group of projects. Make one in **Projects**,
  then choose **Send Album for Review…**. Each reviewer gets one link that
  plays the newest mix of every project, in order. See [Sending an album for
  review](02-working-together.md#sending-an-album-for-review).
- **Tracks:** select tracks and choose **Save as New Project…** to make a
  project with only those tracks. For example, send the drummer only the
  drums. **Import Tracks…** brings tracks in from another project. The
  audio is not uploaded again. See [Tracks from another
  project](02-working-together.md#tracks-from-another-project).
- **The sound itself:** **Commit Track** prints a track's plug-ins into
  audio, for collaborators who don't own them. **Export** writes stems, a
  mix, a `.dawproject` or an `.aaf` for people who use another DAW.

![Anna sends the Night Drive EP album to Priya: one link for both projects' mixes, in order](videos/album.mp4)

![Anna saves the Drums and Bass as a new project of their own, and it opens with only those two tracks](videos/tracks.mp4)

## Your plug-ins

Togeda plays your **Audio Units** (Mac), **VST3** and **CLAP** plug-ins. On
a Mac, they run in the **Togeda app**. On Windows, they run in **Togeda
Bridge**, a small free app next to your browser. The plug-in windows open on
your desktop, and their sound plays in Togeda. The app also connects your
MIDI controllers. See [Togeda Bridge](03-togeda-bridge.md).

## Working to picture

Togeda is made for TV, film and post work too. You put the cut on a picture
track at the top of the project and work in timecode.

- **Picture track:** the video plays in sync with the sound. A filmstrip
  shows the cut marks, and edits snap to them.
- **Timecode:** the toolbar and ruler show timecode, from 23.976 to 60 fps,
  drop-frame included.
- **Spot:** place a clip at a timecode, with a sync point.
- **New cuts:** link v13 when the editor sends it, and keep v12 to compare.
- **Guide audio:** use the video's own sound as a guide track.
- **AAF:** open the editor's tracks from an AAF, and send your tracks back
  as an AAF for Pro Tools.

See [Working to picture](04-picture.md).

## Files in and out

**In**

- **Audio:** WAV, AIFF, FLAC, MP3, OGG and M4A. A WAV with a BWF time stamp
  lands at its time.
- **Picture:** .mp4, .mov or .m4v.
- **Projects:** `.dawproject` from Bitwig Studio, Cubase or Studio One, and
  `.aaf` from Premiere Pro, Media Composer, Resolve or Pro Tools.

**Out**

- **Stems:** one WAV per track, all from the same start.
- **Mix:** one WAV, and an M4A copy if you want one. WAVs are 24-bit,
  16-bit with dither or 32-bit float, at 48 or 44.1 kHz.
- **Video:** a `.mov` with your mix for the editor, or an `.mp4` to share.
- **Projects:** `.dawproject`, or `.aaf` for Pro Tools.
- **Comments:** markers for Pro Tools, Cubase or Logic (`.mid`), or a
  spreadsheet (`.csv`).

See [Add audio](01-getting-started.md#add-audio), [Export](09-export.md) and
[Comments](02-working-together.md#comments).

## Small tools that save time

- **Key sets:** use Pro Tools, Live, Logic, Cubase, Studio One or REAPER
  shortcuts. See [Key sets](11-shortcuts.md#key-sets-pro-tools-live-logic-cubase-studio-one-or-reaper).
- **Strip Silence** (**Cmd+U**) and **Quantize Audio**, like Beat Detective.
- **Delete Time** and **Insert Silence** across the whole project.
- **Repeat**, **Paste to Fill Selection** and **Consolidate**.
- **Render with Plug-in** renders a plug-in onto a clip. Earlier versions
  are kept.
- **Spot to Original Time Stamp** and **Go to Position** (**Option+G**).
- **Measure Loudness** of a range, a clip or the project.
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
