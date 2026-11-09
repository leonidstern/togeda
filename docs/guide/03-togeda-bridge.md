# Togeda Bridge

Browsers can't load plug-ins. Togeda Bridge hosts the plug-ins you already
own, **Audio Units** (Mac), **VST3** and **CLAP**, for Togeda. Their audio
goes to and from Togeda; their windows open on your desktop as usual.

- **Mac:** it's all one app, **Togeda**. Open it and it opens Togeda in its
  own window, with your plug-ins ready and no pairing code, even when the
  internet drops (see [Togeda on your Mac](#togeda-on-your-mac)). The same
  app runs your plug-ins for Togeda in any browser; there, Togeda calls it
  the **Togeda app**.
- **Windows:** Togeda Bridge is a small free app that runs next to your
  browser.

Bridge also brings in your [MIDI controllers](10-midi-controllers.md), prints
plug-ins into [exports](09-export.md) and [Commit
Track](08-mixing.md#commit-track), and lets Safari and Firefox use **Places**
(folders on your computer).

## Install

| | Download | Needs |
|---|---|---|
| Mac | [Togeda-Bridge-macos.zip](https://bridge.togeda.app/Togeda-Bridge-macos.zip) | macOS 12 or later, Apple silicon or Intel |
| Windows | [Togeda-Bridge-windows.zip](https://bridge.togeda.app/Togeda-Bridge-windows.zip) | Windows 10 (1903) or later, 64-bit |

- **Mac:** unzip, move **Togeda** to Applications and open it. The app is
  signed and notarized by Apple. An older **Togeda Bridge** app you already
  have updates itself into **Togeda**.
- **Windows:** unzip and run **Togeda Bridge.exe**. It is not code signed
  yet, so Windows SmartScreen asks first: choose **More info**, then **Run
  anyway**.

Until it runs, Track View and the browser's Plug-ins section show a
download link for your system: **Download Togeda for Mac** or **Download
Togeda Bridge for Windows**.

## Togeda on your Mac

**Togeda** is a normal Mac app with a Dock icon. Opening it opens a Togeda
window. You don't need an account to make music in the app: it opens your
last project, or a Demo Song the first time. Togeda asks you to sign in with
Google only when you share a project (**Share → Put Online and Share**); Apple's
sign-in sheet opens over the window, and after that the app stays signed in.
Everything works as on studio.togeda.app, and:

- **Plug-ins are ready at once.** The window needs no pairing and no code.
  The info bar says **Plug-ins · 214**, and the Audio menu shows how many
  were found, the CPU they take, any that stopped working, and **Rescan
  Plug-ins**.
- **No internet needed to keep working.** Your edits are saved on this Mac
  first and go out to everyone when you're back online.
- **Save Version, Move to Trash and presets work offline too.** A version
  saved with no internet shows **Waiting to upload** at the top of History
  and keeps the project exactly as it was when you saved it; a project moved to
  Trash moves at once; a preset you save loads straight away. They all go up
  by themselves when you're back online. Restoring an old version still
  needs the internet.
- **New projects stay on your Mac until you share them.** A project you make in
  the Togeda window says **Only on this computer** under its name and in
  Projects. Nothing about it goes to Togeda, not the project, its audio,
  comments or versions, until you open **Share** and choose **Put Online and
  Share**. From then on it works like every shared project, and every change
  goes up. Its folder in ~/Music/Togeda is its copy on disk meanwhile.
- **New versions** download quietly. When one is ready the bar under the
  toolbar says **New version is ready**; **Restart** saves everything and
  opens Togeda again.
- **Your project in a folder, like a Pro Tools session.** The app keeps a copy
  of the open project in **Music › Togeda › (project name)**: the project file
  (`.togeda`: the project with its whole history, its comments and every
  plug-in setting), **Audio Files** with every sound the project uses that's on
  this Mac, **Bounced Files**, and **Backups** (a copy at most every 5
  minutes, the newest 10). Time Machine backs it up. In the browser panel's
  Projects, the open project's menu has **Show in Finder**. Renaming the project
  renames its folder.
- **Open a project from the Finder.** Double-click a `.togeda`, drop it on the
  Dock icon, or choose **File › Open…** (Cmd+O). A project this Mac has opens,
  and if the file has changes the project doesn't (a backup, or the same project
  worked on another Mac), Togeda says how many and offers **Bring In**: it
  saves a version first, so **History › Versions** goes back, then adds the
  file's changes without losing any of yours. A project that's online only takes
  your own changes from a file; a file with someone else's changes, or from a
  copy that never went online, opens as a separate project instead. One from
  another Mac or a backup that this Mac doesn't have opens as a new project on this Mac,
  with its history, comments, plug-in settings and the sounds in its Audio
  Files. A `.dawproject` from another DAW opens the same ways and comes in as
  a new project.
- **Exports and Save to Computer** ask where to save the file, starting in the
  project's **Bounced Files**.
- **Links** you share still point to studio.togeda.app, so anyone can open
  them in a browser.

The window has no separate title bar: Togeda's toolbar is the title bar,
with the window's three buttons at its left. Drag its empty space to move
the window; double-click it to zoom. The Mac's menu bar has Togeda's menus, where Pro Tools
keeps the same things:

- **File:** New Project, Open…, Open Recent, Save Version…, **Import**
  (audio, DAWproject or AAF, tracks from another project, video), **Picture**
  (the picture track's tools), Export…, Share…, Send for Review…, New Album…,
  Project Settings… and Show in Finder (the project's folder).
- **Edit:** Undo and Redo (they name the step: **Undo Split**), cut, copy,
  paste, split, heal, consolidate, **Trim Clip**, **Fades**, Insert Silence,
  Delete Time, **Select** and **Automation**.
- **Clip:** rename, color, Mute Clip, Lock Clip, Clip Gain, Spot, quantize,
  Nudge, Reverse, Render with Plug-in…, Save to Computer….
- **Track:** new tracks, groups, rename, color, timebase, Solo Safe, Make
  Inactive, Protect Track, takes, Commit Track.
- **View:** Session View, Detail View, the Browser, Comments, Notes, Version
  History, Undo History, Automation, zoom, Track Height, **Grid** and
  **Position**.
- **Transport:** play, go to, sections (Go to Section lists them by name),
  comments, cut marks, Loop Playback.
- **Audio:** Playback Engine, Latency (Buffer Size in Native), Mono, Bypass All Plug-ins, Rescan
  Plug-ins, Missing Plug-ins…, MIDI Controllers… and MIDI Map Mode.
- **Window** and **Help:** Togeda (**Cmd+0**), Picture Window, Keep Plug-in
  Windows in Front; Togeda Guide, Keyboard Shortcuts, Send Feedback….

A check mark shows a setting that's on (Snap to Grid, Mute Clip), and an item
that can't run now is grey. Shortcuts follow your key set: Cmd shortcuts are
in the menus' shortcut column, single keys are written beside the name.

Close the window with **Cmd+W**: Togeda keeps running, so plug-ins keep
working in your browser. Its Dock icon or **Window › Togeda** (**Cmd+0**)
opens the window again; **Cmd+Q** quits. With **Open at login** on, Togeda
starts in the background and its window doesn't open.

## Where it lives

Togeda Bridge runs in the background, like a sync app:

- **Mac:** Togeda is in the **Dock**. Its icon also shows in the **menu
  bar** while a browser is paired (or if you turn on **Show in the menu
  bar** in Settings › General): click it to see what's connected, right-click
  it for a menu.
- **Windows:** its icon is in the **notification area** at the right of the
  taskbar. If you don't see it, click the **^** arrow; you can drag it out so
  it always shows. Click it to see the code or what's connected; right-click
  it for a menu.

Closing its window doesn't stop it: plug-ins keep playing in your browser.
To stop it, choose **Quit Togeda** (Mac) or **Exit** (Windows).

![The Togeda menu bar panel with a connected browser](images/bridge-menu.png)
![The Togeda Bridge panel from the Windows notification area](images/bridge-tray.png)

## Pair it with your browser

The Togeda window on a Mac is paired by itself. Each browser pairs once:

1. In a Togeda project, choose **Open Togeda App** on a Mac or **Open Togeda
   Bridge** on Windows (in Track View, or in the Plug-ins section of the
   browser). The first time, open the app yourself once; after that this
   button starts it. Your browser asks once whether it may open the app:
   choose **Always allow**. Chrome and Edge also ask
   whether Togeda may find apps on this device: choose **Allow**. That's how
   the page reaches Togeda Bridge, and Togeda waits while the question is
   open.
2. **Mac:** a notice at the top right says which browser asks, for example
   **Chrome wants to use Togeda's plug-ins**. Choose **Show Code** (or, any
   time, **Settings › Browsers › Pair a Browser…**). **Windows:** the Togeda
   Bridge window comes up by itself.
3. The window shows a six-digit code. When a Togeda page is waiting for it,
   it says **Togeda is waiting for this code** and names the site, so you
   only type it where it belongs. Type it in Togeda and choose **Pair**.
   **Copy Code** puts it on the clipboard.

![A browser asks to use Togeda's plug-ins](images/pair-notice.png)
![The pairing window with a code](images/bridge-window.png)

If you chose **Block** by mistake, Togeda says so instead of looking for
Bridge. Click the icon left of the address bar, choose **Site settings** and
set **Apps on device** (in older versions **Local network access**) to
**Allow**; Togeda then connects by itself.

You pair once per browser. After that Togeda finds Bridge by itself, also
after a reload, and plug-ins load without asking. To pair a second browser,
choose **Pair Another Browser**.

A code lasts 5 minutes. The bar under it runs down, and in the last minute it
turns yellow and counts down to the new code. If you type the old code within
30 seconds of the change, it still works. After three wrong codes, Bridge
shows **Pairing paused** and accepts no code until you choose **New Code**
(on Windows also **Ctrl+N**). This stops other programs or pages from
guessing the code.

Once paired, the menu bar panel (Mac) or the window (Windows) lists each
connected browser and how many tracks and plug-ins it uses, and three lines:
**Plug-ins** (found, and how many are running), **MIDI** and **CPU**. On a
Mac, Safari needs a one-time set-up: **Settings › Browsers › Set Up
Safari…**.

## Settings

On a Mac, choose **Togeda › Settings…** (**Cmd+,**). One window, five tabs:

- **General:** **Open at login**, **Show in the menu bar**, the version and
  **Check for Updates…**.
- **Plug-ins:** which formats Togeda lists (AU, VST3, CLAP), **Keep plug-in
  windows in front** (on by default), how many were found with **Rescan**,
  any that didn't load with **Try Again**, and the CPU they take.
- **MIDI:** the controllers in use.
- **Browsers:** **Pair a Browser…**, every paired browser with **Forget**
  (and **Forget All…**), and **Set Up Safari…**.
- **Places:** the folders Togeda lists under Places, with **Remove**.

![Togeda Settings on a Mac, the Plug-ins tab](images/togeda-settings.png)

On Windows, choose **Settings…** in the window or the icon's panel: the same
plug-in formats, plug-in windows, paired browsers, Places, MIDI and **Open at
sign-in**.

Plug-in windows open where you last left them, or on the screen with your
pointer.

## Updates

Togeda updates itself on both systems. It downloads a new version in the
background and installs it only when no browser is connected, so it never
stops a playing project. With the Togeda window open on a Mac, the window's
bar says **New version is ready** and **Restart** installs it; Settings ›
General has **Restart to Update** too. On Windows the bottom of the window
says when the update installs; choose **Install Now** to install it at
once.

## Use plug-ins

- The **Plug-ins** section of the browser lists every plug-in Bridge found.
  Drag one onto a track, or into Track View.
- **Plug-in Window** on a plug-in card opens its own window on your desktop.
- The **Togeda App** button (Mac) or **Togeda Bridge** button (Windows) at
  the top right of Track View shows the
  round-trip time, dropouts and where the CPU goes. Dropouts count each gap
  in the plug-in sound once, and start again at 0 when you press Play, so the
  button only turns yellow for the play you're hearing. If your computer falls
  behind, Bridge skips audio that would arrive too late, so it catches up as
  soon as the load drops. The menu says how much it skipped.
- After installing new plug-ins, choose **Rescan Plug-ins** in the Plug-ins
  section's right-click menu.

### Collections

Keep the plug-ins you reach for in **Collections**, as in Live. There are five,
each with a color: **Favorites**, **Orange**, **Yellow**, **Green** and
**Blue**. A plug-in can be in more than one.

- **Add a plug-in:** right-click it in the browser or in the **Add plug-in**
  list and choose a collection, or select it and press **1** to **5**. Press
  the same number again to take it out, or **0** to take it out of all of
  them. In the Add plug-in list, press **Down** to move from the search into
  the list first.
- **See a collection:** choose it under **Collections**, below the browser's
  sections. Click **Collections** to open or fold the list; it starts folded
  until a plug-in or preset is in one, to leave room for the list below.
- **Rename a collection:** right-click it and choose **Rename Collection…**,
  or double-click it.
- Presets go in collections too (see [Presets](08-mixing.md#presets)).
- A plug-in's colored dots show which collections it's in. With the search
  empty, the **Add plug-in** list shows these plug-ins first, under **In
  Collections**.
- A plug-in stays in its collections in every format (AU, VST3 and CLAP) and
  after a rescan or an update. Collections are saved to your account, so they
  follow you to any computer. They hold up to 100 plug-ins in all.

![The Favorites collection in the browser](images/collections-browser.png)
![The Add plug-in list with collected plug-ins first](images/collections-add.png)

### Shared projects

- Plug-ins run on the computer of the person who is listening. Collaborators
  need the same plug-ins installed and their own Bridge to hear them. A card
  says **Not installed on this Mac** (or **PC**) when a plug-in is missing;
  the track then plays without it. To share the sound itself, use [Commit
  Track](08-mixing.md#commit-track).
- When you open a project with plug-ins your Bridge doesn't have, a bar under
  the toolbar names them and the tracks they're on ("Pro-Q 4 on Vocals and
  Bass"). **Show List** lists each one with who added it; click a line to open
  that track in Track View. The **Audio** menu in the info bar keeps the same
  list. Without Bridge running, the Audio menu says how many plug-ins the project
  uses. It's only for you, and nothing in the project changes.
- A plug-in's settings are saved with the project a moment after you stop
  changing them, so they open the same for everyone and in every saved
  version. Settings up to 4 MB are kept; offline, up to 180 KB.

### Limits and safety

- Togeda runs plug-ins on up to 64 tracks at once, Main and returns first.
  Past that, a track's plug-in cards say **Plays without it** and the track
  plays dry.
- If a plug-in stops working while it plays (it reports an error, or Apple's
  service that runs AU plug-ins quits), its card says **Stopped working ·
  Plays without it · Reload**, and the text bar says why. The track plays on
  without that plug-in, still in time with the others. **Reload** loads it
  again with the project's settings. An export with **Plug-ins: Printed**,
  a Commit Track or Render with Plug-in that needs it stops and names it, so
  no file goes out without it.

![A plug-in card that stopped working](images/plugin-stopped.png)
- On a Mac, plug-ins run in their own process, **Togeda Plug-ins**, so a
  plug-in that crashes while it plays never closes the Togeda window or the
  project: its card says **Stopped working**, the text bar says its process
  ended, and **Reload** starts it again.
- Bridge scans your plug-ins in small background helpers, so a plug-in that
  crashes or never finishes loading can't take Bridge down. Such plug-ins are
  skipped: the Plug-ins line says how many didn't load, and **Show** lists
  them by name with the reason. Press **Try Again** there, or Rescan, once
  you've fixed them (with an update or a license, for example).
- Togeda sends each plug-in's name and the names of its controls once, so it
  can draw better pictures on plug-in cards. It never sends audio, settings or
  who you are. Turn off **Share plug-in control names** under the **Togeda
  Bridge** button in Track View to stop it.

See [Mixing](08-mixing.md#plug-ins-and-racks) for racks and macros.
