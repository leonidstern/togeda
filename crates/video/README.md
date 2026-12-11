# togeda-video (M7 spike)

Native picture decoding for the GPUI editor, replacing the web view's `<video>`. Standalone crate (own
`[workspace]`, like `crates/app`); `crates/app/src/picture.rs` draws it.

Status: spike. The fake source, the cache, the timecode maths and the app's picture model are tested on Linux. The
AVFoundation source runs in the Togeda app on a Mac.

## Design

```
file ──FrameSource──▶ decoder thread ──▶ ring of N decoded frames ◀── want(t) ── render thread
(AvSource | FakeSource)   (FrameCache)      (map: RGBA → GPU image)      (one short lock, never decodes)
```

- `FrameSource` (src/lib.rs): `open(path)`, `info()` (size, duration, fps, drop frame, start timecode), `seek(t)` (a hint)
  and `frame_at(t) -> Frame` (RGBA8). Time is seconds into the picture; frame `i` covers `[i/fps, (i+1)/fps)`.
- `FrameCache<T>` (src/cache.rs): owns the source on one thread (`picture-decode`, lowered QoS on macOS so sound keeps
  the real-time threads). `want(t, playing)` records the target and returns the best decoded frame: the exact one, else
  the nearest, with `exact: false`, so a scrub shows something and sharpens. The thread decodes the target first, then
  `ahead` frames in the direction of travel (forward while playing, backward on a step back), and evicts the frame
  farthest from the target (behind counts double). `with_map` runs a function on the decoder thread per frame: the app
  makes its BGRA `RenderImage` there, so the render thread only picks one and clones an `Arc`.
- `FakeSource` (src/fake.rs): generated frames with the frame number burned in as digits and a color per frame;
  `fake::read_number` reads it back from pixels. An optional delay stands in for a slow decoder, and a `Probe` records
  which thread decoded what.
- `AvSource` (src/av.rs + src/shim/av_shim.m, macOS): see below.
- `pin` (src/pin.rs): a comment's pin drawn on a frame (ring or box in the accent) and `fit` (scale down to a
  side), for `togeda comments --frames`; `write_jpeg` (macOS, ImageIO in the shim) writes the still.
- App side (`crates/app/src/picture.rs`): `mount(cx, source, offset_secs) -> Entity<PictureView>`; the app calls
  `set_position(pos_secs, playing, cx)` with the engine position (`nativeState` pos / rate, about 20 Hz). The view asks for
  a new frame next paint while the decoder is behind. `offset_secs` is where the picture's first frame sits on the
  project timeline. Layout: a bar with Pin and the 2-pop line, the frame at the picture's aspect, timecode chip bottom
  left, numbered pins in a layer over the frame (positions are fractions of the frame, so they survive resizing),
  decoder errors at the top. The timeline mounts it under the toolbar (Picture in the info bar); docs/dev/native.md
  "Picture" lists what it does.

### Linux: the person's ffmpeg

`FfSource` (src/ffmpeg.rs) runs `ffprobe` once for size, rate, length and the timecode tag (`;` is drop frame), then one
`ffmpeg` that decodes forward from frame `i` (`-ss` a quarter frame before it) as RGBA on a pipe: the next frame is one
read, a jump back or more than 2 s ahead starts a new one. `thumb_at` is one ffmpeg run a tile (keyframes only when the
tolerance allows), `write_jpeg` ffmpeg's MJPEG, `make_playable_copy` and `export_sound` one ffmpeg run each. Programs,
not libraries: nothing of FFmpeg (LGPL or GPL) is linked or loaded, and the app doesn't ship it. Variable-rate files use
their average rate. Decoding is on the GPU where ffmpeg can (`hwaccel`: Vulkan Video, else VAAPI, else the CPU).
`tests/ffmpeg.rs` encodes the fake source's numbered frames and reads them back (skipped without
ffmpeg).

### Why an Objective-C shim and not objc2

The offline registry has no objc2 crates, and the calls needed are few: `AVAssetReader` + `AVAssetReaderTrackOutput`
(BGRA), sample and pixel buffers, the timecode track. `build.rs` compiles `src/shim/av_shim.m` with the `cc` crate (already
in the lock for other crates) only when `CARGO_CFG_TARGET_OS == macos`, with `-fobjc-arc`, and links Foundation,
AVFoundation, CoreMedia, CoreVideo and CoreGraphics. Rust sees a six-function C API (`tv_open`, `tv_read`, `tv_seek`,
`tv_close`). No Swift (no Swift compiler on the Linux boxes, and a Swift shim needs a second toolchain step in build.rs).
Other targets build pure Rust and `open_native` returns `Unsupported`.

### Reading frames

AVAssetReader decodes forward. The shim keeps one reader, the frame covering `t` (`cur`) and the next one read
(`pending`); asking for the following frame is one decode. A jump backward, or more than 2 s forward, drops the reader
and starts a new one 1.5 frames before the target (AVFoundation then decodes from the previous keyframe; long-GOP
files make a jump cost up to a GOP). Not handled: rotated phone video (`preferredTransform`), variable frame rate
(the nominal rate is used), HDR / 10-bit (requested as 8-bit BGRA, so the system converts).
Fallback if reader restarts prove too slow when scrubbing: `AVAssetImageGenerator` with zero tolerances for scrub, the
reader for play. Measure first.

## Timecode

The file's start timecode is the first sample of its timecode track (`tmcd`, a big-endian frame counter) and the track's
drop-frame flag. It is kept as `start_frame`, a count of real frames at `fps`; frame `i` on screen is labelled
`frames_to_tc(start_frame + i)`. Drop frame skips labels, not frames: at 29.97 DF labels `;00` and `;01` do not exist at
the start of each minute except every tenth (59.94: `;00`-`;03`), so 1800 frames after `01:00:00;00` is `01:01:00;02`.
`tc_to_frames` is the inverse and rejects labels that do not exist. The maths is the same as the web's
`arrange/timecode.ts` and the editor core's `panels/timecode.rs` (copied; merge them when the editor gets a workspace).
Without a timecode track the start is 0 (the project's Start Timecode (File › Set Start Timecode…) overrides it, as on the
web; that wiring is M7). fps comes from the track's minimum frame duration, so 24000/1001 is exact.

## Audio

Not played here. Togeda plays the picture's sound through the engine already (guide audio from `pictureRead`
`sound`, `services/PictureRead.h`), locked to the same clock this view reads. This crate decodes the video track only, so
there is no A/V drift to manage: the picture is always the follower of the engine position.

## Tests

- `cargo test --release` in `crates/video`: timecode (plain, drop frame, round trip), the fake source's digits read back
  from pixels, the cache (`tests/cache.rs`): frame follows position, decoded on another thread, `want` returns in under
  10 ms with a 20 ms decoder, ahead frames ready while playing, a jump shows the nearest frame then sharpens, ring stays
  at its capacity and leans ahead, backward stepping decodes backward.
- `cargo test --release --test picture` in `crates/app`: the picture model with an offset, start timecode, 50 frames
  played in real time with at most 2 late.

## What remains for M7

- Wire the entity into the window layout and the clock (one `set_position` call where `nativeState` arrives); the
  picture window itself (sizing from any edge, full screen, keep on top, pop-out) and the project's picture link/offset.
- Pins: `Pin` and the overlay exist; needed are the comments doc's `spot` anchors, click to place, drag (author only),
  fade in its shot, a dot while playing, the card showing the frame (needs a still: `frame_at` on demand), reviewers'
  pins, `togeda comments --frames`.
- Share copy: 720p H.264 through AVAssetExportSession or AVAssetWriter (the bridge's `pictureRead copy` already does it;
  keep it there and only call it), plus Make Playable Copy, WebM/MKV (no AVFoundation: needs the app's own EBML reader
  and a software decoder, or stays web-only), Video from Link.
- Cut marks and Conform fingerprints: `pictureRead cuts` in the bridge already reads with AVFoundation; the editor
  could use `FrameSource` for thumbnails (filmstrip: many small `frame_at` calls through a separate source).
- Burn-in timecode for To Share, per-person timecode overlay setting, dropped-frames line after a play (the cache can
  count late `want`s: `exact == false` at the time the clock needed it).
- Rotation, VFR, 4K memory (a 4K ring of 24 frames is about 800 MB: lower `cap` by resolution, or keep frames as
  `CVPixelBuffer`/IOSurface and upload without a CPU copy; the spike copies through RGBA twice).
- Animated .svg/.html pictures stay a web feature (sandboxed iframe) unless the editor gets a web view for them.
- Windows: Media Foundation source behind the same trait. Linux: done with the person's ffmpeg (above).
