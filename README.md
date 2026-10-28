# Togeda

Make music together in the browser. Togeda is a studio that several people
can work in at once: arrange, warp, launch clips, mix and export a song, each
from their own computer, with everyone's changes showing up as they happen.
Plug-ins people already own (AU, VST3, CLAP) run through **Togeda Bridge**, a
small app for Mac and Windows.

- App: https://studio.togeda.app
- User guide: https://togeda.app/docs (source in [docs/guide](docs/guide/README.md))
- Togeda Bridge: [Mac](https://togeda-bridge.pages.dev/Togeda-Bridge-macos.zip),
  [Windows](https://togeda-bridge.pages.dev/Togeda-Bridge-windows.zip)

![Togeda](docs/guide/images/arrangement.png)

## What it does

- **Start playing at once**: the first sign-in opens your own demo song;
  later visits open the project you had open last.
- **Projects you share**: a link or invites, each person can view, comment or
  edit; live cursors, comments pinned to the timeline, version history.
- **Arrangement View**: clips, clip gain lines with points, takes with swipe comping, bendable fades,
  sections, a Live-style ruler and loop, an info bar that explains what is
  under the pointer.
- **Session View** (Cmd+=): a clip grid with scenes, launching on the bar, and
  scenes made from the song's sections.
- **Warping**: loops follow the project tempo; Complex, Re-Pitch and Beats
  modes, warp markers, Transpose and Formants, Auto-Warp for whole songs.
- **Mixing**: mixer, sends and up to four returns, track-to-track routing,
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
  computer), shared project folders; `.dawproject` import and export; stems
  and mix export as 24-bit or 32-bit float WAV.
- **Jams from the Session app**: a room in the Session app on iPhone or iPad
  can record into a Togeda project, a clip per player.

Not yet: recording (built, hidden for now), MIDI, plug-ins rendered into WAV
exports.

## For developers

Private. Dependencies must be permissive (MIT, BSD, zlib, Apache); GPL and
AGPL code is reading material only.

- [Run Togeda locally](docs/dev/setup.md)
- [How the code is laid out](docs/dev/architecture.md)
- [CI and deploy](docs/dev/deploy.md), [staging setup](deploy/STAGING.md)
- [Building Togeda Bridge](docs/dev/bridge.md)

The quickest start, against the staging servers (no Postgres, Rust or
Emscripten):

```sh
cd web && pnpm install && pnpm dev:staging   # http://localhost:5173/arrange
```
