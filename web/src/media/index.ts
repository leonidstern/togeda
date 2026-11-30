// Audio pipeline for the shell (collab-data.md section 9, engine-media.md
// sections 10 and 11). One MediaPipeline per open project:
//
//   importFiles(files)   drag-in: hash, keep the original in OPFS, decode at
//                        the device rate, build peaks, then claim and upload
//                        in the background (CD-77). Resolves before upload.
//   open(items)          cold open (CD-84): peaks for visible clips, then Opus
//                        proxies, then originals, nearest the playhead first,
//                        6 requests at a time. Call again to reprioritise.
//   peaks(hash)          ENG-59 levels, local or fetched.
//   pcm(hash, start, n)  decoded frames at the device rate, per channel:
//                        the original if decoded, else the proxy.
//   state(hash)          CD-86 state for the clip badge.
//   onBlobFrame(json)    feed the relay's BLOB frames (proto.rs) here.
//
// Events (EventTarget, CustomEvent detail): "state" {hash, ...BlobStatus},
// "peaks" {hash}, "pcm" {hash, quality} when better audio becomes available.

import type { Calibration, Meta, PcmResult, Reply, RequestBody } from "./protocol";
import type * as z from "zod/mini";
import { blobCheckReply, blobFrame, blobStatusReply, blobTokensReply, checked } from "../replies";
import { idb, uploadBlob } from "./upload";
import { getKept, putKept } from "../kept";

/** A pending upload: the file's name and size, and `voice` for a comment's voice note. */
type PendingUpload = { project: string; size: number; name?: string; kind?: "voice" };

/**
 * Queues a file of this computer to go up into `project` when it's online
 * (Put Online's clean copy, ../arrange/shareCopy.ts, names what its new song
 * uses). Pages listening for `togeda:online` then send it.
 */
export async function queueUploadFor(project: string, hash: string, size: number, name?: string, kind?: "voice"): Promise<void> {
  await idb("pending", "readwrite", (s) => s.put({ project, size, ...(name ? { name } : {}), ...(kind ? { kind } : {}) } satisfies PendingUpload, `${project}/${hash}`));
}

export type { Calibration, Meta, PcmResult } from "./protocol";

export type BlobState = "local" | "uploading" | "verifying" | "ready" | "waiting" | "failed" | "invalid";

export interface BlobStatus {
  state: BlobState;
  /** 0-1 while uploading. */
  progress?: number;
  /** "Upload failed" detail, or why the file is invalid. */
  error?: string;
  /** Who has the missing audio, for "Waiting for audio from {name}" (PUX-52). */
  holderName?: string;
}

export interface MediaOptions {
  /** REST api base, e.g. https://api.example (no trailing slash). */
  api: string;
  /** Media edge base (CD-83). */
  media: string;
  project: string;
  /** Device rate: AudioContext.sampleRate. */
  rate: number;
  /** Auth headers for the api: Authorization or, in dev, X-Dev-User. */
  auth(): Promise<Record<string, string>>;
  /**
   * The song is only on this computer (../localProjects.ts): its audio stays
   * here, kept as pending uploads, until Share puts the song online.
   */
  localOnly?: () => boolean;
  /**
   * Quick copies (cloud upload pick 5): on a Mac the app makes an opus-v1 of
   * each original (null when it can't), which goes up before any original so
   * collaborators can play the song sooner. `order` puts files in the order
   * the song plays them.
   */
  quick?: { make(hash: string): Promise<Uint8Array | null>; order?(hashes: string[]): string[] };
  /**
   * The Mac app sends the originals from the project's folder (cloud upload
   * pick 6): the page claims each file and hands the claim over (false: the
   * app can't, the page sends it); `on` hears how each goes.
   */
  app?: { send(job: AppJob): Promise<boolean>; on(fn: (items: AppJobState[]) => void): void };
  /**
   * The Togeda window asks before downloading a shared project's originals
   * when more than `bytes` of them aren't here (cloud upload pick 9): they
   * wait (the quick copies and proxies still come) until releaseOriginals();
   * `ok` is true once the person said yes for this project.
   */
  askAbove?: { bytes: number; ok(): boolean };
  /**
   * A file this page can't decode (M4A, AAC, ALAC, CAF…) converted by the Mac app with Apple's decoders (rec 9):
   * a FLAC of it to import instead, or null when the app can't.
   */
  convert?(file: File): Promise<File | null>;
  /**
   * The Togeda window (Leo 2026-11-30, no WebAssembly in the window): the app keeps, decodes and reads the audio
   * (./app.ts, bridge core/MediaStore.h) instead of the media worker and its media.wasm.
   */
  backend?: { call<T>(req: RequestBody, project: string): Promise<T> };
  /**
   * No media worker and no media.wasm (Leo 2026-11-30, "1,2" on the Wasm picks): the listen view and anything else in
   * a browser that only streams and downloads. Tokens, streamUrl, fetchBlob and blob status work; every call that
   * decodes, reads a local file, makes peaks or imports rejects with "This needs the Togeda app".
   */
  noWorker?: boolean;
}

/** A claimed original the Mac app sends (bridge core/Uploads.h). */
export interface AppJob { project: string; hash: string; upload: string; token: string; size: number; multipart: boolean; partSize: number; edge: string; api: string }
export interface AppJobState { project: string; hash: string; state: "waiting" | "sending" | "done" | "failed"; sent: number; size: number; error: string }

export interface Peaks {
  rate: number;
  channels: number;
  frames: number;
  /** Coarsest last. data holds [min, max] int8 pairs, channels interleaved per peak. */
  levels: { framesPerPeak: number; count: number; data: Int8Array }[];
}

export function parsePeaks(b: Uint8Array): Peaks | null {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  if (b.length < 24 || String.fromCharCode(...b.subarray(0, 4)) !== "PKS1") return null;
  const channels = v.getUint32(8, true);
  const n = v.getUint32(20, true);
  const levels: Peaks["levels"] = [];
  let at = 24 + n * 8;
  for (let l = 0; l < n; l++) {
    const framesPerPeak = v.getUint32(24 + l * 8, true);
    const count = v.getUint32(28 + l * 8, true);
    const len = count * channels * 2;
    levels.push({ framesPerPeak, count, data: new Int8Array(b.buffer, b.byteOffset + at, len) });
    at += len;
  }
  return {
    rate: v.getUint32(4, true),
    channels,
    frames: v.getUint32(12, true) + v.getUint32(16, true) * 2 ** 32,
    levels,
  };
}

/** One clip's priority for open(): distance from the playhead in seconds. */
export interface OpenItem {
  hash: string;
  distance: number;
  visible: boolean;
}

type Task = { phase: 0 | 1 | 2; hash: string; distance: number; tries?: number };

const PARALLEL = 6;
const POLL_MS = 2000;

export class MediaPipeline extends EventTarget {
  private worker: Worker | null = null;
  private ready: Promise<void>;
  private nextId = 1;
  private calls = new Map<number, { ok(v: unknown): void; err(e: Error): void; progress?(p: { phase: string; done: number }): void }>();
  private status = new Map<string, BlobStatus>();
  private memory = new Map<string, Blob>(); // originals when OPFS is missing
  private tokens = new Map<string, { token: string; expires: number }>();
  private queue: Task[] = [];
  private running = 0;
  private loaded = new Set<string>(); // `${phase}:${hash}` started or done
  private deferred: Task[] = []; // failed because the blob was not ready yet
  private poller = 0;
  /** Originals waiting for the person's yes (askAbove); null when they go. */
  private held: Task[] | null = null;
  private heldSize: { bytes: number; files: number } | null = null;
  private released = false;
  private sizes = new Map<string, number>();
  /** Bumped when the held originals change (open adds some): a weigh() that started before it starts over. */
  private heldRev = 0;
  /** Per blob, how often it turned ready: a download that began before the last turn may have been refused just before it. */
  private readyEpoch = new Map<string, number>();
  private closed = false;
  private life = new AbortController();

  constructor(private opts: MediaOptions) {
    super();
    // The window's backend (the app) and the listen view (noWorker) have no media worker.
    if (opts.backend || opts.noWorker) this.ready = Promise.resolve();
    else this.ready = this.startWorker();
    addEventListener("online", () => void this.resumePending(), { signal: this.life.signal });
    addEventListener("togeda:online", (e) => { if ((e as CustomEvent).detail === this.opts.project) void this.resumePending(); }, { signal: this.life.signal });
    if (!opts.noWorker) void this.ready.then(() => this.resumePending());
    opts.app?.on((items) => this.fromApp(items));
  }

  private startWorker(): Promise<void> {
    const worker = this.worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
    const ready = new Promise<void>((ok, err) => {
      this.calls.set(0, { ok: () => ok(), err });
      worker.onerror = (e) => err(new Error(e.message || "media worker failed to start"));
    });
    worker.onmessage = (ev: MessageEvent<Reply>) => {
      const r = ev.data;
      const c = this.calls.get(r.id);
      if (!c) return;
      if ("progress" in r) return c.progress?.(r.progress);
      this.calls.delete(r.id);
      if ("error" in r) c.err(new Error(r.error));
      else c.ok(r.result);
    };
    return ready;
  }

  // The app's uploads of this project: their progress is this page's (and done ones are no longer pending).
  private fromApp(items: AppJobState[]) {
    for (const j of items) {
      if (j.project !== this.opts.project) continue;
      const st = this.status.get(j.hash)?.state;
      if (j.state === "done") {
        if (st === "uploading" || st === "local") { this.set(j.hash, { state: "verifying" }); void this.donePending(j.hash); }
      } else if (j.state === "failed") {
        if (st === "uploading") this.set(j.hash, { state: "failed", error: j.error });
      } else if (st !== "ready" && st !== "verifying") {
        this.set(j.hash, { state: "uploading", progress: j.size ? j.sent / j.size : 0 });
      }
    }
  }

  private async call<T>(req: RequestBody, transfer: Transferable[] = [], progress?: (p: { phase: string; done: number }) => void): Promise<T> {
    await this.ready;
    if (this.opts.backend) return this.opts.backend.call<T>(req, this.opts.project);
    const worker = this.worker;
    if (!worker) throw new Error("This needs the Togeda app: a browser only listens.");
    const id = this.nextId++;
    return new Promise<T>((ok, err) => {
      this.calls.set(id, { ok: ok as (v: unknown) => void, err, progress });
      worker.postMessage({ ...req, id }, transfer);
    });
  }

  private async api<S extends z.ZodMiniType>(path: string, body: unknown, schema?: S): Promise<z.output<S>> {
    const res = await fetch(`${this.opts.api}${path}`, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...(await this.opts.auth()) },
      body: JSON.stringify(body),
    });
    if (!res.ok) throw new Error(`${path}: ${res.status}`);
    return schema ? checked(schema, await res.json(), path) : undefined as z.output<S>;
  }

  private set(hash: string, s: BlobStatus): void {
    this.status.set(hash, s);
    this.dispatchEvent(new CustomEvent("state", { detail: { hash, ...s } }));
    if (s.state === "verifying" || s.state === "waiting") this.poll();
  }

  state(hash: string): BlobStatus | undefined {
    return this.status.get(hash);
  }

  // ---------- Import and upload ----------

  /** Imports dropped files. Each result is the file's meta or an error. */
  async importFiles(
    files: File[],
    onProgress?: (file: File, phase: string, done: number) => void,
  ): Promise<({ file: File; meta: Meta } | { file: File; error: string })[]> {
    const out = [];
    for (const file of files) {
      if (file.size > 2_000_000_000) {
        out.push({ file, error: "larger than 2 GB" });
        continue;
      }
      try {
        const r = await this.call<{ meta: Meta; persistent: boolean }>(
          { op: "import", blob: file, name: file.name, rate: this.opts.rate },
          [],
          (p) => onProgress?.(file, p.phase, p.done),
        );
        if (!r.persistent) this.memory.set(r.meta.hash, file);
        out.push({ file, meta: r.meta });
        this.dispatchEvent(new CustomEvent("peaks", { detail: { hash: r.meta.hash } }));
        await this.queueUpload(r.meta.hash, r.meta.name, r.meta.size);
      } catch (e) {
        const error = e instanceof Error ? e.message : String(e);
        // A format only Apple's decoders read: the app's FLAC of it comes in instead, named like the file.
        const flac = /unsupported format/i.test(error) && this.opts.convert ? await this.opts.convert(file).catch(() => null) : null;
        if (flac) {
          const [r] = await this.importFiles([flac], onProgress && ((_f, phase, done) => onProgress(file, phase, done)));
          out.push("meta" in r ? { file, meta: r.meta } : { file, error });
        } else out.push({ file, error });
      }
    }
    return out;
  }

  /**
   * A file the Togeda app made in the project's folder (Commit Track, Consolidate, Render with Plug-in: Leo
   * 2026-11-30, rec 1), kept here too: the app named its hash, so it isn't hashed again. Uploads like an import.
   */
  async importKnown(file: File, hash: string): Promise<Meta> {
    const r = await this.call<{ meta: Meta; persistent: boolean }>({ op: "import", blob: file, name: file.name, rate: this.opts.rate, hash });
    if (!r.persistent) this.memory.set(r.meta.hash, file);
    this.dispatchEvent(new CustomEvent("peaks", { detail: { hash: r.meta.hash } }));
    await this.queueUpload(r.meta.hash, r.meta.name, r.meta.size);
    return r.meta;
  }

  /** A file's waveform from elsewhere (the app's, rec 1), kept as its own would be: peaks() reads it. */
  async keepPeaks(hash: string, bytes: Uint8Array): Promise<boolean> {
    if (!parsePeaks(bytes)) return false;
    await this.call({ op: "storePeaks", hash, bytes });
    return true;
  }

  /** Imports a recorded take (mono or stereo float, interleaved) as 24-bit FLAC (ENG-80). */
  async importTake(pcm: Float32Array, channels: number, name: string): Promise<Meta> {
    return this.importRendered(await this.call<{ meta: Meta; persistent: boolean }>(
      { op: "take", pcm, rate: this.opts.rate, channels, name },
      [pcm.buffer],
    ));
  }

  /**
   * A warped clip (DAWproject import): renders `map`, flat pairs of (output
   * frame, source frame) at the device rate, from the source file with the
   * pitch kept, then stores and uploads the result like a take.
   */
  async importWarped(blob: Blob, map: number[], name: string, onProgress?: (done: number) => void): Promise<Meta> {
    return this.importRendered(await this.call<{ meta: Meta; persistent: boolean }>(
      { op: "warp", blob, rate: this.opts.rate, map, name }, [], (p) => onProgress?.(p.done),
    ));
  }

  private async importRendered(r: { meta: Meta; persistent: boolean }): Promise<Meta> {
    if (!r.persistent) {
      const flac = await this.call<Blob | null>({ op: "original", hash: r.meta.hash });
      if (flac) this.memory.set(r.meta.hash, flac);
    }
    this.dispatchEvent(new CustomEvent("peaks", { detail: { hash: r.meta.hash } }));
    await this.queueUpload(r.meta.hash, r.meta.name, r.meta.size);
    return r.meta;
  }

  // Pending uploads survive reloads; they are retried at start and when
  // the browser comes back online (CD-77). Kept per project and file: the
  // same file in two songs is claimed by each (older entries are keyed by
  // the hash alone).
  private pendingKey(hash: string): string { return `${this.opts.project}/${hash}`; }

  private async donePending(hash: string): Promise<void> {
    await idb("pending", "readwrite", (s) => s.delete(this.pendingKey(hash)));
    const old = await idb<{ project: string } | undefined>("pending", "readonly", (s) => s.get(hash));
    if (old?.project === this.opts.project) await idb("pending", "readwrite", (s) => s.delete(hash));
  }

  private async queueUpload(hash: string, name: string, size: number, kind?: "voice"): Promise<void> {
    await queueUploadFor(this.opts.project, hash, size, name, kind);
    this.set(hash, { state: "local" });
    void this.upload(hash, size, name, kind);
  }

  private uploading = new Set<string>();

  // The name goes into the uploader's library (My Library in the browser panel).
  private async upload(hash: string, size: number, name?: string, kind?: "voice"): Promise<void> {
    if (this.uploading.has(hash) || !navigator.onLine || this.opts.localOnly?.()) return;
    this.uploading.add(hash);
    try {
      const local = () => this.memory.get(hash) ?? (kind ? getKept<Blob>(`voice:${hash}`) : this.call<Blob | null>({ op: "original", hash }));
      // Queued without its size (a clean copy's file this browser has no notes on): the file says.
      if (!size) size = (await local())?.size ?? 0;
      this.checking++;
      const check = await this.api("/v1/blobs/check", { project: this.opts.project, files: [{ hash, size, ...(kind ? { kind } : { name }) }] }, blobCheckReply)
        .finally(() => this.checking--);
      const a = check.files[hash];
      if (a.action === "refused") {
        this.set(hash, { state: a.reason === "invalid" ? "invalid" : "failed", error: a.reason });
        await this.donePending(hash);
        return;
      }
      if (a.action === "upload") {
        if (!kind && this.opts.quick) await this.quickFirst(hash);
        // On a Mac the app sends it from the project's folder, also with the window closed.
        const app = !kind && this.opts.app && await this.opts.app.send({
          project: this.opts.project, hash, upload: a.upload, token: a.token, size: a.size, multipart: a.multipart,
          partSize: a.partSize, edge: this.opts.media, api: this.opts.api,
        }).catch(() => false);
        if (app) {
          if (this.status.get(hash)?.state !== "verifying") this.set(hash, { state: "uploading", progress: 0 });
          return; // pending until the app says it's done (fromApp)
        }
        const blob = await local();
        if (!blob) throw new Error("the original is no longer in this browser");
        this.set(hash, { state: "uploading", progress: 0 });
        await uploadBlob(this.opts.media, blob, a, (p) => this.set(hash, { state: "uploading", progress: p }));
        await this.api(`/v1/blobs/${hash}/complete`, { upload: a.upload });
        this.set(hash, { state: "verifying" });
      } else {
        this.set(hash, { state: "ready" });
      }
      await this.donePending(hash);
    } catch (e) {
      this.set(hash, { state: "failed", error: e instanceof Error ? e.message : String(e) });
    } finally {
      this.uploading.delete(hash);
    }
  }

  private checking = 0; // originals being claimed: their quick copies go first too
  private quickWanted: string[] = [];
  private quickRunning = 0;
  private quickAsked = new Set<string>();

  /**
   * Sends `hash`'s quick copy (made by the app), then waits until no
   * original is being claimed and no quick copy is waiting or going up, so
   * every original goes after them. A quick copy that can't be made or sent
   * is skipped: the original still goes.
   */
  private async quickFirst(hash: string): Promise<void> {
    if (!this.quickAsked.has(hash)) {
      this.quickAsked.add(hash);
      this.quickWanted.push(hash);
      this.quickPump();
    }
    while (this.checking || this.quickWanted.length || this.quickRunning) await new Promise((ok) => setTimeout(ok, 200));
  }

  // Two at a time (the app encodes each on its own thread), in the order the song plays them.
  private quickPump() {
    while (this.quickRunning < 2 && this.quickWanted.length) {
      const first = this.opts.quick?.order?.([...this.quickWanted])[0];
      const next = first && this.quickWanted.includes(first) ? first : this.quickWanted[0];
      this.quickWanted.splice(this.quickWanted.indexOf(next), 1);
      this.quickRunning++;
      void this.sendQuick(next).catch((e) => console.warn("quick copy", next.slice(0, 12), e)).finally(() => {
        this.quickRunning--;
        this.quickPump();
      });
    }
  }

  private async sendQuick(of: string): Promise<void> {
    const bytes = await this.opts.quick?.make(of);
    if (!bytes?.length) return;
    const blob = new Blob([bytes as BlobPart]);
    const hash = await this.call<string>({ op: "hash", blob });
    const check = await this.api("/v1/blobs/check", { project: this.opts.project, files: [{ hash, size: blob.size, kind: "proxy", of }] }, blobCheckReply);
    const a = check.files[hash];
    if (a?.action !== "upload") return; // already up, or refused (an older server, not this song's file)
    await uploadBlob(this.opts.media, blob, a, () => {});
    await this.api(`/v1/blobs/${hash}/complete`, { upload: a.upload });
  }

  private offered = new Set<string>();
  /**
   * Files that clips made in this browser play and the project doesn't have
   * (cloud upload pick 4: a clip brought back or brought in after the song
   * was shared): uploaded from here when this browser has the original.
   * Cheap to call often: each file is asked about once.
   */
  async offerLocal(hashes: string[]): Promise<void> {
    if (this.opts.localOnly?.() || !navigator.onLine) return;
    const fresh = [...new Set(hashes)].filter((h) => !this.offered.has(h) && !this.uploading.has(h));
    if (!fresh.length) return;
    for (const h of fresh) this.offered.add(h);
    const r = await this.api("/v1/blobs/status", { project: this.opts.project, hashes: fresh }, blobStatusReply).catch(() => null);
    if (!r) { for (const h of fresh) this.offered.delete(h); return; }
    for (const h of fresh) {
      const st = r.blobs[h]?.state;
      if (st === "ready" || st === "invalid" || st === "uploading") continue;
      const meta = await this.meta(h).catch(() => null);
      if (meta && (this.memory.has(h) || (await this.call<Blob | null>({ op: "original", hash: h }).catch(() => null)))) {
        await this.queueUpload(h, meta.name, meta.size);
      }
    }
  }

  /** Retries every pending upload of this project. */
  async resumePending(): Promise<void> {
    const keys = await idb<IDBValidKey[]>("pending", "readonly", (s) => s.getAllKeys());
    for (const k of keys) {
      const p = await idb<PendingUpload | undefined>("pending", "readonly", (s) => s.get(k));
      const key = String(k), hash = key.slice(key.indexOf("/") + 1);
      if (p?.project === this.opts.project) void this.upload(hash, p.size, p.name, p.kind);
    }
  }

  /**
   * Brings a verified file from another of the user's projects into this one
   * (My Library): the check answers `have`, so nothing uploads, and this
   * project may then download it (CD-80). False if the server refused.
   */
  async adopt(hash: string, size: number): Promise<boolean> {
    const r = await this.api("/v1/blobs/check", { project: this.opts.project, files: [{ hash, size }] }, blobCheckReply);
    if (r.files[hash]?.action !== "have") return false;
    this.tokens.delete(hash);
    this.set(hash, { state: "ready" });
    // Its clip can be in before the yes, and its downloads refused meanwhile: they go again now.
    this.requeue(hash);
    return true;
  }

  /**
   * A picture copy (video design B) or a comment's voice note: claims the
   * bytes as that kind, uploads them and waits until media-jobs has checked
   * them, so collaborators can fetch the file as soon as the project names
   * it. Throws with the reason.
   */
  async uploadFile(blob: Blob, hash: string, kind: "video" | "voice", onProgress: (done: number) => void): Promise<void> {
    // A voice note in a song that's only here (cloud upload pick 1): kept on
    // this computer, and up with the song when it's shared.
    if (kind === "voice" && this.opts.localOnly?.()) {
      await putKept(`voice:${hash}`, blob);
      await this.queueUpload(hash, "", blob.size, "voice");
      onProgress(1);
      return;
    }
    const check = await this.api("/v1/blobs/check", { project: this.opts.project, files: [{ hash, size: blob.size, kind }] }, blobCheckReply);
    const a = check.files[hash];
    if (!a || a.action === "refused") throw new Error(a?.reason ?? "refused");
    if (a.action === "upload") {
      this.set(hash, { state: "uploading", progress: 0 });
      await uploadBlob(this.opts.media, blob, a, (p) => { onProgress(p); this.set(hash, { state: "uploading", progress: p }); });
      await this.api(`/v1/blobs/${hash}/complete`, { upload: a.upload });
      this.set(hash, { state: "verifying" });
      const t0 = Date.now();
      for (;;) {
        const st = this.status.get(hash)?.state;
        if (st === "ready") break;
        if (st === "failed" || st === "invalid") throw new Error(this.status.get(hash)?.error ?? st);
        if (Date.now() - t0 > 15 * 60e3) throw new Error("the server took too long to check it");
        await new Promise((ok) => setTimeout(ok, POLL_MS));
        await this.ask([hash]).catch(() => {});
      }
    } else {
      this.set(hash, { state: "ready" });
    }
    onProgress(1);
  }

  /** A verified file from the media store, with progress (0..1). Null if it can't be had (yet). */
  async fetchBlob(hash: string, onProgress: (done: number) => void, type = ""): Promise<Blob | null> {
    const kept = await getKept<Blob>(`voice:${hash}`);
    if (kept) { onProgress(1); return kept; }
    const res = await this.download(hash, "").catch(() => null);
    if (!res?.body) return null;
    const total = Number(res.headers.get("Content-Length") ?? 0);
    const parts: Uint8Array[] = [];
    let got = 0;
    const reader = res.body.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      parts.push(value);
      got += value.byteLength;
      if (total) onProgress(Math.min(1, got / total));
    }
    return this.checked(hash, new Blob(parts as BlobPart[], { type }));
  }

  /**
   * The blob if its bytes are the file `hash` names, else null: what comes
   * from the server is checked before anyone sees, plays or saves it
   * (security review 2026-11-09).
   */
  private async checked(hash: string, blob: Blob): Promise<Blob | null> {
    if (!this.worker) { // no worker: the browser's own SHA-256 (the same hex as the worker's)
      const d = new Uint8Array(await crypto.subtle.digest("SHA-256", await blob.arrayBuffer()));
      return [...d].map((b) => b.toString(16).padStart(2, "0")).join("") === hash ? blob : null;
    }
    return (await this.call<string>({ op: "hash", blob }).catch(() => null)) === hash ? blob : null;
  }

  /** The file as it came in (Save to Computer): this browser's copy, else the server's. */
  async original(hash: string): Promise<Blob | null> {
    const local = this.memory.get(hash) ?? (await this.call<Blob | null>({ op: "original", hash }).catch(() => null));
    if (local) return local;
    const res = await this.download(hash, "").catch(() => null);
    return res ? this.checked(hash, await res.blob()) : null;
  }

  /**
   * Stop Sharing (cloud upload pick 7): the file's original kept in this
   * browser, downloaded and checked first when it isn't here. False when it
   * can't be had (never uploaded, refused, no network).
   */
  async keepOriginal(hash: string, name: string): Promise<boolean> {
    if (this.memory.has(hash) || (await this.call<Blob | null>({ op: "original", hash }).catch(() => null))) return true;
    const res = await this.download(hash, "").catch(() => null);
    const blob = res ? await this.checked(hash, await res.blob()).catch(() => null) : null;
    if (!blob) return false;
    const meta = await this.call<Meta | null>({ op: "meta", hash }).catch(() => null);
    await this.call({ op: "import", blob, name: meta?.name || name || hash.slice(0, 8), rate: this.opts.rate, hash, check: true });
    this.dispatchEvent(new CustomEvent("pcm", { detail: { hash, quality: "original" } }));
    return true;
  }

  /** A BLOB frame from the relay: media-jobs finished with a hash. */
  onBlobFrame(json: string): void {
    let raw: unknown;
    try { raw = JSON.parse(json); } catch { return; }
    const r = blobFrame.safeParse(raw);
    if (!r.success) return;
    const n = r.data;
    if (n.state === "ready") {
      // Possession is per project (CD-80): ask the api what this project may read.
      void this.refresh([n.hash]);
    } else {
      this.set(n.hash, { state: n.state, error: n.error ?? undefined });
    }
  }

  /** Asks the api for the state of hashes (CD-86) and updates them. */
  async refresh(hashes: string[]): Promise<void> {
    if (!hashes.length || this.opts.localOnly?.()) return;
    await this.ask(hashes);
  }

  /** refresh, also for a song that's only here: a review's mix goes up from one (cloud upload pick 2). */
  private async ask(hashes: string[]): Promise<void> {
    const r = await this.api("/v1/blobs/status", { project: this.opts.project, hashes }, blobStatusReply);
    let learned = false;
    for (const [hash, b] of Object.entries(r.blobs)) {
      if (typeof b.size === "number") { learned ||= !this.sizes.has(hash); this.sizes.set(hash, b.size); }
      // A quick copy came first (cloud upload pick 5): play it while the file is on its way.
      if (b.quick && b.state !== "ready" && this.quick.get(hash) !== b.quick) {
        this.quick.set(hash, b.quick);
        const waiting = this.deferred.filter((d) => d.hash === hash && d.phase === 1);
        this.deferred = this.deferred.filter((d) => !waiting.includes(d));
        this.queue.push(...waiting);
        this.queue.sort((a, b) => a.phase - b.phase || a.distance - b.distance);
        this.kick();
      }
      const mine = this.status.get(hash)?.state;
      const state: BlobState =
        b.state === "ready" ? "ready"
        : b.state === "invalid" ? "invalid"
        : b.state === "failed" ? "failed"
        : mine === "verifying" || mine === "uploading" || mine === "local" ? mine
        : "waiting";
      const prev = this.status.get(hash);
      if (prev?.state !== state) {
        this.set(hash, { state, error: b.error ?? undefined, holderName: b.holderName ?? undefined });
        if (state === "ready") this.requeue(hash);
      }
    }
    // Sizes that weren't known when the originals were weighed: weigh them again.
    if (learned && this.held) void this.weigh();
  }

  /** The downloads that waited for a blob this project may now read go back in the queue. */
  private requeue(hash: string): void {
    this.readyEpoch.set(hash, (this.readyEpoch.get(hash) ?? 0) + 1);
    this.queue.push(...this.deferred.filter((d) => d.hash === hash));
    this.deferred = this.deferred.filter((d) => d.hash !== hash);
    this.queue.sort((a, b) => a.phase - b.phase || a.distance - b.distance);
    this.kick();
  }

  /**
   * Another project opens in this page: no more downloads, polls or events.
   * The worker stops once the calls it has (an import being written, an
   * upload) are done; an unfinished upload goes on when the project opens again.
   */
  close(): void {
    this.closed = true;
    this.life.abort();
    clearInterval(this.poller);
    this.poller = 0;
    clearTimeout(this.proxyTimer);
    this.queue = [];
    this.deferred = [];
    const t0 = Date.now();
    const end = () => { if (!this.calls.size || Date.now() - t0 > 120_000) this.worker?.terminate(); else setTimeout(end, 500); };
    end();
  }

  // Polls while something is verifying or waiting, in case a BLOB frame
  // was missed (no relay connection, reconnect gap).
  private poll(): void {
    if (this.poller) return;
    this.poller = window.setInterval(() => {
      const open = [...this.status].filter(([, s]) => s.state === "verifying" || s.state === "waiting");
      if (!open.length) {
        clearInterval(this.poller);
        this.poller = 0;
        return;
      }
      void this.refresh(open.map(([h]) => h)).catch(() => {});
    }, POLL_MS);
  }

  // ---------- Download and cold open ----------

  /** Download tokens handed over by someone else (a reviewer's link: ../review/data.ts), so no /v1/blobs/tokens call is needed. */
  useTokens(tokens: Record<string, string>, expires: number) {
    for (const [h, token] of Object.entries(tokens)) this.tokens.set(h, { token, expires });
  }

  /** An address the browser's own <audio> can stream `hash` from (the listen view's mix); null without access. */
  async streamUrl(hash: string): Promise<string | null> {
    const token = await this.token(hash);
    return token ? `${this.opts.media}/${hash}?t=${encodeURIComponent(token)}` : null;
  }

  private async token(hash: string): Promise<string | null> {
    const t = this.tokens.get(hash);
    if (t && t.expires * 1000 > Date.now() + 60_000) return t.token;
    const pending = [hash, ...[...this.queue].map((q) => q.hash)].filter((h, i, a) => a.indexOf(h) === i).slice(0, 200);
    const r = await this.api("/v1/blobs/tokens", { project: this.opts.project, hashes: pending }, blobTokensReply);
    for (const [h, token] of Object.entries(r.tokens)) this.tokens.set(h, { token, expires: r.expires });
    return this.tokens.get(hash)?.token ?? null;
  }

  private async download(hash: string, suffix: string): Promise<Response | null> {
    const token = await this.token(hash);
    if (!token) return null;
    const res = await fetch(`${this.opts.media}/${hash}${suffix}`, { headers: { "X-Media-Token": token } });
    return res.ok ? res : null;
  }

  async peaks(hash: string): Promise<Peaks | null> {
    let bytes = await this.call<Uint8Array | null>({ op: "peaks", hash });
    if (!bytes) {
      const res = await this.download(hash, "/peaks-v1").catch(() => null);
      if (!res) return null;
      bytes = new Uint8Array(await res.arrayBuffer());
      await this.call({ op: "storePeaks", hash, bytes: bytes.slice() });
    }
    return parsePeaks(bytes);
  }

  /** What this browser knows about a source (format, length, cached copies), or null. */
  meta(hash: string): Promise<Meta | null> {
    return this.call<Meta | null>({ op: "meta", hash });
  }

  pcm(hash: string, start: number, frames: number): Promise<PcmResult | null> {
    return this.call<PcmResult | null>({ op: "pcm", hash, rate: this.opts.rate, start, frames });
  }

  /** How much of a source's first playable audio has downloaded (0..1), while it downloads. */
  downloading(hash: string): number | undefined { return this.got.get(hash); }
  private got = new Map<string, number>();
  /** Reads a download through, telling "progress" listeners every 2%: the timeline fills each clip as its audio comes in. */
  private async readAll(hash: string, res: Response): Promise<Uint8Array> {
    const total = Number(res.headers.get("Content-Length") ?? 0);
    if (!res.body || !total) return new Uint8Array(await res.arrayBuffer());
    const out = new Uint8Array(total), reader = res.body.getReader();
    let at = 0, told = -1;
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        if (at + value.byteLength > total) throw new Error("longer than its Content-Length");
        out.set(value, at);
        at += value.byteLength;
        const p = Math.floor((at / total) * 50) / 50;
        if (p !== told) { told = p; this.got.set(hash, p); this.dispatchEvent(new CustomEvent("progress", { detail: { hash } })); }
      }
    } finally { this.got.delete(hash); }
    return at === total ? out : out.slice(0, at);
  }

  /** Cold open (CD-84): set what the project shows; loading starts at once. */
  open(items: OpenItem[]): void {
    const tasks: Task[] = [];
    const ask = this.opts.askAbove;
    const hold = !this.released && !!ask && !ask.ok() && !this.opts.localOnly?.();
    if (hold && !this.held) this.held = [];
    this.heldRev++;
    for (const it of items) {
      if (it.visible) tasks.push({ phase: 0, hash: it.hash, distance: it.distance });
      tasks.push({ phase: 1, hash: it.hash, distance: it.distance });
      const original: Task = { phase: 2, hash: it.hash, distance: it.distance };
      if (hold && this.held) { if (!this.held.some((t) => t.hash === it.hash)) this.held.push(original); } else tasks.push(original);
    }
    this.deferred = [];
    this.proxyTries = 0;
    this.proxyWait = 5000;
    this.queue = tasks
      .filter((t) => !this.loaded.has(`${t.phase}:${t.hash}`))
      .sort((a, b) => a.phase - b.phase || a.distance - b.distance);
    this.kick();
    // Learn which blobs are still on their way (holder, failures).
    const hashes = [...new Set(items.map((i) => i.hash))].filter((h) => !this.status.has(h));
    void this.refresh(hashes).catch(() => {}).then(() => this.weigh());
  }

  /** Originals not here yet, while they wait for a yes (Download Originals); else null. */
  originalsHeld(): { bytes: number; files: number } | null { return this.heldSize; }

  /** Download Originals: what waited goes, and nothing waits again in this project. */
  releaseOriginals(): void {
    const h = this.held;
    this.held = null;
    this.heldSize = null;
    this.released = true;
    if (h?.length) {
      this.queue.push(...h);
      this.queue.sort((a, b) => a.phase - b.phase || a.distance - b.distance);
      this.kick();
    }
    this.dispatchEvent(new CustomEvent("originals"));
  }

  // Small enough (or all here): they go; else the page asks ("originals").
  private async weigh(): Promise<void> {
    if (!this.held || !this.opts.askAbove) return;
    const rev = this.heldRev;
    let bytes = 0, files = 0, unknown = false;
    for (const h of new Set(this.held.map((t) => t.hash))) {
      const meta = await this.call<Meta | null>({ op: "meta", hash: h }).catch(() => null);
      if (meta?.decoded.includes(this.opts.rate)) continue;
      const size = this.sizes.get(h);
      // Not known because the status request hasn't answered (failed): held. Answered without a size (not on the server yet): nothing to download, as before.
      if (size === undefined) { if (!this.status.has(h)) unknown = true; } else bytes += size;
      files++;
    }
    if (!this.held) return;
    if (rev !== this.heldRev) return this.weigh(); // more originals were added while this waited: weigh all of them
    // A size not known yet is not zero: the originals stay held until it is (a later status answer weighs again) or the person says yes.
    if (unknown) return;
    if (bytes <= this.opts.askAbove.bytes) { this.releaseOriginals(); return; }
    this.heldSize = { bytes, files };
    this.dispatchEvent(new CustomEvent("originals"));
  }

  private kick(): void {
    while (!this.closed && this.running < PARALLEL && this.queue.length) {
      const t = this.queue.shift()!;
      const key = `${t.phase}:${t.hash}`;
      if (this.loaded.has(key)) continue;
      this.loaded.add(key);
      this.running++;
      const epoch = this.readyEpoch.get(t.hash) ?? 0;
      void this.load(t)
        .catch(() => {
          // Retried when refresh() sees the blob ready, or on the next open().
          this.loaded.delete(key);
          if ((this.readyEpoch.get(t.hash) ?? 0) !== epoch && (t.tries ?? 0) < 3) {
            // The blob turned ready while this was running, so requeue() found nothing waiting: go again now.
            this.queue.push({ ...t, tries: (t.tries ?? 0) + 1 });
            this.queue.sort((a, b) => a.phase - b.phase || a.distance - b.distance);
            return;
          }
          this.deferred.push(t);
          if (t.phase === 1) this.retryProxies();
        })
        .finally(() => {
          this.running--;
          this.kick();
        });
    }
  }

  // A file's proxy is made once its project is shared (media-jobs), so a
  // collaborator opening it right after the invite finds none yet: it is
  // asked for again, 5 s later and then less often (a minute apart, for
  // about 6 minutes), while the original is still on its way. A proxy that
  // comes first plays first.
  private proxyTimer = 0;
  /** Each file's quick copy from a Mac (its hash), while the file isn't here yet. */
  private quick = new Map<string, string>();
  private proxyWait = 5000;
  private proxyTries = 0;
  private retryProxies(): void {
    if (this.proxyTimer || this.closed || this.proxyTries >= 9) return;
    this.proxyTimer = window.setTimeout(() => {
      this.proxyTimer = 0;
      this.proxyTries++;
      const again = this.deferred.filter((d) => d.phase === 1 && this.status.get(d.hash)?.state === "ready");
      if (!again.length) return;
      this.deferred = this.deferred.filter((d) => !again.includes(d));
      this.proxyWait = Math.min(60_000, this.proxyWait * 2);
      this.queue.push(...again);
      this.queue.sort((a, b) => a.phase - b.phase || a.distance - b.distance);
      this.kick();
    }, this.proxyWait);
  }

  private async load(t: Task): Promise<void> {
    const meta = await this.call<Meta | null>({ op: "meta", hash: t.hash });
    if (t.phase === 0) {
      if (await this.peaks(t.hash)) this.dispatchEvent(new CustomEvent("peaks", { detail: { hash: t.hash } }));
      else throw new Error("no peaks yet");
      return;
    }
    const rate = this.opts.rate;
    if (meta?.decoded.includes(rate)) return; // original already here
    if (t.phase === 1) {
      if (meta?.proxies.includes(rate)) return;
      const res = await this.download(t.hash, "/opus-v1");
      let bytes: Uint8Array;
      if (res) bytes = await this.readAll(t.hash, res);
      else {
        // The Mac's quick copy (an opus-v1 of its own hash), checked before it plays.
        const quick = this.quick.get(t.hash);
        const q = quick ? await this.download(quick, "") : null;
        const blob = q && quick ? await this.checked(quick, new Blob([await this.readAll(t.hash, q)] as BlobPart[])) : null;
        if (!blob) throw new Error("no proxy yet");
        bytes = new Uint8Array(await blob.arrayBuffer());
      }
      if (!await this.call<boolean>({ op: "storeProxy", hash: t.hash, bytes, rate, meta: {} }, [bytes.buffer])) throw new Error("unusable proxy"); // tried again like a proxy that isn't there yet
      this.dispatchEvent(new CustomEvent("pcm", { detail: { hash: t.hash, quality: "proxy" } }));
      return;
    }
    const res = await this.download(t.hash, "");
    if (!res) throw new Error("no original yet");
    const blob = await res.blob();
    await this.call({ op: "import", blob, name: meta?.name ?? t.hash.slice(0, 8), rate, hash: t.hash, check: true });
    this.dispatchEvent(new CustomEvent("pcm", { detail: { hash: t.hash, quality: "original" } }));
  }

  // ---------- Calibration maths (used by recorder.ts) ----------

  calibrationSignal(): Promise<Float32Array> {
    return this.call<Float32Array>({ op: "calSignal", rate: this.opts.rate });
  }

  calibrate(rec: Float32Array): Promise<Calibration> {
    return this.call<Calibration>({ op: "calibrate", rec, rate: this.opts.rate }, [rec.buffer]);
  }

  get rate(): number {
    return this.opts.rate;
  }
}
