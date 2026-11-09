# Togeda Bridge

**Bring the plug-ins you already own.** Togeda plays your **Audio Units**
(Mac), **VST3** and **CLAP** plug-ins. Their sound plays in Togeda, and
their windows open on your desktop as usual.

- **Mac:** it's all one app, **Togeda**. Open it and your plug-ins are
  ready, with no pairing code, even offline. See [Togeda on your
  Mac](#togeda-on-your-mac). The same app runs your plug-ins for Togeda in
  any browser. There, Togeda calls it the **Togeda app**.
- **Windows:** **Togeda Bridge** is a small free app that runs next to your
  browser.

It also brings in your [MIDI controllers](10-midi-controllers.md), prints
plug-ins into [exports](09-export.md) and [Commit
Track](08-mixing.md#commit-track), and lets Safari and Firefox use **Places**
(folders on your computer).

## Install

**Download, open, done.**

| | Download | Needs |
|---|---|---|
| Mac | [Togeda-Bridge-macos.zip](https://bridge.togeda.app/Togeda-Bridge-macos.zip) | macOS 12 or later, Apple silicon or Intel |
| Windows | [Togeda-Bridge-windows.zip](https://bridge.togeda.app/Togeda-Bridge-windows.zip) | Windows 10 (1903) or later, 64-bit |

- **Mac:** unzip, move **Togeda** to Applications and open it. The app is
  signed and notarized by Apple. An older **Togeda Bridge** app updates
  itself into **Togeda**.
- **Windows:** unzip and run **Togeda Bridge.exe**. It isn't code signed
  yet, so Windows SmartScreen asks first. Choose **More info**, then **Run
  anyway**.

Until it runs, Track View and the browser's Plug-ins section show a download
link for your system: **Download Togeda for Mac** or **Download Togeda
Bridge for Windows**.

## Togeda on your Mac

**A real Mac app for your music.** **Togeda** has a Dock icon and opens in
its own window. You need no account to make music. It opens your last
project, or a Demo Song the first time. Togeda asks you to sign in with
Google only when you share a project (**Share › Put Online and Share**).
Apple's sign-in sheet opens over the window, and the app stays signed in.

Everything works as on studio.togeda.app, and more:

- **Plug-ins, ready at once.** No pairing and no code. The info bar says
  **Plug-ins · 214**. The Audio menu shows how many were found, the CPU
  they take, any that stopped working, and **Rescan Plug-ins**.
- **Keep working offline.** Your edits are saved on this Mac first, and go
  out to everyone when you're back online.
- **Versions, Trash and presets work offline too.** A version saved offline
  shows **Waiting to upload** at the top of History, and keeps the project
  exactly as it was. A project moved to Trash moves at once. A preset you
  save loads straight away. They all go up by themselves when you're back
  online. Restoring an old version still needs the internet.
- **New projects stay on your Mac until you share them.** A new project says
  **Only on this computer** under its name and in Projects. Nothing about
  it goes to Togeda, not its audio, comments or versions, until you choose
  **Share › Put Online and Share**. Then it works like every shared
  project, and every change goes online. Until then, its folder in
  ~/Music/Togeda is its copy on disk.
- **Updates in the background.** When a new version is ready, the bar under
  the toolbar says **New version is ready**. **Restart** saves everything
  and opens Togeda again.

### Your project in a folder

**Like a Pro Tools session.** The app keeps a copy of the open project in
**Music › Togeda › (project name)**:

- The project file, `.togeda`: the project with its whole history, its
  comments and every plug-in setting.
- **Audio Files:** every sound the project uses that's on this Mac.
- **Bounced Files:** your exports. Exports and **Save to Computer** start
  here when they ask where to save.
- **Backups:** a copy at most every 5 minutes, the newest 10.

Time Machine backs it all up. **Show in Finder**, in the open project's menu
in Projects, opens the folder. Renaming the project renames its folder.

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
- **A `.dawproject`** from another DAW opens the same ways, as a new
  project.

Links you share still point to studio.togeda.app, so anyone can open them in
a browser.

### The window and the menu bar

**Togeda's toolbar is the title bar.** The window's three buttons sit at its
left. Drag its empty space to move the window, and double-click it to zoom.

The Mac's menu bar has Togeda's menus, with things where Pro Tools keeps
them:

- **File:** New Project, Open…, Open Recent, Save Version…, **Import**
  (audio, DAWproject or AAF, tracks from another project, video),
  **Picture** (the picture track's tools), Export…, Share…, Send for
  Review…, New Album…, Project Settings… and Show in Finder.
- **Edit:** Undo and Redo, named for the step (**Undo Split**), cut, copy,
  paste, split, heal, consolidate, **Trim Clip**, **Fades**, Insert Silence,
  Delete Time, **Select** and **Automation**.
- **Clip:** rename, color, Mute Clip, Lock Clip, Clip Gain, Spot, quantize,
  Nudge, Reverse, Render with Plug-in… and Save to Computer….
- **Track:** new tracks, groups, rename, color, timebase, Solo Safe, Make
  Inactive, Protect Track, takes and Commit Track.
- **View:** Session View, Detail View, the Browser, Comments, Notes, Version
  History, Undo History, Automation, zoom, Track Height, **Grid** and
  **Position**.
- **Transport:** play, go to, sections (Go to Section lists them by name),
  comments, cut marks and Loop Playback.
- **Audio:** Playback Engine, Latency (Buffer Size in Native), Mono, Bypass
  All Plug-ins, Rescan Plug-ins, Missing Plug-ins…, MIDI Controllers… and MIDI Map Mode.
- **Window:** Togeda (**Cmd+0**), Picture Window and Keep Plug-in Windows in
  Front.
- **Help:** Togeda Guide, Keyboard Shortcuts and Send Feedback….

A check mark shows a setting that's on, such as Snap to Grid or Mute Clip.
An item that can't run now is grey. Shortcuts follow your key set: Cmd
shortcuts are in the shortcut column, and single keys are written beside the
name.

**Cmd+W** closes the window, and Togeda keeps running, so plug-ins keep
working in your browser. The Dock icon or **Window › Togeda** (**Cmd+0**)
opens it again. **Cmd+Q** quits. With **Open at login** on, Togeda starts
in the background without opening its window.

## Where it lives

**Always there, never in the way.** Togeda Bridge runs in the background,
like a sync app.

- **Mac:** Togeda is in the **Dock**. Its icon also shows in the **menu
  bar** while a browser is paired, or when **Show in the menu bar** is on in
  Settings › General. Click it to see what's connected. Right-click it for a
  menu.
- **Windows:** its icon is in the **notification area** at the right of the
  taskbar. If you don't see it, click the **^** arrow. You can drag it out
  so it always shows. Click it to see the code or what's connected.
  Right-click it for a menu.

Closing its window doesn't stop it, so plug-ins keep playing in your
browser. To stop it, choose **Quit Togeda** (Mac) or **Exit** (Windows).

![The Togeda menu bar panel with a connected browser](images/bridge-menu.png)
![The Togeda Bridge panel from the Windows notification area](images/bridge-tray.png)

## Pair it with your browser

**Pair once, play forever.** The Togeda window on a Mac pairs by itself.
Each browser pairs once.

To pair a browser:

1. In a Togeda project, choose **Open Togeda App** on a Mac, or **Open
   Togeda Bridge** on Windows. It's in Track View and in the browser's
   Plug-ins section. The first time, open the app yourself once. After
   that, this button starts it.
2. Your browser asks once whether it may open the app. Choose **Always
   allow**. Chrome and Edge also ask whether Togeda may find apps on this
   device. Choose **Allow**: that's how the page reaches Togeda Bridge.
3. **Mac:** a notice at the top right names the browser, such as **Chrome
   wants to use Togeda's plug-ins**. Choose **Show Code**, or at any time
   **Settings › Browsers › Pair a Browser…**. **Windows:** the Togeda Bridge
   window comes up by itself.
4. The window shows a six-digit code. When a Togeda page is waiting for it,
   it says **Togeda is waiting for this code** and names the site, so you
   only type it where it belongs. Type it in Togeda and choose **Pair**.
   **Copy Code** puts it on the clipboard.

![A browser asks to use Togeda's plug-ins](images/pair-notice.png)
![The pairing window with a code](images/bridge-window.png)

If you chose **Block** by mistake, Togeda says so. Click the icon left of
the address bar, choose **Site settings**, and set **Apps on device** (in
older versions **Local network access**) to **Allow**. Togeda then connects
by itself.

After pairing, Togeda finds Bridge by itself, also after a reload, and
plug-ins load without asking. To pair a second browser, choose **Pair
Another Browser**.

**Safe by design.** A code lasts 5 minutes. The bar under it runs down, and
in the last minute it turns yellow and counts down to the new code. The old
code still works for 30 seconds after the change. After three wrong codes,
Bridge shows **Pairing paused** and takes no code until you choose **New
Code** (on Windows also **Ctrl+N**). This stops other programs or pages from
guessing the code.

Once paired, the menu bar panel (Mac) or the window (Windows) lists each
connected browser and how many tracks and plug-ins it uses, with three
lines: **Plug-ins** (found, and how many are running), **MIDI** and **CPU**.
On a Mac, Safari needs a one-time set-up: **Settings › Browsers › Set Up
Safari…**.

## Settings

**Set it up your way.** On a Mac, choose **Togeda › Settings…** (**Cmd+,**).
One window, five tabs:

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

On Windows, choose **Settings…** in the window or the icon's panel. It has
the same plug-in formats, plug-in windows, paired browsers, Places, MIDI, and
**Open at sign-in**.

Plug-in windows open where you last left them, or on the screen with your
pointer.

## Updates

**Updates that never stop the music.** Togeda updates itself on both
systems. It downloads a new version in the background, and installs it only
when no browser is connected, so it never stops a playing project.

- **Mac:** with the Togeda window open, its bar says **New version is
  ready**, and **Restart** installs it. Settings › General has **Restart to
  Update** too.
- **Windows:** the bottom of the window says when the update installs.
  **Install Now** installs it at once.

## Use plug-ins

**Drag, drop, play.**

- The **Plug-ins** section of the browser lists every plug-in Bridge found.
  Drag one onto a track, or into Track View.
- **Plug-in Window** on a plug-in card opens its own window on your desktop.
- After installing new plug-ins, choose **Rescan Plug-ins** in the Plug-ins
  section's right-click menu.

**See how it's running.** The **Togeda App** button (Mac) or **Togeda
Bridge** button (Windows) at the top right of Track View shows the
round-trip time, dropouts and where the CPU goes. Dropouts count each gap in
the plug-in sound once, and start at 0 when you press Play, so the button
only turns yellow for the play you're hearing. If your computer falls
behind, Bridge skips audio that would arrive too late, so it catches up as
soon as the load drops. The menu says how much it skipped.

### Collections

**Your go-to plug-ins, a key away.** Keep the plug-ins you reach for in
**Collections**, as in Live. There are five, each with a color:
**Favorites**, **Orange**, **Yellow**, **Green** and **Blue**. A plug-in can
be in more than one.

- **Add a plug-in:** right-click it in the browser or in the **Add plug-in**
  list and choose a collection. Or select it and press **1** to **5**. The
  same number again takes it out, and **0** takes it out of all of them. In
  the Add plug-in list, press **Down** first to move from the search into
  the list.
- **See a collection:** choose it under **Collections**, below the browser's
  sections. Click **Collections** to open or fold the list. It starts folded
  until something is in one.
- **Rename a collection:** right-click it and choose **Rename Collection…**,
  or double-click it.
- Presets go in collections too. See [Presets](08-mixing.md#presets).
- A plug-in's colored dots show which collections it's in. With the search
  empty, the **Add plug-in** list shows them first, under **In
  Collections**.
- A plug-in stays in its collections in every format (AU, VST3 and CLAP),
  and after a rescan or an update. Collections follow your account to any
  computer. They hold up to 100 plug-ins in all.

![The Favorites collection in the browser](images/collections-browser.png)
![The Add plug-in list with collected plug-ins first](images/collections-add.png)

### Shared projects

**Everyone hears your chain.** Plug-ins run on the computer of the person
listening. Collaborators need the same plug-ins and their own Bridge to hear
them. To share the sound itself, use [Commit
Track](08-mixing.md#commit-track).

- A card says **Not installed on this Mac** (or **PC**) when a plug-in is
  missing. The track plays without it.
- When a project uses plug-ins you don't have, a bar under the toolbar names
  them and their tracks, such as "Pro-Q 4 on Vocals and Bass". **Show List**
  lists each one with who added it. Click a line to open that track in Track
  View. The **Audio** menu in the info bar keeps the same list. Without
  Bridge running, the Audio menu says how many plug-ins the project uses.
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
- An export with **Plug-ins: Printed**, a Commit Track or a Render with
  Plug-in that needs a stopped plug-in stops and names it. No file goes out
  without it.

![A plug-in card that stopped working](images/plugin-stopped.png)

- On a Mac, plug-ins run in their own process, **Togeda Plug-ins**. A
  plug-in that crashes never closes the Togeda window or the project. Its
  card says **Stopped working**, the info bar says its process ended, and
  **Reload** starts it again.
- Bridge scans your plug-ins in small background helpers, so a plug-in that
  crashes or never finishes loading can't take Bridge down. It's skipped.
  The Plug-ins line says how many didn't load, and **Show** lists them with
  the reason. Once you've fixed them, with an update or a license for
  example, press **Try Again** or Rescan.
- Togeda sends each plug-in's name and the names of its controls once, to
  draw better pictures on plug-in cards. It never sends audio, settings or
  who you are. To stop it, turn off **Share plug-in control names** under
  the **Togeda Bridge** button in Track View.

See [Mixing](08-mixing.md#plug-ins-and-racks) for racks and macros.
