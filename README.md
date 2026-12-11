# Togeda

**Make music together.** Togeda is a DAW for bands, producers, mixers and
post teams. Work in one project at the same time, each on your own
computer, and hear every change as it happens.

Start on your Mac or Linux PC, with no account and no internet. When you're ready to
bring people in, **Share** puts the project online. Or open Togeda in any
browser. Bring the plug-ins you already own (AU, VST3, CLAP): they run in
the **Togeda** app for Mac and Linux (AU on a Mac only). Windows is on hold until its build is back.

- Togeda for Mac (Apple silicon): [Togeda-macos.zip](https://bridge.togeda.app/Togeda-macos.zip)
- Togeda for Linux (x64): [Togeda-linux.AppImage](https://bridge.togeda.app/Togeda-linux.AppImage)
- In a browser: https://studio.togeda.app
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
- **Edit audio closely.** Clips, clip gain, takes and comping, fades,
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
  `.aaf` in; `.aaf`, stems and mixes out, as WAV (24-bit, 16-bit dithered
  or 32-bit float, 48 or 44.1 kHz) and M4A, with plug-ins printed.
- **Made for the Mac.** Togeda's menus in the menu bar, each plug-in in its
  own process, and a native Playback Engine (Core Audio).
- **Jam with the Session app.** A room in the Session app on iPhone or iPad
  records into a Togeda project, one clip per player.

Not yet: instruments. MIDI tracks and the piano roll play a test tone for now.

## For developers

Dependencies must be permissive (MIT, BSD, zlib, Apache); GPL, LGPL and AGPL
code is never copied in.

- [Run Togeda locally](docs/dev/setup.md)
- [How the code is laid out](docs/dev/architecture.md)
- [CI and deploy](docs/dev/deploy.md), [staging setup](deploy/STAGING.md)
- [The app's C++ (native/)](docs/dev/bridge.md)

The quickest start, against the staging servers (no Postgres or Rust):

```sh
cd web && pnpm install && pnpm dev:staging   # http://localhost:5173/arrange
```

## License

Togeda is under the [PolyForm Small Business License 1.0.0](LICENSE). It is
free for personal and noncommercial use, and for companies with fewer than 100
people and under 1,000,000 USD (2019, adjusted for inflation) in revenue the
year before. Larger companies need a separate license.
