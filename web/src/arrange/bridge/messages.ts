// Messages from Togeda Bridge (bridge/src/core/Bridge.cpp), checked before the
// page acts on them: anything on the bridge's port can talk to us, and a
// plug-in can hand back odd values. A message that doesn't match is dropped
// (logged once per kind), so it can't put bad values into the project.

import * as z from "zod/mini";

/** JSON has no NaN: the bridge's JSON library writes a plug-in's NaN as null. */
const num = z.pipe(z.nullable(z.number()), z.transform((v) => v ?? 0));
/** The output in Native (bridge core/NativeOut.h Info): the Mac's, or Windows' through WASAPI with Low Latency (Exclusive). */
const nativeOut = z.object({ buffer: z.int(), min: z.int(), max: z.int(), rate: num, deviceMs: num, device: z.string().check(z.maxLength(300)),
  canExclusive: z.optional(z.boolean()), exclusive: z.optional(z.boolean()), note: z.optional(z.string().check(z.maxLength(300))) });
const str = z.string().check(z.maxLength(10_000));
const id = z.string().check(z.maxLength(200));

const plugin = z.object({ id, format: id, name: str, vendor: str, version: str, category: str, tags: z.optional(str) });
const slot = z.object({
  key: id, plugin: id, name: z.optional(str), status: id, error: z.optional(str), warning: z.optional(str),
  latency: z.optional(num), editor: z.optional(z.boolean()),
});
const param = z.object({ i: z.int(), id: str, name: str, unit: str, v: num, text: str, steps: z.int(), def: z.optional(num) });
const bands = z.array(z.int()).check(z.maxLength(64));
const info = z.object({ id: str, name: str, unit: str, v: num, text: str });
const midiPort = z.object({ name: str, on: z.boolean(), open: z.boolean(), error: z.optional(str) });
const hwDevice = z.object({ id: str, name: str, ins: z.int(), outs: z.int() });
const midiBytes = z.array(z.int().check(z.gte(0), z.lte(255))).check(z.maxLength(1024));

const message = z.discriminatedUnion("t", [
  z.object({ t: z.literal("hello"), nonce: id, version: z.optional(str), formats: z.optional(z.array(id).check(z.maxLength(32))),
    can: z.optional(z.array(id).check(z.maxLength(64))) }),
  z.object({ t: z.literal("paired"), id, token: id }),
  z.object({ t: z.literal("ready"), mac: z.optional(id) }),
  // hidden: ids of installed plug-ins in a format hidden in Settings › Plug-ins (not offered, still installed).
  z.object({ t: z.literal("plugins"), list: z.array(plugin).check(z.maxLength(20_000)), hidden: z.optional(z.array(str).check(z.maxLength(20_000))), scanning: z.optional(z.boolean()) }),
  // realign: the bridge lines a running stream up with a new latency itself (Chain::refreshLatency);
  // older bridges need a new epoch for it.
  // lead: frames play waits for outboard gear in the chain (bridge core/Hardware.h), 0 without.
  z.object({ t: z.literal("chain"), track: id, stream: z.int(), latency: num, realign: z.optional(z.boolean()), lead: z.optional(z.int()), slots: z.array(slot).check(z.maxLength(256)) }),
  z.object({ t: z.literal("latency"), track: id, samples: num, realign: z.optional(z.boolean()), lead: z.optional(z.int()) }),
  // After a render: its blocks that missed their moment through outboard gear (a gap in the print).
  z.object({ t: z.literal("renderLate"), track: id, count: z.int() }),
  z.object({ t: z.literal("params"), track: id, key: id, list: z.array(param).check(z.maxLength(4000)) }),
  z.object({ t: z.literal("param"), track: id, key: id, i: z.int(), id: z.optional(str), v: num, text: str, echo: z.optional(z.boolean()) }),
  z.object({ t: z.literal("dirty"), track: id, key: id }),
  z.object({ t: z.literal("state"), track: id, key: id, plugin: id, data: z.string(), params: z.optional(z.array(info)), req: z.optional(z.int()) }),
  // Preset surfing on a card (Leo 2026-11-30): the plug-in's own presets (factory and preset files, by number), one
  // of them or a library patch loaded into the plug-in that plays (its settings, as with "state"), and a
  // Spectrasonics library's patches ([folder, name]) read from the library files.
  z.object({ t: z.literal("presets"), track: id, key: id, list: z.array(z.object({ name: str, folder: str, file: z.boolean() })).check(z.maxLength(2000)), req: z.optional(z.int()) }),
  z.object({ t: z.literal("presetLoaded"), track: id, key: id, plugin: id, data: z.string(), params: z.optional(z.array(info)), req: z.optional(z.int()) }),
  z.object({ t: z.literal("library"), product: id, list: z.array(z.tuple([str, str])).check(z.maxLength(200_000)), req: z.optional(z.int()) }),
  // A setState the plug-in took: settings it reports after this are the new ones.
  z.object({ t: z.literal("stateSet"), track: id, key: id, ok: z.optional(z.boolean()), latency: z.optional(z.number()) }),
  z.object({ t: z.literal("editor"), track: id, key: id, open: z.boolean() }),
  z.object({
    t: z.literal("stats"), cpu: num, net: z.optional(num),
    tracks: z.array(z.object({
      track: id, load: num, latency: num, backlog: num, resets: z.optional(z.int()), late: z.optional(z.int()),
      slots: z.optional(z.array(z.object({ key: id, load: num, asleep: z.optional(z.boolean()) })).check(z.maxLength(256))),
    })).check(z.maxLength(1000)),
  }),
  // Levels of devices whose meters are on screen: per block, [epoch, stream
  // position, frames, peak in dB, peak out dB, the plug-in's own gain
  // reduction in dB or null], and the spectrum when asked for.
  z.object({
    t: z.literal("levels"), track: id,
    slots: z.array(z.object({
      key: id, w: z.array(z.tuple([z.int(), z.int(), z.int(), num, num, z.nullable(z.number())])).check(z.maxLength(256)),
      // With the spectrum on: each block's band levels in dB, [in, out], or null.
      s: z.optional(z.array(z.nullable(z.tuple([bands, bands]))).check(z.maxLength(256))),
      // With stereo on: each block's output correlation, -1..1, or null when silent.
      c: z.optional(z.array(z.nullable(num)).check(z.maxLength(256))),
    })).check(z.maxLength(64)),
  }),
  z.object({
    t: z.literal("places"), list: z.array(z.object({ id, name: str })).check(z.maxLength(500)),
    canAdd: z.optional(z.boolean()), added: z.optional(id),
  }),
  z.object({
    t: z.literal("listing"), req: z.int(), place: id, path: str,
    entries: z.array(z.object({ name: str, dir: z.optional(z.boolean()), size: z.optional(num) })).check(z.maxLength(5000)),
  }),
  // One chunk of a file in Places: base64 of at most 4 MB (kPlaceChunk).
  z.object({ t: z.literal("file"), req: z.int(), offset: num, size: num, data: z.string().check(z.maxLength(6_000_000)) }),
  // The Togeda window's song folder (bridge core/SongFolders.h): where it is,
  // the sounds already in it, and each written piece of a file.
  z.object({
    t: z.literal("song"), req: z.int(), project: id, folder: str,
    have: z.array(z.string().check(z.regex(/^[0-9a-f]{64}$/))).check(z.maxLength(100_000)),
    /** Lock to This Mac (cloud upload pick 8); an older app says nothing. */
    locked: z.optional(z.boolean()),
    /** The song this project is an alternative of (Alternatives/<name>/ in its folder), "" for none. */
    altOf: z.optional(z.string().check(z.maxLength(100))),
  }),
  // A song's alternatives, each with a token that reads its file (openRead); Combine into One Project; an
  // alternative's folder to the Trash; the newest project offered to an empty window.
  z.object({ t: z.literal("songAlts"), req: z.int(), alts: z.array(z.object({ project: id, name: str, token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)) })).check(z.maxLength(1000)) }),
  z.object({ t: z.literal("songFolded"), req: z.int() }),
  z.object({ t: z.literal("songForgot"), req: z.int() }),
  z.object({ t: z.literal("songLatest"), req: z.int(), offered: z.boolean() }),
  // Stop Sharing's project took the folder; Lock to This Mac as it is now.
  z.object({ t: z.literal("songMoved"), req: z.int() }),
  z.object({ t: z.literal("songLocked"), req: z.int(), locked: z.boolean() }),
  // What the app keeps for the window changed (bridge core/AppState.h): the page hears it from the window instead (../../appState.ts).
  z.object({ t: z.literal("appStateChanged"), key: str, value: z.nullable(str) }),
  z.object({ t: z.literal("songWritten"), req: z.int(), offset: num, done: z.optional(z.boolean()), skipped: z.optional(z.boolean()) }),
  // Edits from outside the window (headless agents): the song file changed (read it with openRead and its token);
  // sounds another writer put in Audio Files, now the song's.
  z.object({
    t: z.literal("songChecked"), req: z.int(), changed: z.boolean(), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))),
    audio: z.array(str).check(z.maxLength(5000)),
    // Agents asking while the window has the project open: write now ("flush"), or bring in their edits ("edit", read with the token).
    inbox: z.optional(z.array(z.object({ id: z.string().check(z.regex(/^[0-9a-f]{1,32}$/)), kind: z.enum(["flush", "edit", "ask"]), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))), body: z.optional(z.string().check(z.maxLength(8192))) })).check(z.maxLength(16))),
  }),
  z.object({ t: z.literal("songInboxDone"), req: z.int() }),
  // An agent's ask just landed in the open project's inbox: look now (headless speed rec 1).
  z.object({ t: z.literal("songInboxWaiting"), project: id }),
  // The project's picture in its folder's Picture (an agent attached it): read it with openRead and the token; none when it isn't there.
  z.object({ t: z.literal("songPictured"), req: z.int(), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))), size: z.optional(num) }),
  // A video from a link (songDownload) and Make Playable Copy (songPlayableCopy), into the folder's Picture:
  // read it with openRead and the token; an error says why not; neither (a copy) when the person canceled.
  z.object({ t: z.literal("songDownloaded"), req: z.int(), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))), size: z.optional(num), error: z.optional(z.string().check(z.maxLength(400))) }),
  z.object({ t: z.literal("songCopied"), req: z.int(), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))), name: z.optional(z.string().check(z.maxLength(500))), size: z.optional(num), error: z.optional(z.string().check(z.maxLength(400))) }),
  z.object({ t: z.literal("songCopying"), p: num }),
  // Exports the app makes (Bridge.cpp handleExport): started; how far (0..1); the files in Bounced Files, read
  // with openRead and their tokens. A level or peak of null is silence (-Infinity).
  z.object({ t: z.literal("exportStarted"), req: z.int(), job: z.int(), dir: z.optional(z.string().check(z.maxLength(4096))) }),
  z.object({ t: z.literal("exportProgress"), job: z.int(), p: num }),
  z.object({
    t: z.literal("exportDone"), req: z.optional(z.int()), job: z.int(), error: z.optional(z.string().check(z.maxLength(2000))),
    dir: z.optional(z.string().check(z.maxLength(4096))), tail: z.optional(num), frames: z.optional(num),
    files: z.array(z.object({
      key: z.string().check(z.maxLength(100)), name: z.string().check(z.maxLength(500)), token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)),
      channels: z.int(), peakDb: z.nullable(z.number()), overs: num, size: num,
      // Made for the project's Audio Files (Commit Track, Consolidate, Render with Plug-in in the app).
      hash: z.optional(z.string().check(z.regex(/^[0-9a-f]{64}$/))), frames: z.optional(num),
      // Its waveform (peaks-v1, base64), so the window takes it without reading the file back (Leo 2026-11-30, rec 1).
      peaks: z.optional(z.string().check(z.maxLength(40_000_000), z.regex(/^[A-Za-z0-9+/]*={0,2}$/))),
      // Share Copy made in the app (pictureRead "copy"): its picture size.
      w: z.optional(z.int()), h: z.optional(z.int()),
    })).check(z.maxLength(600)),
    loudness: z.optional(z.object({ lufs: z.nullable(z.number()), truePeak: z.nullable(z.number()), lra: num, samplePeak: z.nullable(z.number()) })),
    missing: z.optional(z.array(z.string().check(z.regex(/^[0-9a-f]{64}$/))).check(z.maxLength(5000))),
    m4a: z.optional(z.object({ name: z.string().check(z.maxLength(500)), token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)), size: num })),
    m4aError: z.optional(z.string().check(z.maxLength(400))),
    video: z.optional(z.object({ name: z.string().check(z.maxLength(500)), token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)), size: num })),
    // A picture read in the app (pictureRead): its cut marks, in seconds.
    cuts: z.optional(z.array(num).check(z.maxLength(200_000))),
  }),
  z.object({ t: z.literal("exportNoted"), req: z.int() }),
  // Voice notes recorded by the app (rec 16).
  z.object({ t: z.literal("voiceStarted"), req: z.int() }),
  z.object({ t: z.literal("voiceLevel"), req: z.int(), level: num, secs: num }),
  z.object({ t: z.literal("voiceStopped"), req: z.int(), secs: num, token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))), size: z.optional(num) }),
  // A file converted with Apple's decoders (rec 9): each piece taken (job), the last answers with the FLAC's token.
  z.object({ t: z.literal("audioConverted"), req: z.int(), job: z.int(), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))), size: z.optional(num) }),
  // Save to Computer in the window (rec 14): the sound copied into Bounced Files.
  z.object({ t: z.literal("nativeMicCalibrated"), req: z.int(), ok: z.boolean(), frames: z.int(), error: z.optional(z.string().check(z.maxLength(400))) }),
  z.object({ t: z.literal("songNeed"), req: z.int(), need: z.array(z.string().check(z.regex(/^[0-9a-f]{64}$/))).check(z.maxLength(10000)) }),
  z.object({ t: z.literal("songAdopted"), req: z.int(), done: z.boolean() }),
  // The window's media connection key (bridge core/MediaStore.h, ../../media/app.ts).
  z.object({ t: z.literal("mediaKey"), req: z.int(), key: z.string().check(z.regex(/^[0-9a-f]{64}$/)) }),
  z.object({ t: z.literal("exportCopied"), req: z.int(), token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)), name: z.string().check(z.maxLength(500)) }),
  // An AAF's linked media found on disk (rec 15): read with openRead.
  z.object({ t: z.literal("linkedFile"), req: z.int(), token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)), name: z.string().check(z.maxLength(500)), size: num }),
  // Audio analysis made in the app (bridge core/Analyze.h, rec 11): beats or hits in frames, or levels (base64 float32).
  z.object({ t: z.literal("analyzed"), req: z.int(), frames: num, at: z.optional(z.array(z.int()).check(z.maxLength(20_000_000))),
    bpm: z.optional(num), downbeat: z.optional(num), confidence: z.optional(num), levels: z.optional(z.string()) }),
  z.object({ t: z.literal("exportSaved"), req: z.int(), offset: num, folder: z.optional(z.string().check(z.maxLength(500))), done: z.optional(z.boolean()),
    name: z.optional(z.string().check(z.maxLength(500))), token: z.optional(z.string().check(z.regex(/^[0-9a-f]{1,64}$/))) }),
  // Ask Agent (../agentAsk.ts): Claude Code started on a comment; later how it ended.
  z.object({ t: z.literal("agentStarted"), req: z.int(), thread: str }),
  z.object({
    t: z.literal("agentDone"), project: str, thread: str, ok: z.boolean(),
    session: z.optional(z.string().check(z.regex(/^[0-9a-f-]{1,100}$/))), message: z.optional(z.string().check(z.maxLength(2000))),
  }),
  // Song files opened from the Finder (bridge Bridge::offerFile): some wait;
  // the list (and each one's Audio Files beside it); a piece of one.
  z.object({ t: z.literal("opensWaiting") }),
  z.object({
    t: z.literal("opens"), req: z.int(),
    files: z.array(z.object({
      token: z.string().check(z.regex(/^[0-9a-f]{1,64}$/)), kind: z.enum(["togeda", "dawproject"]), name: str, size: num, project: z.string().check(z.maxLength(100)),
      audio: z.array(z.object({ name: str, size: num })).check(z.maxLength(5000)),
    })).check(z.maxLength(100)),
  }),
  z.object({ t: z.literal("openFile"), req: z.int(), offset: num, size: num, data: z.string().check(z.maxLength(6_000_000)) }),
  z.object({ t: z.literal("songQuick"), req: z.int(), offset: num, size: num, data: z.string().check(z.maxLength(6_000_000)) }),
  // The app uploads a project's audio from its folder (bridge core/Uploads.h): queued; and the queue, whenever it changes.
  z.object({ t: z.literal("songUploading"), req: z.int() }),
  z.object({
    t: z.literal("uploads"), req: z.optional(z.int()),
    items: z.array(z.object({
      project: z.string().check(z.maxLength(100)), hash: z.string().check(z.regex(/^[0-9a-f]{64}$/)), upload: z.string().check(z.maxLength(64)),
      state: z.enum(["waiting", "sending", "done", "failed"]), sent: num, size: num, error: z.string().check(z.maxLength(500)),
    })).check(z.maxLength(100_000)),
  }),
  // The native engine (bridge core/NativeEngine.h): Native on or off, and
  // 20 times a second while it plays: the playhead, peaks (tracks, then Main),
  // files not in the song's folder (said once each).
  // out: the Mac output's Buffer Size (frames per cycle, in the device's
  // frames), the range it allows, its rate, its own latency past the buffer
  // and its name (Leo 2026-11-09); nativeOut again when it changes.
  z.object({ t: z.literal("native"), on: z.boolean(), rate: z.int(), out: z.optional(nativeOut) }),
  z.object({ t: z.literal("nativeOut"), out: nativeOut }),
  // Recording in Native (recording recs 1 and 2): a take started, stopped (where it starts in the song, its
  // length, whether audio was lost), and its float32 stereo samples a piece at a time.
  z.object({ t: z.literal("nativeRec"), on: z.boolean(), req: z.optional(z.int()) }),
  z.object({ t: z.literal("nativeTake"), start: num, frames: num, lost: z.boolean(), req: z.optional(z.int()) }),
  z.object({ t: z.literal("nativeTakeData"), offset: num, size: num, data: z.string().check(z.maxLength(1_500_000)), req: z.optional(z.int()) }),
  z.object({
    t: z.literal("nativeState"), playing: z.boolean(), pos: num,
    peaks: z.array(num).check(z.maxLength(257)),
    missing: z.array(z.string().check(z.regex(/^[0-9a-f]{64}$/))).check(z.maxLength(4096)),
    // Main's loudness: momentary, short-term, integrated (LUFS), true peak (dBTP); null before there is any.
    loud: z.optional(z.array(z.nullable(num)).check(z.maxLength(4))),
    // Dropouts since the last state, while playing: the Mac's overloads, plug-in blocks back late, frames not read from disk in time.
    drops: z.optional(z.object({ over: num, plugins: num, disk: num })),
  }),
  z.object({ t: z.literal("error"), code: z.optional(id), message: z.optional(str), for: z.optional(id), req: z.optional(z.int()), track: z.optional(id), key: z.optional(id) }),
  z.object({ t: z.literal("pong"), at: z.optional(num) }),
  // MIDI controllers (bridge core/Midi.h): the ports on this computer, whether
  // this page owns them, and their messages, each [port, bytes].
  z.object({
    t: z.literal("midiPorts"),
    ins: z.array(midiPort).check(z.maxLength(256)), outs: z.array(midiPort).check(z.maxLength(256)),
  }),
  z.object({ t: z.literal("midiOwner"), mine: z.boolean() }),
  z.object({ t: z.literal("midi"), ev: z.array(z.tuple([str, midiBytes])).check(z.maxLength(4096)), age: z.optional(z.array(z.number()).check(z.maxLength(4096))) }),
  // Outboard gear (bridge core/Hardware.h): the Audio menu's Hardware
  // Interface (the interfaces with inputs and outputs, the one picked, "" for
  // automatic, the one open now), a hardware plug-in's own state (on this Mac
  // or where the gear is, its MIDI port) and a Ping's round trip in frames.
  z.object({
    t: z.literal("hwStatus"), devices: z.array(hwDevice).check(z.maxLength(64)), picked: str, open: z.boolean(), mac: str,
    midi: z.array(str).check(z.maxLength(256)), device: z.optional(z.extend(hwDevice, { buffer: z.int() })), error: z.optional(str),
    // Recording from its inputs in Native: the round trip takes move back by, and whether Calibrate measured it.
    roundTrip: z.optional(z.int()), measured: z.optional(z.boolean()),
  }),
  z.object({ t: z.literal("hwCalibrated"), ok: z.boolean(), frames: z.int(), error: z.optional(str) }),
  z.object({ t: z.literal("hw"), track: id, key: id, here: z.boolean(), mac: str, instrument: z.boolean(), port: str }),
  z.object({ t: z.literal("hwPing"), track: id, key: id, ok: z.boolean(), frames: z.int(), error: z.optional(str) }),
  // What went out to a test port (headless Bridge with DAW_BRIDGE_MIDI=test), for tests.
  z.object({ t: z.literal("midiSent"), port: str, d: midiBytes }),
]);
export type BridgeMessage = z.infer<typeof message>;
export type NativeOutInfo = z.infer<typeof nativeOut>;
export type HardwareStatus = Extract<BridgeMessage, { t: "hwStatus" }>;

const warned = new Set<string>();
/** The message, or null when it isn't one the page knows how to handle. */
export function parseBridgeMessage(text: string): BridgeMessage | null {
  let raw: unknown;
  try { raw = JSON.parse(text); } catch { raw = undefined; }
  const r = message.safeParse(raw);
  if (r.success) return r.data;
  const kind = String((raw as { t?: unknown } | null)?.t ?? "not JSON");
  if (!warned.has(kind)) {
    warned.add(kind);
    console.warn(`Togeda app: ignored a "${kind}" message that doesn't match:`, z.prettifyError(r.error));
  }
  return null;
}
