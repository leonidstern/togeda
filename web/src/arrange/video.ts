// The picture track, this browser's side (video design, sections A to C):
// the video file linked on this computer, the <video> element that plays it
// in time with the song, the filmstrip's pictures, finding cuts, and where
// the picture window is. What describes the video is in the project
// (model.ts Video); the file, its offset and the window are this person's.
//
// The file stays on the computer. In Chrome and Edge Togeda keeps a handle
// to it (File System Access), so a reload asks only for permission again; in
// Safari and Firefox the file has to be chosen again after a reload.
//
// Share Copy (section B): someone with the file can make a 720p copy here
// (video-worker.ts) and upload it, only when they choose to. Collaborators
// without the file then download that copy once, keep it in the browser's
// own storage (OPFS) and play it like the original.

import type { MediaPipeline } from "../media";
import type { Model, Video, VideoCopy } from "./model";
import { FRAME_SLACK, frameAt, framesToTc, nearestRate, rateLabel, tcAt, videoTime, type Picture, type Rate } from "./timecode";
import type { Copy, FromWorker, Prints, Probe } from "./video-worker";
import { CodeFrame, readCode } from "./codePicture";
import { CutPlayer } from "./cutPlayer";
import { appState } from "../appState";

export type PictureMode = "float" | "dock" | "popout" | "hidden";
/** none: no video in the project; missing: not linked on this computer; permission: linked before, the browser asks again. */
export type LinkState = "none" | "missing" | "permission" | "linked";
export type WindowBox = { x: number; y: number; w: number };
/**
 * The timecode over the picture (Pro Tools' Timecode Overlay), this person's:
 * on or off, at the top or the bottom, its size, how dark the box behind it
 * is (0 to 100), and the song position under it.
 */
export type Overlay = { on: boolean; top: boolean; size: "small" | "medium" | "large"; box: number; bars: boolean };
export const OVERLAY: Overlay = { on: true, top: false, size: "medium", box: 65, bars: false };
/** The overlay's type, as a share of the picture's height. */
export const OVERLAY_SIZE = { small: 4.5, medium: 6.5, large: 9 } as const;
/** What the last play showed: frames the browser dropped and how far the picture fell out of sync, from where. */
export type PassReport = { dropped: number; behind: number; at: number };

// Video files the page can try (rec 8), and code pictures (recs 14-17): what plays depends on the browser's codecs.
const ACCEPT = { "video/*": [".mp4", ".mov", ".m4v", ".webm", ".mkv"], "image/svg+xml": [".svg"], "text/html": [".html", ".htm"] };
const ACCEPT_INPUT = "video/*,.mp4,.mov,.m4v,.webm,.mkv,.svg,image/svg+xml,.html,.htm,text/html,.cut";
/** The names Link Video… takes. */
const VIDEO_NAME = /\.(mp4|mov|m4v|webm|mkv)$/i;
const DB = "togeda-picture";
/** The filmstrip's pictures are made at the tile's size in device pixels; this many pixels of them are kept (~64 MB). */
const THUMB_PIXELS = 16_000_000;

/** Chrome and Edge keep a file's handle across reloads; Safari and Firefox don't. */
const keepsHandles = () => "showOpenFilePicker" in window;

/** "1.24 GB", "380 MB". */
export function fmtSize(bytes: number): string {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(2)} GB` : `${Math.max(1, Math.round(bytes / 1e6))} MB`;
}

/** The shared copies this browser keeps, one folder per project in the origin's private storage. */
async function copyDir(project: string): Promise<FileSystemDirectoryHandle> {
  const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("picture", { create: true });
  return root.getDirectoryHandle(project, { create: true });
}
async function readCopy(project: string, c: VideoCopy): Promise<File | null> {
  try {
    const f = await (await (await copyDir(project)).getFileHandle(`${c.hash}.mp4`)).getFile();
    return f.size === c.size ? f : null; // a download cut short is fetched again
  } catch { return null; }
}
async function keepCopy(project: string, c: VideoCopy, blob: Blob, keep: string[]) {
  try {
    const dir = await copyDir(project);
    // Copies of cuts no longer in the project go; the other cuts' stay for switching back.
    for await (const name of (dir as unknown as { keys(): AsyncIterable<string> }).keys()) if (!keep.includes(name.replace(/\.mp4$/, ""))) await dir.removeEntry(name).catch(() => {});
    const w = await (await dir.getFileHandle(`${c.hash}.mp4`, { create: true })).createWritable();
    await w.write(blob);
    await w.close();
  } catch { /* no private storage (Safari before 17, a private window): it downloads again next time */ }
}

/**
 * Safari and Firefox can't keep access to a file across a reload (no File
 * System Access), so there the original is copied into the browser's
 * private storage once linked (Leo 2026-10-28: "do it"), one folder per
 * project, a file per cut. It costs as much disk as the video; Unlink on
 * This Computer removes it.
 */
async function originalsDir(project: string): Promise<FileSystemDirectoryHandle> {
  const root = await (await navigator.storage.getDirectory()).getDirectoryHandle("picture-originals", { create: true });
  return root.getDirectoryHandle(project, { create: true });
}
async function readOriginal(project: string, v: Video): Promise<File | null> {
  try {
    const f = await (await (await originalsDir(project)).getFileHandle(v.id)).getFile();
    // Named as the project's video, so the guide track and messages use its name; a copy cut short is made again.
    return f.size === v.size ? new File([f], v.name, { type: f.type || "video/mp4" }) : null;
  } catch { return null; }
}
/** Keeps `file` as cut `v`'s original; other cuts' stay while they are in the project. False when there's no room. */
async function keepOriginal(project: string, v: Video, file: File, keep: string[], stopped: () => boolean = () => false): Promise<boolean> {
  try {
    const { quota = 0, usage = 0 } = await navigator.storage.estimate();
    if (quota && quota - usage < file.size * 1.1) return false;
    void navigator.storage.persist?.().catch(() => false);
    const dir = await originalsDir(project);
    for await (const name of (dir as unknown as { keys(): AsyncIterable<string> }).keys()) if (!keep.includes(name)) await dir.removeEntry(name).catch(() => {});
    if (stopped()) return false; // unlinked while this waited: the file is never made
    const w = await (await dir.getFileHandle(v.id, { create: true })).createWritable();
    await w.write(file);
    await w.close();
    return true;
  } catch { return false; } // no private storage (Safari before 17, a private window)
}
async function dropOriginal(project: string, id: string) {
  try { await (await originalsDir(project)).removeEntry(id); } catch { /* none kept */ }
}

type FileHandle = { kind: "file"; name: string; getFile(): Promise<File>; queryPermission?(o: object): Promise<string>; requestPermission?(o: object): Promise<string> };

/** "links": the file handle per cut; "prints": each cut's frame fingerprints (./conform.ts), made once per computer. */
function idb<T>(run: (s: IDBObjectStore) => IDBRequest<T>, write = false, store: "links" | "prints" = "links"): Promise<T | undefined> {
  return new Promise((ok) => {
    try {
      const open = indexedDB.open(DB, 2);
      open.onupgradeneeded = () => { for (const n of ["links", "prints"]) if (!open.result.objectStoreNames.contains(n)) open.result.createObjectStore(n); };
      open.onerror = () => ok(undefined);
      open.onsuccess = () => {
        const tx = open.result.transaction(store, write ? "readwrite" : "readonly");
        const r = run(tx.objectStore(store));
        r.onsuccess = () => ok(r.result);
        r.onerror = () => ok(undefined);
        tx.oncomplete = () => open.result.close();
      };
    } catch { ok(undefined); }
  });
}

export class PictureTrack {
  /** Plays the picture: the window, the dock or the pop-out window holds it. */
  readonly el: HTMLVideoElement;
  private thumbEl: HTMLVideoElement;
  private url: string | null = null;
  private handle: FileHandle | null = null;
  private worker: Worker | null = null;
  file: File | null = null;
  /** The video id the linked file is for. */
  private linked: string | null = null;
  /** What plays: the original file from this computer, the shared 720p copy, or a code picture's text from the project. */
  source: "original" | "copy" | "code" | null = null;
  /** A code picture's frame (./codePicture.ts), while one plays. */
  private code: CodeFrame | CutPlayer | null = null;
  private codeOff: (() => void) | null = null;
  private codeTimer = 0;
  /** Whether this person may write the project (a code picture's length and marks from what it reported). main.tsx sets it. */
  canEdit: () => boolean = () => false;
  private copyHash: string | null = null;
  /** For uploading and downloading the shared copy (main.tsx sets it). */
  media: MediaPipeline | null = null;
  /** Share Copy under way: making the copy, uploading it, or the server checking it; done is 0..1. */
  sharing: { step: "making" | "uploading" | "checking"; done: number } | null = null;
  /** The shared copy downloading, 0..1. */
  fetching: number | null = null;
  /** The video's own sound being read for a guide track, 0..1. */
  guiding: number | null = null;
  state: LinkState = "none";
  mode: PictureMode;
  box: WindowBox;
  /** Frames: positive shows the picture later (a screen that runs early). This person's. */
  offset: number;
  /** How far the picture is from the sound while playing, in frames (smoothed). */
  drift = 0;
  /** Whether the song played at the last frame loop (the pins on the picture shrink to dots meanwhile). */
  playing = false;
  /** Pin in the picture window: the next click or drag on the picture places a pin (./ui/PicturePins.tsx). This person's, not kept. */
  pinning = false;
  setPinning(on: boolean) { if (this.pinning !== on) { this.pinning = on; this.onChange(); } }
  /** The playhead is before the picture's first frame or after its last. */
  outside: "before" | "after" | null = null;
  /** Cut marks being found: 0..1, null when not running. */
  cutsDone: number | null = null;
  private cutsFor = new Set<string>();
  private popup: Window | null = null;
  /** The pop-out is Chrome's picture-in-picture window, which stays above other apps (Keep on Top). */
  onTop = false;
  /** This person's timecode overlay. */
  overlay: Overlay;
  /** The last play, while it showed dropped or late frames; cleared when play starts again. */
  lastPass: PassReport | null = null;
  private pass: { dropped0: number; t0: number; started: number; dropped: number; behind: number; at: number | null } | null = null;
  /** Fingerprints being read for a cut (Conform, the 2-pop check): 0..1. */
  reading: number | null = null;
  private prints = new Map<string, Prints>();
  onChange: () => void = () => {};
  /** Says something went wrong or is needed (the page's toast). */
  notify: (text: string) => void = () => {};
  /** Before this computer downloads a cut from its link (main.tsx asks; nothing is downloaded without a yes). */
  confirmLink: (v: Video, url: string) => Promise<boolean> = async () => false;
  /**
   * The cut's file from the project's folder on this Mac (Picture/, where an agent's
   * `togeda picture --attach` puts it), or null: the Togeda window sets it (main.tsx).
   */
  fromFolder: ((v: Video) => Promise<File | null>) | null = null;
  /**
   * A file of the project folder's Picture/ by name (a cut list's shots; with `proxy`, the small copy the app made
   * in Picture/Proxies, null when there is none), or null: the Togeda window sets it (main.tsx).
   */
  pictureFile: ((name: string, proxy: boolean) => Promise<File | null>) | null = null;
  /**
   * The Togeda app downloads a link into the project folder's Picture (rec 12): main.tsx sets it in the
   * window. Elsewhere the browser fetches the link itself, which works only where the site allows it (CORS).
   */
  appDownload: ((url: string, name: string) => Promise<File | { error: string }>) | null = null;
  /**
   * The Togeda app reads the picture with the Mac's own decoders (rec 6, ./nativeExport.ts pictureInApp): cut
   * marks, fingerprints and the guide track, for any file the Mac plays. main.tsx sets it in the window. Each
   * answers undefined when the app can't read this cut (not in the project's folder or picked, an older app) and
   * throws when reading failed: the page's worker reads it then.
   */
  appRead: {
    cuts: (v: Video, progress: (p: number) => void) => Promise<{ cuts: number[]; prints: Prints } | undefined>;
    prints: (v: Video, range: [number, number] | undefined, progress: (p: number) => void) => Promise<Prints | undefined>;
    sound: (v: Video, name: string, progress: (p: number) => void) => Promise<File | null | undefined>;
    /** Share Copy made with the Mac's encoder (rec 19). */
    copy: (v: Video, o: { w: number; h: number; bitrate: number; fps: number }, progress: (p: number) => void) => Promise<Copy | undefined>;
  } | null = null;

  constructor(private project: string, private model: Model) {
    this.el = document.createElement("video");
    this.thumbEl = document.createElement("video");
    for (const v of [this.el, this.thumbEl]) { v.muted = true; v.playsInline = true; v.preload = "auto"; v.disablePictureInPicture = true; }
    this.el.className = "block w-full h-full object-contain bg-black";
    const saved = this.load<{ mode?: PictureMode; box?: WindowBox; offset?: number; overlay?: Partial<Overlay> }>("daw.picture", {});
    this.mode = saved.mode && saved.mode !== "popout" ? saved.mode : "float";
    this.box = saved.box ?? { x: -1, y: -1, w: 560 };
    this.overlay = { ...OVERLAY, ...saved.overlay };
    this.offset = this.load<number>(`daw.pictureOffset.${project}`, 0);
  }

  /** Where this computer keeps the handle to a cut's file. */
  private key(id: string) { return `${this.project}/${id}`; }

  private load<T>(key: string, fallback: T): T {
    try { return (JSON.parse(appState.getItem(key) ?? "null") as T) ?? fallback; } catch { return fallback; }
  }
  private save() {
    try {
      appState.setItem("daw.picture", JSON.stringify({ mode: this.mode === "popout" ? "float" : this.mode, box: this.box, overlay: this.overlay }));
      appState.setItem(`daw.pictureOffset.${this.project}`, JSON.stringify(this.offset));
    } catch { /* private window */ }
  }

  /** Where the picture sits, with this person's offset. */
  place(): Picture {
    const v = this.model.video();
    return { rate: this.model.videoRate(), tc: v?.tc ?? 0, at: this.model.videoAt(), offset: this.offset };
  }
  /**
   * The timecode at song time `t` (seconds), as everyone reads it: this
   * person's offset only moves the picture they see, so the toolbar, Go to
   * Timecode and Spot agree with each other and with collaborators.
   */
  tc(t: number): string { return tcAt({ ...this.place(), offset: 0 }, t); }
  /** The picture's frame at song time `t`, without this person's offset. */
  frame(t: number): number { return frameAt({ ...this.place(), offset: 0 }, t); }

  /** The element that shows the picture: the video, or a code picture's frame. */
  view(): HTMLElement { return this.code?.el ?? this.el; }

  // ---------- Linking the file ----------

  /** After the project loads or the video changes: links the file this computer had, or says what's needed. */
  async refresh() {
    const v = this.model.video(), copy = this.model.videoCopy();
    if (!v) { if (this.state !== "none") { this.detach(); this.state = "none"; this.onChange(); } return; }
    if (this.linked === v.id && (this.source === "original" || this.source === "code" || (copy && copy.hash === this.copyHash))) {
      // Someone else's reload changed a code picture's size: this frame follows it.
      if (this.source === "code") this.code?.size(v.w, v.h);
      return;
    }
    if (this.linked) this.detach();
    // A code picture is in the project: everyone has it, nothing to link.
    if (v.code) { this.attachCode(v); this.onChange(); return; }
    this.state = "missing";
    // This look for the file is the current one only until the cut changes, the file is unlinked or the page closes.
    const mine = ++this.req;
    const stale = () => mine !== this.req || this.model.video()?.id !== v.id;
    // One handle per cut, so switching between v12 and v13 needs no linking again (before versions: one per project).
    const saved = await idb<{ id: string; handle: FileHandle }>((s) => s.get(this.key(v.id))) ?? await idb<{ id: string; handle: FileHandle }>((s) => s.get(this.project));
    if (stale()) return;
    if (saved?.id === v.id && saved.handle) {
      this.handle = saved.handle;
      const p = await saved.handle.queryPermission?.({ mode: "read" }).catch(() => "prompt") ?? "granted";
      if (stale()) return;
      if (p === "granted") {
        try {
          const file = await saved.handle.getFile();
          if (stale()) return; // another cut became the active one while the file was opened
          await this.attach(file, v);
        } catch { if (!stale()) this.state = "missing"; }
      }
      else this.state = "permission";
    } else if (!keepsHandles()) {
      const kept = await readOriginal(this.project, v);
      if (stale()) return;
      if (kept) await this.attach(kept, v, null);
    }
    if (stale()) return;
    // An agent attached it and put the file in the project's folder: linked from there, no Link Video click
    // (Leo 2026-11-28, "build it"). Kept in the window's storage as a linked file is, so a reload finds it.
    if ((this.state as LinkState) === "missing" && this.fromFolder) {
      const file = await this.fromFolder(v).catch(() => null);
      if (stale()) return;
      if (file) await this.attach(file, v, null);
    }
    if (stale()) return;
    // A cut from a link (rec 12): downloaded on this computer too, once, and kept like a linked file.
    // Never on its own: the address is whatever the person who added the cut typed, so this computer asks first.
    if ((this.state as LinkState) === "missing" && v.src && !copy && await this.confirmLink(v, v.src)) {
      if (stale()) return;
      const got = await this.fetchLink(v.src, v.name);
      if (stale()) return;
      if (got instanceof File) {
        if (v.size && got.size !== v.size) this.notify(`The file at the link of ${v.name} changed since it was added: link the file you have with Link Video….`);
        else await this.attach(got, v, null);
      } else this.notify(`Couldn't download ${v.name} from its link (${got.error}). Link Video… links a copy you have.`);
    }
    if (stale()) return;
    if ((this.state as LinkState) !== "linked" && copy) void this.useCopy(v, copy);
    this.onChange();
  }

  /** Plays the shared copy: from this browser's storage, else downloaded once. A newer cut's copy takes over from one still coming down. */
  private async useCopy(v: Video, c: VideoCopy) {
    const key = `${v.id}/${c.hash}`;
    if (this.copyJob === key) return;
    this.copyJob = key;
    this.fetching = null;
    const mine = () => this.copyJob === key; // only the newest request shows progress or attaches
    try {
      let blob: Blob | null = await readCopy(this.project, c);
      if (!mine()) return;
      if (!blob) {
        if (!this.media) return;
        this.fetching = 0;
        this.onChange();
        blob = await this.media.fetchBlob(c.hash, (p) => { if (mine()) { this.fetching = p; this.onChange(); } }, "video/mp4").catch(() => null);
        if (!mine()) return;
        this.fetching = null;
        if (!blob) { this.notify("Couldn't download the shared picture. Togeda tries again when you open the project."); this.onChange(); return; }
        await keepCopy(this.project, c, blob, [c.hash, ...this.model.videoVersions().flatMap((x) => (x.copy ? [x.copy.hash] : []))]);
        if (!mine()) return;
      }
      // Something else won meanwhile: the original got linked, or the copy changed.
      if (this.state === "linked" || this.model.video()?.id !== v.id || this.model.videoCopy()?.hash !== c.hash) { this.onChange(); return; }
      await this.attach(new File([blob], v.name, { type: "video/mp4" }), v, null, c.hash);
    } finally {
      if (mine()) { this.copyJob = null; this.fetching = null; }
    }
  }
  /**
   * A video from a link (rec 12): the app downloads it into the project's folder; a browser fetches it, when the
   * site lets other sites read it. Progress shows as `fetching`. The file, or why not.
   */
  async fetchLink(url: string, name: string): Promise<File | { error: string }> {
    this.fetching = 0;
    this.onChange();
    try {
      if (this.appDownload) return await this.appDownload(url, name);
      let r: Response;
      try { r = await fetch(url, { mode: "cors", credentials: "omit", referrerPolicy: "no-referrer" }); }
      catch { return { error: "the site doesn't let browsers download it. In the Togeda app for Mac any link works; else download the file and choose Add Video…" }; }
      if (!r.ok || !r.body) return { error: `the site answered ${r.status}` };
      const total = Number(r.headers.get("content-length")) || 0, parts: Uint8Array[] = [];
      let got = 0;
      for (const reader = r.body.getReader(); ;) {
        const { done, value } = await reader.read();
        if (done) break;
        parts.push(value);
        got += value.length;
        if (total) { this.fetching = Math.min(1, got / total); this.onChange(); }
      }
      return new File(parts as BlobPart[], name, { type: r.headers.get("content-type")?.split(";")[0] || "video/mp4" });
    } finally { this.fetching = null; this.onChange(); }
  }
  private copyJob: string | null = null;
  /** Which look for a cut's file is the current one (bumped by each, by unlink and by close). */
  private req = 0;

  /** Someone with the file can share it: their original is linked and this browser can make video files. */
  canShare(): boolean {
    return this.source === "original" && (!!this.appRead || (typeof VideoEncoder !== "undefined" && typeof VideoDecoder !== "undefined"));
  }

  /** Share Copy: makes the 720p copy here, uploads it, and names it in the project when the server has checked it. */
  async shareCopy(by: string) {
    const v = this.model.video(), file = this.file;
    if (!v || !file || !this.canShare() || !this.media || this.sharing) return;
    this.sharing = { step: "making", done: 0 };
    this.onChange();
    try {
      // The Mac's own encoder first (rec 19): the size and rate the worker would pick (COPY_LINES, COPY_BITRATE there).
      const h = Math.min(720, v.h) & ~1, w = Math.round((v.w * h) / Math.max(1, v.h) / 2) * 2;
      const o = { w, h, bitrate: Math.max(300_000, Math.round((1_200_000 * w * h) / (1280 * 720))), fps: this.model.videoRate().fps };
      const step = (p: number) => { this.sharing = { step: "making", done: p }; this.onChange(); };
      const inApp = v.w > 0 && v.h > 0 ? await this.appRead?.copy(v, o, step).catch((e) => {
        console.warn("the app couldn't make the copy", e); // the page makes it then
        return undefined;
      }) : undefined;
      const copy = inApp ?? await new Promise<Copy>((ok, err) => {
        if (typeof VideoEncoder === "undefined") { err(new Error("this window can't make video files")); return; }
        const w = new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });
        w.onmessage = (e: MessageEvent<FromWorker>) => {
          const m = e.data;
          if (m.kind === "progress") { this.sharing = { step: "making", done: m.done }; this.onChange(); return; }
          w.terminate();
          if (m.kind === "copy") ok(m.copy); else err(new Error(m.kind === "error" ? m.error : "unexpected answer"));
        };
        w.onerror = (e) => { w.terminate(); err(new Error(e.message || "the copy stopped")); };
        w.postMessage({ kind: "copy", file });
      });
      if (this.model.video()?.id !== v.id) return;
      this.sharing = { step: "uploading", done: 0 };
      this.onChange();
      await this.media.uploadFile(copy.blob, copy.hash, "video", (p) => { this.sharing = { step: p >= 1 ? "checking" : "uploading", done: p }; this.onChange(); });
      if (this.model.video()?.id !== v.id) return;
      this.model.setVideoCopy({ id: v.id, hash: copy.hash, size: copy.size, w: copy.w, h: copy.h, by });
      this.notify(`The picture is shared: everyone in the project sees a ${copy.h}p copy. ${v.name} stays on this computer.`);
    } catch (e) {
      this.notify(`Couldn't share the picture: ${e instanceof Error ? e.message : String(e)}. Choose Share Picture Copy in the track's menu to try again.`);
    } finally {
      this.sharing = null;
      this.onChange();
    }
  }

  /**
   * The linked original's own sound as a 24-bit WAV, named after the video, or
   * null when it has none (copies have no sound: the original is needed).
   */
  async readSound(): Promise<File | null> {
    const v = this.model.video(), file = this.file;
    if (!v || !file || this.source !== "original" || this.guiding !== null) return null;
    this.guiding = 0;
    this.onChange();
    const name = `${v.name.replace(/\.[^.]+$/, "")} Guide.wav`;
    try {
      const made = await this.appRead?.sound(v, name, (p) => { this.guiding = p; this.onChange(); }).catch((e) => {
        console.warn("the app couldn't read the picture's sound", e); // the page reads it then
        return undefined;
      });
      if (made === null) { this.notify(`${v.name} has no sound to make a guide track from.`); return null; }
      if (made) return made;
      this.guiding = 0;
      const wav = await new Promise<Blob | null>((ok, err) => {
        const w = new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });
        w.onmessage = (e: MessageEvent<FromWorker>) => {
          const m = e.data;
          if (m.kind === "progress") { this.guiding = m.done; this.onChange(); return; }
          w.terminate();
          if (m.kind === "audio") ok(m.wav); else err(new Error(m.kind === "error" ? m.error : "unexpected answer"));
        };
        w.onerror = (e) => { w.terminate(); err(new Error(e.message || "reading stopped")); };
        w.postMessage({ kind: "audio", file });
      });
      if (!wav) { this.notify(`${v.name} has no sound to make a guide track from.`); return null; }
      return new File([wav], name, { type: "audio/wav" });
    } catch (e) {
      this.notify(`Couldn't read the video's sound: ${e instanceof Error ? e.message : String(e)}.`);
      return null;
    } finally {
      this.guiding = null;
      this.onChange();
    }
  }

  /** The browser asked again for a file linked before: ask inside the click. */
  async allow() {
    const v = this.model.video();
    if (!this.handle || !v) return;
    const mine = this.req;
    try {
      if (await this.handle.requestPermission?.({ mode: "read" }) === "denied") return;
      const file = await this.handle.getFile();
      if (mine !== this.req || this.model.video()?.id !== v.id) return; // the cut changed, or was unlinked, while the browser asked
      await this.attach(file, v);
    } catch { this.notify(`Couldn't open ${this.handle.name}. Choose Link Video… to find it again.`); this.state = "missing"; }
    this.onChange();
  }

  /** A file from the system's file picker (call it inside a click: Safari needs that). */
  async choose(): Promise<{ file: File; handle: FileHandle | null } | null> {
    const w = window as unknown as { showOpenFilePicker?: (o: object) => Promise<FileHandle[]> };
    if (w.showOpenFilePicker) {
      try {
        const [h] = await w.showOpenFilePicker({ id: "togeda-video", types: [{ description: "Video", accept: ACCEPT }], excludeAcceptAllOption: false });
        return { file: await h.getFile(), handle: h };
      } catch (e) {
        if ((e as Error)?.name === "AbortError") return null; // cancelled
        // Anything else (a blocked picker, a file it can't open) is said, never swallowed.
        console.warn("video picker", e);
        this.notify(`Couldn't open the file picker (${(e as Error)?.message ?? e}). Try Add Video… again.`);
        return null;
      }
    }
    return new Promise((ok) => {
      // In the page while it's open: Safari can drop a detached input before it says what was chosen.
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ACCEPT_INPUT;
      input.hidden = true;
      document.body.append(input);
      const done = (got: { file: File; handle: null } | null) => { input.remove(); ok(got); };
      input.onchange = () => done(input.files?.[0] ? { file: input.files[0], handle: null } : null);
      input.oncancel = () => done(null);
      input.click();
    });
  }

  /** Reads the file's frame rate, size, length and start timecode; null with a message when it can't be used. */
  /** The last file probe() turned down because this window can't play it, when the app can make a copy (rec 11). */
  unplayable: string | null = null;
  async probe(file: File): Promise<Probe | null> {
    this.unplayable = null;
    const bad = `Can't read ${file.name}. Use a video (.mp4, .mov, .webm or .mkv) or an animation (.svg or .html), then choose Link Video… again.`;
    if (!VIDEO_NAME.test(file.name)) { this.notify(bad); return null; }
    // Reading a big file's header and checking it plays can take a few seconds: say so at once.
    this.notify(`Reading ${file.name}…`);
    const r = await this.ask<{ kind: "probe" }>({ kind: "probe", file });
    if (!r || r.kind !== "probe" || !r.probe) {
      const why = r?.kind === "probe" && r.error ? ` (${r.error})` : "";
      this.notify(`Can't read ${file.name}${why}. Use a video (.mp4, .mov, .webm or .mkv), then choose Link Video… again.`);
      return null;
    }
    if (!(await this.playable(file))) {
      this.unplayable = this.makeCopy ? file.name : null;
      this.notify(this.cantPlay(file.name, r.probe.codec));
      return null;
    }
    this.unplayable = null;
    return r.probe;
  }

  /**
   * Why a file doesn't play here, and the way out (rec 8): its codec by name, and in the Mac app Make Playable
   * Copy (rec 11), elsewhere an H.264 export.
   */
  cantPlay(name: string, codec: string): string {
    const c = codec.split(".")[0];
    const named = ({ apcn: "ProRes 422", apch: "ProRes 422 HQ", apcs: "ProRes 422 LT", apco: "ProRes 422 Proxy", ap4h: "ProRes 4444", ap4x: "ProRes 4444 XQ",
      hvc1: "HEVC", hev1: "HEVC", avc1: "H.264", vp09: "VP9", vp8: "VP8", av01: "AV1", AVdn: "DNxHD", AVdh: "DNxHR", mp4v: "MPEG-4" } as Record<string, string>)[c] ?? c;
    return this.makeCopy
      ? `This window can't play ${name} (${named}). Make Playable Copy… makes an H.264 copy with the same frames in the project's folder.`
      : `This browser can't play ${name} (${named}). Use an H.264 copy, such as the editor's review export, or open it in the Togeda app for Mac, which makes one.`;
  }
  /**
   * The Togeda app for Mac makes an H.264 copy of a video this window can't play (rec 11), with Apple's
   * AVFoundation, into the project folder's Picture/: main.tsx sets it there. It asks for the file itself
   * (the app needs its path) and returns the copy, or null.
   */
  makeCopy: (() => Promise<File | { error: string } | null>) | null = null;

  private playable(file: File): Promise<boolean> {
    return new Promise((ok) => {
      const v = document.createElement("video"), url = URL.createObjectURL(file);
      const done = (yes: boolean) => { clearTimeout(t); v.removeAttribute("src"); v.load(); URL.revokeObjectURL(url); ok(yes); };
      const t = setTimeout(() => done(false), 15000);
      v.muted = true;
      v.onloadeddata = () => done(v.videoWidth > 0);
      v.onerror = () => done(false);
      v.preload = "auto";
      v.src = url;
    });
  }

  private ask<T extends { kind: string }>(msg: { kind: "probe"; file: File }): Promise<Extract<FromWorker, T> | null> {
    return new Promise((ok) => {
      const w = new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });
      // A header is read in well under a minute, however long the film; past that, the worker is stuck.
      const t = setTimeout(() => { w.terminate(); ok({ kind: "probe", probe: null, error: "reading it took too long" } as Extract<FromWorker, T>); }, 60_000);
      w.onmessage = (e: MessageEvent<FromWorker>) => { clearTimeout(t); w.terminate(); ok(e.data as Extract<FromWorker, T>); };
      w.onerror = (e) => { clearTimeout(t); w.terminate(); console.warn("video worker", e.message); ok({ kind: "probe", probe: null, error: e.message || "the reader didn't start" } as Extract<FromWorker, T>); };
      w.postMessage(msg);
    });
  }

  /** What a linked file says about itself, for the project. */
  describe(file: File, p: Probe, by: string): { video: Video; rate: Rate } {
    const id = `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
    return {
      video: { id, name: file.name.slice(0, 255), size: file.size, dur: p.dur, w: p.w, h: p.h, tc: p.tc, by },
      rate: nearestRate(p.fps, p.df),
    };
  }

  /** Whether a chosen file is the project's video: same name and size (frame rate too when known). */
  matches(file: File, v: Video): boolean { return file.size === v.size && file.name === v.name; }

  /** Plays `file` as the project's video: the original (with its handle, kept for next time), or the shared copy (`copy`, its hash). */
  async attach(file: File, v: Video, handle: FileHandle | null = this.handle, copy: string | null = null) {
    this.detach();
    this.file = file;
    this.url = URL.createObjectURL(file);
    this.el.src = this.url;
    this.thumbEl.src = this.url;
    this.linked = v.id;
    this.state = "linked";
    this.source = copy ? "copy" : "original";
    this.copyHash = copy;
    if (!copy) {
      this.handle = handle;
      if (handle) await idb((s) => s.put({ id: v.id, handle }, this.key(v.id)), true);
      else await idb((s) => s.delete(this.key(v.id)), true);
      if (!handle && !keepsHandles()) void this.keepForReload(file, v);
    }
    this.onChange();
  }
  /**
   * Plays a code picture from the project's text (recs 14-17), and plays it again whenever the text changes (an
   * edit, an agent's `togeda picture --attach`, a collaborator's). With `handle` (Chrome, Edge: the file chosen),
   * a save in an editor updates the project's text too (rec 16), checked every second while it plays here.
   */
  attachCode(v: Video, handle: { getFile(): Promise<File> } | null = null) {
    this.detach();
    const text = this.model.videoCodeText(v.id);
    if (!text || !v.code) { this.state = "missing"; this.onChange(); return; }
    const kind = v.code;
    // A cut list plays its shots from the project's Picture folder (./cutPlayer.ts); svg and html in a frame.
    const files = this.pictureFile;
    const frame = this.code = kind === "cut" ? new CutPlayer(async (name, proxy) => (files ? files(name, proxy) : null)) : new CodeFrame(v.w, v.h);
    if (frame instanceof CutPlayer) frame.size(v.w, v.h);
    frame.onError = (t) => console.warn("code picture", t);
    frame.onLoaded = (r) => this.codeReported(v.id, r);
    let shown = "";
    const show = () => { const now = text.toString(); if (now !== shown) { shown = now; frame.load(kind, now); } };
    show();
    let wait = 0;
    const off = text.subscribe(() => { clearTimeout(wait); wait = window.setTimeout(show, 120); });
    this.codeOff = () => { clearTimeout(wait); off(); };
    this.linked = v.id;
    this.state = "linked";
    this.source = "code";
    // In the Mac app, the project folder's copy (Picture/<name>) is watched when nothing else was chosen.
    const folder = this.fromFolder;
    const watched = handle ?? (folder ? { getFile: async () => { const f = await folder(v); if (!f) throw new Error("not in the folder"); return f; } } : null);
    if (watched) this.watchCode(v, watched);
    this.onChange();
  }
  /**
   * Reads the chosen file again each second (in the Mac app, the project folder's Picture/ copy, which an agent or
   * an editor saves); a change goes into the project as the smallest edit (Undo skips it).
   */
  private watchCode(v: Video, handle: { getFile(): Promise<File> }) {
    let last: { at: number; size: number; text: string } | null = null, busy = false;
    const look = async () => {
      if (busy || this.linked !== v.id || this.source !== "code" || document.hidden) return;
      busy = true;
      try {
        const f = await handle.getFile();
        if (last && f.lastModified === last.at && f.size === last.size) return; // unchanged on disk (a handle's file)
        const text = await f.text();
        const first = !last, same = last?.text === text;
        last = { at: f.lastModified, size: f.size, text };
        if (first || same || !this.canEdit()) return;
        const r = readCode(v.name, text);
        if ("error" in r) { this.notify(`Couldn't reload ${v.name}: ${r.error}.`); return; }
        const now = this.model.video();
        if (now?.id !== v.id) return;
        this.model.setVideoCode(v.id, r.text, true);
        if (Math.abs(now.dur - r.dur) > 1e-3 || now.w !== r.w || now.h !== r.h) this.model.updateVideo({ ...now, dur: r.dur, w: r.w, h: r.h, size: r.text.length });
        if (now.w !== r.w || now.h !== r.h) this.code?.size(r.w, r.h);
        if (r.cuts.length && r.cuts.join() !== this.model.videoCuts().join()) this.model.setVideoCuts(v.id, r.cuts);
      } catch { /* moved, or the permission went: it plays what the project has */ } finally { busy = false; }
    };
    this.codeTimer = window.setInterval(() => void look(), 1000);
    void look();
  }
  /** What the code said once it ran: its own length and marks, kept in the project when it didn't declare them before. */
  private codeReported(id: string, r: { duration: number | null; cuts: number[] | null }) {
    const v = this.model.video();
    if (!v || v.id !== id || !this.canEdit()) return;
    const fd = 1 / this.model.videoRate().fps;
    if (r.duration && Math.abs(r.duration - v.dur) > fd / 2) this.model.updateVideo({ ...v, dur: Math.min(86400, r.duration) });
    const cuts = (r.cuts ?? []).filter((c) => c > 0 && c < (r.duration ?? v.dur)).sort((a, b) => a - b);
    if (cuts.length && cuts.join() !== this.model.videoCuts().join()) this.model.setVideoCuts(id, cuts);
  }

  /** Safari, Firefox: the original into the browser's storage, so a reload finds it (see keepOriginal). */
  private async keepForReload(file: File, v: Video) {
    // Unlink waits for this save to stop before it deletes the file, so a late save never brings the original back.
    const job = { stop: false, done: Promise.resolve() };
    this.keeping.set(v.id, job);
    job.done = (async () => {
      try {
        if (await readOriginal(this.project, v)) return;
        const keep = this.model.videoVersions().map((x) => x.v.id);
        if (!(await keepOriginal(this.project, v, file, keep, () => job.stop)) && this.linked === v.id && !job.stop) {
          this.notify(`There isn't room in this browser to keep ${v.name}, so link it again after a reload.`);
        }
      } finally { if (this.keeping.get(v.id) === job) this.keeping.delete(v.id); }
    })();
    await job.done;
  }
  private keeping = new Map<string, { stop: boolean; done: Promise<void> }>();

  private detach() {
    this.codeOff?.();
    this.codeOff = null;
    clearInterval(this.codeTimer);
    if (this.code) { const f = this.code; this.code = null; f.close(); }
    this.el.pause();
    this.el.removeAttribute("src");
    this.thumbEl.removeAttribute("src");
    this.el.load();
    if (this.url) URL.revokeObjectURL(this.url);
    this.url = null;
    this.file = null;
    this.linked = null;
    this.source = null;
    this.copyHash = null;
    for (const b of this.thumbs.values()) b.close();
    this.thumbs.clear();
    this.thumbPixels = 0;
    this.thumbTries.clear();
    this.thumbWait.clear();
    this.wanted = [];
    this.worker?.terminate();
    this.worker = null;
    this.cutsDone = null;
  }

  /** Another project opens in this page: the video and its window let go. */
  close() {
    this.req++;
    this.copyJob = null;
    this.detach();
    this.popup?.close();
    this.popup = null;
  }

  /** Unlink on This Computer: the project keeps its video, this computer forgets the file. */
  async unlink() {
    this.detach();
    this.handle = null;
    const v = this.model.video();
    this.req++;
    if (v) {
      const saving = this.keeping.get(v.id);
      if (saving) { saving.stop = true; await saving.done.catch(() => {}); }
      await idb((s) => s.delete(this.key(v.id)), true);
      await dropOriginal(this.project, v.id);
    }
    await idb((s) => s.delete(this.project), true);
    this.state = this.model.video() ? "missing" : "none";
    this.onChange();
    void this.refresh(); // the shared copy, if there is one
  }

  // ---------- Cut marks ----------

  /** Finds the cuts once per video, if nobody has yet and this browser can decode it. */
  findCuts(canEdit: boolean) {
    const v = this.model.video();
    if (!v || !canEdit || !this.file || this.source !== "original" || this.linked !== v.id || this.cutsFor.has(v.id) || this.model.videoCuts().length) return;
    if (!this.appRead && typeof VideoDecoder === "undefined") return;
    this.cutsFor.add(v.id);
    if (!this.appRead) { this.workerCuts(v); return; }
    this.cutsDone = 0;
    this.onChange();
    void this.appRead.cuts(v, (p) => { this.cutsDone = p; this.onChange(); }).catch((e) => {
      console.warn("the app couldn't read the picture", e); // the page reads it then
      return undefined;
    }).then((r) => {
      if (!r) { this.cutsDone = null; this.workerCuts(v); return; }
      this.cutsDone = null;
      void this.keepPrints(v.id, r.prints);
      if (this.model.video()?.id === v.id) this.model.setVideoCuts(v.id, r.cuts);
      this.onChange();
    });
  }
  /** Cut marks found by the page's worker (WebCodecs). */
  private workerCuts(v: Video) {
    if (typeof VideoDecoder === "undefined" || !this.file || this.linked !== v.id) { this.onChange(); return; }
    const w = this.worker = new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });
    this.cutsDone = 0;
    w.onmessage = (e: MessageEvent<FromWorker>) => {
      const m = e.data;
      if (m.kind === "progress") this.cutsDone = m.done;
      else {
        w.terminate();
        if (this.worker === w) this.worker = null;
        this.cutsDone = null;
        if (m.kind === "cuts") void this.keepPrints(v.id, m.prints);
        if (m.kind === "cuts" && this.model.video()?.id === v.id) this.model.setVideoCuts(v.id, m.at);
      }
      this.onChange();
    };
    w.onerror = () => { w.terminate(); this.cutsDone = null; this.onChange(); };
    w.postMessage({ kind: "cuts", file: this.file });
    this.onChange();
  }

  // ---------- Fingerprints (./conform.ts) ----------

  private async keepPrints(id: string, p: Prints) {
    this.prints.set(id, p);
    await idb((s) => s.put(p, id), true, "prints");
  }

  /**
   * A cut's file on this computer: linked now, its handle from before (asking
   * again inside a click), the copy Safari and Firefox keep, or the shared
   * copy this browser downloaded, which has every frame.
   */
  private async fileOf(v: Video, copy: VideoCopy | null): Promise<File | null> {
    if (this.linked === v.id && this.file) return this.file;
    const saved = await idb<{ id: string; handle: FileHandle }>((s) => s.get(this.key(v.id)));
    if (saved?.handle) {
      try {
        let p = await saved.handle.queryPermission?.({ mode: "read" }).catch(() => "prompt") ?? "granted";
        if (p !== "granted") p = await saved.handle.requestPermission?.({ mode: "read" }).catch(() => "denied") ?? "denied";
        if (p === "granted") return await saved.handle.getFile();
      } catch { /* moved or deleted: try the copies */ }
    }
    if (!keepsHandles()) { const kept = await readOriginal(this.project, v); if (kept) return kept; }
    if (copy) return readCopy(this.project, copy);
    return null;
  }

  /**
   * Every frame's fingerprint of cut `v`: kept from before, else read from its
   * file on this computer (a minute or two for a long film; `reading` says how
   * far). With `range` (seconds of the video) only those frames, not kept.
   * Null when this computer has no file for it.
   */
  async printsFor(v: Video, copy: VideoCopy | null, range?: [number, number]): Promise<Prints | null> {
    const have = this.prints.get(v.id) ?? await idb<Prints>((s) => s.get(v.id), false, "prints");
    if (have) { this.prints.set(v.id, have); return have; }
    if (this.appRead) {
      this.reading = 0;
      this.onChange();
      const got = await this.appRead.prints(v, range, (p) => { this.reading = p; this.onChange(); }).catch((e) => {
        console.warn("the app couldn't read the picture", e); // the page reads it then
        return undefined;
      }).finally(() => { this.reading = null; this.onChange(); });
      if (got) {
        if (!range) await this.keepPrints(v.id, got);
        return got;
      }
    }
    const file = await this.fileOf(v, copy);
    if (!file || typeof VideoDecoder === "undefined") return null;
    this.reading = 0;
    this.onChange();
    try {
      const got = await new Promise<Prints>((ok, err) => {
        const w = new Worker(new URL("./video-worker.ts", import.meta.url), { type: "module" });
        w.onmessage = (e: MessageEvent<FromWorker>) => {
          const m = e.data;
          if (m.kind === "progress") { this.reading = m.done; this.onChange(); return; }
          w.terminate();
          if (m.kind === "prints") ok(m.prints); else err(new Error(m.kind === "error" ? m.error : "unexpected answer"));
        };
        w.onerror = (e) => { w.terminate(); err(new Error(e.message || "reading stopped")); };
        w.postMessage(range ? { kind: "prints", file, from: range[0], to: range[1] } : { kind: "prints", file });
      });
      if (!range) await this.keepPrints(v.id, got);
      return got;
    } catch (e) {
      this.notify(`Couldn't read the frames of ${v.name}: ${e instanceof Error ? e.message : String(e)}.`);
      return null;
    } finally {
      this.reading = null;
      this.onChange();
    }
  }

  // ---------- Playing in time with the song ----------

  /** Each frame: `t` is the song time being heard, in seconds. */
  sync(playing: boolean, t: number) {
    this.playing = playing;
    const v = this.model.video();
    if (v && this.state === "linked" && this.code) {
      // A code picture runs on this clock exactly: the time of the frame showing, never a frame between two.
      const p = this.place(), want = videoTime(p, t);
      this.outside = want < 0 ? "before" : want >= v.dur ? "after" : null;
      const opacity = this.outside ? "0" : "";
      if (this.code.el.style.opacity !== opacity) this.code.el.style.opacity = opacity;
      const f = Math.floor(want * p.rate.fps + FRAME_SLACK);
      this.code.time(Math.max(0, Math.min(v.dur, f / p.rate.fps)), playing);
      this.drift = 0;
      return;
    }
    if (!v || this.state !== "linked" || !this.url) return;
    const p = this.place(), fd = 1 / p.rate.fps;
    const dur = Number.isFinite(this.el.duration) && this.el.duration > 0 ? this.el.duration : v.dur;
    const want = videoTime(p, t);
    this.outside = want < 0 ? "before" : want >= dur ? "after" : null;
    // Outside the picture every window is black, with a line saying so (./ui/Picture.tsx, the pop-out), not a held frame.
    const opacity = this.outside ? "0" : "";
    if (this.el.style.opacity !== opacity) this.el.style.opacity = opacity;
    this.watchPass(playing, t);
    if (!playing || this.outside) {
      if (!this.el.paused) this.el.pause();
      this.el.playbackRate = 1;
      this.drift = 0;
      // The middle of the frame, so rounding never shows the one before.
      const target = Math.max(0, Math.min(dur - fd / 2, (Math.floor(want * p.rate.fps + FRAME_SLACK) + 0.5) * fd));
      if (!this.el.seeking && Math.abs(this.el.currentTime - target) > fd / 2) this.el.currentTime = target;
      return;
    }
    if (this.el.paused) {
      this.el.currentTime = want;
      void this.el.play().catch(() => {});
      return;
    }
    if (this.el.seeking) return;
    const d = (this.el.currentTime - want) * p.rate.fps; // frames ahead
    this.drift = this.drift * 0.85 + d * 0.15;
    // A jump (a loop, a click on the ruler) seeks; small drift is pulled in by the speed, so the picture never stutters.
    // The speed changes only past a frame of drift, in two steps, and back at a quarter frame: every change of
    // playbackRate restarts the browser's frame clock, and changing it each animation frame made the picture judder.
    if (Math.abs(d) > 6) { this.el.currentTime = want; this.drift = 0; this.el.playbackRate = 1; return; }
    const a = Math.abs(this.drift), now = this.el.playbackRate;
    const rate = a > 3 ? 1 - Math.sign(this.drift) * 0.06 : a > 1 ? 1 - Math.sign(this.drift) * 0.02 : a < 0.25 ? 1 : now;
    if (rate !== now) this.el.playbackRate = rate;
  }

  /**
   * Pro Tools' Dropped Frames indicator: while playing, counts the frames the
   * browser dropped and how far the picture fell out of sync, and where it
   * started; after Stop, `lastPass` keeps that until the next play. The first
   * half second of a play (the picture starting) doesn't count.
   */
  private watchPass(playing: boolean, t: number) {
    const dropped = () => this.el.getVideoPlaybackQuality?.().droppedVideoFrames ?? 0;
    if (playing && !this.pass) {
      this.pass = { dropped0: dropped(), t0: t, started: performance.now(), dropped: 0, behind: 0, at: null };
      if (this.lastPass) { this.lastPass = null; this.onChange(); }
      return;
    }
    const p = this.pass;
    if (!p) return;
    if (playing) {
      if (performance.now() - p.started < 500 || this.outside) { p.dropped0 = dropped(); return; }
      const n = dropped() - p.dropped0, off = this.framesOff();
      if ((n > p.dropped || off > 1) && p.at === null) p.at = t;
      p.dropped = Math.max(p.dropped, n);
      if (off > 1) p.behind = Math.max(p.behind, off);
      return;
    }
    this.pass = null;
    if (p.at !== null && (p.dropped > 0 || p.behind > 1)) { this.lastPass = { dropped: p.dropped, behind: p.behind, at: p.at }; this.onChange(); }
  }
  /** "Last play: 4 frames dropped, from 01:00:12:04", or ""; short: "4 frames dropped at 01:00:12:04" (the header). */
  passText(short = false): string {
    const r = this.lastPass;
    if (!r) return "";
    if (short) return `${r.dropped ? `${r.dropped} frame${r.dropped === 1 ? "" : "s"} dropped` : `${r.behind} frames behind`} at ${this.tc(r.at)}`;
    const what = [r.dropped ? `${r.dropped} frame${r.dropped === 1 ? "" : "s"} dropped` : "", r.behind > 1 ? `out of sync by up to ${r.behind} frames` : ""].filter(Boolean).join(", ");
    return `Last play: ${what}, from ${this.tc(r.at)}`;
  }
  clearPass() { if (this.lastPass) { this.lastPass = null; this.onChange(); } }

  /** Whole frames out of sync while playing (0 when stopped). */
  framesOff(): number { return this.el.paused ? 0 : Math.round(Math.abs(this.drift)); }
  /** The same with its sign: positive when the picture is ahead of the sound. */
  framesDrift(): number { return this.el.paused ? 0 : Math.round(this.drift); }
  setOffset(frames: number) { this.offset = Math.round(frames); this.save(); this.onChange(); }

  // ---------- The filmstrip ----------

  private thumbs = new Map<number, ImageBitmap>();
  private thumbPixels = 0;
  /** Failed tries per frame (seeks or pictures that didn't come). */
  private thumbTries = new Map<number, number>();
  /** When a frame that failed four times may be asked again (performance.now() ms). */
  private thumbWait = new Map<number, number>();
  private wanted: number[] = [];
  private making = false;
  /** The size the timeline draws a tile at, in device pixels: pictures are made at it, so they are drawn 1:1. */
  private thumbW = 256;
  private thumbH = 144;
  /**
   * A picture of frame `f` for the filmstrip, if made; asks for it otherwise. With a size (device pixels),
   * a picture made at another size still shows while one at this size is made.
   */
  thumb(f: number, w?: number, h?: number): ImageBitmap | null {
    if (this.source === "code") return null; // a code picture has no filmstrip: its cut marks show on a plain strip
    if (w && h) { this.thumbW = Math.min(1920, Math.max(16, Math.round(w))); this.thumbH = Math.min(1080, Math.max(9, Math.round(h))); }
    const b = this.thumbs.get(f);
    if (b) { this.thumbs.delete(f); this.thumbs.set(f, b); } // the newest drawn go last
    const fits = b && (!w || (b.width === this.thumbW && b.height === this.thumbH));
    if (!fits && this.state === "linked" && (this.thumbTries.get(f) ?? 0) < 8 && !((this.thumbWait.get(f) ?? 0) > performance.now()) && !this.wanted.includes(f)) {
      // What the timeline drew last is made first; older asks are dropped when it moves on.
      if (this.wanted.push(f) > 120) this.wanted.shift();
      void this.makeThumbs();
    }
    return b ?? null;
  }
  onThumb: () => void = () => {};
  private async makeThumbs() {
    if (this.making) return;
    this.making = true;
    const v = this.thumbEl, rate = this.model.videoRate().fps;
    let missed = false;
    try {
      while (this.wanted.length && this.url) {
        const f = this.wanted.pop()!, w = this.thumbW, h = this.thumbH, url = this.url;
        const had = this.thumbs.get(f);
        if (had && had.width === w && had.height === h) continue;
        // Asked again while its last try ran: it waits for its second like the rest.
        if ((this.thumbTries.get(f) ?? 0) >= 8 || (this.thumbWait.get(f) ?? 0) > performance.now()) continue;
        const b = await this.grab(v, Math.max(0, (f + 0.5) / rate), 0.4 / rate, w, h);
        if (this.url !== url) { b?.close(); break; } // the video was let go or replaced meanwhile
        if (!b) {
          // Seeks after a while paused can be slow or come back without a picture (the browser let the
          // decoder go): try again a few times rather than leave the tile empty until the next scroll.
          const n = (this.thumbTries.get(f) ?? 0) + 1;
          this.thumbTries.set(f, n);
          if (n < 4) this.wanted.unshift(f); else { missed = true; this.thumbWait.set(f, performance.now() + 1000); }
          continue;
        }
        this.thumbTries.delete(f);
        this.thumbWait.delete(f);
        const old = this.thumbs.get(f);
        if (old) { this.thumbs.delete(f); this.thumbPixels -= old.width * old.height; old.close(); }
        this.thumbs.set(f, b);
        this.thumbPixels += w * h;
        while (this.thumbPixels > THUMB_PIXELS && this.thumbs.size > 1) {
          const [k, o] = this.thumbs.entries().next().value!;
          this.thumbs.delete(k); this.thumbPixels -= o.width * o.height; o.close();
        }
        this.onThumb();
      }
    } finally { this.making = false; }
    // Frames that failed four times in a row are asked again by a draw a second from now, up to 8 tries in all.
    if (missed) setTimeout(() => this.onThumb(), 1010);
    // A run that stopped for a replaced video leaves the new one's asks: start on them.
    if (this.wanted.length && this.url) void this.makeThumbs();
  }
  /** The frame at `t` seconds of `v` as a w x h picture, or null when the seek or its picture didn't come. */
  private async grab(v: HTMLVideoElement, t: number, near: number, w: number, h: number): Promise<ImageBitmap | null> {
    const until = async (done: () => boolean, ms: number) => {
      for (const end = performance.now() + ms; !done(); await new Promise((ok) => setTimeout(ok, 20))) if (performance.now() > end) return false;
      return true;
    };
    if (!(await until(() => v.readyState >= 1, 5000))) return null;
    if (Number.isFinite(v.duration)) t = Math.min(t, Math.max(0, v.duration - 0.001)); // the last tile's frame
    if (v.seeking || Math.abs(v.currentTime - t) > near) v.currentTime = t;
    // The picture can come a moment after "seeked": wait for both.
    if (!(await until(() => !v.seeking && v.readyState >= 2 && Math.abs(v.currentTime - t) <= near, 5000)) || !v.videoWidth) return null;
    return createImageBitmap(v, { resizeWidth: w, resizeHeight: h, resizeQuality: "high" }).catch(() => null);
  }

  // ---------- The window ----------

  setMode(m: PictureMode) {
    if (m === this.mode) return;
    if (this.mode === "popout" && this.popup && !this.popup.closed) { const w = this.popup; this.popup = null; w.close(); }
    this.mode = m;
    this.save();
    this.onChange();
  }
  setBox(b: WindowBox, notify = false) { this.box = b; this.save(); if (notify) this.onChange(); }

  setOverlay(o: Partial<Overlay>) {
    this.overlay = { ...this.overlay, ...o };
    this.save();
    this.styleOverlay();
    this.onChange();
  }

  /** Chrome and Edge's picture-in-picture window for any page (Document Picture-in-Picture), which stays on top of other apps. */
  static canKeepOnTop(): boolean { return "documentPictureInPicture" in window; }
  /** The displays Chrome knows about (Window Management), asking the first time; [] elsewhere or when not allowed. */
  static async screens(): Promise<{ label: string; left: number; top: number; width: number; height: number; current: boolean }[]> {
    const w = window as unknown as { getScreenDetails?: () => Promise<{ screens: { label: string; availLeft: number; availTop: number; availWidth: number; availHeight: number }[]; currentScreen: object }> };
    if (!w.getScreenDetails) return [];
    try {
      const d = await w.getScreenDetails();
      return d.screens.map((x, i) => ({ label: x.label || `Display ${i + 1}`, left: x.availLeft, top: x.availTop, width: x.availWidth, height: x.availHeight, current: x === d.currentScreen }));
    } catch { return []; }
  }

  /**
   * The picture in its own browser window, to drag to a second screen or a
   * TV, or put there (`screen`: filling that display's free area). The same
   * element moves there and back. Keep on Top (`top`) uses Chrome's
   * picture-in-picture window instead, which stays above other apps.
   * Call it inside a click: browsers open windows only then.
   */
  async popOut(o: { top?: boolean; screen?: { left: number; top: number; width: number; height: number } } = {}): Promise<boolean> {
    // A code picture's frame talks to this page only (its parent): it stays in this window, docked or floating.
    if (this.code) { this.notify("An animation plays in this window only: float or dock it, or choose Enter Full Screen."); return false; }
    if (this.popup && !this.popup.closed) { const old = this.popup; this.popup = null; old.close(); this.el.style.cssText = ""; }
    const v = this.model.video();
    const h = 540, wd = Math.round((h * (v?.w || 16)) / (v?.h || 9));
    let w: Window | null = null;
    if (o.top) {
      const pip = (window as unknown as { documentPictureInPicture?: { requestWindow(o: object): Promise<Window> } }).documentPictureInPicture;
      w = pip ? await pip.requestWindow({ width: Math.min(wd, 640), height: Math.round((Math.min(wd, 640) * h) / wd) }).catch(() => null) : null;
      if (!w) { this.notify("Keep on Top works in Chrome and Edge. Use Pop Out and put the window where you want it."); return false; }
    } else {
      const at = o.screen;
      w = window.open("", "togeda-picture", at ? `popup,left=${at.left},top=${at.top},width=${at.width},height=${at.height}` : `popup,width=${Math.max(480, wd)},height=${h + 20}`);
      if (!w) { this.notify("Couldn't open the picture window. Allow pop-ups for Togeda, then choose Pop Out again."); return false; }
      if (at) { try { w.moveTo(at.left, at.top); w.resizeTo(at.width, at.height); } catch { /* the browser placed it */ } }
    }
    this.popup = w;
    this.onTop = !!o.top;
    const d = w.document;
    d.title = `Picture · ${v?.name ?? ""}`;
    d.body.style.cssText = "margin:0;background:#000;height:100vh;overflow:hidden;font-family:system-ui,sans-serif";
    d.body.replaceChildren(this.el);
    this.el.style.cssText = "width:100%;height:100%;object-fit:contain;display:block";
    const box = d.createElement("div");
    box.id = "picture-overlay";
    const tc = d.createElement("div");
    tc.id = "picture-tc";
    const bars = d.createElement("div");
    bars.id = "picture-bars";
    box.append(tc, bars);
    const outside = d.createElement("div");
    outside.id = "picture-outside";
    outside.style.cssText = "position:fixed;left:0;right:0;top:50%;transform:translateY(-50%);text-align:center;color:#fff;font:500 18px/1.4 system-ui,sans-serif";
    // Full screen needs a click in that window: a double-click, or F.
    const full = () => { if (d.fullscreenElement) void d.exitFullscreen().catch(() => {}); else void d.documentElement.requestFullscreen?.().catch(() => {}); };
    d.addEventListener("dblclick", full);
    d.addEventListener("keydown", (e) => { if (e.key === "f" || e.key === "F") full(); });
    d.body.append(box, outside);
    this.styleOverlay();
    this.mode = "popout";
    this.onChange();
    const watch = setInterval(() => {
      if (!w.closed && this.popup === w) return;
      clearInterval(watch);
      if (this.popup === w) { this.popup = null; this.onTop = false; this.el.style.cssText = ""; this.mode = "float"; this.onChange(); }
    }, 500);
    return true;
  }
  /** The pop-out window's overlay drawn as this person set it. */
  private styleOverlay() {
    const w = this.popup;
    if (!w || w.closed) return;
    const o = this.overlay, box = w.document.getElementById("picture-overlay"), bars = w.document.getElementById("picture-bars");
    if (!box || !bars) return;
    box.style.cssText = `position:fixed;left:50%;${o.top ? "top" : "bottom"}:2vh;transform:translateX(-50%);display:${o.on ? "flex" : "none"};flex-direction:column;align-items:center;`
      + `background:rgba(0,0,0,${o.box / 100});color:#fff;font:500 ${OVERLAY_SIZE[o.size] * 0.85}vh/1.25 ui-monospace,Menlo,monospace;padding:0 0.5em;${o.box ? "" : "text-shadow:0 0 3px #000,0 0 1px #000;"}`;
    bars.style.cssText = `display:${o.bars ? "block" : "none"};font-size:0.6em;opacity:0.85`;
  }
  /** Full Screen: the floating or docked picture fills this screen; Esc goes back. Inside a click. */
  fullScreen(host: HTMLElement | null) {
    if (!host) return;
    if (document.fullscreenElement) { void document.exitFullscreen().catch(() => {}); return; }
    void host.requestFullscreen?.().catch(() => this.notify("This browser didn't allow full screen here. Pop Out the picture and double-click it."));
  }
  /** The pop-out window's song position line, written each frame. */
  popupBars(): HTMLElement | null { return this.popup && !this.popup.closed ? this.popup.document.getElementById("picture-bars") : null; }
  /** The pop-out window's timecode line, written each frame. */
  popupTc(): HTMLElement | null { return this.popup && !this.popup.closed ? this.popup.document.getElementById("picture-tc") : null; }
  /** The pop-out window's line before or after the picture. */
  popupOutside(): HTMLElement | null { return this.popup && !this.popup.closed ? this.popup.document.getElementById("picture-outside") : null; }
  /** "After the picture · it ends at 01:00:24:12" while the playhead is outside the video, else "". */
  outsideText(): string {
    const v = this.model.video();
    if (!v || this.state !== "linked" || !this.outside) return "";
    const r = this.model.videoRate();
    return this.outside === "before" ? `Before the picture · it starts at ${framesToTc(v.tc, r)}`
      : `After the picture · it ends at ${framesToTc(v.tc + Math.round(v.dur * r.fps), r)}`;
  }

  /** "Ep3_v12.mp4 · 23.976 fps · 1920×1080" */
  summary(v: Video): string {
    const c = this.source === "copy" ? this.model.videoCopy() : null;
    return c ? `${c.h}p copy · ${rateLabel(this.model.videoRate())} · ${v.name}` : `${v.name} · ${rateLabel(this.model.videoRate())} · ${v.w}×${v.h}`;
  }
}
