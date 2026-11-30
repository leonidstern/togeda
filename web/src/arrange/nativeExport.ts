// Exports made in the app (Leo 2026-11-30, "do 1 and 3 do more native"): in the Togeda window, a mix or stems
// render in the app's own process (bridge core/NativeExport.h) and go straight into the project's Bounced
// Files. The page decides everything as for its own export (./export.ts renderFiles: what plays, file names,
// Turn Down, the BWF stamp) and loads each plug-in chain's print copy as for its own prints (./prints.ts); the
// app decodes the files from the project's folder, prints the chains a routing level at a time in its own
// process (no block crosses the connection) and renders the passes side by side with the engine's export code.
// Outboard gear prints in real time with a retry, so a job with gear in it stays on the page's path, and so
// does one whose audio isn't all in the folder yet (the app says which).

import { inApp } from "../app";
import type { ExportContext, ExportOptions, RenderResult, Rendered } from "./export";
import type { BridgeClient, ExportDone, RenderSlot } from "./bridge/client";
import type { Engine } from "./engine";
import { RATE, type Made } from "./media";
import { fxOff, type Model } from "./model";
import { chains } from "./prints";
import { BRIDGE_START } from "./bridge/name";
import type { Prints } from "./video-worker";

/** Audio fed before a range starts so reverbs and compressors are going (./prints.ts PREROLL). */
const PREROLL = 2 * RATE;
const FORMAT_CODE = { int24: 0, float32: 1, int16: 2 } as const;

function base64(b: Uint8Array): string {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}

/** This export can be made in the app: the window, an app that makes them, a mix, stems or To Share, no outboard gear. */
export function inAppExport(ctx: ExportContext, opts: ExportOptions, printing: boolean): boolean {
  const b = ctx.bridge;
  if (!inApp || (globalThis as { __pageExport?: boolean }).__pageExport) return false;
  if (!b || b.state !== "ready" || !b.can.has("exportRun") || !ctx.projectId || !ctx.engine.exportSnap) return false;
  if (opts.kind === "video" ? opts.videoFor !== "share" || !opts.appVideo || !b.can.has("exportVideo") : opts.kind !== "mix" && opts.kind !== "stems") return false;
  if (opts.m4a && !b.can.has("exportM4a")) return false; // the page's own AAC encoder needs the WAV in the page
  if (opts.measure && !b.can.has("exportMeasure")) return false; // an older app would write the mix into Bounced Files
  return !printing || !chains(ctx.model).some((t) => t.fx.some((x) => x.plugin.startsWith("Hardware:") && !fxOff(t, x)));
}

/** A print for exportRun: [engine index, chain] and its key, so the app keeps it in the project's Print Cache (rec 12). */
function withKey(bridge: BridgeClient, index: number, id: string): [number, string] | [number, string, string] {
  const key = bridge.printKeyOf(id);
  return key ? [index, id, key] : [index, id];
}

export type AppPass = { key: string; name: string; track: number; channels: number; measure: boolean };

/**
 * The export in the app. Null when the app can't take it after all (audio not in the folder yet): the page
 * then makes it itself. Throws "cancelled" when the signal aborts, else the app's sentence.
 */
export async function renderInApp(ctx: ExportContext, opts: ExportOptions, o: {
  start: number; end: number; printing: boolean; tail: number; passes: AppPass[]; master: number; stemsFolder: string;
}, progress: (done: number) => void, signal: AbortSignal): Promise<RenderResult | null> {
  const bridge = ctx.bridge!, snap = ctx.engine.exportSnap!, model = ctx.model;
  const mainId = model.masterTrack()?.id ?? null;
  const prints: ([number, string] | [number, string, string])[] = [];
  const loaded: string[] = [];
  const at = o.printing ? Math.max(0, o.start - PREROLL) : o.start;
  const tick = model.framesToTicks(at);
  const [num, den] = model.sigAt(tick);
  try {
    if (o.printing) {
      // One chain after another, as the page's prints load them: two copies of a plug-in starting at once can
      // clash (Omnisphere's STEAM check file, 2026-11-28).
      const want = chains(model).flatMap((t) => {
        const index = t.id === mainId ? -1 : ctx.engine.exportIndexOf(t.id);
        return index === undefined ? [] : [[index, t.id] as [number, string]];
      });
      for (const [index, track] of want) {
        if (signal.aborted) throw new Error("cancelled");
        const id = await bridge.loadPrint(track, signal);
        loaded.push(id);
        prints.push(withKey(bridge, index, id));
        progress((0.1 * prints.length) / want.length);
      }
    }
    const base = o.printing ? 0.1 : 0;
    const rate = opts.rate ?? RATE;
    const done = await bridge.exportRun({
      project: ctx.projectId, snap: base64(snap.snap), sources: snap.sources, renders: snap.renders,
      start: o.start, end: o.end, tail: o.tail, untilSilent: o.printing && opts.tail === "silent", prints,
      bpm: model.bpmAt(tick), num, den,
      // To Share: the mix only goes into the video (the app names it).
      passes: (opts.kind === "video" ? o.passes.slice(0, 1).map((p) => ({ ...p, name: "mix.wav" })) : o.passes).map((p) => ({ ...p, gain: 10 ** ((opts.gainDb.get(p.key) ?? 0) / 20), description: p.name.replace(/\.wav$/i, "") })),
      heard: opts.mode === "heard", master: o.master, format: FORMAT_CODE[opts.format], rate,
      bext: true, stampAt: model.startSeconds() + o.start / RATE, folder: o.stemsFolder, m4a: !!opts.m4a,
      ...(opts.kind === "video" ? { video: opts.appVideo } : {}),
      // Measure Loudness (rec 13): the mix measured in the app, no file written.
      ...(opts.measure ? { to: "measure" } : {}),
    }, (p) => progress(base + (1 - base) * p), signal);
    if (done.error === "cancelled" || signal.aborted) throw new Error("cancelled");
    if (done.error === "missing") return null;
    if (done.error) throw new Error(`${BRIDGE_START} couldn't export: ${done.error}.`);
    const db = (v: number | null | undefined) => (typeof v === "number" ? v : -Infinity);
    const files: Rendered[] = done.files.map((f) => ({
      key: f.key, name: f.name, channels: f.channels, frames: done.frames ?? 0, peakDb: db(f.peakDb), overs: f.overs,
      gainDb: opts.gainDb.get(f.key) ?? 0, data: new Blob(), crc: 0, token: f.token, size: f.size,
    }));
    const l = done.loudness;
    return {
      files, frames: done.frames ?? 0, rate, tail: done.tail ?? 0,
      loudness: { lufs: db(l?.lufs), truePeak: db(l?.truePeak), lra: l?.lra ?? 0, samplePeak: db(l?.samplePeak) },
      // Stems go in a folder of their own, renamed by the app when the name was taken: its name, not ours.
      inApp: { dir: done.dir ?? "", folder: o.stemsFolder ? (done.dir ?? "").split(/[\\/]/).filter(Boolean).pop() ?? o.stemsFolder : null, m4a: done.m4a ?? null, m4aError: done.m4aError ?? null,
        video: done.video ?? null },
    };
  } finally {
    for (const id of loaded) bridge.unloadPrint(id);
  }
}

// ---------- Sounds the app makes for the project (Leo 2026-11-30, rec 4) ----------
// Commit Track and Consolidate (exportRun `to` "audio") and Render with Plug-in (processRun) render in the app
// as an export does, into the project's Audio Files as its own sounds (so the window's copy of them is skipped).
// The page then takes the file into Project Audio as if it had made it (Media.importFile). Null from each: the
// app can't (not the window, an older app, a file not in the folder yet), and the page makes it itself.

/** The app makes sounds for this project: the Togeda window and an app that does. */
export function appMakesAudio(bridge: BridgeClient | null | undefined): bridge is BridgeClient {
  if (!inApp || (globalThis as { __pageExport?: boolean }).__pageExport) return false;
  return !!bridge && bridge.state === "ready" && bridge.can.has("exportAudio") && !!bridge.projectId;
}

/**
 * A file the app made in Audio Files, with what the app said of it (hash, length, waveform) and a reader for the
 * page's own copy: media.takeMade takes it without reading it back first (Leo 2026-11-30, rec 1).
 */
export type MadeFile = Made & { key: string };
function madeFiles(bridge: BridgeClient, done: ExportDone, frames: number): MadeFile[] {
  return done.files.map((f) => ({
    key: f.key, name: f.name, hash: f.hash ?? "", frames: f.frames ?? frames, channels: f.channels, size: f.size,
    peaks: f.peaks ? fromBase64(f.peaks) : null,
    read: async () => new File([await bridge.openRead(f.token) as BlobPart], f.name, { type: "audio/wav" }),
  }));
}
function fromBase64(b64: string): Uint8Array {
  const s = atob(b64), out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

/**
 * Tracks rendered in the app into Audio Files, pre-fader (For Mixing), 32-bit float, stamped at `stampAt`:
 * Commit Track (one track with its plug-ins printed: `prints`, and a tail cut where it falls silent) and
 * Consolidate (several, no plug-ins). Throws "cancelled" or the app's sentence.
 */
export async function tracksInApp(d: { bridge: BridgeClient; engine: Engine; model: Model }, o: {
  start: number; end: number; tail: number; prints: string[];
  passes: { key: string; name: string; track: number; channels: number }[]; stampAt: number;
}, progress: (done: number) => void, signal?: AbortSignal): Promise<MadeFile[] | null> {
  const { bridge, engine, model } = d, snap = engine.exportSnap;
  if (!snap) return null;
  const loaded: string[] = [], prints: ([number, string] | [number, string, string])[] = [];
  const at = o.prints.length ? Math.max(0, o.start - PREROLL) : o.start;
  const tick = model.framesToTicks(at);
  const [num, den] = model.sigAt(tick);
  try {
    for (const track of o.prints) {
      if (signal?.aborted) throw new Error("cancelled");
      const index = engine.exportIndexOf(track);
      if (index === undefined) continue;
      const id = await bridge.loadPrint(track, signal);
      loaded.push(id);
      prints.push(withKey(bridge, index, id));
    }
    const base = o.prints.length ? 0.1 : 0;
    progress(base);
    const done = await bridge.exportRun({
      to: "audio", project: bridge.projectId, snap: base64(snap.snap), sources: snap.sources, renders: snap.renders,
      start: o.start, end: o.end, tail: o.tail, untilSilent: o.tail > 0, prints, bpm: model.bpmAt(tick), num, den,
      passes: o.passes.map((p) => ({ ...p, gain: 1, description: p.name.replace(/\.wav$/i, "") })),
      heard: false, master: 1, format: FORMAT_CODE.float32, rate: RATE, bext: true, stampAt: o.stampAt, folder: "", m4a: false,
    }, (p) => progress(base + (1 - base) * p * 0.95), signal);
    if (done.error === "cancelled" || signal?.aborted) throw new Error("cancelled");
    if (done.error === "missing") return null;
    if (done.error) throw new Error(`${BRIDGE_START} couldn't render it: ${done.error}.`);
    const made = madeFiles(bridge, done, done.frames ?? 0);
    if (signal?.aborted) throw new Error("cancelled"); // canceled while it was read back: not used
    return made;
  } finally {
    for (const id of loaded) bridge.unloadPrint(id);
  }
}

/**
 * Render with Plug-in in the app: frames [from, to) of a project's file (channel `ch`, else its first two)
 * through one plug-in, as process.ts run() makes it, into Audio Files. Throws "Render canceled." or the app's sentence.
 */
type ProcessJob = {
  hash: string; ch: number | null; from: number; to: number; tail: boolean; name: string; stampAt: number;
  chain: { name: string; slots: RenderSlot[] };
};
export async function processInApp(bridge: BridgeClient, model: Model, o: ProcessJob, progress: (done: number) => void,
  signal?: AbortSignal): Promise<MadeFile | null> {
  const reused = keptRender?.bridge === bridge && keptRender.key === JSON.stringify(o.chain);
  try { return await processOnce(bridge, model, o, progress, signal); } catch (e) {
    // A kept plug-in the app no longer has (it restarted meanwhile): once more, loaded afresh.
    if (!reused || signal?.aborted) throw e;
    return processOnce(bridge, model, o, progress, signal);
  }
}
async function processOnce(bridge: BridgeClient, model: Model, o: ProcessJob, progress: (done: number) => void,
  signal?: AbortSignal): Promise<MadeFile | null> {
  if (signal?.aborted) throw new Error("Render canceled.");
  // The plug-in stays loaded between renders with the same settings (rec 7): a next clip starts at once.
  const key = JSON.stringify(o.chain);
  let id: string;
  const kept = keptRender?.bridge === bridge && keptRender.key === key && bridge.state === "ready" ? keptRender.id : null;
  if (keptRender && !kept) dropKeptRender();
  if (kept) { id = kept; clearTimeout(keptRender!.timer); keptRender = null; }
  else try { id = await bridge.loadPrint(`proc-${o.hash.slice(0, 8)}`, signal, o.chain); } catch (e) {
    if (signal?.aborted) throw new Error("Render canceled.");
    throw e;
  }
  let keep = false;
  try {
    const [num, den] = model.sig();
    const done = await bridge.exportRun({
      t: "processRun", project: bridge.projectId, chain: id, hash: o.hash, ch: o.ch ?? -1, from: o.from, to: o.to, tail: o.tail,
      name: `${o.name.replace(/[\\/:]/g, " ").slice(0, 120)}.wav`, description: o.name.slice(0, 250), stampAt: o.stampAt,
      bpm: model.bpm(), num, den, ...(bridge.printKeyOf(id) ? { key: bridge.printKeyOf(id) } : {}),
    }, progress, signal);
    if (done.error === "cancelled" || signal?.aborted) throw new Error("Render canceled.");
    if (done.error === "missing") return null;
    if (done.error) throw new Error(`${BRIDGE_START} couldn't render it: ${done.error}.`);
    const made = madeFiles(bridge, done, 0)[0] ?? null;
    if (signal?.aborted) throw new Error("Render canceled.");
    keep = true;
    return made;
  } finally {
    if (keep) keptRender = { bridge, key, id, timer: setTimeout(dropKeptRender, KEEP_RENDER_MS) };
    else bridge.unloadPrint(id);
  }
}
/** How long a Render with Plug-in's plug-in stays loaded for the next render with the same settings. */
const KEEP_RENDER_MS = 60_000;
let keptRender: { bridge: BridgeClient; key: string; id: string; timer: ReturnType<typeof setTimeout> } | null = null;
function dropKeptRender() {
  if (!keptRender) return;
  clearTimeout(keptRender.timer);
  keptRender.bridge.unloadPrint(keptRender.id);
  keptRender = null;
}

// ---------- Exports the page made, straight to disk (rec 5) ----------
// In the Togeda window what the page still makes itself (outboard gear printed, For the Editor's movie, AAF,
// DAWproject, To Share from a linked picture) goes straight into the project's Bounced Files too, as the app's
// own exports do, instead of a download and its save sheet.

/** The page's exports go into Bounced Files: the Togeda window and an app that takes them. */
export function appSaves(bridge: BridgeClient | null | undefined): bridge is BridgeClient {
  return inApp && !!bridge && bridge.state === "ready" && bridge.can.has("exportSave") && !!bridge.projectId;
}

const PIECE = 4 << 20; // bytes per message (bridge kSongChunk)
function pieceBase64(part: Blob): Promise<string> {
  return new Promise((ok, fail) => {
    const r = new FileReader();
    r.onload = () => { const s = String(r.result); ok(s.slice(s.indexOf(",") + 1)); };
    r.onerror = () => fail(r.error ?? new Error("Couldn't read the file."));
    r.readAsDataURL(part);
  });
}

/**
 * Files into Bounced Files, or with `folder` into a new folder there (a free name: "Song stems 2" when taken).
 * Resolves with the names they got, their tokens (Show in Finder) and the folder's name. All or nothing: on a
 * failure, a Cancel (`signal`) or another project opened meanwhile, the files it saved go again and it throws.
 */
export async function saveToBounced(bridge: BridgeClient, files: { name: string; data: Blob }[], folder?: string, signal?: AbortSignal):
  Promise<{ folder: string | null; saved: { name: string; token: string }[] }> {
  let into = folder ?? "";
  const project = bridge.projectId;
  const saved: { name: string; token: string }[] = [];
  let sending: string | null = null; // a file part-way across, whose unfinished piece the app drops on a Cancel
  try {
    for (const [i, f] of files.entries()) {
      const size = f.data.size;
      for (let offset = 0; offset === 0 || offset < size; offset += PIECE) {
        if (signal?.aborted) throw new Error("cancelled");
        const data = await pieceBase64(f.data.slice(offset, offset + PIECE));
        if (signal?.aborted) throw new Error("cancelled");
        if (bridge.projectId !== project) throw new Error("Another project was opened during the export.");
        sending = f.name;
        const r = await bridge.exportSave({ project, folder: into || undefined, fresh: !!into && i === 0 && offset === 0,
          name: f.name, offset, size, data });
        if (r.folder) into = r.folder;
        if (r.done) { sending = null; saved.push({ name: r.name ?? f.name, token: r.token ?? "" }); }
        if (bridge.projectId !== project) throw new Error("Another project was opened during the export.");
        if (r.done) break;
      }
    }
    if (signal?.aborted) throw new Error("cancelled"); // canceled during the last piece: nothing kept
  } catch (e) {
    if (sending) bridge.send({ t: "exportSave", project, folder: into || undefined, name: sending, drop: true });
    const tokens = saved.map((s) => s.token).filter(Boolean);
    if (tokens.length) bridge.send({ t: "exportDiscard", tokens });
    throw e;
  }
  return { folder: into || null, saved };
}

// ---------- The picture read in the app (rec 6) ----------
// In the Togeda window the app reads the linked picture with the Mac's own decoders (bridge core/PictureRead.h,
// mac/ReadPicture.mm): cut marks, every frame's fingerprint (Conform) and the guide track, for any file the Mac
// plays (an editor's ProRes .mov, HEVC), at the hardware decoder's speed. The page's worker reads it otherwise.

/** The app reads pictures: the Togeda window and an app that does. */
export function appReadsPictures(bridge: BridgeClient | null | undefined): bridge is BridgeClient {
  if (!inApp || (globalThis as { __pageExport?: boolean }).__pageExport) return false;
  return !!bridge && bridge.state === "ready" && bridge.can.has("pictureRead");
}

const PRINT = 16 * 9, PRINT_BYTES = 8 + PRINT; // a frame: its second, then ./video-worker.ts PRINT bytes

/**
 * Cut marks (with every frame's fingerprint) or a stretch's fingerprints (`range`, seconds of the picture) of the
 * picture behind `picture` (songPicture's token). Throws "cancelled" or the app's sentence.
 */
export async function pictureInApp(bridge: BridgeClient, project: string, picture: string, read: "cuts" | "prints", range: [number, number] | undefined,
  progress: (p: number) => void): Promise<{ cuts: number[]; prints: Prints }> {
  const done = await bridge.exportRun({ t: "pictureRead", project, picture, read, ...(range ? { from: range[0], to: range[1] } : {}) }, progress);
  if (done.error) throw new Error(done.error);
  const f = done.files[0];
  if (!f) throw new Error("the app sent no fingerprints");
  try {
    const b = await bridge.openRead(f.token), n = Math.floor(b.length / PRINT_BYTES), dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
    const at = new Float64Array(n), data = new Uint8Array(n * PRINT);
    for (let i = 0; i < n; i++) {
      at[i] = dv.getFloat64(i * PRINT_BYTES, true);
      data.set(b.subarray(i * PRINT_BYTES + 8, (i + 1) * PRINT_BYTES), i * PRINT);
    }
    return { cuts: done.cuts ?? [], prints: { at, data } };
  } finally {
    bridge.send({ t: "exportDiscard", tokens: [f.token] });
  }
}

/**
 * Share Copy made by the app (rec 19, mac/ShareVideo.mm): the picture at w×h, H.264 at `bitrate`, a keyframe each
 * second, every frame at its own time, no sound, as ./video-worker.ts copy makes it.
 */
export async function copyInApp(bridge: BridgeClient, project: string, picture: string, o: { w: number; h: number; bitrate: number; fps: number },
  progress: (p: number) => void): Promise<{ blob: Blob; hash: string; size: number; w: number; h: number; codec: string }> {
  const done = await bridge.exportRun({ t: "pictureRead", project, picture, read: "copy", ...o }, progress);
  if (done.error) throw new Error(done.error);
  const f = done.files[0];
  if (!f?.hash) throw new Error("the app sent no copy");
  try {
    const b = await bridge.openRead(f.token);
    return { blob: new Blob([b as BlobPart], { type: "video/mp4" }), hash: f.hash, size: b.length, w: f.w ?? o.w, h: f.h ?? o.h, codec: "avc1.640028" };
  } finally {
    bridge.send({ t: "exportDiscard", tokens: [f.token] });
  }
}

/** The picture's guide track, made by the app in the project's Audio Files; null when it has no sound. */
export async function guideInApp(bridge: BridgeClient, project: string, picture: string, name: string, progress: (p: number) => void): Promise<File | null> {
  const done = await bridge.exportRun({ t: "pictureRead", project, picture, read: "sound", name }, progress);
  if (done.error === "none") return null;
  if (done.error) throw new Error(done.error);
  const made = madeFiles(bridge, done, 0)[0];
  return made ? made.read() : null;
}
