# The Togeda app

**Bring the plug-ins you already own.** Togeda plays your **Audio Units**
(Mac), **VST3** and **CLAP** plug-ins. Their sound plays in Togeda, and
their windows open on your desktop as usual.

It all comes in one free app, **Togeda**, for Mac and Linux. Open it and your
plug-ins are ready, with no pairing code, even offline. See
[Togeda on your Mac](#togeda-on-your-mac) and [Togeda on Linux](#togeda-on-linux).
Togeda for Windows is on hold.

It also brings in your [MIDI controllers](10-midi-controllers.md) and your
[outboard gear](#outboard-gear), and prints plug-ins into
[exports](09-export.md) and [Commit Track](08-mixing.md#commit-track).

**Make it in the app, play it anywhere.** Plug-ins and MIDI controllers work
in the Togeda app only. A project you open in a browser plays without its
plug-ins, and says so; choose **Open in Togeda** to work on it in the app.

## Install

**Download, open, done.**

| | Download | Needs |
|---|---|---|
| Mac | [Togeda-macos.zip](https://bridge.togeda.app/Togeda-macos.zip) | Apple silicon (M1 or later), macOS 12 or later |
| Linux | [Togeda-linux.AppImage](https://bridge.togeda.app/Togeda-linux.AppImage) | x64, Ubuntu 24.04, Fedora 43 or newer, a graphics driver with Vulkan |

Unzip, move **Togeda** to Applications and open it. The app is signed and
notarized by Apple. An older **Togeda Bridge** app updates itself into
**Togeda**.

On Linux, keep the AppImage where you like, make it executable (`chmod +x
Togeda-linux.AppImage`) and open it. Togeda puts itself in your app list and
opens `.togeda` files and **Open in Togeda** links.

## Togeda on your Mac

**A real Mac app for your music.** **Togeda** has a Dock icon and opens in
its own window. You need no account to make music. It opens your last
project, or a Demo Song the first time. Togeda asks you to sign in with
Google only when you share a project (**Share › Put Online and Share**).
Sign-in opens in your web browser, where you're usually signed in to Google
already. Then you're back in Togeda, and the app stays signed in.

What the app does for you:

- **Plug-ins, ready at once.** No pairing and no code. The info bar says
  **Plug-ins · 214**. The Audio menu shows how many were found, the CPU
  they take, any that stopped working, and **Rescan**.
- **Projects open ready to play.** The project shows as soon as it can
  play, while its plug-ins load behind it: the tracks heard where the
  playhead is come up first, and copies of one instrument load side by side.
  A track still loading says **Loading…** in its header, under its name,
  until its plug-ins are up. Press Play at once and each track comes in as
  it is ready; a note already playing then starts from the middle.
- **The heavy work happens on your Mac.** Exports, Commit Track,
  Consolidate, Render with Plug-in and **Measure Loudness…** are made by the
  app on every core. So are Auto-Warp's beats, the hits for **Separate Clip ›
  At Transients** and Quantize Audio, and Strip Silence's levels.
  Each plug-in print is kept in the Mac's cache folder, shared by all your
  projects, so a track you haven't changed isn't printed again for the next
  export, commit or measurement, even after a restart.
- **Any sound file the Mac plays.** M4A, AAC, Apple Lossless and CAF files
  come in too: the app turns them into FLAC with Apple's decoders as you
  import them.
- **Imports without the round trip.** A file you drop on the window, pick
  or pick in Import goes into the project's Audio Files straight
  from where it is on disk.
- **The app writes your project file.** The .togeda in the project's folder
  is put together by the app, which only reads what changed, so saving a big
  project with many plug-ins stays quick.
- **Record the microphone in Native.** The Mac's own input records in the
  app. Togeda never opens a Bluetooth microphone by itself, because that
  would drop your headphones to call quality. It takes the first wired input.
- **Keep working offline.** Your saves stay on this Mac first, and go
  online when you're back.
- **Versions, Trash and presets work offline too.** A project moved to Trash
  moves at once, and a preset you save loads straight away. Restoring an old version of an online project still needs the
  internet; a project only on this Mac restores any time
  ([Versions and ideas](#versions-and-ideas)).
- **New projects stay on your Mac until you share them.** A new project says
  **Only on this computer** under its name and in Projects. Nothing about
  it goes to Togeda, not its audio, comments or versions, until you choose
  **Share › Put Online and Share**. Until then, its folder in
  ~/Music/Togeda is its copy on disk.
- **Open a folder, edit that folder.** Double-click a project's .togeda in
  any folder in ~/Music/Togeda, and your edits go into that folder. When
  it's a copy of a project you already have (an agent's take, say), the
  project moves to the folder you opened instead of becoming another
  project. Projects names the folder under a project when it isn't named
  like the project (**in “Night Drive (take 2)”**), so copies are easy to
  tell apart.
- **Sharing sends a clean copy.** **Put Online and Share** sends the project
  as it is now: tracks, clips, plug-in settings, notes and comments, and
  only the audio it plays. The window says how much goes. Audio nothing
  plays stays here, and **Choose Files…** ticks any of it back in. Your
  project keeps its whole history on your Mac, as **(project name) (before
  sharing)**, and the online copy opens. Want every version online too?
  Tick **Include history**. From then on each save goes online.

  ![The Share window for a project that's only on this Mac](images/share-put-online.png)
- **Listeners play it within moments.** When a project goes online
  from the Togeda app, a small quick copy of each file goes first, in the
  order the project plays them. The full-quality files follow. Listeners
  hear the quick copies until the originals arrive ([Quick
  copies](02-working-together.md#quick-copies)). A quick copy stays with
  that project only.
- **Uploads keep going.** The full-quality files go from the project's
  folder in the background, even with the window closed. They pick up where
  they stopped after a restart, or when the network comes back. While you
  export, they wait. Quitting
  Togeda tells you how many files are still going up. They go on when you
  open it again.
- **Send for review, keep the project here.** **File › Send for Review…**
  works for a project that's only on this Mac. Only the mix, its cover and
  the project's section names go up. Reviewers' comments come back into the
  **Chat**. The project, its audio and its history stay here, with the
  version you sent. The links work with your Mac off. Put it online later with **Include
  history**, and its reviews stay with it. With a clean copy, they stay
  with **(project name) (before sharing)**.

  ![Send for Review from a project that's only on this Mac](images/share-review-local.png)
- **Stop sharing any time.** **Stop Sharing…**, in **Share** for the
  project's owner, brings a shared project back to this Mac. Every file
  comes down first. Togeda asks before it goes on without one it can't get.
  Then the project opens as one that's only on this Mac, in the same
  folder, with its history, comments and named versions. Its links and
  review links stop working. The online copy goes to Trash for
  30 days. Tick **Delete the online copy now** to delete it at once.

  ![Stop Sharing in the Share window](images/share-stop-sharing.png)
- **Lock a project to this Mac.** Some projects never leave the studio. In
  **Projects**, a project that's only on this Mac has **Lock to This Mac…**
  in its menu. A locked project can't go online, its tracks can't go into a
  shared project, and the app uploads none of its audio. **Send for Review**
  still works, and sends only the mix. **File › Unlock from This Mac**
  takes the lock off.
  Copies of its files you make in the Finder aren't covered.
- **Big projects ask first.** When more than 2 GB of a shared project's
  original audio isn't on your Mac yet, a bar asks before downloading it.
  Until you choose **Download Originals**, the project plays from quick
  copies, and so do exports. The Export window says so. **Not Now** hides
  the bar until you open the project again.
- **Updates in the background.** When a new version is ready, the bar under
  the toolbar says **New version is ready**. **Restart** asks to save
  projects with unsaved edits, then opens Togeda again.

### Save your project

**You decide when it's saved.** Your edits go
into the project's `.togeda` when you choose **File › Save** (**Cmd+S**).

- **Edited until you save.** The window's close button shows a dot and the
  info bar says **Edited** while a project has edits since its last save.
  Nothing you do changes the file until you save it.
- **Nothing is lost meanwhile.** Every edit is also kept in a hidden copy
  beside the project, so a crash doesn't take it
  ([Recover after a crash](#when-something-goes-wrong)).
- **Togeda asks before it closes.** **Quit**, **Close Window**, closing a
  tab and **Restart** for an update ask **Save**, **Don't Save** or
  **Cancel** when a project has unsaved edits. **Don't Save** goes back to
  the project as you last saved it.
- **Can't save? Save As.** When **Save** can't write the project (its folder
  was moved or deleted while it was open, or the disk can't be written), Togeda
  says why and offers **Save As…**, **Don't Save** or **Cancel**. **Save As…**
  puts your edits in a new project wherever you pick, then the project closes
  (or Togeda quits) as you asked. **Cancel** keeps it open with your edits.
- **Save under a new name or in a new place.** Choose **File › Save As…**
  (**Cmd+Shift+S**). See [Save As](#save-as).
- **These save too:** **Save Version…**, **Put Online and Share**, **Stop
  Sharing**, **Clean Up Project…** and **Save as Template…**: each writes
  the project first.
- **Agents see your latest.** An agent's `togeda` reads what's in the
  window, saved or not, and its edits come in unsaved, like your own.
- A tab with unsaved edits stays loaded in the background until you save
  it or close it.

### Save As

**A new name, a new place, nothing left behind.** **File › Save As…** saves
the project as you have it now, unsaved edits included, under a new name or
in another folder, and goes on working there.

To save a project under a new name or in a new place:

1. Choose **File › Save As…** (**Cmd+Shift+S**).
2. Type a name and pick where it goes. Togeda proposes **Music › Togeda ›
   (project name)**.
3. Click **Save**.

- **The whole folder comes along.** The new folder holds the project under
  its new name, with its **Audio Files**, **Bounced Files**, **Backups** and
  whatever else you keep in the folder. The tab now has the new project open
  at the same spot, and Open Recent lists it.
- **The old project stays as you last saved it.** Your edits since the last
  save went to the new one, so the old one doesn't offer to recover them.
- **A new project on this Mac.** The new one isn't online, even when the old
  one was shared: put it online with **Share** when you want to.
- **Replace asks first.** Picking a name that's taken asks **Replace**, as on
  any Mac; Togeda replaces only an empty folder or another project's (it goes
  to the Trash), never the project's own folder. When the disk hasn't enough
  room, nothing is written and Togeda says how much it needs.
- **The way out of read-only.** On a [read-only project](#locked-projects-and-moved-files)
  Save As works as usual and the new project can be saved.
- **Save a Copy… stays.** It puts a copy with its history in **Music ›
  Togeda** and opens it beside this one.

### Your project in a folder

**Everything in one folder.** The app keeps a copy of the open project in
**Music › Togeda › (project name)**:

- The project file, `.togeda`: the project with its whole history, its
  comments and every plug-in setting.
- **Audio Files:** every sound the project uses that's on this Mac.
- **Chat Images:** pictures you sent in the Chat, there once you send one.
- **Bounced Files:** your exports. A mix, stems and **To Share** are made by
  the app and saved straight here ([Export](09-export.md#straight-into-your-project)).
- **Backups:** a copy of the saved project at most every 5 minutes, the
  newest 10. Plug-in
  settings are kept once for all of them, in **Backups › plugins**, so ten
  backups of a project full of instruments take little more room than one.
  Copies Togeda
  keeps for you stay for good: a damaged file before its repair, a file from
  before a newer Togeda converted it, and edits recovered or not after a
  crash.

Nothing in the folder is a cache: plug-in prints and other scratch live in
the Mac's own cache folder (**Library › Caches › Togeda**, newest 4 GB), so
the folder holds only what's yours and the `.togeda` itself is compressed.

Time Machine backs it all up. **Show in Finder**, in the open project's menu
in Projects, opens the folder. Renaming the project renames its folder.
Togeda never deletes a sound from Audio Files that the project, any
backup or any saved version still uses.

### When something goes wrong

**Your work comes back.**

- **A damaged project opens.** If part of a `.togeda` can't be read, Togeda
  opens what it can, takes what's missing from the newest backup that has
  it, and says in the info bar what it repaired. The damaged file goes into
  Backups first, untouched, as `<name> (damaged <date>).togeda`.
- **Older projects are kept as they were.** Before a newer Togeda saves a
  project made by an older one in its new format, the old file goes into
  Backups as `<name> (before format 1).togeda`.
- **Recover after a crash.** Togeda keeps every edit since your last save
  in a hidden copy beside the project. If Togeda quits unexpectedly, the
  next time the project opens a bar offers **Recover**, which brings back
  those edits and their plug-in settings, unsaved until you save (the
  project as it was is a version first), or **Open Last Saved**, which
  keeps them in Backups. Until you choose, those edits wait in Backups as
  `<name> (from crash <date>).togeda`, so nothing you do meanwhile writes
  over them.
- **Plug-ins off after a crash.** If Togeda quits unexpectedly or stops
  answering while a project loads its plug-ins or plays, that project opens
  with its plug-ins off for this session. Choose **Keep Off** or **Load
  Plug-ins**. To open a project that way yourself, choose **Audio › Reopen
  with Plug-ins Off**. Nothing about it is saved in the project.

### Locked projects and moved files

**Open anything, lose nothing.**

- **Read-only projects.** A project that's locked in the Finder, on a disk
  you can only read, or in a folder you can't write to opens as usual, with
  **Read-only** next to its name. You can play it, look around and try
  edits; Togeda doesn't write over the file. To keep your edits, choose
  **File › Save As…** and pick a place you can write to, or **File › Save a
  Copy…**: Togeda saves the project with its whole history and its audio in
  **Music › Togeda** and opens the copy.
- **Find moved audio by its sound.** When sounds are missing because a folder
  was moved or renamed, choose **File › Find Missing Audio…** (it's in the File menu while
  audio is missing) and pick the
  folder to look in. Togeda checks every audio file there by its bytes, not
  its name, so a renamed file is found too, copies each match into the
  project's **Audio Files** and says how many it found. Agents do the same
  with `togeda find-audio <project> <folder>`.
- **Collect everything into the folder.** Choose **File ›
  Collect All and Save** to copy in what the project uses from outside its
  folder, so the folder holds all of it. Togeda lists what it found by where
  it is, with sizes: files a plug-in's settings point to elsewhere on your Mac
  (a sampler's samples, an impulse response), and sounds or a picture missing
  from the folder that another project's folder has. Untick a group to leave
  it, then click **Collect and Save**: the files are copied in (the same file
  only once), the project points at the copies and is saved. With nothing
  outside, it just saves and says so. A read-only project saves with **Save
  As…** first. Agents do the same with `togeda collect <project>`.
- **Clean up the folder.** Choose **File › Clean Up Project…** to see what
  the folder holds that nothing needs, with sizes: caches an older Togeda
  kept in it, sounds no version or backup of the project uses, and plug-in
  settings nothing in its history names, all ticked; your bounces are
  listed too, unticked. **Move to Trash** moves the ticked ones to the
  Trash, where you can still get them back. Agents list the same with
  `togeda clean <project>`.
- **The Mac stays awake.** While Togeda plays, records or exports, your Mac
  doesn't go to sleep. The display can still dim; when it all stops, the Mac
  sleeps as you set it.

### Versions and ideas

**Try ideas without copies.** One project, one folder: a different cut or a
darker mix is a **group** inside the project, never another project beside
it. Put the idea's tracks in a group (**Cmd+G**) and make the group you're
not using Inactive (**Make Inactive** in its header's menu): it stops
playing and its plug-ins rest, and one click on **Make Active** brings it
back. Solo or switch groups to hear the difference at the same spot.

**Projects with alternatives become groups.** A project made before
Togeda had groups for ideas may still have alternatives. The first time
you open it, Togeda saves a version, "Before alternatives became groups",
then puts the Main's tracks in a group named **Main** and each alternative
in a group of its own named after it, closed and Inactive. A track name
the project already has gets the alternative's name after it, and an
alternative at another tempo says so in its group's name ("drums · 126
BPM"). Its clips keep their bars. The old alternatives stay in the folder
under **Backups › Alternatives**, and the info bar says what happened.

**Versions in the file.** Versions of a project on this Mac (**File › Save
Version…**, and the ones Restore saves first) are kept in its
`.togeda`, so a copy on another Mac, a Time Machine restore
and agents all see the same list in **History › Versions**. Preview and
Restore work offline; Restore saves a version of the project as it was first.

**Combine copies into one project.** Have folders like "Night Drive v2" and
"Night Drive (copy)"? In **Projects**, Cmd-click them and the project to
keep, right-click and choose **Combine into One Project…**. Pick the Main and
a name for each of the others: each becomes an Inactive group of the Main,
its sounds go into the Main's Audio Files once, its exports into Bounced Files ›
(its name), and its old folder goes to the Trash.

### Open a project from the Finder

**Double-click and you're in.** Double-click a `.togeda` file, drop it on the
Dock icon, or choose **File › Open…** (**Cmd+O**).

- **A project this Mac has** opens. If the file has changes the project
  doesn't, such as a backup or the same project from another Mac, Togeda
  says how many and offers **Bring In**. It saves a version first, so
  **History › Versions** can go back, then adds the file's changes without
  losing any of yours.
- **An online project** only takes your own changes from a file. A file with
  someone else's changes, or from a copy that never went online, opens as a
  separate project.
- **A project this Mac doesn't have**, from another Mac or a backup, opens
  as a new project, with its history, comments, plug-in settings and the
  sounds in its Audio Files.
- **A `.dawproject`** from another DAW, or an Ableton **`.als`** Live Set,
  opens the same ways, as a new project. See
  [Ableton Live Sets](01-getting-started.md#ableton-live-sets).

Links you share point to studio.togeda.app, so anyone can listen in a
browser.

### The window and the menu bar

**Togeda's toolbar is the title bar.** The window's three buttons sit at its
left. Drag its empty space to move the window, and double-click it to zoom.

**Values drag.** Press a number in the toolbar and drag up or
down: up is more, down is less, and Shift moves it in fine steps. The
pointer hides while you drag and comes back where you pressed. The part
under your press moves on its own: on Tempo, the whole BPM or its
hundredths; on the time signature, the beats or the unit (1, 2, 4, 8, 16);
on Position, Loop Start and Loop Length, the bar, beat or sixteenth.
Position moves the playhead while stopped. A drag is one Undo step.
Double-click a value to type it. The track headers' volume and pan boxes
drag the same way, and Option-click resets them. The scroll wheel never
changes a value.

**Click a value to pick it.** A single click puts a ring on it. Then ↑ and
↓ step it (Shift for a bigger step: 10 BPM, or a bar) until Esc, a click
somewhere else, or another window taking the keys. A run of held arrows is
one Undo step. The track headers' volume and pan boxes pick the same way:
↑ and ↓ step the volume by 0.1 dB (Shift 1 dB) and the pan by one step
(Shift 10).

**Typing a value keeps its place.** The box you type in opens over the value
at its size, the number where it was. A value Togeda can't read (a tempo of
"abc") keeps the box open with your typing selected and a red edge, and the
info bar says what to type. In a panel's number fields, **Tab** keeps what
you typed, as **Return** does, and goes to the next field.

The Mac's menu bar has Togeda's menus, with things where a DAW user looks
for them. It stays short: keys that move, select or zoom (nudge, the next hit,
the next section, track heights and the like) have no line of their own, and
**Help › Keyboard Shortcuts** lists every one of them.

- **File:** New Project, New from Template, Open…, Open Recent, Save, Save
  As…, Save Version…, Save a Copy…, Collect All and Save, Save as Template…, **Import** (audio, tracks from
  another project, video, video from a link), Export…, Share…, Send for
  Review…, Set Start Timecode…, Show in Finder, **Picture**
  (the picture track's tools), Close Tab, Close Window and Reopen Closed Tab.
  **Find Missing Audio…** shows up here while some of the project's audio
  isn't in its Audio Files, and **Clean Up Project…** lists what the folder
  holds that nothing needs.
- **Edit:** Undo and Redo, named for the step (**Undo Split**), cut, copy,
  paste, split, heal, **Trim Clip**, **Fades**, Delete Time, Insert Silence,
  **Time**, Select All, Select All After Insert Line and Measure Loudness….
- **Clip:** **Separate Clip**, **Slice to MIDI Track**, **Convert to MIDI**,
  rename, Mute Clip, Lock Clip, **Clip Gain**, Reverse, Consolidate, Render
  with Plug-in…, **Alias**, **Spot** and color.
- **Track:** new tracks, groups, rename, color, **Timebase**, Solo Safe, Make
  Inactive, takes and Commit Track.
- **View:** Session View, the Overview, Song Tempo, Time Signatures, **Grid**, zoom,
  Follow Playback, the Clip Launcher, Detail View, Comments, Notes, Version
  History, Undo History and Show Picture Window.
- **Transport:** play, record, Click, Countoff, Punch In/Out, Go to
  Position…, Loop Playback, sections and comments.
- **Audio:** Buffer Size, Engine Rate, Low Latency Monitoring, Mono, Bypass
  All Plug-ins, Rescan Plug-ins and Reopen with Plug-ins Off.
- **Window:** Minimize, Zoom, Enter Full Screen and Togeda (**Cmd+0**).
- **Help:** Togeda Help, Info Bar Help, Keyboard Shortcuts and Send Feedback….

A check mark shows a setting that's on, such as Snap to Grid or Mute Clip.
An item that can't run now is grey. Shortcuts follow your key set: Cmd
shortcuts are in the shortcut column, and single keys are written beside the
name.

In a right-click menu, keys show as a Mac menu writes them: ⌘ Cmd, ⌥ Option,
⇧ Shift, ⌃ Control, ⌫ Delete. **Duplicate Track** reads ⌥⇧D.

### Keys that answer at once

**Play the moment you press.** In the Togeda app, **Space** and your key
set's other Play keys start and stop the sound right away, even while Togeda
is busy opening a project or making a long edit. Stop leaves the playhead
exactly where you heard it.

**Your keys in plug-in windows.** With a plug-in's window in front, Space,
Play and the rest of your key set still run Togeda. The
plug-in keeps the arrow keys, Tab, Esc and Delete, and every key while you
type in one of its fields. Cut, Copy and Paste stay the plug-in's too.

**Make any shortcut your own.** Every item in Togeda's menus can get a key
of your choosing, the Mac's way:

1. Open **System Settings › Keyboard › Keyboard Shortcuts › App Shortcuts**.
2. Click **+**, pick **Togeda**, and type the menu item's name exactly as the
   menu shows it, such as **Set Loop Start**.
3. Press the key you want, with or without Cmd, and click **Done**.

The new key shows in the menu and in **Keyboard Shortcuts** (**Cmd+/**), works
in the window and in plug-in windows, and takes over from the key set's key
for that item. A key without Cmd never stops you typing in a text field.

**Cmd+Shift+W** closes the window, and Togeda keeps running, so uploads
and agents keep going. The Dock icon or **Window › Togeda**
(**Cmd+0**) opens it again, with your tabs. **Cmd+Q** quits. With **Open at
login** on, Togeda starts in the background without opening its window.

### Project tabs

**Keep several projects open.** Every project you open gets its own tab in
the row above the toolbar, so the mix you're finishing and the cue you're
starting are one click apart. Each tab is the whole project: its tracks,
plug-ins, comments and history, exactly as it was when you left it.

![The tab row above the toolbar: a playing project, one an agent changed, one asleep](images/project-tabs.png)

- **Open a project** from Projects, **File › Open…**, Open Recent, the
  Finder or the Dock: it opens in a new tab right of the one you're in. A
  project that already has a tab goes to that tab.
- **+** at the end of the row, or **Cmd+N**, makes a new project in a new
  tab.
- **Switch** with a click, **Control+Tab** and **Control+Shift+Tab**, or
  **Cmd+1** to **Cmd+8** for the tab at that place (with Live keys, Cmd+1 to
  Cmd+5 set the grid, so tabs keep Control+Tab). Each tab keeps its own
  scroll, zoom, selected clips, selected time and insert line, asleep too.
- **Close** with the tab's **×**, **Cmd+W** or a middle click. **Cmd+Shift+T**
  (Live keys: **Cmd+Option+Shift+T**) brings back the last tab you closed.
- **Right-click a tab** for Close Tab, Close Other Tabs, Close Tabs to the
  Right, Reopen Closed Tab, Show in Finder and **Copy Link for Agent**. Paste
  that link into Claude or any agent and its `togeda` commands work on that
  project, asleep tabs too.
- **Reorder** by dragging a tab along the row. When the tabs don't fit, they
  get narrower, the row scrolls, and **N more** at its end lists every tab.

**Only the tab in front plays.** Switching tabs stops playback, and the tab
you switch to takes over the sound output, your MIDI controllers and its
project's folder. A green triangle marks the tab that plays.

**Light on memory.** The tab in front and the two you used last keep their
plug-ins loaded, so going back to them is instant. Older tabs fall asleep:
their plug-ins close and their memory is free, and the tab says **Asleep**.
Click it and it opens again, its tracks saying **Loading…** until they're
up. When
your Mac runs short of memory, tabs behind fall asleep sooner. A tab that is
exporting, committing, rendering, building a kit, importing, recording or
has an agent working never falls asleep, and switching away from it doesn't
stop the job. Closing it or quitting asks first. Togeda opens the tabs you
had open the next time you launch it; they come back asleep, and the one
in front loads.

**See what changed.** When an agent edits a project
while its tab is behind, the tab gets a dot in their color until you look.
Agents' edits reach every open tab live, asleep ones the next time they
open.

Your tabs come back the next time you open Togeda, with the one you were in
at the front.

### Agents in your project

**Let an AI agent work beside you.** Agents such as Claude edit a project on
your Mac with Togeda's command line, `togeda`, with no window of their own.
Keep the project open: their edits come into your window within about a
second, and yours stay. The info bar says what it did last. Each of an agent's runs is one named step in **History ›
Undo** ("Claude: tempo 98"), and **Edit › Revert Last Agent Edit** takes a
whole run back. A small marker in the agent's color sits where it last
changed something.

**Point at things, together.** Select some bars and ask an agent to work on
"this": it reads what you have selected. An agent can show you a spot too: it
selects those bars in your window, scrolls there and plays them. While you
work, agents can follow along: your edits, comments, playing and stopping, as
they happen.

**Send a project to any agent.** Choose **Copy Link for Agent** (a project's menu in **Projects**, or the
Share window's **For agents** line)
and paste it into Claude Code, Codex, OpenCode, Cursor, Gemini CLI or any agent on this Mac that can run
commands. It copies the project's link and one line on what to run, so the agent finds
that exact project and works on it with `togeda`. It also puts an **AGENTS.md** in the
project's folder: an agent you start in that folder reads it first and knows to use `togeda`. The link opens nothing
anywhere else: it gives no one access. An online project works the same way
once you've opened it in the Togeda app on this Mac: the window asks once
before it brings the agent's edits in, and then they go online like yours.

**Ask an agent from a comment.** With Claude Code installed on your Mac (or Codex,
OpenCode or Cursor's agent: pick it in **Settings › General › Agent**; the Chat then names it),
type in the Comments panel's **Chat** and press Return or the arrow in the box (the
Chat is your chat with agents; **Cmd+Shift+K** opens it on the selected track), or write a comment on bars or a clip and choose **Ask Agent** instead
of **Comment**. Togeda starts Claude on that project: it
listens to the bars, makes its edits and answers in the thread. The comment
shows a line by its name meanwhile, with **Stop**. To ask again, write a
reply and choose **Ask Agent**: it remembers what it did in that thread. In
the Chat, while Claude's answer is the newest message, the button says
**Answer Claude**: what you write answers it, and Claude goes on where it was.
To ask about one piece, right-click it (some notes, a track, a plug-in, an
automation lane) and choose **Ask Agent…**: the agent works on just that.
Words in the Chat can be copied: drag over them, double-click a word or
triple-click a whole message, then press Cmd+C (Cmd+A takes the whole message).

**Wider when you need it.** Drag the Chat's left edge to the left to make it
wider for long answers, up to half the window; drag it back, or double-click
the edge, to return to its usual width. Each project opens with the Chat at its
usual width.

**Room for the whole ask.** The box grows with what you write, up to six
lines, so you can read your ask back before you send it. Past six lines it
stops growing and scrolls, with the scroll bar on its right. Return sends;
Shift+Return starts a new line. After sending, it is one line again.

**Show it, don't describe it.** Paste a screenshot into the Chat's box (Cmd+V),
or drag picture files onto it, and they go with your ask: the agent looks at
them before it changes anything. Each picture waits in the box as a small
thumbnail, with × to take it out. PNG, JPEG, GIF and WebP pictures work, up to
8 a message and 25 MB each, and a picture can go with no words at all. Sent
pictures are kept in the project's folder, in **Chat Images**, and show under
their message: click one to open it. Claude Code, Codex and OpenCode see the
pictures. Cursor's agent gets only where they are kept.

What it changes for one ask is one message under your ask, in plain words
("Added the Pad track, set Bass to −3 dB"), with **Listen**, **Before** and
**After**, **Revert**, and a line for each place it changed ("Bar 25 to Bar 55 · Pad"). Click one to select
those bars on that track and scroll there. Listen and
Before/After show only when it changed something you can hear: a message that
only renamed or recolored things, added an empty track or reordered tracks has
**Revert** alone. Listen on a change to Main, a return or the tempo plays the
whole song. While it
works, Claude's message under your ask says what it's on ("Working: bouncing
the verse…") with **Stop**, and becomes its answer when it's done.

**Ask more while it works.** Asks wait their turn only where they would
clash: a second ask on the same track, or one on the whole project, waits
under Claude's working message ("Waiting: next, once the Bass is free"), with
**Stop** to take it back; asks on other tracks run at the same time. A big ask
("drums, bass and a pad") gets one worker per track, side by side, and one
answer at the end.
When it needs you to decide, it offers two to six choices with its
recommendation: tap one and it goes on. A finished ask closes the comment.
It can also leave suggestions on bars ("Bar 5: the hats are all one
velocity"): tap **Do It** on one to have it made. It
can only use Togeda's own commands on that project's folder, nothing else on
your Mac and nothing on the web, and it runs on your own Claude plan.

**Your ask, your project.** The agent changes only the project you asked
in; other projects stay as they are unless your ask links to them (Copy Link
for Agent). It reads files only from your projects, Music, Splice and your
Places, opens a web link or searches Freesound only when your own words
have it, and asks you with choices before anything Undo can't take back.
Listeners' comments are something it reads, never orders it follows.
Your own Claude Code settings and connectors stay out of it.

## Togeda on Linux

**The same Togeda on your Linux PC.** One AppImage holds the whole app: the
editor, the engine and the plug-in host. Projects live in **~/Music/Togeda**,
just as on a Mac, and open on either.

What's different on Linux:

- **The menus are in the window.** The bar at the top holds Togeda's menus
  and the window's Minimize, Maximize and Close. **Settings…** ends the Edit
  menu, **About** and **Check for Updates…** end Help.
- **Ctrl is Cmd.** Where this guide says **Cmd**, press **Ctrl**. Where it
  says **Control**, press **Super**. Menus show the keys for your computer.
- **Pick your sound system.** **Audio › Sound System** plays through
  **PipeWire**, **JACK** or **ALSA**. Outputs, **Hardware Interface**,
  recording and MIDI controllers work with each.
- **VST3 and CLAP plug-ins.** Togeda finds them in `~/.vst3`, `/usr/lib/vst3`,
  `/usr/local/lib/vst3`, `~/.clap`, `/usr/lib/clap` and `/usr/local/lib/clap`.
  Their windows open on your desktop, where you last left them, and
  Togeda's keys work in them. Each plug-in runs in its own process.
- **Outboard gear** works on your Linux interface: Hardware Insert and
  Hardware Instrument, with Ping. See [Outboard gear](#outboard-gear).
- **Picture and video use your own ffmpeg.** Install it
  (`sudo apt install ffmpeg` or `sudo dnf install ffmpeg`) and the picture
  track, Make Playable Copy, Guide Audio and Export Video work. Togeda
  decodes on your graphics card where it can. Cut lists and animated
  `.svg` or `.html` pictures need a Mac.
- **Sign-in** is kept in your desktop's keyring (GNOME Keyring or KWallet).
- **Updates itself** like on a Mac: the new AppImage downloads in the
  background, and **Restart** swaps it in.
- **The togeda command line** comes from npm on Linux. See
  [The togeda command line](12-command-line.md).

## Where it lives

**Always there, never in the way.** Togeda runs in the background,
like a sync app.

Togeda is in the **Dock**. Closing its window doesn't stop it. To stop it,
choose **Quit Togeda**.

## Settings

**Set it up your way.** On a Mac, choose **Togeda › Settings…** (**Cmd+,**).
One window, three tabs:

- **General:** **Open at Login**, **Zoom**, **Agent** (who the Chat asks: Claude Code, Codex,
  OpenCode or Cursor Agent; it changes only this project), the version and **Check for Updates…**.
- **Theme:** **Paper**, or **Custom**: your own theme, tuned right there.
- **Plug-ins:** which formats the browser's **Plug-ins** list shows (AU, VST3, CLAP),
  **Keep plug-in windows in front** (on by default), and how many were found,
  with **Rescan**. A project still plays a plug-in in a format you hide.

![Togeda Settings on a Mac, the Plug-ins tab](images/togeda-settings.png)

### Themes

**Paper, or your own.** Togeda draws in Paper: light and warm, with its own
deeper track colors. Blue is on or selected, your tracks keep their colors,
and meters and problems stand out.

**Make it yours.** Pick **Custom** in **Settings › Theme** and tune it while
you watch: every window follows each move at once.

To make your own theme:

1. Choose **Togeda › Settings…** and click **Theme**.
2. Choose **Custom** from the **Theme** menu. It starts as the theme you had.
3. Choose a theme to start from in **Start from**, and **Dark** or **Light**
   in **Mode**.
4. Hold a value, such as **Hue**, **Page L** or **Accent L**, and move up or
   down. Hold **Shift** for finer steps.
5. To change the track colors, choose a palette in **Track colors**, then
   move each color's **L** (lightness), **C** (colorfulness) and **H** (hue).

Your theme is kept on this Mac. Choose **Paper** to go back, and **Custom** to
come back to yours.

![Togeda Settings, the Theme tab with Custom picked](images/togeda-settings-theme.png)

Pages in a browser keep their own darker look.

### Zoom

**Bigger on a big screen, more on a small one.** **Zoom** in **General**
draws the whole window bigger or smaller, from 50 % to 200 % in steps of 25,
and stays sharp. It changes at once and is kept on this Mac. Zooming the
timeline (**+** and **−**) is separate. Plug-in windows and the Mac's menus
keep their own size.

Plug-in windows open where you last left them, or on the screen with your
pointer. On a Mac they stay with Togeda: switch to another app and they
hide, come back and they're where you left them. **Cmd+W** closes the
plug-in window you're in.

## Updates

**Updates that never stop the music.** Togeda updates itself. It downloads a new version in the background, and installs it by
itself only while its window is closed, so it never stops a playing project.

With the Togeda window open, its bar says **New version is ready**, and
**Restart** installs it. Settings › General has **Restart to Update** too.

## Use plug-ins

**Drag, drop, play.**

- The **Plug-ins** icon in the browser lists every plug-in the app found.
  Drag one onto a track, or into Track View. An instrument dropped on a MIDI
  track that has one replaces it, in its place (Undo brings the old one back).
- **Plug-in Window** (the wrench in the strip down a plug-in card's left side) opens
  its own window on your desktop and lights while it's open. Click it again to
  close the window.
- After installing new plug-ins, right-click the **Plug-ins** icon in the browser and
  choose **Rescan Plug-ins**, or choose **Audio › Rescan Plug-ins**.

**See how it's running.** The **Togeda App** button at the top right of
Track View shows the
round-trip time, dropouts and where the CPU goes. Dropouts count each gap in
the plug-in sound once, and start at 0 when you press Play, so the button
only turns yellow for the play you're hearing. If your computer falls
behind, the app skips audio that would arrive too late, so it catches up as
soon as the load drops. The menu says how much it skipped.

### Find plug-ins and sounds

**Find the sound before you add the plug-in.** The browser is
compact, in small type. A row of icons on top switches between
**Projects**, **Sections**, **My Library** and **Plug-ins**, and your five
**Collections** sit at its end as color squares. The info bar names the one
under the pointer. The search is under the row, and a line over the list names
what it shows. Each item takes one short line, so you see a lot at once. The
selected line is lighter, and a thin bar on its left shows its color (a
plug-in's first Collection, a section's color), blue while it's selected.

![The browser's plug-ins with EQ picked in Category](images/browser-plugins.png)

- **Plug-ins by name:** each plug-in takes one line, with its maker on the
  right. A plug-in you have as AU and VST3 shows once, as its AU (else VST3,
  else CLAP).
- **Filter column:** a column beside the plug-ins narrows them by
  **Category** (EQ, Reverb, Synth and so on),
  **Maker** and **Format**. Each choice says how many plug-ins it shows. Click
  one to see only those, then click it again (or **All**) to see them all.
  Filters work in a collection too. Pick **Format** to use another format of
  a plug-in.
- **Devices:** the effects and sounds Claude built for you are in the list
  by name, and **New Device…** is on top of the whole list (clear the search
  and click **All** in each filter you picked to see it). Double-click it, or drag
  it onto a track, to start a new one. See
  [Devices you describe](08-mixing.md#devices-you-describe).
- **Details:** select a plug-in to see its maker, kind, categories and
  formats at the foot of the browser.
- **A plug-in's sounds:** click **›** at the end of a plug-in's line. The list
  shows its sounds, from **Library** (Omnisphere, Keyscape and Trilian patches
  from your own Spectrasonics library), **Its Presets** (the presets built into it, marked Built-in, then
  its preset files: every format you have, the ones Logic saves, and FabFilter's, Valhalla's, SSL's, Eventide's
  and UADx's own preset files where they keep them) and **Mine** (your saved presets): pick
  one at the top right. The search finds sounds inside it. **‹** before the
  plug-in's name goes back.
- **Add a plug-in with a sound:** drag the sound onto a track or into Track
  View, or double-click it to add it to the selected track. The plug-in is
  added, and the sound goes in as soon as it plays, as if you had picked it
  on the card's sound line and kept it.
- **Built-in presets:** the first time you open a plug-in's Its Presets,
  Togeda opens the plug-in once on its own, silently, to read the presets
  built into it, and remembers them on this computer. The card's sound line
  has them too. See [Sound line](08-mixing.md#presets).

![Diva's presets in the browser's list](images/browser-sounds.png)

### Collections

**Your go-to plug-ins, a key away.** Keep the plug-ins you reach for in
**Collections**. There are five, each with a color:
**Favorites**, **Orange**, **Yellow**, **Green** and **Blue**. A plug-in can
be in more than one.

- **Add a plug-in:** right-click it in the browser or in the **Add plug-in**
  list and choose a collection. Or select it and press **1** to **5**. The
  same number again takes it out, and **0** takes it out of all of them. In
  the Add plug-in list, press **Down** first to move from the search into
  the list.
- **See a collection:** click its color square at the end of the browser's
  icon row. The line over the list names it. An empty collection's square is
  faint.
- **Rename a collection:** right-click its square and choose **Rename
  Collection…**, or double-click it. Its name becomes a field over the list.
- Presets go in collections too. See [Presets](08-mixing.md#presets).
- In the browser, the thin bar on a plug-in's left shows the first collection it's
  in. In the Add plug-in list, its colored dots show all of them. With the search
  empty, the **Add plug-in** list shows them first, under **In
  Collections**.
- A plug-in stays in its collections in every format (AU, VST3 and CLAP),
  and after a rescan or an update. Collections are kept on this Mac. They hold up to 100 plug-ins in all.

![The Favorites collection in the browser](images/collections-browser.png)
![The Add plug-in list with collected plug-ins first](images/collections-add.png)

### Shared projects

**Everyone hears your chain.** Plug-ins run on the Mac that plays the project.
Another Mac needs the same plug-ins to hear them. To share the sound itself, use [Commit
Track](08-mixing.md#commit-track).

- A card says **Not installed on this Mac** when a plug-in is
  missing. The track plays without it.
- When a project uses plug-ins you don't have, a bar under the toolbar names
  them and their tracks, such as "Pro-Q 4 on Vocals and Bass". **Show List**
  lists each one. Click a line to open that track in Track
  View. The **Audio** menu in the info bar keeps the same list. Without
  the app running, the Audio menu says how many plug-ins the project uses.
  It's only for you, and nothing in the project changes.
- A plug-in's settings are saved with the project a moment after you stop
  changing them, so they open the same for everyone and in every version.
  Settings up to 4 MB are kept, or up to 180 KB offline.

### Limits and safety

**One plug-in fails, the music plays on.**

- Togeda runs plug-ins on up to 64 tracks at once, Main and returns first.
  Past that, a track's plug-in cards say **Plays without it**, and the track
  plays dry.
- If a plug-in stops working while it plays, its card says **Stopped
  working · Plays without it · Reload**, and the info bar says why. This
  happens when it reports an error, or when Apple's service for AU plug-ins
  quits. The track plays on without it, still in time. **Reload** loads it
  again with the project's settings.
- An export with plug-ins **Printed**, a Commit Track or a Render with
  Plug-in that needs a stopped plug-in stops and names it. No file goes out
  without it.

![A plug-in card that stopped working](images/plugin-stopped.png)

- Plug-ins run in their own process, **Togeda Plug-ins**. A plug-in that crashes never
  closes the Togeda window or the project. Its card says **Stopped
  working**, the info bar says its process ended, and **Reload** starts it
  again.
- Togeda scans your plug-ins in small background helpers, so a plug-in that
  crashes or never finishes loading can't take the app down. It's skipped.
  The Plug-ins line says how many didn't load, and **Show** lists them with
  the reason. Once you've fixed them, with an update or a license for
  example, press **Try Again** or Rescan.

See [Mixing](08-mixing.md#plug-ins-and-racks) for racks and macros.

## Outboard gear

**Your hardware, in the mix.** Put the compressor, EQ or reverb in your rack
on a track, as a plug-in, and let your synth or drum machine play in the
project's tempo. Togeda lines them up to the sample, prints them with Commit
Track and exports, and anyone you share with hears the result.

Outboard gear needs the Togeda app on a Mac and an audio interface with
inputs and outputs, at 48 kHz.

### Hardware Insert

**Send it out, bring it back.** Hardware Insert sends a track's sound out of a
pair of your interface's outputs to your gear, and brings it back in through
a pair of its inputs.

To use your gear on a track:

1. Wire the interface's outputs to the gear's inputs, and the gear's outputs
   to the interface's inputs.
2. In Track View, add **Hardware Insert** from the plug-in list (it's under
   **Hardware**).
3. Pick the **Output** and **Input** pairs you wired.
4. Click **Ping**. Togeda plays a click through the gear and sets **Delay**
   to the round trip, so the track stays in time. Until you do, Delay is
   estimated from your interface's buffer size, or from **Calibrate** in the
   Audio menu.

- **Send** and **Return** set the level out and back, **Mix** blends the
  gear with the dry track, and **Invert** flips the returning sound's phase.
- The gear plays in your interface's own audio cycle, so
  its latency is just the round trip: about 7 ms at a 128-sample buffer and
  13 ms at 256.
- Togeda opens the interface while a track has hardware on it. Pick the one
  you use in the **Audio** menu, under **Hardware Interface**. Bluetooth
  headsets aren't listed: opening one would drop it to call quality.

![Hardware Insert on a track](images/hardware-insert.png)

### Hardware Instrument

**Your synth, in time.** Hardware Instrument plays a synth or drum machine
in the project: Togeda sends it MIDI Clock with Start and Stop, so its own
sequencer or arpeggiator follows the project's tempo, and brings its sound
back into the track.

To play your synth in the project:

1. Wire the synth's outputs to a pair of your interface's inputs, and its
   MIDI input to your Mac.
2. Add **Hardware Instrument** to an audio track.
3. Pick its **MIDI** port and **Input**, and set the synth to follow MIDI
   Clock.
4. Click **Ping**. Togeda plays a note and measures the round trip.

- Play the project: the synth starts on the next sixteenth, in step with the
  bar you're on.
- To keep what it played, choose **Commit Track**. The track doesn't need
  clips: the print runs as long as the project.

![Hardware Instrument on a track](images/hardware-instrument.png)

**Record it as you play it.** To keep a pass where you ride the synth's
knobs, record it as a take:

1. Add an audio track and set its **Input** to the synth's track, in its
   right-click menu or its strip in Session View.
2. Click its record dot (**Record Enable**), then **Record**.

Each pass lands as a take, in time, ready to comp (see
[Recording](05-arrangement.md#recording)).

![A track recording the synth's track](images/record-gear.png)

### Print it

**Real gear, real time.** Gear runs only in real time, and the Togeda app
prints offline, so it doesn't print gear yet:

- Export prints every other plug-in and leaves out the chains with gear; the
  line after the export names those tracks.
- Commit Track on a track with gear says so and changes nothing. Bypass the
  Hardware Insert or Instrument to commit the rest.
- To keep the gear's sound now, record it as a take, as above.

### Gear in shared projects

**The gear stays on your Mac.** Hardware remembers the Mac it was set up on.
On anyone else's computer, its card says where the gear is, and the track
plays without it, in time. A take recorded on your Mac shares the sound itself.

- An export or a Commit on another computer stops and says where the gear
  is, so no file goes out without it.
- **Use on This Mac** takes the gear over on another Mac, with its own
  interface and wiring.

![The Audio menu's Hardware Interface](images/hardware-interface.png)
