# togeda-applink

The Rust client of the Togeda engine (`native/`). The GPUI editor keeps its project in its own process and asks the
engine only for what is native: playback, meters, media, plug-ins, exports.

## Two ways to the engine

- **Direct** (`conn.rs`, step 9c of the Mac shell plan): the engine runs in the editor's process, and
  `togeda_engine_connect` (native/include/togeda_engine.h) hands the same messages over with no socket, port or
  pairing. The app registers an `Opener` with `conn::set_local` once its engine started (crates/app
  `app/native.rs`); `conn::expect_local` before that makes `Dialer::find` wait for it instead of reading a link
  file. A direct main connection is let in as the window at once (`hello`, then `ready` without a `mac`); the media
  connection is a plain one and says its key, as over a socket.
- **Socket**: a Togeda running beside the editor (its own engine couldn't start), the tests' and tools' headless
  hosts. Below.

`Client::open(data_dir, within)` takes whichever `Dialer::find` gives; `Client::connect_with` and
`Media::connect_with` take a `Dialer`. Test of the direct way: crates/engine `tests/applink.rs`.

```
cargo build --release
DAW_BRIDGE_HEADLESS=/path/to/daw-bridge-headless cargo test --release
```

Without `DAW_BRIDGE_HEADLESS` the integration test says SKIPPED and passes. The binary must be built from a
tree with `Bridge::publishAppLink` and `MediaStore` (branch `editor-m1-applink`).

## Over the socket: who is the window?

The app lets only one origin play, open songs, keep media or upload: `options_.appOrigin` (`http://127.0.0.1:47801`, the address the old
web view was served from), and a connection from it must also hold the window's pairing (id and token; `auth` is
an HMAC of both sides' nonces). The native editor reads the pairing from `app-link.json`.

Smallest change: when the app has an `appOrigin` it writes `<data>/app-link.json`
(`{port, origin, id, token}`, mode 0600) as soon as its port is bound (`Bridge::publishAppLink`, using the same
`appPairing()` the window uses, so it is the same pairing, nothing new to trust). The client reads that file,
connects with `Origin: <origin>` and the usual `hello` / `auth` / `ready` handshake (and checks the app's `mac`).
Why this and not an env secret or a unix socket: the handshake, the origin check and every window-only guard
stay exactly as they are (no second kind of window to audit), nothing is passed on a command line, and who can
read the file is who owns the data folder, the same line that already protects `pairings.json`. A web page can't
read it; another local program of the same user could, as it could read `pairings.json` today. Test:
`native/tests/app-link-e2e.mjs`.

For the GPUI app to run with a window, the app must be started with an `appOrigin` (the Mac app passes a fixed one, `http://127.0.0.1:47801`; headless takes it from
`DAW_BRIDGE_APP_ORIGIN`).

## Layout

- `conn.rs` `Dialer` (direct or socket) and `Conn`, one connection either way as a stream and sink of messages.
- `link.rs` the link file, HMAC and nonce.
- `msg.rs` typed messages: `ServerMsg` (app to client; an unknown kind or shape is `Unknown(raw)`, never lost;
  JSON `null` numbers are 0 as in messages.ts) and `ClientMsg`.
- `client.rs` `Client`: connect and auth, `request` (answered by `req`), `events()` (broadcast of everything),
  `media_key`, `song_open`, and the native engine: `native_on`, `native_buffer`, `song(bytes, sources, links,
  renders)`, `play`, `stop`, `locate`, `set_loop`, `live`. Position and meters arrive as
  `ServerMsg::NativeState` (about 20 a second); `transport()` holds the newest.
- `media.rs` `Media`: the media connection, a port of `web/src/media/app.ts` (binary frames `[u32 id][u32 0] +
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
