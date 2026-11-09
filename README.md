# Togeda

Togeda is a DAW for working together. Several people can work in one
project at the same time, each on their own computer.

Togeda works on your computer first. On a Mac, the Togeda app needs no
account and no internet, and keeps projects on the Mac. **Share** puts a
project online. Togeda also runs in any browser. Your own plug-ins (AU,
VST3, CLAP) run in the Mac app, or in **Togeda Bridge** on Windows.

- Togeda for Mac: [Togeda-Bridge-macos.zip](https://bridge.togeda.app/Togeda-Bridge-macos.zip)
  (the app is called Togeda; Togeda Bridge is inside)
- In a browser: https://studio.togeda.app, and Togeda Bridge for Windows:
  [Togeda-Bridge-windows.zip](https://bridge.togeda.app/Togeda-Bridge-windows.zip)
- User guide: https://togeda.app/docs (source in [docs/guide](docs/guide/README.md))

![Togeda](docs/guide/images/arrangement.png)

## What it does

- **Offline first:** the Mac app opens with no sign-in. Each project has a
  folder on the Mac (`.togeda` file, Audio Files, Bounced Files, Backups).
  Versions, Trash and presets work offline.
- **Online when you share:** **Share › Put Online and Share** signs in with
  Google and puts the project online. Invite people to listen, comment or
  edit. You get live cursors, comments on the timeline, version history,
  and review links and albums for people outside the project.
- **Arrangement View:** clips, clip gain, takes and comping, fades,
  sections, and an info bar that explains what is under the pointer.
- **Session View** (Cmd+=): a clip grid with scenes. It is also the mixer.
- **Warping:** loops follow the project tempo, with Complex, Re-Pitch and
  Beats modes, warp markers and Auto-Warp.
- **Mixing:** sends and up to four returns, routing, plug-in racks with
  eight macros, a loudness meter on Main, and automation.
- **Working to picture:** a video on a picture track, timecode, cut marks,
  Spot and frame nudges. The video file stays on each person's computer.
- **Files in and out:** audio files, `.dawproject` and `.aaf` import and
  export, and stems and mixes as WAV (24-bit, 16-bit dithered or 32-bit
  float, 48 or 44.1 kHz) and M4A, with plug-ins printed.
- **On a Mac:** Togeda's menus in the menu bar, each plug-in in its own
  process, and a native Playback Engine (Core Audio).
- **Jams from the Session app:** a room in the Session app on iPhone or
  iPad can record into a Togeda project, one clip per player.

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
