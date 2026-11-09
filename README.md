# Togeda

Make music together, on your computer first and online when you share.
Togeda is a studio that several people can work in at once: arrange, warp,
launch clips, mix and export a project, each from their own computer, with
everyone's changes showing up as they happen. On a Mac it's an app that needs
no account and no internet: projects stay on the Mac until **Share** puts
them online. It also runs in any browser. Plug-ins people already own (AU,
VST3, CLAP) run in the Mac app, or through **Togeda Bridge** on Windows.

- Togeda for Mac: [Togeda-Bridge-macos.zip](https://bridge.togeda.app/Togeda-Bridge-macos.zip)
  (the app is called Togeda; Togeda Bridge is inside)
- In a browser: https://studio.togeda.app, and Togeda Bridge for Windows:
  [Togeda-Bridge-windows.zip](https://bridge.togeda.app/Togeda-Bridge-windows.zip)
- User guide: https://togeda.app/docs (source in [docs/guide](docs/guide/README.md))

![Togeda](docs/guide/images/arrangement.png)

## What it does

- **Offline first**: the Mac app opens your own Demo Song with no sign-in,
  then the project you had open last. Projects stay on the Mac, in a folder
  per project (`.togeda` file, Audio Files, Bounced Files, Backups), with
  versions, Trash and presets working offline.
- **Online when you share**: **Share › Put Online and Share** signs in with
  Google and puts the project online with its history. Then a link or
  invites, each person can listen, comment or edit; live cursors, comments
  pinned to the timeline, version history, review links and albums for
  people outside the project. Online projects keep working offline and catch
  up when the connection is back.
- **Arrangement View**: clips, clip gain lines with points, takes with swipe comping, bendable fades,
  sections, a Live-style ruler and loop, an info bar that explains what is
  under the pointer.
- **Session View** (Cmd+=): a clip grid with scenes, launching on the bar, and
  scenes made from the project's sections.
- **Warping**: loops follow the project tempo; Complex, Re-Pitch and Beats
  modes, warp markers, Transpose and Formants, Auto-Warp for whole songs.
- **Mixing**: the mixer in Session View, sends and up to four returns, track-to-track routing,
  plug-in chains and racks with eight macros through Togeda Bridge; on Main,
  a live loudness meter (LUFS, true peak), Mono and Bypass all plug-ins;
  volume, pan and Main automation lanes with Touch, Latch and Write to
  Selection.
- **Working to picture**: a video on a picture track (the file stays on each
  person's computer), timecode on the ruler and toolbar, cut marks found
  automatically, a floating, docked or popped-out picture window, Spot and
  frame nudges; Share Copy uploads a 720p copy (made in the browser) only
  when you choose to, so collaborators see the picture without the file.
- **Audio in and out**: drag in files, My Library, Places (folders on your
  computer), shared project folders; `.dawproject` import and export; `.aaf`
  import and export for Pro Tools and picture editors; stems and mix export
  as 24-bit, 16-bit dithered or 32-bit float WAV (48 or 44.1 kHz) and M4A,
  with plug-ins printed.
- **On a Mac**: the Togeda window with Togeda's menus in the menu bar,
  plug-ins in their own process, and a native Playback Engine (Core Audio)
  beside the browser engine.
- **Jams from the Session app**: a room in the Session app on iPhone or iPad
  can record into a Togeda project, a clip per player.

Not yet: recording (built, hidden for now), MIDI tracks and instruments.

## For developers

Private. Dependencies must be permissive (MIT, BSD, zlib, Apache); GPL and
AGPL code is reading material only.

- [Run Togeda locally](docs/dev/setup.md)
- [How the code is laid out](docs/dev/architecture.md)
- [CI and deploy](docs/dev/deploy.md), [staging setup](deploy/STAGING.md)
- [Building Togeda Bridge and the Mac app](docs/dev/bridge.md)

The quickest start, against the staging servers (no Postgres, Rust or
Emscripten):

```sh
cd web && pnpm install && pnpm dev:staging   # http://localhost:5173/arrange
```
