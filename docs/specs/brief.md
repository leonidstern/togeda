# Browser DAW: shared brief for spec writers (2026-10-26)

Owner: Leo. Working name: none yet (call it "the DAW"). Separate product from O11 Session (Leo's networked jam plug-in, C++20, JUCE, Opus, Live and Intervals modes).

## Goal (Leo's words)
"A place for collaborative music production. It could have less features, but should work in common scenarios." Look and feel: Ableton Live style, Figma-like speed and polish.

## Decided
- Browser only for version 1. No desktop app. Native VST3/CLAP/AU cannot load in a browser.
- Version 2: a small desktop "connector" helper (Mac, Windows) hosts native VST3/CLAP/AU for the browser tab over a local connection; plug-in state saved in the project; collaborators without the plug-in hear an auto-rendered audio copy. VST3 SDK is MIT since 3.8 (Oct 2025), CLAP MIT, AU via Apple APIs. No JUCE (JUCE is AGPLv3 or paid).
- Jamming stays in the O11 Session plug-in inside each player's own DAW; the browser DAW imports recorded stems.
- Licences: permissive only (MIT/BSD/zlib/Apache). AGPL/GPL code (openDAW, GridSound, Tracktion Engine, JUCE, Ardour) is reading material at most, never copied.
- Architecture: heavy parts are C++ compiled to WebAssembly with Emscripten, Figma-style:
  - Audio engine: C++ on the realtime AudioWorklet thread (Emscripten Wasm Audio Worklets, -sAUDIO_WORKLET -sWASM_WORKERS). Transport, mixing graph, built-in devices, recording, plug-in delay compensation. One audio thread per AudioContext, 128-sample quanta; extra Wasm Workers render ahead via SharedArrayBuffer (site must be cross-origin isolated: COOP/COEP).
  - Renderer: C++ with Skia CanvasKit on WebGPU/WebGL (arrangement, piano roll, clip grid, mixer, meters).
  - Media: C/C++ in workers: decoding, waveform overviews, Signalsmith Stretch (MIT) for warping, Opus (BSD).
  - Project model: Loro CRDT (Rust to WASM, MIT; has Map, List, MovableList, Tree, Text, Counter; snapshots/time travel). Audio files stored by content hash in blob storage, only the hash in the CRDT.
  - Thin TypeScript shell: panels, menus, dialogs, sign-in, networking. No audio or drawing in JS.
  - Same C++ also builds natively (tests, server-side rendering, the v2 connector).
- Import/export: DAWproject (MIT, Bitwig/PreSonus XML in ZIP; read by Bitwig, Studio One, Cubase; NOT Ableton). Ableton users get stems.
- Later plug-in format in browser: WCLAP (CLAP compiled to WASM), young. Web Audio Modules 2 as alternative.

## Roadmap (agreed)
First release:
1. Shared project by link: live co-editing with visible cursors/presence, autosave, offline edits that sync later.
2. Arrangement view: audio and MIDI tracks; move, trim, split, loop clips; tempo and snap grid.
3. Audio in: drag in WAV/MP3; record from an audio interface with one-click latency calibration (loopback).
4. MIDI: piano roll, one synth, a drum sampler.
5. Mixer: volume, pan, mute, solo; built-in EQ, compressor, reverb, delay.
6. Comments pinned to the timeline; restore any earlier version.
7. Export a mixdown and stems.
Second release (rest of v1): clip grid with scenes (Session view), warping/time-stretch, sends, voice chat, DAWproject export.
Version 2: desktop connector for VST3/CLAP/AU.
Out of v1: native plug-ins, take comping, complex routing, video, notation, surround.

## "Works" means
- 32 tracks with built-in effects, no dropouts, on a 2020-era laptop.
- Chrome, Edge, Safari, Firefox on Mac and Windows (state per-browser gaps honestly).
- Local-first: a dropped connection never loses work.
- Audio uploaded once, shared by content hash.
- Browser audio adds roughly 10-40 ms; fine for arranging/mixing, weak for live monitoring through effects.
- Needs a small backend: sign-in, project storage, blob storage, CRDT sync relay, voice-chat signalling.

## Style for specs
Leo reads on his phone. Plain English, short sentences, concrete numbers and acceptance criteria, no filler. Every requirement testable. Mark anything uncertain as an open question rather than inventing it.

## Update 2026-10-26 10:31: the product is a home for jams (Leo)
Leo's original idea: "this kind of daw for jam sessions, so people could upload their jams online, edit in collaborative mode, some features could get stems for them from jam and help to build up projects."
- O11 Session (the jam plug-in) has two modes: Intervals (NINJAM-style: each player's audio for one interval of BPI beats at the room BPM is sent as a separate stream per player/channel and heard one interval late; Opus raw packets or FLAC) and Live (direct all-to-all real-time UDP, 10 ms Opus frames, per-player streams). Rooms are hosted by one player's plug-in. Room settings: BPM, BPI (2/4/8/12/16), mode, codec. There is a text chat. The plug-in currently does NOT record jams; a test client can record what it hears to one WAV.
- So per-player stems are naturally available: each player is a separate stream with known tempo and interval boundaries. AI stem separation (e.g. Demucs, server-side) is only for mixed recordings.
- Proposed (awaiting Leo's confirmation, treat as the working plan) first release, rebuilt around jams:
  1. Upload a jam: per-player tracks plus room tempo, interval markers and chat, uploaded as a new online project; the jam's players invited.
  2. Edit together live (co-editing, cursors, autosave, offline-safe).
  3. Jam-to-song tools: markers per interval, highlight finder (energy and repetition), trim silence, split, loop/duplicate sections, fades.
  4. Mixer with EQ, compressor, reverb, delay.
  5. Comments and version history.
  6. Export mixdown and stems.
  7. Exporter plug-in (desktop VST3/AU/CLAP, JUCE is OK for this one; separate from O11 Session) to send tracks from any desktop DAW (audio, name, tempo, position; captured during offline export).
- Moves to the second release: in-browser recording, MIDI (piano roll, synth, drum sampler), clip grid, warping, voice chat, AI stem separation, partial import of Ableton .als / Reaper .rpp / DAWproject (tracks, audio/MIDI clips, tempo, warp markers, mixer levels; devices as placeholders).
- Open: does jam upload live in the O11 Session plug-in (recommended: it has the per-player streams) or in the exporter plug-in? Leo said the exporter itself is "not in session plugin".

## Desktop connector design rule (Leo, 2026-10-26 20:59)
"connector just to run, everything else in browser like search and insert etc". The V2 connector is headless: it scans installed VST3/AU/CLAP, hosts instances and processes audio/MIDI sent from the browser engine's render-ahead (latency compensated). All UI is in the browser: plug-in browser and search, insert, reorder, bypass, remove, presets, per-track insert chains, and a generic parameter panel built from each plug-in's parameter list. The plug-in's own native editor can only open as a desktop window (optional "Open plug-in window" button). Plug-in state saved per track in the project; collaborators lacking a plug-in get that track's rendered audio copy.
