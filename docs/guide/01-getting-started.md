# Getting started

Togeda works on your computer first, and online when you want others in. On
a Mac, the **Togeda app** is the studio: you need no account and no internet
to make music, and your projects are saved on your Mac. When you want to work
with someone, **Share** puts the project online, and from then on everyone in
it works on it together. Togeda also runs in any browser at
**https://studio.togeda.app**, where you sign in and your projects are stored
online.

This chapter covers getting Togeda, projects on your computer and online,
signing in, the project window, updates, adding audio and sharing.

## Get Togeda

- **Mac:** download [Togeda for
  Mac](https://bridge.togeda.app/Togeda-Bridge-macos.zip), move **Togeda** to
  Applications and open it. The first time, it opens a project of your own
  called **Demo Song**, with a short song already in it: press Space to play
  it. After that it opens the project you had open last. Your plug-ins are
  ready in the window, with no set-up (see [Togeda on your
  Mac](03-togeda-bridge.md#togeda-on-your-mac)).
- **Any browser**, on Windows or anywhere else: open
  **https://studio.togeda.app** and sign in (see [Sign in](#sign-in)). On
  Windows, [Togeda Bridge](03-togeda-bridge.md) runs your plug-ins next to
  the browser.

## On your computer first, online when you share

A project you make in the Togeda app stays on your Mac. Projects lists it
with **Only on this computer** under its name. Nothing about it goes to
Togeda's servers, not the project, its audio, comments or versions, and it
keeps a copy in a folder in **Music › Togeda**, like a Pro Tools session.
Versions, Trash and presets work with no internet too.

When you want to work on it with someone, choose **Share** and **Put Online
and Share** (see [Share](#share)). Togeda asks you to sign in with Google
first, then the project goes online with its history, comments, versions and
audio. From then on it works like every shared project: each change goes up as
you make it, collaborators see it at once, and it opens on any computer you
sign in on.

An online project keeps working when the internet drops: your changes wait on
your computer and go up when you're back. In a browser at studio.togeda.app,
every project is online from the start.

## Sign in

In the Togeda app you sign in only to share, or to see the projects others
share with you: **Share** signs you in, in Apple's sign-in sheet, and the app
stays signed in.

In a browser, Togeda is in private beta. Open **https://studio.togeda.app**
and choose **Continue with Google**: that puts your Google address on the
waitlist, and we write to you when it's your turn. If you've been let in
already, your projects open straight away. Google is the only way to sign in.
Someone who invites you to a project by email gives you access too.

![The waitlist on studio.togeda.app](images/waitlist.png)

Signed in but not let in yet? You can still work in any project someone
shares with you; you just can't make projects of your own online until it's
your turn. In the Togeda app your own projects keep working on your Mac
meanwhile; they can go online once you're let in.

The first time you sign in in a browser, Togeda opens a project of your own
called **Demo Song**. After that, studio.togeda.app opens the project you had
open last.

## Your projects

Choose **Projects** at the top of the browser on the left. It lists **My
Projects**, **Shared with Me** and **Trash**. In the Togeda app, a project
that's only on your Mac says **Only on this computer** under its name; the
others say when they were last edited. Projects shared with you show once
you're signed in.

![The Projects section](images/projects.png)

- Click a project to open it. **New Project** starts an empty one, with one
  track (**Audio 1**) to drop audio on. In the Togeda app it starts on your
  Mac, also with no internet.
- Another project opens in the same window without loading the page again:
  the browser stays as it is, with the same section, search, open folders and
  scroll. The browser's Back and Forward buttons step between the projects
  you opened. Long project names wrap onto a second line, so you always see
  all of them.
- **Pin to Top** in a project's right-click menu keeps it in a **Pinned**
  group above the others; **Unpin** puts it back. Your pins are yours and
  follow your account.
- Double-click the project name in the toolbar to rename it.
- Right-click a project to open it in a new tab, rename it, move it to
  Trash, or leave a project someone shared with you. A project stays in
  Trash for 30 days. **Trash** is a folder at the bottom of the list, closed
  until you click its arrow; right-click a project in it to **Restore** it.
  After 30 days it is deleted for good, with its history and versions. Audio
  it shares with your other projects stays in those.
- Right-click the open project and choose **Project Settings…** for the
  project's Start Timecode (see [Start timecode and time
  stamps](04-picture.md#start-timecode-and-time-stamps)).
- **Sign Out** is in the same place.

## The project window

- **Toolbar** (top), in three parts. On the left, the project name, **Snap**
  and **Nudge**. In the middle, always in the same place: Play, Stop, the loop
  fields, the position, tempo and time signature (and the timecode in a film
  project). On the right, the frame rate (film projects), who else is here,
  then one strip of icons: **Comments**
  (a speech bubble, with a blue count when there are new ones), **Version
  History** (a clock), **Share** (a person with a plus), **Export** (an arrow
  out of a page) and **Import** (an arrow back into the page). Point at any of them
  and the info bar names it. In a narrow window the icons on the right move
  into a **More** menu. In a browser **More** also holds the menus the Mac
  app has in its menu bar (File, Edit, Clip, Track, View, Transport, Audio
  and Help), so every command is there.
- **Browser** (left): Projects, Project Audio, Recordings, My Library,
  Plug-ins and Places. Drag anything from here onto a track.
- **Arrangement** (middle): tracks and clips on a timeline. Press **Cmd+=** for
  [Session View](06-session-view.md) and the mixer (**Tab** with
  [Live keys](11-shortcuts.md#key-sets-pro-tools-live-logic-cubase-studio-one-or-reaper), **Option+V** or **X** with Logic keys).
- **Detail View** (bottom): **Clip View** for the selected clip (with
  **Clip FX** to render a plug-in onto it, **Option+Shift+P**; **Option+R** with the other key sets), **Track View**
  for the selected track's plug-ins. Click **Clip** or **Track** at its top left to switch (Live keys: **Shift+Tab**; Logic, Cubase, Studio One and REAPER keys: **Option+Shift+D**),
  **Option+D** or its **Hide** button hides it. It always keeps the same
  height, with room for a plug-in's picture and two rows of knobs.
- **Info bar** (bottom edge): what the thing under the pointer does, and
  whether your changes are saved. Press **?** to hide or show it.
  With a time selection or selected clips it also shows, as Live does, where
  they start and end, their length in bars and their duration, such as
  "Time Selection Start: 18.4.1 End: 19.3.2 Length: 0.3.1 (Duration:
  0:01:413)", plus the timecode with a picture track.
  On its right: **Audio** (the gauge) opens the Audio menu,
  the socket icon turns **MIDI Map Mode** on and off (**Option+M**), the bug
  button sends us feedback (see below), the keyboard button opens
  **Keyboard Shortcuts** (**⌘/**), and the last icon switches between the
  arrangement (horizontal lines) and Session View (vertical lines).

Messages appear at the bottom of the window. An error message stays until
you choose **OK**. Undo and Redo name the step and what it changed, such as
"Undo Move Clip: Bass moved" (see [Undo with others](02-working-together.md#undo-with-others)).

Togeda remembers where you were: a reload brings back the same view, zoom and
scroll.

### Send feedback

While Togeda is in beta, the bug button at the right of the info bar opens
**Send Feedback**. Tell us which features you'd like and what should work
better, then choose **Send**. Your name and email go with it, so we can
write back.

You can also say it: choose **Record** under the box and speak for up to a
minute, then **Stop**. Play the take back before you send, or remove it with
the ✕. The team hears your voice note with your feedback. A note can go on
its own, without typed words.

Under **What's sent with it** you choose what else goes along:

- **Where you are and what you just did** (ticked): your view, what's
  selected, and your last 200 actions and errors in this project, so we can
  find the problem without asking you for steps. Tracks and clips appear as
  ids, not names. No audio, no pictures of your screen and no text you
  typed go with it.
- **Include my last session**: everything you did in this project since you
  opened it, summed up. If the problem came before a reload, pick the
  earlier session from the list. Sessions stay in your browser for 7 days
  and are only sent when you tick this.
- **Include names of tracks, clips and people**: the names as you see them,
  instead of ids.

**Show What's Sent** shows exactly what goes with your words before you
send it.

![Send Feedback](images/feedback.png)

## When Togeda updates

When a new version of Togeda comes out while a project is open, a bar under
the toolbar says **New version is ready**. Choose **Reload** when it suits
you: the project opens again where you were, with all your changes. Togeda
never reloads by itself, so playback and exports are never cut off. If one is
running, Reload asks first.

![The update bar](images/update-bar.png)

Occasionally an update changes how Togeda talks to its servers. The bar then
adds **Reload to keep working**: the page can't save changes until you
reload. Nothing is lost. Your changes wait on your computer and are sent
after the reload.

## Add audio

- Drag audio files (WAV, AIFF, FLAC, MP3, OGG, M4A) from the desktop onto a
  track or onto empty space, or use **Import** (the arrow into a page) in the toolbar.
- Or copy them in Finder (or Explorer) and press **Cmd+V** in Togeda: see
  [Paste audio files](#paste-audio-files).
- Drag from the browser on the left: files already in the project, **My
  Library** (audio from all your projects, with no second upload), or
  **Places** (folders on your computer).
- An empty project offers **Load Demo Song** to bring the demo back.

Large files show their progress as they come in. Several files come in one at
a time, each on its own track, and the message at the bottom counts them
("Importing 2 of 5"). Files play at once; in an online project they also
upload in the background. Short loops come in warped to the project tempo;
see [Warping](07-warping.md).

### Paste audio files

Copy audio files in Finder or Explorer, point at a track in Togeda and press
**Cmd+V**. The file lands on the track under the mouse, on its lane or its
header.

![A file pasted on Bass, and the message that says where it went](images/paste-audio.png)

If the mouse isn't over a track, it goes on the track with the
insert line, else on the selected track, else on a new track. It lands at the
insert line, else at the playhead, as **Cmd+V** pastes clips (the mouse sets
the track, not the time). With a time selection, it lands at the
selection's start on its first track.

- Several files: the first goes on that track and each of the others on a
  new track right under it, in order.
- The pasted audio replaces what was under it on that track, as Paste does.
- The message at the bottom says where it went ("Pasted Kick.wav on Bass at
  9.1.1"), and **Cmd+Z** takes it all back in one step.
- The last thing you copied is what pastes: once you copy clips in Togeda, a
  file copied earlier in Finder no longer does.
- If you come back to the window with **Cmd+Tab** and don't move the mouse,
  Togeda doesn't use the mouse's old place. It uses the insert line's track
  or the selected track instead.
- Some browsers paste only a file's icon, not the file. The message at the
  bottom says so: drag the file in instead.

### Files with a time stamp

WAVs from Pro Tools, field recorders and most DAWs carry a time stamp (BWF):
the time of day they were recorded, or where they sat in the session. Such
files land at that time, counted from the project's **Start Timecode**
([Start timecode and time stamps](04-picture.md#start-timecode-and-time-stamps)),
so stems from another session line up on their own. Files without one land
where you drop or paste them. Pasted files with a time stamp land at it too.

If the time stamps are before the project's start, or an hour or more after it
(a Pro Tools session at 01:00:00:00 dropped on a project that starts at
00:00:00:00), the files keep their spacing from where you dropped them, and
the message at the bottom says which Start Timecode would place them.

When you open a project in a new browser, or someone shares one with you, its
audio still has to download. Each clip waits in its track color, faded, and
fills up from left to right as its audio comes in. The name bar says
**Loading** with how far along it is ("Loading 42%"). When the audio is still
on a collaborator's computer, it says **Waiting for audio from** and their
name.

![A clip filling up as its audio loads](images/loading-clip.png)

### Projects from another DAW

**Import** also opens a `.dawproject` file from Bitwig Studio, Cubase,
Studio One and others.

- Audio, fades, warping (with its mode), sends, volume and pan come across.
- Clip launcher scenes land in [Session View](06-session-view.md).
- A group track comes in as a [group](08-mixing.md#group-tracks) with its
  tracks inside, keeping its own volume, pan and plug-ins.
- VST3, AU and CLAP plug-ins come across with their settings, Main's
  included, and play through Togeda Bridge.
- MIDI and the other DAW's own devices are left out. A short report lists
  what was skipped.

An editor's `.aaf` (Premiere Pro, Media Composer, Resolve, Pro Tools) opens
the same way, with its tracks lined up with the picture by timecode; see
[The editor's tracks](04-picture.md#the-editors-tracks-aaf).

## Share

In the Togeda app, a project that's only on your Mac opens **Share** with
**Put Online and Share**. It says what goes up (the project with its
history, comments, versions and audio) and that every change goes up from
then on. Choose it: if you aren't signed in, Apple's sign-in sheet asks for
your Google account first. With no connection, the project goes online by
itself when there is one, and sharing opens then. While you're on the
waitlist it stays on your Mac, and you keep working on it. **Cancel** leaves
it on your Mac.

Once the project is online, **Share** has two tabs. The **People** tab is
for the project itself: **Invite to project** by email as **Can comment** or
**Can edit**, and the **Project link**. Changes by anyone show up for
everyone straight away, with their name on their cursor.

![The Share window, People tab](images/share.png)

- Owners and editors can invite. Togeda sends no email: an invited person
  joins when they sign in with that address. After **Invite** the window
  shows the project's address with **Copy Link** to send them, and each
  pending invite has **Copy Link** too. The address opens the project only for
  people who are in it or invited, so it's safe to send even with the Project
  link off. Your invite also lets them past the waitlist.
- **Project link** can be off, or let anyone with it listen, comment or
  edit. A listen link needs no account. With a comment or edit link, people
  sign in, then land in the project.
- The link names the project: `studio.togeda.app/p/night-drive/K7mQ2xP9vR4tW8nZ`.
  Only the code at the end counts, so renaming the project doesn't break it,
  and links copied before this format keep working.
- The owner changes roles, removes people and sets the link. **Make New
  Link** makes the old link stop working: whoever opens it is told it's off
  and to ask for a new one.

Pasted into Messages, Slack, WhatsApp or an email, the link shows a preview:
the project's name, who shared it, its length, tracks and tempo, and a picture
of the arrangement in the tracks' colors. Togeda draws the picture when you
copy the link, and again only if the project has changed since.

![A project link's preview picture](images/share-card.png)

People who open a listen link can still play the project, solo tracks and
export. See [Working together](02-working-together.md) for what each role
can do.

The **Review** tab sends a mix to people outside the project, such as a
director or a client: their own link to one version, with the picture, and
no account needed. See [Sending for review](02-working-together.md#sending-for-review).
