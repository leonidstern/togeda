// The browser panel left of the arrangement (PUX-21; boards approved by Leo
// 2026-10-27: https://claude.ai/artifact/YPg9Kr6bBW4WPjgqKbvX6t). What each
// section lists, the preview player and pinned folders (Places). React draws
// it in ui/Browser.tsx; main.tsx handles the drops.

import * as z from "zod/mini";
import { api } from "../account";
import { checked } from "../replies";
import { RATE, type Media } from "./media";
import { fadeGain, type FadeShape, type Model } from "./model";
import type { BridgeClient } from "./bridge/client";
import { bextChunk, withChunk } from "./bwf";

export type Section = "projects" | "project" | "tracks" | "sections" | "recordings" | "library" | "plugins" | "places";

/** dataTransfer types for drags out of the panel (main.tsx reads them on drop). */
export const DRAG = {
  blob: "application/x-daw-blob",       // a file in this project: its hash
  section: "application/x-daw-section", // a song section in the Sections list: its marker id (reorders the song)
  jam: "application/x-daw-jam",         // JamDrag JSON: every player, lined up
  library: "application/x-daw-library", // LibraryFile JSON: from another project
  place: "application/x-daw-place",     // a file in a pinned folder: its key in placeFiles
  plugin: "application/x-daw-plugin",   // a Togeda Bridge plug-in id
  fx: "application/x-daw-fx",           // a plug-in slot or rack dragged in Track View or the inserts: "track|key" or "track|rack:<id>"
  preset: "application/x-daw-preset",   // a rack or plug-in preset from the browser: its id (presets.ts)
};

const time = (frames: number) => {
  const s = Math.round(frames / RATE);
  return s >= 3600
    ? `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`
    : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};
export const fmtLength = (frames: number) => (frames > 0 ? time(frames) : "");

/** Case-insensitive match of every word in the query. */
export function matches(query: string, ...texts: string[]): boolean {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const hay = texts.join(" ").toLowerCase();
  return words.every((w) => hay.includes(w));
}

// ---------- Project Audio ----------

export type FileItem = {
  hash: string; name: string; frames: number;
  clips: string[];       // the clips that use it (selected on click)
  status: string;        // upload or download state, when not ready
  folder: string | null; // Project Audio folder, null at the top
  by: string;            // who added it, when listed
};

/** The doc's part of projectAudio, kept until the doc changes: walking every clip on each panel redraw was 5 ms at 860 clips (panels-bench). */
const audioRead = new WeakMap<Model, { at: string; files: (FileItem & { docName: string })[] }>();
function projectFiles(model: Model): (FileItem & { docName: string })[] {
  const at = model.audioStamp(), kept = audioRead.get(model);
  if (kept && kept.at === at && !model.doc.getPendingTxnLength()) return kept.files;
  // The shared list (model.files) plus any audio clips use that isn't in it yet (older projects).
  const listed = new Map(model.files().map((f) => [f.hash, f]));
  const out = new Map<string, FileItem & { docName: string }>();
  const item = (hash: string, name: string, frames: number): FileItem & { docName: string } => {
    const f = listed.get(hash);
    return { hash, name: "", docName: f?.name || name || "Audio", frames: f?.frames ?? frames, clips: [], status: "", folder: f?.folder ?? null, by: f?.by ?? "" };
  };
  for (const c of model.clips()) {
    if (!c.blob) continue;
    let f = out.get(c.blob);
    if (!f) out.set(c.blob, (f = item(c.blob, c.name, 0)));
    f.clips.push(c.id);
    f.frames = Math.max(f.frames, c.span.o + c.span.n);
  }
  for (const f of listed.values()) if (!f.deleted && !out.has(f.hash)) out.set(f.hash, item(f.hash, f.name, f.frames));
  for (const id of model.clipMap.keys()) {
    const c = model.clip(id);
    const blob = c?.get("blob");
    if (c?.get("deleted") && typeof blob === "string" && !out.has(blob) && !listed.get(blob)?.deleted) out.set(blob, item(blob, String(c.get("name") ?? ""), 0));
  }
  const files = [...out.values()];
  audioRead.set(model, { at, files });
  return files;
}

/** Every file in the project: those clips use first, then unused ones (imported here, or left by deleted clips). */
export function projectAudio(model: Model, media: Media): FileItem[] {
  // Copies, with what this browser knows of each file (its name, length and upload state) read fresh.
  const out = new Map<string, FileItem>(projectFiles(model).map(({ docName, ...f }) => [f.hash, { ...f, name: media.name(f.hash) || docName }]));
  const all = [...out.values()];
  for (const f of all) {
    const a = media.get(f.hash);
    if (a) f.frames = a.frames;
    const s = media.state(f.hash), quick = !!a && media.quick(f.hash);
    f.status = quick ? (s?.state === "waiting" && s.holderName ? `Quick copy · original waiting for ${s.holderName}` : "Quick copy")
      : s?.state === "uploading" ? `Uploading ${Math.round((s.progress ?? 0) * 100)}%`
      : s?.state === "local" || s?.state === "verifying" ? "Uploading"
      : s?.state === "waiting" ? (s.holderName ? `Waiting for ${s.holderName}` : "Waiting")
      : s?.state === "failed" || s?.state === "invalid" ? "Couldn't upload"
      : !a && f.clips.length && !f.hash.startsWith("gen:") ? "Loading" : "";
  }
  return all;
}

// ---------- Recordings ----------

export type JamPlayer = { clip: string; hash: string; name: string; frames: number; tick: number };
export type Jam = { key: string; started: number; players: JamPlayer[]; frames: number };
export type Take = { key: string; track: string; name: string; by: string; at: number; hash: string | null; frames: number; clips: string[] };

// Jams from the Session app arrive as one clip per player with the id
// `jam<started, hex>t<player>` (services/relay room.rs, apply_jam).
const JAM_ID = /^jam([0-9a-f]+)t(\d+)$/;

export function recordings(model: Model): { jams: Jam[]; takes: Take[] } {
  const clips = model.clips();
  const jams = new Map<string, Jam>();
  for (const c of clips) {
    const m = JAM_ID.exec(c.id);
    if (!m || !c.blob) continue;
    let j = jams.get(m[1]);
    if (!j) {
      const n = parseInt(m[1], 16);
      jams.set(m[1], (j = { key: m[1], started: n < 1e11 ? n * 1000 : n, players: [], frames: 0 }));
    }
    j.players.push({ clip: c.id, hash: c.blob, name: c.name || "Player", frames: c.span.n, tick: c.span.s });
    j.frames = Math.max(j.frames, c.span.n);
  }
  const takes: Take[] = [];
  for (const t of model.tracks()) {
    for (const l of t.lanes) {
      const own = clips.filter((c) => c.span.t === t.id && c.lane === l.id);
      if (!own.length) continue;
      takes.push({
        key: `${t.id}/${l.id}`, track: t.id, name: `${t.name} · ${l.name}`, by: l.by,
        at: Math.min(...own.map((c) => c.ct)), hash: own[0].blob, frames: own.reduce((n, c) => n + c.span.n, 0),
        clips: own.map((c) => c.id),
      });
    }
  }
  return {
    jams: [...jams.values()].sort((a, b) => b.started - a.started),
    takes: takes.sort((a, b) => b.at - a.at),
  };
}

/** What a jam drag carries: each player's file and where it starts, relative to the first. */
export type JamDrag = { name: string; hash: string; frames: number; offset: number }[];
export function jamDrag(j: Jam, only?: string): JamDrag {
  const t0 = Math.min(...j.players.map((p) => p.tick));
  return j.players.filter((p) => !only || p.clip === only)
    .map((p) => ({ name: p.name, hash: p.hash, frames: p.frames, offset: only ? 0 : p.tick - t0 }));
}

/** "Today, 7:29 PM", "Yesterday", "Oct 26" (in the viewer's locale). */
export function when(ms: number): string {
  if (!ms) return "";
  const d = new Date(ms), now = new Date();
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  if (diff === 0) return `Today, ${d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
  if (diff === 1) return "Yesterday";
  return d.toLocaleDateString([], { day: "numeric", month: "short" });
}

/** A version's time: "Today, 7:31 PM", "Yesterday, 6:02 PM", "Oct 27, 7:31 PM" (no seconds). */
export function whenAt(ms: number): string {
  const d = new Date(ms), now = new Date();
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  const time = d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return `${diff === 0 ? "Today" : diff === 1 ? "Yesterday" : d.toLocaleDateString([], { day: "numeric", month: "short" })}, ${time}`;
}

// ---------- My Library ----------

const libraryReply = z.object({
  files: z.array(z.object({
    hash: z.string(), name: z.string(), size: z.number(), seconds: z.nullable(z.number()),
    project: z.nullable(z.string()), projectName: z.nullable(z.string()), added: z.number(),
  })),
});
export type LibraryFile = z.output<typeof libraryReply>["files"][number];

/** The signed-in user's audio from all their projects (GET /v1/library). */
export async function loadLibrary(): Promise<LibraryFile[]> {
  return checked(libraryReply, await api("/v1/library", { schema: z.unknown() }), "/v1/library").files;
}

// ---------- Places (pinned folders) ----------
// Chrome and Edge open folders themselves (File System Access); the folders
// stay in this browser. Safari and Firefox can't, so there Places are the
// folders picked in Togeda Bridge, which lists and reads them for the page.

export type FileRef = { getFile(): Promise<File> };
export type Folder = { list(ask: boolean): Promise<Entry[] | "locked"> };
export type Entry = { name: string; dir?: Folder; file?: FileRef };
export type Place = { id: string; name: string; folder: Folder };

type Picker = (o?: { id?: string; mode?: "read" }) => Promise<FileSystemDirectoryHandle>;
type Permissions = { queryPermission(o: { mode: "read" }): Promise<PermissionState>; requestPermission(o: { mode: "read" }): Promise<PermissionState> };
const picker = () => (globalThis as unknown as { showDirectoryPicker?: Picker }).showDirectoryPicker;
export const placesSupported = () => typeof picker() === "function";

export const AUDIO_FILE = /\.(wav|wave|aif|aiff|mp3|flac|ogg|opus|m4a)$/i;
const names = new Intl.Collator(undefined, { numeric: true }); // localeCompare with options builds one per call: 10,000 files took 180 ms
const byName = (a: Entry, b: Entry) => Number(!!a.file) - Number(!!b.file) || names.compare(a.name, b.name);

let placesDb: Promise<IDBDatabase> | null = null;
function placesStore<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest): Promise<T> {
  placesDb ??= new Promise((ok, err) => {
    const r = indexedDB.open("daw-places", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("places");
    r.onsuccess = () => ok(r.result);
    r.onerror = () => err(r.error);
  });
  return placesDb.then((d) => new Promise<T>((ok, err) => {
    const r = f(d.transaction("places", mode).objectStore("places"));
    r.onsuccess = () => ok(r.result as T);
    r.onerror = () => err(r.error);
  }));
}

/** A folder opened by this browser; asks for read access again after a restart (needs a click). */
function handleFolder(dir: FileSystemDirectoryHandle): Folder {
  return {
    async list(ask) {
      const h = dir as unknown as Permissions;
      if ((await h.queryPermission({ mode: "read" })) !== "granted"
        && !(ask && (await h.requestPermission({ mode: "read" })) === "granted")) return "locked";
      const out: Entry[] = [];
      for await (const x of (dir as unknown as { values(): AsyncIterable<FileSystemHandle> }).values()) {
        if (x.name.startsWith(".")) continue;
        if (x.kind === "directory") out.push({ name: x.name, dir: handleFolder(x as FileSystemDirectoryHandle) });
        else if (AUDIO_FILE.test(x.name)) out.push({ name: x.name, file: x as FileSystemFileHandle });
      }
      return out.sort(byName);
    },
  };
}

/** Pinned folders, kept in this browser only. */
export async function loadPlaces(): Promise<Place[]> {
  if (!placesSupported()) return [];
  const all = await placesStore<{ id: string; name: string; handle: FileSystemDirectoryHandle }[]>("readonly", (s) => s.getAll()).catch(() => []);
  return all.map((p) => ({ id: p.id, name: p.name, folder: handleFolder(p.handle) })).sort((a, b) => a.name.localeCompare(b.name));
}
/** Asks for a folder and pins it. Call from a click. */
export async function addPlace(): Promise<Place | null> {
  const pick = picker();
  if (!pick) return null;
  try {
    const handle = await pick({ id: "daw-places", mode: "read" });
    const place = { id: crypto.randomUUID(), name: handle.name, handle };
    await placesStore("readwrite", (s) => s.put(place, place.id));
    return { id: place.id, name: place.name, folder: handleFolder(handle) };
  } catch {
    return null; // cancelled
  }
}
export function removePlace(id: string): Promise<unknown> {
  return placesStore("readwrite", (s) => s.delete(id));
}

/** A folder in Togeda Bridge's Places, listed and read through the bridge. */
type BridgeFiles = Pick<BridgeClient, "listPlace" | "readPlace">;
export function bridgeFolder(bridge: BridgeFiles, place: string, path = ""): Folder {
  return {
    async list() {
      const entries = await bridge.listPlace(place, path);
      return entries.filter((e) => e.dir || AUDIO_FILE.test(e.name)).map((e): Entry => {
        const p = path ? `${path}/${e.name}` : e.name;
        return e.dir ? { name: e.name, dir: bridgeFolder(bridge, place, p) }
          : { name: e.name, file: { getFile: () => bridge.readPlace(place, p, e.name) } };
      }).sort(byName);
    },
  };
}

/** Files being dragged out of Places, by key (a drop reads the file then). */
export const placeFiles = new Map<string, FileRef>();

// ---------- Preview ----------

/**
 * Click-to-preview (Leo's boards: "on the beat"). Plays one sound at a time
 * on the engine's audio context, outside the project mix; starts on the next
 * beat while the song plays, at the file's own speed.
 */
export class Preview {
  key: string | null = null;
  title = "";
  onBeat = false; // waiting for, or started on, the song's next beat
  private src: AudioBufferSourceNode | null = null;
  private start = 0;
  private length = 0;
  private ctx: AudioContext | null = null;

  constructor(private changed: () => void) {}

  play(key: string, title: string, ctx: AudioContext, channels: Float32Array[], rate: number, delay = 0) {
    this.stop(false);
    if (!channels.length || !channels[0].length) return;
    const buf = ctx.createBuffer(Math.min(2, channels.length), channels[0].length, rate);
    // set(), not copyToChannel: the channels may be views of the engine's shared heap, which copyToChannel refuses.
    channels.slice(0, 2).forEach((ch, i) => buf.getChannelData(i).set(ch));
    const src = ctx.createBufferSource();
    const gain = ctx.createGain();
    gain.gain.value = 0.7; // about -3 dB, under the mix it may play over
    src.buffer = buf;
    src.connect(gain).connect(ctx.destination);
    this.start = ctx.currentTime + Math.max(0, delay);
    this.length = buf.duration;
    src.start(this.start);
    src.onended = () => { if (this.src === src) this.stop(); };
    this.src = src;
    this.ctx = ctx;
    this.key = key;
    this.title = title;
    this.onBeat = delay > 0;
    this.changed();
  }

  stop(notify = true) {
    const s = this.src;
    this.src = null;
    this.key = null;
    if (s) { s.onended = null; try { s.stop(); } catch { /* not started */ } s.disconnect(); }
    if (notify) this.changed();
  }

  /** 0..1 through the sound. */
  progress(): number {
    if (!this.ctx || !this.src || !this.length) return 0;
    return Math.min(1, Math.max(0, (this.ctx.currentTime - this.start) / this.length));
  }
}

/** Starts a file decoded by the browser (a file in Places). */
export async function decodeFile(ctx: AudioContext, file: File): Promise<{ channels: Float32Array[]; rate: number }> {
  const b = await ctx.decodeAudioData(await file.arrayBuffer());
  return { channels: Array.from({ length: b.numberOfChannels }, (_, i) => b.getChannelData(i)), rate: b.sampleRate };
}

/**
 * A clip's own audio as a 24-bit WAV (Save to Computer on a clip): its trimmed
 * part, clip gain and fades; `stamp` adds a BWF time stamp (bwf.ts) at where it plays.
 */
export function clipWav(channels: Float32Array[], offset: number, frames: number, gainDb: number, fadeIn: number, fadeOut: number,
  inShape: FadeShape = "lin", outShape: FadeShape = "lin", line?: (frame: number) => number, stamp?: { at: number; name: string }): Blob {
  const ch = Math.min(2, channels.length);
  const n = Math.max(0, Math.min(frames, (channels[0]?.length ?? 0) - offset));
  const g = gainDb <= -60 ? 0 : Math.pow(10, gainDb / 20);
  const bytes = new Uint8Array(44 + n * ch * 3);
  const v = new DataView(bytes.buffer);
  const str = (o: number, s: string) => { for (let i = 0; i < s.length; i++) bytes[o + i] = s.charCodeAt(i); };
  str(0, "RIFF"); v.setUint32(4, 36 + n * ch * 3, true); str(8, "WAVE");
  str(12, "fmt "); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, ch, true);
  v.setUint32(24, RATE, true); v.setUint32(28, RATE * ch * 3, true); v.setUint16(32, ch * 3, true); v.setUint16(34, 24, true);
  str(36, "data"); v.setUint32(40, n * ch * 3, true);
  let o = 44;
  for (let i = 0; i < n; i++) {
    let env = line ? g * line(offset + i) : g;
    if (fadeIn > 0 && i < fadeIn) env *= fadeGain(inShape, i / fadeIn);
    if (fadeOut > 0 && i >= n - fadeOut) env *= fadeGain(outShape, (n - i - 1) / fadeOut); // as the engine plays it
    for (let c = 0; c < ch; c++) {
      const s = Math.max(-1, Math.min(1, channels[c][offset + i] * env));
      const x = Math.round(s < 0 ? s * 0x800000 : s * 0x7fffff);
      bytes[o++] = x & 0xff; bytes[o++] = (x >> 8) & 0xff; bytes[o++] = (x >> 16) & 0xff;
    }
  }
  if (!stamp) return new Blob([bytes], { type: "audio/wav" });
  const head = withChunk(bytes.subarray(0, 44), bextChunk({ at: stamp.at, rate: RATE, description: stamp.name, channels: ch, bits: 24 }));
  return new Blob([head, bytes.subarray(44)], { type: "audio/wav" });
}

/** Saves a blob as a download (Save to Computer). */
export function saveBlob(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const a = Object.assign(document.createElement("a"), { href: url, download: name });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}
