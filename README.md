# Togeda

**Make music together.** Togeda is a DAW for bands, producers, mixers and
post teams. Work in one project at the same time, each on your own
computer, and hear every change as it happens.

Start on your Mac, with no account and no internet. When you're ready to
bring people in, **Share** puts the project online. Or open Togeda in any
browser. Bring the plug-ins you already own (AU, VST3, CLAP): they run in
the Mac app, or in **Togeda Bridge** on Windows.

- Togeda for Mac: [Togeda-Bridge-macos.zip](https://bridge.togeda.app/Togeda-Bridge-macos.zip)
  (the app is called Togeda; Togeda Bridge is inside)
- In a browser: https://studio.togeda.app, and Togeda Bridge for Windows:
  [Togeda-Bridge-windows.zip](https://bridge.togeda.app/Togeda-Bridge-windows.zip)
- User guide: https://togeda.app/docs (source in [docs/guide](docs/guide/README.md))

![Togeda](docs/guide/images/arrangement.png)

## What it does

- **Start on your Mac.** No sign-in, no upload. Each project gets its own
  folder (`.togeda` file, Audio Files, Bounced Files, Backups), and
  versions, Trash and presets work offline.
- **Go online when you share.** **Share › Put Online and Share** signs in
  with Google and takes the project online. Invite people to listen,
  comment or edit, with live cursors, comments on the timeline and version
  history.
- **Get feedback.** Review links for a mix or a whole album. No account
  needed, and it works on a phone.
- **Edit like Pro Tools.** Clips, clip gain, takes and comping, fades,
  sections, Strip Silence and Beat Detective.
- **Jam with clips.** Session View, a clip grid with scenes, is also the
  mixer (Cmd+=).
- **Any loop, any tempo.** Complex, Re-Pitch and Beats warping, warp
  markers and Auto-Warp.
- **Mix together.** Sends and up to four returns, routing, plug-in racks
  with eight macros, a loudness meter on Main, and automation.
- **Score to picture.** A video on a picture track, timecode, cut marks,
  Spot and frame nudges. The video file stays on each person's computer.
- **Any file in, the right file out.** Audio files, `.dawproject` and
  `.aaf` in and out, stems and mixes as WAV (24-bit, 16-bit dithered or
  32-bit float, 48 or 44.1 kHz) and M4A, with plug-ins printed.
- **Made for the Mac.** Togeda's menus in the menu bar, each plug-in in its
  own process, and a native Playback Engine (Core Audio).
- **Jam with the Session app.** A room in the Session app on iPhone or iPad
  records into a Togeda project, one clip per player.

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
