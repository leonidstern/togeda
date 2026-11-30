// Export (product-ux.md section 12, engine-media.md section 17, as revised by
// the mix engineer review in specs/review-mix-engineer-export.md):
// "Stems for mixing" is one ZIP of 24-bit (or 32-bit float) WAV stems, all
// from bar 1 and the same length, mono kept mono, plus "00 Reference Mix.wav"
// and "Session info.txt". "Mix for mastering" is one WAV. No limiter, no
// normalising, no dither. The engine renders and encodes (engine/src/export.cpp);
// this file names, packs and downloads the files; ./ui/ExportDialog.tsx runs the dialog.
// "Video" is the picture with the mix, for the editor (./movwrite.ts).

import { dbToGain, type Engine } from "./engine";
import { RATE, type Media } from "./media";
import { returnLetter, type Model, type Track } from "./model";
import { crc32, zip } from "./zipwrite";
import { M4A_KBPS, wavToM4a } from "./m4a";
import { chains, PRINT_CHUNK, printChains, ringOut, withExportEngine, type PrintFeed } from "./prints";
import type { BridgeClient } from "./bridge/client";
import { writeMov, type MovSource } from "./movwrite";
import { bextChunk, withChunk } from "./bwf";
import type { Rate } from "./timecode";
import { BRIDGE, CONNECT_BRIDGE } from "./bridge/name";
import { inAppExport, renderInApp, type AppPass } from "./nativeExport";

export { crc32, zip };

export type ExportKind = "stems" | "mix" | "video" | "project" | "aaf";
export type StemMode = "mixing" | "heard";
export type Format = "int24" | "int16" | "float32";
/** The files' sample rate: the engine's 48 kHz, or 44.1 kHz resampled (engine Resampler). */
export type ExportRate = 48000 | 44100;
const FORMAT_CODE: Record<Format, number> = { int24: 0, float32: 1, int16: 2 }; // daw_export_render, daw_wav_header
export const formatBytes = (f: Format) => (f === "int16" ? 2 : f === "int24" ? 3 : 4);
export type ExportRange = "song" | "loop" | "selection" | "bars";
/** After the end: nothing, two seconds, or until the printed plug-ins fall silent (at most TAIL_MAX). */
export type TailMode = "none" | "2s" | "silent";
export const TAIL_MAX = 10 * RATE;
/** Plug-ins printed through Togeda Bridge, or left out. */
export type PluginMode = "printed" | "off";

export type ExportOptions = {
  kind: ExportKind;
  mode: StemMode;
  format: Format;
  /** Left out: 48 kHz. */
  rate?: ExportRate;
  /** Also an M4A (AAC) copy of the mix, for listening (./m4a.ts). */
  m4a?: boolean;
  tracks: string[];               // stems to include, by track id
  range: ExportRange;
  plugins: PluginMode;
  /** Only with printed plug-ins: nothing else rings on past the end. Left out: none. */
  tail?: TailMode;
  /** Range "bars": ticks [start, end). */
  bars?: [number, number];
  /** Video: engine frames [start, end) of the picture, from its first frame to its last (or of the stretch To Share makes). */
  span?: [number, number];
  /** Video: the picture copied for the editor (.mov), or made smaller to share (.mp4, ./mp4share.ts). Left out: for the editor. */
  videoFor?: "editor" | "share";
  /** To Share: at most this many lines (never more than the picture has), and the timecode drawn on it. */
  lines?: 1080 | 720;
  burnIn?: boolean;
  /** To Share made in the app (../nativeExport.ts): the picture's token in the project folder's Picture and the job. */
  appVideo?: AppVideo;
  /** The file name typed in the dialog (the extension is added); empty: the automatic one. */
  name?: string;
  notes: string;
  gainDb: Map<string, number>;    // per file key ("mix" or track id): turn-down after a clip warning
  /** Files it was printed from as quick copies (Export with Quick Copies): named in Session info.txt. */
  quick?: string[];
  /** Measure Loudness: only the mix's loudness is wanted, no file (in the window the app measures it, rec 13). */
  measure?: boolean;
};

/** To Share for the app (bridge core/ShareVideo.h): as the page's worker gets it (./mp4share.ts packShare). */
export type AppVideo = {
  picture: string; name: string; first: number; count: number; fps: number; w: number; h: number; bitrate: number;
  tc: { start: number; df: boolean; top: boolean; size: 0 | 1 | 2 } | null;
};

export type ExportContext = {
  model: Model; media: Media; engine: Engine; user: string; project: string;
  /** Prints the plug-ins (./prints.ts); without it exports leave them out. */
  bridge?: BridgeClient;
  /** The project's id, for plug-in settings stored by hash (../fxstates.ts). */
  projectId?: string;
  version?: { name: string; at: number } | null;
  comments?: { tick: number; author: string; text: string }[];
  /** Ticks [start, end): the loop and the selected clips' span, when there are. */
  loop?: [number, number] | null;
  selection?: [number, number] | null;
  /** The selected track and the selected clips' tracks, for "Selected Tracks". */
  selectedTracks?: string[];
  /** Adds a rendered mix to Project Audio for everyone; missing for viewers. */
  addToProject?: (file: File) => Promise<void>;
  /** The picture, when the project has one: for Export Video. */
  picture?: ExportPicture;
};

export type ExportPicture = {
  /** The cut's file name, where it plays (song seconds) and how long it is, as the project has them. */
  name: string; at: number; dur: number;
  /** "01:00:00:00" and "23.976 fps", "1920×1080". */
  tc: string; endTc: string; rate: string; size: string;
  /** The linked original on this computer; null with only the shared copy, or nothing linked. */
  file: File | null;
  /** What To Share reads: the original, or the shared copy when that's what's linked here; and which it is. */
  shareFile: File | null; shareFrom: "original" | "copy" | null;
  /** The frame rate and the first frame's timecode (a frame count at that rate), for the burn-in and frame snapping. */
  r: Rate; tcFrames: number;
  /** Where and how big To Share's burn-in is: as this person set the picture's timecode overlay. */
  burn: { top: boolean; size: "small" | "medium" | "large" };
  /** "the shared 720p copy", "nothing": what plays here when there's no original. */
  instead: string;
};

/** Video: the picture's first to last frame, in engine frames. `dur` is the picture track's own length when read. */
export function pictureSpan(p: ExportPicture, dur = p.dur): [number, number] {
  const s = Math.round(p.at * RATE);
  return [s, s + Math.round(dur * RATE)];
}

/**
 * To Share: the picture's frames [first, first + count) the export covers,
 * counted from its first frame: all of them, or the loop or selection where
 * it overlaps the picture, inside whole frames. Null: no overlap.
 */
export function shareFrames(ctx: ExportContext, o: { range: ExportRange; bars?: [number, number] }, dur: number): { first: number; count: number } | null {
  const p = ctx.picture;
  if (!p) return null;
  const all = Math.max(0, Math.round(dur * p.r.fps));
  const r = o.range === "loop" || o.range === "selection" ? rangeTicks(ctx, o) : null;
  if (!r) return all ? { first: 0, count: all } : null;
  // A frame counts when the range covers all of it (a thousandth of a frame of slack for sample rounding).
  const at = (tick: number) => (ctx.model.ticksToFrames(tick) / RATE - p.at) * p.r.fps;
  const first = Math.max(0, Math.ceil(at(r[0]) - 1e-3)), end = Math.min(all, Math.floor(at(r[1]) + 1e-3));
  return end > first ? { first, count: end - first } : null;
}
/** The engine frames of picture frames [first, first + count). */
export function frameSpan(p: ExportPicture, first: number, count: number): [number, number] {
  return [Math.round((p.at + first / p.r.fps) * RATE), Math.round((p.at + (first + count) / p.r.fps) * RATE)];
}

/** The ticks an export covers; null: the whole song from bar 1. */
export function rangeTicks(ctx: ExportContext, o: { range: ExportRange; bars?: [number, number] }): [number, number] | null {
  const r = o.range === "loop" ? ctx.loop : o.range === "selection" ? ctx.selection : o.range === "bars" ? o.bars : null;
  return r && r[1] > r[0] ? r : null;
}
/** "bars 5–13" (the bar each end is in; an end on a bar line is the bar before). */
export function rangeLabel(model: Model, [s, e]: [number, number]): string {
  const map = model.tempoMap();
  const a = Math.floor(map.barAt(s) + 1e-9) + 1, b = Math.max(a, Math.ceil(map.barAt(e) - 1e-9));
  return a === b ? `bar ${a}` : `bars ${a}–${b}`;
}

export type Rendered = {
  key: string; name: string; channels: number; frames: number;
  peakDb: number; overs: number; gainDb: number; data: Blob; crc: number;
  /** Made in the app (./nativeExport.ts): the file is in Bounced Files, read with openRead and this token. */
  token?: string; size?: number;
};
/** What render() makes: the files, the mix's loudness, their length in file frames at `rate`, the tail in engine frames. */
export type RenderResult = { files: Rendered[]; loudness: Loudness; frames: number; rate: number; tail: number; m4a?: { data: Blob; crc: number };
  /** Made in the app (./nativeExport.ts): written into the project's Bounced Files (dir), stems in their own folder. */
  inApp?: { dir: string; folder: string | null; m4a: { name: string; token: string; size: number } | null; m4aError: string | null;
    video?: { name: string; token: string; size: number } | null } };
export type Loudness = { lufs: number; truePeak: number; lra: number; samplePeak: number };
export type Missing = { track: string; clip: string; bar: number };

/** Tracks, returns and Main with plug-ins on, by name: what an export prints or leaves out. */
export function withPlugins(model: Model): string[] {
  const main = model.masterTrack()?.id;
  return chains(model).map((t) => (t.id === main ? "Main" : t.name));
}

const CHUNK = PRINT_CHUNK; // frames per render call

// ---------- Rendered files go to disk (S8, ENG-125) ----------

// Each WAV is written to the origin's private files (OPFS) as it renders,
// so a stems export doesn't hold its hundreds of MB in memory; the ZIP is a
// Blob made of those files. Without OPFS writers (older Safari) it stays in
// memory as before. Each export gets a folder of its own, so two tabs
// exporting at once don't remove each other's files (test 2026-10-28). A
// finished export's folder is removed once the browser has had time to copy
// the download and the Export window is closed, at the next export in this
// tab, or (the tab closed first) when Togeda next opens. A shared Web Lock
// marks folders an open tab still uses, so opening Togeda elsewhere doesn't
// remove them mid-export.
type Sink = { write(b: Uint8Array): Promise<void>; done(): Promise<Blob> };
const EXPORT_DIR = "export", EXPORT_LOCK = "togeda-export-files";
let cleanup: number | null = null;
let unlock: (() => void) | null = null;
let current: string | null = null; // this tab's export folder
let currentDir: FileSystemDirectoryHandle | null = null;
let locked: Promise<void> | null = null;
/** Takes the shared lock (once for all exports of this tab) and resolves when it is held, so no folder is made before it protects it. */
const holdFiles = (): Promise<void> => {
  if (locked || !navigator.locks) return locked ?? Promise.resolve();
  return locked = new Promise<void>((granted) => {
    navigator.locks.request(EXPORT_LOCK, { mode: "shared" }, () => new Promise<void>((done) => { unlock = done; granted(); }))
      .catch(() => { locked = null; granted(); });
  });
};
const letGoOfFiles = () => { unlock?.(); unlock = null; locked = null; };
const removeFolder = (name: string) => navigator.storage.getDirectory()
  .then((root) => root.getDirectoryHandle(EXPORT_DIR))
  .then((d) => d.removeEntry(name, { recursive: true })).catch(() => {});
/** At startup: export files of tabs that are gone, if no open tab still uses any. */
export function sweepExportFiles() {
  try {
    void navigator.locks?.request(EXPORT_LOCK, { ifAvailable: true }, async (lock) => {
      if (lock) await navigator.storage.getDirectory().then((root) => root.removeEntry(EXPORT_DIR, { recursive: true })).catch(() => {});
    }).catch(() => {});
  } catch { /* no OPFS or locks: nothing was written */ }
}
async function exportDir(): Promise<FileSystemDirectoryHandle | null> {
  try {
    await holdFiles();
    currentDir = null;
    const root = await navigator.storage.getDirectory();
    if (cleanup !== null) { clearTimeout(cleanup); cleanup = null; }
    if (current) await removeFolder(current); // this tab's last export
    current = crypto.randomUUID();
    const all = await root.getDirectoryHandle(EXPORT_DIR, { create: true });
    const dir = await all.getDirectoryHandle(current, { create: true });
    const probe = await dir.getFileHandle(".probe", { create: true });
    if (!("createWritable" in probe)) return null;
    return currentDir = dir;
  } catch {
    return null;
  }
}
/**
 * Where exportFile(name) is, as folder names from the storage root, for a
 * worker to open itself: Safari and the Mac app can't send a worker a file
 * handle ("The object can not be cloned"). Null: no export folder.
 */
export function exportFilePath(name: string): string[] | null {
  return current && currentDir ? [EXPORT_DIR, current, name] : null;
}
/** A new file in the folder of the export just rendered, or null to keep it in memory. */
export async function exportFile(name: string): Promise<FileSystemFileHandle | null> {
  if (!current || !currentDir) return null;
  try { return await currentDir.getFileHandle(name, { create: true }); } catch { return null; }
}
/** The disk refused a write: a private window's small quota, or a full disk. */
class DiskFull extends Error {}
async function sink(dir: FileSystemDirectoryHandle | null, name: string, type: string): Promise<Sink> {
  if (dir) {
    const full = (e: unknown) => { throw new DiskFull(String(e)); };
    const fh = await dir.getFileHandle(name, { create: true }).catch(full);
    const w = await fh.createWritable().catch(full);
    return { write: (b) => w.write(b).catch(full), async done() { await w.close().catch(full); return fh.getFile(); } };
  }
  const parts: BlobPart[] = [];
  return { write: async (b) => void parts.push(b), done: async () => new Blob(parts, { type }) };
}
/**
 * Frees the export's disk files once the browser has had time to copy the
 * download: a minute, or longer for a big ZIP (at 20 MB/s, a slow disk).
 */
export function releaseExport(bytes = 0) {
  if (cleanup !== null) clearTimeout(cleanup);
  const name = current;
  cleanup = window.setTimeout(() => {
    cleanup = null;
    if (!name || name !== current) return; // a newer export took over
    current = null;
    // Only when no newer export has started meanwhile: its folder needs the lock.
    void removeFolder(name).then(() => { if (!current) letGoOfFiles(); });
  }, Math.max(60_000, bytes / 20_000));
}

/**
 * Why a track gets no stem in this mode, or null. As heard: a track that
 * plays into another track (Audio To) is inside that track's stem, so the
 * stems still add up to the mix. For mixing: a track others play into that
 * has no clips of its own would be silent.
 */
export function stemSkip(model: Model, t: Track, mode: StemMode): string | null {
  if (t.kind !== "audio") return null;
  if (t.vca) return "a VCA, no audio of its own";
  const routes = model.routes();
  const to = routes.get(t.id)?.to;
  if (mode === "heard" && to) return `in ${model.allTracks().find((x) => x.id === to)?.name ?? "another track"}`;
  if (mode === "mixing" && model.sourcesOf(t.id, routes).length && !model.clips().some((c) => c.span.t === t.id)) return "no clips";
  return null;
}

// ---------- Names (review items 11 and 12) ----------

export function safeName(s: string, fallback = "Track"): string {
  const out = s.replace(/[\\/:*?"<>|\u0000-\u001f\u007f]/g, "_").replace(/\s+/g, " ").trim()
    .replace(/[. ]+$/, "").slice(0, 60).trim();
  return out || fallback;
}

/** "NN Track Name.wav" for every track in session order; duplicates get " 2", " 3". */
export function stemNames(tracks: Track[]): Map<string, string> {
  const width = Math.max(2, String(tracks.length).length);
  const seen = new Map<string, number>();
  const out = new Map<string, string>();
  tracks.forEach((t, i) => {
    let base = safeName(t.name);
    const n = (seen.get(base.toLowerCase()) ?? 0) + 1;
    seen.set(base.toLowerCase(), n);
    if (n > 1) base = `${base} ${n}`;
    out.set(t.id, `${String(i + 1).padStart(width, "0")} ${base}.wav`);
  });
  return out;
}

const bpmTag = (bpm: number) => `${Number(bpm.toFixed(2))}bpm`;
const kHz = (rate: number) => (rate % 1000 ? (rate / 1000).toFixed(1) : String(rate / 1000));
const formatTag = (f: Format, rate: number) => `${kHz(rate)}k${f === "int24" ? "24" : f === "int16" ? "16" : "32f"}`;

type NameOpts = Pick<ExportOptions, "kind" | "format" | "range" | "bars" | "rate" | "videoFor"> & { name?: string };
const videoExt = (o: NameOpts) => (o.videoFor === "share" ? ".mp4" : ".mov");
export function exportFileName(ctx: ExportContext, o: NameOpts): string {
  const { kind, format } = o;
  const parts = [safeName(ctx.project, "Project")];
  if (ctx.version) parts.push(safeName(ctx.version.name, "Version"));
  const r = kind !== "project" && kind !== "aaf" && (kind !== "video" || o.videoFor === "share") && rangeTicks(ctx, o);
  if (r) parts.push(rangeLabel(ctx.model, r).replace("–", "-"));
  if (kind === "stems") return [...parts, bpmTag(ctx.model.bpm()), formatTag(format, o.rate ?? RATE), "stems"].join(" - ") + ".zip";
  if (kind === "project") return parts.join(" - ") + ".dawproject";
  if (kind === "aaf") return parts.join(" - ") + ".aaf";
  if (kind === "video") return [...parts, safeName((ctx.picture?.name ?? "Picture").replace(/\.[^.]+$/, ""), "Picture")].join(" - ") + videoExt(o);
  return [...parts, "mix"].join(" - ") + ".wav";
}
/** The M4A copy's name: the mix's, with .m4a. */
export const m4aName = (ctx: ExportContext, o: NameOpts) =>
  (o.kind === "stems" ? "00 Reference Mix.wav" : outName(ctx, { ...o, kind: "mix" })).replace(/\.wav$/i, ".m4a");
/** The name the download gets: the typed one with its extension, or the automatic one. */
export function outName(ctx: ExportContext, o: NameOpts): string {
  const ext = o.kind === "stems" ? ".zip" : o.kind === "project" ? ".dawproject" : o.kind === "aaf" ? ".aaf" : o.kind === "video" ? videoExt(o) : ".wav";
  const typed = safeName((o.name ?? "").replace(new RegExp(`\\${ext}$`, "i"), ""), "");
  return typed ? typed + ext : exportFileName(ctx, o);
}

// ---------- Missing audio (PUX-154) ----------

export function missingAudio(model: Model, media: Media): Missing[] {
  const tracks = model.tracks();
  const clips = model.clips();
  const names = new Map(tracks.map((t) => [t.id, t.name]));
  const out: Missing[] = [];
  const add = (c: (typeof clips)[number], tick: number) => {
    if (c.blob && !media.get(c.blob) && names.has(c.span.t))
      out.push({ track: names.get(c.span.t)!, clip: c.name || "Clip", bar: Math.floor(model.tempoMap().barAt(tick) + 1e-9) + 1 });
  };
  for (const c of clips) if (!c.lane) add(c, c.span.s);
  for (const t of tracks) for (const p of model.compPieces(t, clips)) add(p.clip, p.s);
  return out;
}

/**
 * The files the project plays that are still quick copies (quick-copy marker
 * pick 3, Leo 2026-11-10): an export waits for their originals or says it
 * used them.
 */
export function quickAudio(model: Model, media: Media): string[] {
  const clips = model.clips();
  return media.quickOf([...clips.filter((c) => !c.lane).map((c) => c.blob),
    ...model.tracks().flatMap((t) => model.compPieces(t, clips).map((p) => p.clip.blob))]);
}

// ---------- Render ----------

const db = (lin: number) => (lin > 0 ? 20 * Math.log10(lin) : -Infinity);

/** Renders every file of an export. Throws "cancelled" when the signal aborts. */
export function render(ctx: ExportContext, opts: ExportOptions,
  progress: (done: number) => void, signal: AbortSignal): Promise<RenderResult> {
  return withExportEngine("An export", () => renderFiles(ctx, opts, progress, signal));
}

async function renderFiles(ctx: ExportContext, opts: ExportOptions,
  progress: (done: number) => void, signal: AbortSignal): Promise<RenderResult> {
  const range = opts.kind === "video" ? null : rangeTicks(ctx, opts);
  const printing = opts.plugins === "printed" && chains(ctx.model).length > 0;
  // A range's tail rings out the printed plug-ins over silence, not over the bars after it.
  const until = range && printing && opts.tail !== "none" ? ctx.model.ticksToFrames(range[1]) : undefined;
  let m = ctx.engine.prepareExport(ctx.model, ctx.media, until);
  // Warped clips export from the same renders that play (./warp.ts): wait for any still on the way.
  for (let i = 0; i < 4 && m && ctx.engine.warps.working(); i++) {
    await ctx.engine.warps.idle();
    if (signal.aborted) throw new Error("cancelled");
    m = ctx.engine.prepareExport(ctx.model, ctx.media, until);
  }
  if (!m) throw new Error("Audio isn't ready yet. Try again in a moment.");
  const video = opts.kind === "video";
  if (video && !opts.span) throw new Error("The picture's length isn't known yet. Try again in a moment.");
  const start = video ? opts.span![0] : range ? ctx.model.ticksToFrames(range[0]) : 0;
  const end = video ? opts.span![1] : range ? ctx.model.ticksToFrames(range[1]) : m._daw_export_length();
  if (end <= start) throw new Error("There is no audio to export.");

  // In the Togeda window the app makes it, straight into the project's Bounced Files (./nativeExport.ts).
  if (inAppExport(ctx, opts, printing)) {
    const mainId = ctx.model.masterTrack()?.id;
    const printed = new Set(printing ? chains(ctx.model).flatMap((t) => t.id === mainId ? [] : [ctx.engine.exportIndexOf(t.id) ?? -1]) : []);
    let r: RenderResult | null;
    try {
      r = await renderInApp(ctx, opts, { start, end, printing, tail: printing && opts.tail === "silent" ? TAIL_MAX : printing && opts.tail === "2s" ? 2 * RATE : 0,
        passes: exportPasses(ctx, opts, (i) => printed.has(i), (i) => m._daw_export_channels(i)),
        master: dbToGain(ctx.model.master().volumeDb), stemsFolder: opts.kind === "stems" ? outName(ctx, opts).replace(/\.zip$/i, "") : "" }, progress, signal);
    } catch (e) {
      m._daw_export_end();
      if (signal.aborted) throw new Error("cancelled");
      throw e;
    }
    if (r) { m._daw_export_end(); return r; }
  }

  // Plug-ins first: every chain through Togeda Bridge, then the passes play the prints.
  // Only printed plug-ins ring on past the end, so only they get a tail.
  let feed: PrintFeed | null = null;
  let tail = 0;
  if (printing) {
    if (!ctx.bridge || ctx.bridge.state !== "ready") throw new Error(`${CONNECT_BRIDGE} to print the plug-ins, or choose Plug-ins: Left Out.`);
    // A video ends with the picture.
    const most = video ? 0 : opts.tail === "silent" ? TAIL_MAX : opts.tail === "2s" ? 2 * RATE : 0;
    try {
      const p = await printChains({ model: ctx.model, bridge: ctx.bridge, engine: ctx.engine, m, start, end, tail: most, main: true,
        signal, progress: (d) => progress(d / 2) });
      feed = p.feed;
      tail = !video && opts.tail === "silent" ? ringOut(p.set, end) : most;
    } catch (e) {
      m._daw_export_end();
      if (signal.aborted) throw new Error("cancelled");
      throw e;
    }
  }
  m._daw_export_range(start, end + tail);
  const length = m._daw_export_length(); // engine frames
  const rate = opts.rate ?? RATE;
  const frames = m._daw_export_out_frames(length, RATE, rate); // file frames
  if (frames > 0xffffffff / 8) { m._daw_export_end(); feed?.free(); throw new Error("The project is too long for one WAV file (4 GB). Export stems or a shorter loop."); }
  const share = printing ? 0.5 : 0; // of the progress bar, for the prints
  const printed = new Set<number>(feed ? feed.indices() : []);

  const master = dbToGain(ctx.model.master().volumeDb);
  const passes = exportPasses(ctx, opts, (i) => printed.has(i), (i) => m._daw_export_channels(i));

  const fmt = FORMAT_CODE[opts.format];
  const bytes = formatBytes(opts.format);
  const stampAt = ctx.model.startSeconds() + start / RATE; // seconds since midnight at the first sample
  const out = m._malloc((CHUNK + 1024) * 2 * 4); // resampled, the last call also brings out the rest
  const hdr = m._malloc(64);
  const lou = m._malloc(32);
  const files: Rendered[] = [];
  let dir = await exportDir();
  let lastYield = performance.now();
  let loudness: Loudness = { lufs: -Infinity, truePeak: -Infinity, lra: 0, samplePeak: -Infinity };
  try {
    // If the disk fills up (Stems As Heard in a private window), start again in memory.
    for (;;) {
      try {
        files.length = 0;
        for (const [n, p] of passes.entries()) {
          const gainDb = opts.gainDb.get(p.key) ?? 0;
          const ch = m._daw_export_begin(p.track, opts.mode === "heard" ? 1 : 0, master, p.channels, p.measure ? 1 : 0, RATE, rate);
          const hlen = m._daw_wav_header(ch, rate, fmt, frames, hdr);
          const file = await sink(dir, `${n}.wav`, "audio/wav");
          // A BWF time stamp at the file's first sample (bwf.ts), for Pro Tools' Spot to Original Time Stamp. Not in a video's sound.
          const raw = m.HEAPU8.slice(hdr, hdr + hlen);
          const head = video ? raw : withChunk(raw, bextChunk({ at: stampAt, rate, description: p.name.replace(/\.wav$/i, ""), channels: ch, bits: bytes * 8, float: opts.format === "float32" }));
          let crc = crc32(head);
          await file.write(head);
          for (;;) {
            const done = m._daw_export_position() - start; // engine frames rendered
            feed?.window(start + done, Math.max(0, Math.min(CHUNK, length - done)));
            await ctx.engine.cueExport(start + done, CHUNK); // long files: their pages for this chunk
            const got = m._daw_export_render(CHUNK, fmt, dbToGain(gainDb), out);
            if (!got) break;
            const chunk = m.HEAPU8.slice(out, out + got * ch * bytes); // read after the call: memory may have grown
            crc = crc32(chunk, crc);
            await file.write(chunk);
            // Hand the main thread back every ~80 ms so the page stays responsive.
            if (performance.now() - lastYield > 80) {
              progress(share + (1 - share) * (n + done / length) / passes.length);
              await new Promise((r) => setTimeout(r, 0));
              lastYield = performance.now();
              if (signal.aborted) throw new Error("cancelled");
            }
          }
          if ((frames * ch * bytes) % 2) { const pad = new Uint8Array(1); crc = crc32(pad, crc); await file.write(pad); }
          if (p.measure) {
            m._daw_export_loudness(lou);
            const v = m.HEAPF64.subarray(lou >> 3, (lou >> 3) + 4);
            loudness = { lufs: v[0], truePeak: v[1], lra: v[2], samplePeak: v[3] };
          }
          files.push({ key: p.key, name: p.name, channels: ch, frames, peakDb: db(m._daw_export_peak()),
            overs: m._daw_export_overs(), gainDb, data: await file.done(), crc });
        }
        break;
      } catch (e) {
        if (!(e instanceof DiskFull) || !dir) throw e;
        dir = null;
      }
    }
  } finally {
    m._daw_export_end();
    feed?.free();
    m._free(out); m._free(hdr); m._free(lou);
  }
  const mix = files.find((f) => f.key === "mix");
  let m4a: RenderResult["m4a"];
  if (opts.m4a && mix && !video) {
    const data = await wavToM4a(mix.data, signal);
    m4a = { data, crc: crc32(new Uint8Array(await data.arrayBuffer())) };
  }
  return { files, loudness, frames, rate, tail, m4a };
}

/** One file each: the mix, then the stems picked (a printed track's stem is stereo). */
function exportPasses(ctx: ExportContext, opts: ExportOptions, printed: (index: number) => boolean, channels: (index: number) => number): AppPass[] {
  const tracks = ctx.model.allTracks();
  const names = stemNames(tracks);
  const passes: AppPass[] = [
    { key: "mix", name: opts.kind === "stems" ? "00 Reference Mix.wav" : outName(ctx, opts), track: -1, channels: 2, measure: true },
  ];
  if (opts.kind === "stems") {
    for (const t of tracks) {
      if (!opts.tracks.includes(t.id) || stemSkip(ctx.model, t, opts.mode)) continue;
      const i = ctx.engine.exportIndexOf(t.id)!;
      passes.push({ key: t.id, name: names.get(t.id)!, track: i, channels: opts.mode === "heard" || printed(i) ? 2 : channels(i), measure: false });
    }
  }
  return passes;
}

// ---------- Session info.txt (review item 13) ----------

export const fmtDb = (v: number, unit: string) => (Number.isFinite(v) ? `${v > 0 ? "+" : ""}${v.toFixed(1).replace("-", "−")} ${unit}` : `−∞ ${unit}`);
function clock(seconds: number): string {
  const m = Math.floor(seconds / 60);
  return `${m}:${(seconds - m * 60).toFixed(3).padStart(6, "0")}`;
}
const fmtPan = (p: number) => (Math.abs(p) < 0.005 ? "C" : `${p < 0 ? "L" : "R"}${Math.round(Math.abs(p) * 100)}`);
const stamp = (ms: number) => new Date(ms).toISOString().replace("T", " ").slice(0, 16) + " UTC";

export function sessionInfo(ctx: ExportContext, opts: ExportOptions, files: Rendered[], loudness: Loudness,
  frames: number, missing: Missing[], tail = 0, rate: number = RATE): string {
  const { model } = ctx;
  const tracks = model.allTracks();
  const names = stemNames(tracks);
  const byKey = new Map(files.map((f) => [f.key, f]));
  const map = model.tempoMap(), tickTime = (t: number) => map.frameAt(t) / model.rate();
  const [num, den] = model.sig();
  const key = (model.meta.get("key") as string | undefined) || "not set";
  const L: string[] = [];
  const h = (title: string) => L.push("", title, "-".repeat(title.length));
  const row = (k: string, v: string) => L.push(`${(k + ":").padEnd(14)}${v}`);

  L.push("Session info", "============");
  row("Project", ctx.project);
  row("Version", ctx.version ? `${ctx.version.name} (${stamp(ctx.version.at)})` : "current state (not a saved version)");
  row("Exported", `${stamp(Date.now())} by ${ctx.user}`);
  if (opts.notes.trim()) { h("Notes"); L.push(...opts.notes.trim().split(/\r?\n/)); }

  h("Format");
  row("Tempo", `${Number(model.bpm().toFixed(2))} BPM, ${num}/${den}` + (map.steady && map.oneSig ? "" : " at the start; changes below"));
  row("Key", key);
  row("Sample rate", rate !== RATE
    ? `${kHz(rate)} kHz, resampled from Togeda's ${kHz(RATE)} kHz (linear-phase low-pass, flat to 20 kHz, no delay)`
    : `${kHz(RATE)} kHz` + (model.rate() !== RATE ? ` (project rate ${kHz(model.rate())} kHz; sources were played at ${kHz(RATE)} kHz)` : ", project rate, no resampling"));
  row("Bit depth", opts.format === "int24" ? "24-bit integer WAV, no dither"
    : opts.format === "int16" ? "16-bit integer WAV, triangular (TPDF) dither, no noise shaping" : "32-bit float WAV");
  row("Processing", `Togeda adds none: no limiter, no normalizing${opts.format === "int16" ? "; dither only for 16-bit" : ", no dither"}`);
  row("Stem mode", opts.mode === "mixing" ? "For mixing (pre-fader, pre-pan, unity gain)" : "As heard (post-fader, post-pan, Main fader, stereo)");
  row("Pan law", "balance (0 dB at center; the far side fades out; applies to as-heard stems and the mix)");
  const range = rangeTicks(ctx, opts);
  const what = { loop: "the loop", selection: "the selected clips", bars: "typed in", song: "" }[opts.range];
  row("Start", range
    ? `${rangeLabel(model, range)} of the project (${what}), from ${clock(model.ticksToFrames(range[0]) / RATE)}, for every file`
    : "bar 1 (0:00.000) for every file");
  row("Length", `${clock(frames / rate)} (${frames} samples) for every file`);
  row("Tail", tail ? `${(tail / RATE).toFixed(1)} s after the end, where the printed plug-ins ring out, in every file` : "none: every file stops at the end");

  h("Reference mix (00 Reference Mix.wav)");
  L.push("Shared mute is respected, everyone's solo is ignored.");
  row("Integrated", fmtDb(loudness.lufs, "LUFS"));
  row("True peak", fmtDb(loudness.truePeak, "dBTP"));
  row("Range (LRA)", `${loudness.lra.toFixed(1)} LU`);
  row("Sample peak", fmtDb(loudness.samplePeak, "dBFS"));
  if (opts.m4a) L.push(`00 Reference Mix.m4a is the same mix as AAC at ${M4A_KBPS} kbps, for listening only.`);

  h("Tracks");
  const width = Math.max(4, ...tracks.map((t) => names.get(t.id)!.length));
  L.push(`${"File".padEnd(width)}  ${"Ch".padEnd(6)}  ${"Fader".padStart(9)}  ${"Pan".padEnd(4)}  ${"Status".padEnd(9)}  Peak`);
  for (const t of tracks) {
    const f = byKey.get(t.id);
    const skip = opts.kind === "stems" ? stemSkip(model, t, opts.mode) : null;
    const status = [t.mute ? "muted" : "", f ? "" : skip ?? "left out"].filter(Boolean).join(", ") || "-";
    const ch = f ? (f.channels === 1 ? "mono" : "stereo") : "-";
    L.push(`${(f ? f.name : names.get(t.id)!).padEnd(width)}  ${ch.padEnd(6)}  ${fmtDb(t.volumeDb, "dB").padStart(9)}  ${fmtPan(t.pan).padEnd(4)}  ${status.padEnd(9)}  ${f ? fmtDb(f.peakDb, "dBFS") : "-"}`);
  }
  L.push(`Main fader: ${fmtDb(model.master().volumeDb, "dB")}` + (opts.mode === "mixing" ? " (in the reference mix only)" : ""));
  const routes = [...model.routes()].filter(([, r]) => r.to);
  if (routes.length) {
    h("Routing");
    L.push(opts.mode === "heard"
      ? "These tracks play into another track; that track's stem includes them, so the stems add up to the mix."
      : "These tracks play into another track in the mix. Their stems are their own clips only.");
    for (const [id, r] of routes) L.push(`${names.get(id)!} -> ${names.get(r.to!)!}`);
  }
  const fx = withPlugins(model);
  if (fx.length) {
    h("Plug-ins");
    if (opts.plugins === "printed") {
      L.push(`Printed through ${BRIDGE}, as they play in Togeda:`);
      for (const n of fx) L.push(n);
      if (fx.includes("Main")) L.push("Main's plug-ins are in the reference mix only; the stems leave them out.");
    } else {
      L.push("Left out at export. These play through plug-ins in Togeda but export without them:");
      for (const n of fx) L.push(n);
    }
  }
  const returns = model.returns();
  if (returns.length) {
    h("Sends and returns");
    L.push("A track's stem leaves out its sends. A return's stem is everything sent to it, through the return."
      + (opts.mode === "mixing" ? " For mixing: return fader and pan at unity." : ""));
    for (const t of model.tracks()) {
      const sends = returns.flatMap((r, i) => {
        const s = t.sends[r.id];
        return s && s[0] > -60 ? [`${returnLetter(i)} ${fmtDb(s[0], "dB")} ${s[1] ? "pre" : "post"}`] : [];
      });
      if (sends.length) L.push(`${names.get(t.id)!}: ${sends.join(", ")}`);
    }
  }

  h("Sections");
  const ms = model.markers();
  if (!ms.length) L.push("None.");
  for (const mk of ms) L.push(`Bar ${String(Math.floor(map.barAt(mk.tick) + 1e-9) + 1).padEnd(5)} ${clock(tickTime(mk.tick))}  ${mk.name}`);
  // The tempo map, for whoever rebuilds the session elsewhere (Pro Tools' tempo ruler, Logic's tempo track).
  if (!map.steady || !map.oneSig) {
    h("Tempo and signature changes");
    const at = (t: number) => `Bar ${model.barsText(t).padEnd(9)} ${clock(tickTime(t))}  `;
    const rows: [number, string][] = [
      ...map.points.map((p): [number, string] => [p.tick, `${at(p.tick)}${Number(p.bpm.toFixed(2))} BPM${p.ramp ? " (ramp from the point before)" : ""}`]),
      ...map.sigStarts().slice(1).map((x): [number, string] => [x.tick, `${at(x.tick)}${x.n}/${x.d}`]),
    ];
    for (const [, line] of rows.sort((a, b) => a[0] - b[0])) L.push(line);
  }

  h("Open comments");
  const cs = ctx.comments ?? [];
  if (!cs.length) L.push("None.");
  for (const c of cs) L.push(`Bar ${String(Math.floor(map.barAt(c.tick) + 1e-9) + 1).padEnd(5)} ${clock(tickTime(c.tick))}  ${c.author}: ${c.text.replace(/\s+/g, " ")}`);

  h("Warnings");
  const warn: string[] = [];
  for (const f of files) {
    if (f.gainDb) warn.push(`${f.name}: turned down ${Math.abs(f.gainDb).toFixed(1)} dB at export to avoid clipping.`);
    if (f.overs && opts.format !== "float32") warn.push(`${f.name}: CLIPPED, ${f.overs.toLocaleString("en-US")} samples at full scale (peak ${fmtDb(f.peakDb, "dBFS")} before clipping).`);
    else if (f.overs) warn.push(`${f.name}: ${f.overs.toLocaleString("en-US")} samples above 0 dBFS, kept in the float file.`);
  }
  for (const g of missing) warn.push(`Missing audio, exported as silence: “${g.clip}” on ${g.track} at bar ${g.bar}.`);
  for (const n of opts.quick ?? []) warn.push(`Quick copy, not the original: ${n} (Opus, 80 kbps a channel), exported before its original was here.`);
  L.push(...(warn.length ? warn : ["None."]));
  return L.join("\r\n") + "\r\n";
}

/** Video: the picture copied from the linked file, with the rendered mix as its sound. */
export async function packVideo(ctx: ExportContext, opts: ExportOptions, r: RenderResult, src: MovSource): Promise<{ name: string; blob: Blob }> {
  const mix = r.files[0];
  return { name: outName(ctx, opts), blob: await writeMov(src, mix.data, { rate: r.rate, ch: mix.channels, bits: opts.format === "int16" ? 16 : 24 }) };
}

/** The download: the mix WAV, or the stems ZIP. A mix's M4A copy is a second download (m4aName). */
export function pack(ctx: ExportContext, opts: ExportOptions, r: Omit<RenderResult, "rate"> & { rate?: number },
  missing: Missing[]): { name: string; blob: Blob } {
  if (opts.kind === "mix") return { name: outName(ctx, opts), blob: r.files[0].data };
  const info = new TextEncoder().encode(sessionInfo(ctx, opts, r.files, r.loudness, r.frames, missing, r.tail, r.rate));
  const entries = [...r.files.map((f) => ({ name: f.name, data: f.data, crc: f.crc }))];
  if (r.m4a) entries.splice(1, 0, { name: m4aName(ctx, opts), data: r.m4a.data, crc: r.m4a.crc });
  entries.push({ name: "Session info.txt", data: new Blob([info]), crc: crc32(info) });
  return { name: outName(ctx, opts), blob: zip(entries) };
}

/** What pack() zips, as files: into a folder for stems (named as the zip without .zip), else beside each other. */
export function packFiles(ctx: ExportContext, opts: ExportOptions, r: Omit<RenderResult, "rate"> & { rate?: number },
  missing: Missing[]): { folder: string | null; files: { name: string; data: Blob }[] } {
  if (opts.kind === "mix") {
    const files = [{ name: outName(ctx, opts), data: r.files[0].data }];
    if (r.m4a) files.push({ name: m4aName(ctx, opts), data: r.m4a.data });
    return { folder: null, files };
  }
  const info = sessionInfo(ctx, opts, r.files, r.loudness, r.frames, missing, r.tail, r.rate);
  const files = r.files.map((f) => ({ name: f.name, data: f.data }));
  if (r.m4a) files.splice(1, 0, { name: m4aName(ctx, opts), data: r.m4a.data });
  files.push({ name: "Session info.txt", data: new Blob([info]) });
  return { folder: outName(ctx, opts).replace(/\.zip$/i, ""), files };
}

export function download(name: string, blob: Blob) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(a.href), 60_000);
}
