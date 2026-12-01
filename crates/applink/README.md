# togeda-applink

The Rust client of the Togeda app's local WebSocket (M1c of the GPUI migration). The GPUI editor keeps its
project in its own process and asks the C++ app (`native/`) only for what is native: playback, meters, media,
plug-ins, exports.

```
cargo build --release
DAW_BRIDGE_HEADLESS=/path/to/daw-bridge-headless cargo test --release
```

Without `DAW_BRIDGE_HEADLESS` the integration test says SKIPPED and passes. The binary must be built from a
tree with `Bridge::publishAppLink` and `MediaStore` (branch `editor-m1-applink`).

## Connecting: who is the window?

The app lets only one origin play, open songs, keep media or upload: `options_.appOrigin` (the web build's
`http://127.0.0.1:47801`), and a connection from it must also hold the window's pairing (id and token; `auth` is
an HMAC of both sides' nonces). The page gets the pairing from the app's window object; a native UI has no page.

Smallest change: when the app has an `appOrigin` it writes `<data>/app-link.json`
(`{port, origin, id, token}`, mode 0600) as soon as its port is bound (`Bridge::publishAppLink`, using the same
`appPairing()` the window uses, so it is the same pairing, nothing new to trust). The client reads that file,
connects with `Origin: <origin>` and the usual `hello` / `auth` / `ready` handshake (and checks the app's `mac`).
Why this and not an env secret or a unix socket: the handshake, the origin check and every window-only guard
stay exactly as they are (no second kind of window to audit), nothing is passed on a command line, and who can
read the file is who owns the data folder, the same line that already protects `pairings.json`. A web page can't
read it; another local program of the same user could, as it could read `pairings.json` today. Test:
`native/tests/app-link-e2e.mjs`.

For the GPUI app to run with a window, the app must be started with an `appOrigin` (the Mac app has it while the
web window's `AppServer` runs; a build without the web window should pass a fixed one, e.g.
`DAW_BRIDGE_APP_ORIGIN` in headless).

## Layout

- `link.rs` the link file, HMAC and nonce.
- `msg.rs` typed messages: `ServerMsg` (app to client; an unknown kind or shape is `Unknown(raw)`, never lost;
  JSON `null` numbers are 0 as in messages.ts) and `ClientMsg`.
- `client.rs` `Client`: connect and auth, `request` (answered by `req`), `events()` (broadcast of everything),
  `media_key`, `song_open`, and the native engine: `native_on`, `native_buffer`, `song(bytes, sources, links,
  renders)`, `play`, `stop`, `locate`, `set_loop`, `live`. Position and meters arrive as
  `ServerMsg::NativeState` (about 20 a second); `transport()` holds the newest.
- `media.rs` `Media`: the media socket, a port of `web/src/media/app.ts` (binary frames `[u32 id][u32 0] +
  bytes`, 4 MB pieces, each flushed before the next, which bounds what is unsent where the page checks
  `bufferedAmount`): `import`, `hash`, `take`, `warp`, `pcm`, `peaks`, `meta`, `original`, `store_peaks`,
  `store_proxy`, `cal_signal`, `calibrate`.

## Not done here

- The ESN1 snapshot writer: `song` takes bytes (the test uses `native/tests/engine/snapshot_v1.bin`).
- Plug-in messages are typed (`chain`, `params`, `set`, `state`, `presets`, `editor`, ...) and parsed from
  recordings, but only a few are exercised live; the plug-in audio blocks (binary frames on the main socket) are
  ignored by the reader.
- Songs folder, exports, uploads, MIDI, hardware, picture messages arrive as `Unknown`.
- No reconnect: `ServerMsg::Closed` ends the event stream; the caller reconnects.

## Recorded messages

`tests/recorded.jsonl` was captured from `daw-bridge-headless` (hello, ready, plugins, mediaKey, song, native,
nativeOut, nativeState, error, and a Test Gain chain: chain, params, param, state, presets) with a throwaway
script over `native/tests/ws.mjs`; `tests/messages.rs` parses every line into a typed message.
