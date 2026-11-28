// Media worker (engine-media.md section 10, ENG-122): runs media.wasm and
// owns the OPFS files. Hashes and decodes imports, keeps originals, decoded
// PCM, peaks and proxies, encodes recorded takes to FLAC and runs the
// latency calibration maths. Requests and replies are in protocol.ts.
//
// OPFS layout (ENG-52):
//   originals/<hash>          the file as imported or recorded
//   cache/<hash>.json         what we know about the source (Meta)
//   cache/<hash>.peaks-v1     ENG-59 peaks
//   cache/<hash>@<rate>.f32   decoded original, interleaved float32 at <rate>
//   cache/<hash>@<rate>.pxy   decoded Opus proxy, same layout
// A .f32 or .pxy counts only once its meta says it is complete.

import type { Meta, PcmResult, Reply, Request } from "./protocol";

declare class FileReaderSync {
  readAsArrayBuffer(blob: Blob): ArrayBuffer;
}
interface SyncHandle {
  write(data: ArrayBufferView, opts: { at: number }): number;
  read(data: ArrayBufferView, opts: { at: number }): number;
  getSize(): number;
  truncate(size: number): void;
  flush(): void;
  close(): void;
}

type MediaModule = {
  HEAPU8: Uint8Array;
  HEAPF32: Float32Array;
  HEAPU32: Uint32Array;
  _malloc(n: number): number;
  _free(p: number): void;
  _media_hash(src: number, size: number, out: number): number;
  _media_sha256(data: number, size: number, out: number): void;
  _media_import(src: number, size: number, rate: number): number;
  _media_proxy_decode(data: number, size: number, rate: number, ch: number, frames: number): number;
  _media_warp(src: number, size: number, rate: number, map: number, points: number, ch: number, frames: number): number;
  _media_flac_new(rate: number, channels: number): number;
  _media_flac_add(enc: number, data: number, frames: number): number;
  _media_flac_finish(enc: number, size: number): number;
  _media_cal_signal(rate: number, frames: number): number;
  _media_calibrate(rec: number, frames: number, rate: number, out: number): number;
  readSource(src: number, offset: number, dst: number, size: number): number;
  onInfo(json: string): void;
  onPcm(ptr: number, floats: number): void;
  onPeaks(ptr: number, size: number): void;
  onError(msg: string): void;
  onProgress(done: number): void;
};

const sources = new Map<number, Blob>();
let nextSource = 1;
let current: { onInfo(j: string): void; onPcm(p: number, n: number): void; onPeaks(p: number, n: number): void; onError(m: string): void; onProgress(d: number): void } | null = null;

const mod: MediaModule = await (async () => {
  const url = `${__ENGINE__}daw_media.js`;
  const { default: create } = (await import(/* @vite-ignore */ url)) as {
    default: (m: object) => Promise<MediaModule>;
  };
  return create({
    readSource(src: number, offset: number, dst: number, size: number): number {
      const blob = sources.get(src);
      if (!blob) return -1;
      const buf = new FileReaderSync().readAsArrayBuffer(blob.slice(offset, offset + size));
      mod.HEAPU8.set(new Uint8Array(buf), dst);
      return buf.byteLength;
    },
    onInfo: (j: string) => current?.onInfo(j),
    onPcm: (p: number, n: number) => current?.onPcm(p, n),
    onPeaks: (p: number, n: number) => current?.onPeaks(p, n),
    onError: (m: string) => current?.onError(m),
    onProgress: (d: number) => current?.onProgress(d),
  });
})();

// ---------- Storage: OPFS with sync handles, or memory when unavailable ----------

interface Store {
  write(path: string): Promise<{ write(b: Uint8Array): void; close(): void }>;
  read(path: string, start?: number, length?: number): Promise<Uint8Array | null>;
  file(path: string): Promise<Blob | null>;
  remove(path: string): Promise<void>;
}

async function opfsStore(): Promise<Store | null> {
  try {
    const root = await navigator.storage.getDirectory();
    const dirs = new Map<string, FileSystemDirectoryHandle>();
    const dir = async (name: string) => {
      let d = dirs.get(name);
      if (!d) dirs.set(name, (d = await root.getDirectoryHandle(name, { create: true })));
      return d;
    };
    const split = (path: string) => {
      const i = path.indexOf("/");
      return [path.slice(0, i), path.slice(i + 1)] as const;
    };
    const handle = async (path: string, create: boolean) => {
      const [d, f] = split(path);
      return (await dir(d)).getFileHandle(f, { create });
    };
    // Probe once: Safari before 17 and private windows lack sync handles.
    const probe = await handle("cache/.probe", true);
    const h = (await (probe as unknown as { createSyncAccessHandle(): Promise<SyncHandle> }).createSyncAccessHandle());
    h.close();
    return {
      async write(path) {
        const fh = await handle(path, true);
        const sh = await (fh as unknown as { createSyncAccessHandle(): Promise<SyncHandle> }).createSyncAccessHandle();
        // The exclusive handle must not outlive a failure here: a later import of the same file needs it.
        try { sh.truncate(0); } catch (e) { sh.close(); throw e; }
        let at = 0;
        return {
          write(b) {
            // A write may take only part of what it was given: the rest goes on from where it stopped.
            for (let done = 0; done < b.byteLength;) {
              const n = sh.write(done ? b.subarray(done) : b, { at });
              if (!(n > 0)) throw new Error("the disk took only part of the audio");
              done += n;
              at += n;
            }
          },
          close() {
            try { sh.flush(); } finally { sh.close(); }
          },
        };
      },
      async read(path, start = 0, length) {
        try {
          const file = await (await handle(path, false)).getFile();
          const end = length === undefined ? file.size : Math.min(file.size, start + length);
          return new Uint8Array(await file.slice(start, end).arrayBuffer());
        } catch {
          return null;
        }
      },
      async file(path) {
        try {
          return await (await handle(path, false)).getFile();
        } catch {
          return null;
        }
      },
      async remove(path) {
        const [d, f] = split(path);
        await (await dir(d)).removeEntry(f).catch(() => {});
      },
    };
  } catch {
    return null;
  }
}

function memoryStore(): Store {
  const files = new Map<string, Uint8Array>();
  return {
    async write(path) {
      const parts: Uint8Array[] = [];
      return {
        write: (b) => void parts.push(b.slice()),
        close() {
          const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
          let at = 0;
          for (const p of parts) all.set(p, (at += p.length) - p.length);
          files.set(path, all);
        },
      };
    },
    async read(path, start = 0, length) {
      const f = files.get(path);
      return f ? f.slice(start, length === undefined ? undefined : start + length) : null;
    },
    async file(path) {
      const f = files.get(path);
      return f ? new Blob([f]) : null;
    },
    async remove(path) {
      files.delete(path);
    },
  };
}

const opfs = await opfsStore();
// Without OPFS nothing survives a reload: imports still play, and uploads
// must finish before the tab closes.
const persistent = opfs !== null;
const store: Store = opfs ?? memoryStore();

async function readMeta(hash: string): Promise<Meta | null> {
  // Another tab's worker may be rewriting it this moment (writeMeta empties
  // the file first): a cut file is read again once, then counts as not there
  // (stress Y7: a JSON error on the receiving side).
  for (let tries = 0; ; tries++) {
    const b = await store.read(`cache/${hash}.json`);
    if (!b) return null;
    try {
      return JSON.parse(new TextDecoder().decode(b)) as Meta;
    } catch {
      if (tries) return null;
      await new Promise((r) => setTimeout(r, 50));
    }
  }
}
async function writeMeta(meta: Meta): Promise<void> {
  const w = await store.write(`cache/${meta.hash}.json`);
  try { w.write(new TextEncoder().encode(JSON.stringify(meta))); } finally { w.close(); }
}

// ---------- Operations ----------

const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

function hashBlob(blob: Blob, progress: (d: number) => void): string {
  const src = nextSource++;
  sources.set(src, blob);
  const out = mod._malloc(32);
  try {
    current = { onInfo() {}, onPcm() {}, onPeaks() {}, onError() {}, onProgress: progress };
    if (mod._media_hash(src, blob.size, out)) throw new Error("could not read the file");
    return toHex(mod.HEAPU8.slice(out, out + 32));
  } finally {
    current = null;
    mod._free(out);
    sources.delete(src);
  }
}

// Copies the file into originals/<hash> (CD-77) unless it is there already.
async function keepOriginal(hash: string, blob: Blob): Promise<void> {
  const have = await store.file(`originals/${hash}`);
  if (have && have.size === blob.size) return;
  const w = await store.write(`originals/${hash}`);
  const chunk = 8 << 20;
  try {
    for (let at = 0; at < blob.size; at += chunk) {
      w.write(new Uint8Array(new FileReaderSync().readAsArrayBuffer(blob.slice(at, at + chunk))));
    }
  } finally { w.close(); }
}

// Decodes to cache/<hash>@<rate>.f32 and builds peaks; returns the meta.
async function decode(hash: string, blob: Blob, rate: number, name: string, progress: (d: number) => void): Promise<Meta> {
  const out = await store.write(`cache/${hash}@${rate}.f32`);
  let info: Omit<Meta, "hash" | "name" | "size" | "decoded" | "proxies"> | null = null;
  let peaks: Uint8Array | null = null;
  let error = "";
  const src = nextSource++;
  sources.set(src, blob);
  current = {
    onInfo: (j) => (info = JSON.parse(j)),
    // A failed write ends the import (below): its error is kept, not thrown into the decoder.
    onPcm: (p, n) => { try { out.write(mod.HEAPU8.slice(p, p + n * 4)); } catch (e) { error ||= e instanceof Error ? e.message : String(e); } },
    onPeaks: (p, n) => (peaks = mod.HEAPU8.slice(p, p + n)),
    onError: (m) => (error = m),
    onProgress: progress,
  };
  try {
    mod._media_import(src, blob.size, rate);
  } finally {
    current = null;
    sources.delete(src);
    try { out.close(); } catch (e) { error ||= e instanceof Error ? e.message : String(e); }
  }
  if (error || !info || !peaks) {
    await store.remove(`cache/${hash}@${rate}.f32`);
    throw new Error(error || "could not decode");
  }
  const pw = await store.write(`cache/${hash}.peaks-v1`);
  try { pw.write(peaks); } finally { pw.close(); }
  const old = await readMeta(hash);
  const meta: Meta = {
    ...(info as Omit<Meta, "hash" | "name" | "size" | "decoded" | "proxies">),
    hash,
    name: old?.name ?? name,
    size: blob.size,
    decoded: [...new Set([...(old?.decoded ?? []), rate])],
    proxies: old?.proxies ?? [],
  };
  await writeMeta(meta);
  return meta;
}

async function importBlob(id: number, blob: Blob, name: string, rate: number, knownHash?: string, check = false): Promise<Reply> {
  const progress = (phase: "hash" | "decode") => (done: number) => post({ id, progress: { phase, done } });
  const hash = knownHash && !check ? knownHash : hashBlob(blob, progress("hash"));
  // A download whose bytes aren't the file it names is never kept or played.
  if (knownHash && hash !== knownHash) throw new Error("the server's copy doesn't match the file");
  let meta = await readMeta(hash);
  if (!meta?.decoded.includes(rate) || !(await store.file(`cache/${hash}.peaks-v1`))) {
    await keepOriginal(hash, blob);
    meta = await decode(hash, blob, rate, name, progress("decode"));
  } else {
    await keepOriginal(hash, blob);
  }
  return { id, result: { meta, persistent } };
}

async function pcm(hash: string, rate: number, start: number, frames: number): Promise<PcmResult | null> {
  let meta = await readMeta(hash);
  if (!meta) return null;
  // A cache file the meta lists can be gone or empty (B4: an import was
  // silent after a reload): take it off the meta, and decode the original again.
  for (const field of ["decoded", "proxies"] as const) {
    const f = meta[field].includes(rate) ? await store.file(`cache/${hash}@${rate}.${field === "decoded" ? "f32" : "pxy"}`) : null;
    if (meta[field].includes(rate) && !f?.size) {
      meta = { ...meta, [field]: meta[field].filter((r) => r !== rate) };
      await writeMeta(meta);
    }
  }
  if (!meta.decoded.includes(rate)) {
    // Behind the writes: an import of the same file and rate may be decoding into the same cache file this moment, and two can't hold its handle.
    const known = meta;
    meta = await exclusive(async () => {
      const now = (await readMeta(hash)) ?? known;
      if (now.decoded.includes(rate) && (await store.file(`cache/${hash}@${rate}.f32`))?.size) return now; // the import finished meanwhile
      const original = await store.file(`originals/${hash}`);
      if (original?.size) {
        try { return await decode(hash, original, rate, now.name, () => {}); } catch { /* the proxy, if any, still plays */ }
      }
      return now;
    });
  }
  const kind = meta.decoded.includes(rate) ? "f32" : meta.proxies.includes(rate) ? "pxy" : null;
  if (!kind) return null;
  const ch = meta.channels;
  const bytes = await store.read(`cache/${hash}@${rate}.${kind}`, start * ch * 4, frames * ch * 4);
  if (!bytes) return null;
  const inter = new Float32Array(bytes.buffer, bytes.byteOffset, bytes.byteLength / 4);
  const n = inter.length / ch;
  const planar = Array.from({ length: ch }, () => new Float32Array(n));
  for (let i = 0; i < n; i++) for (let c = 0; c < ch; c++) planar[c][i] = inter[i * ch + c];
  return { channels: planar, quality: kind === "f32" ? "original" : "proxy" };
}

// The source's rate, length and channels from an opus-v1 header
// (engine/include/daw/media.h); null when it isn't one.
function proxyHeader(b: Uint8Array): { rate: number; frames: number; channels: number } | null {
  if (b.length < 32 || String.fromCharCode(...b.subarray(0, 4)) !== "OPX1") return null;
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  return { rate: v.getUint32(4, true), frames: Number(v.getBigUint64(8, true)), channels: v.getUint16(16, true) };
}

// Decodes an Opus proxy to cache/<hash>@<rate>.pxy. Its meta takes the
// source's rate and length from the proxy's header: without them a
// collaborator's player read 0 frames and stayed silent until the original
// came (M2). The decoded audio goes to the file straight from the Wasm heap,
// in 8 MB writes, not through a second whole copy in JS (M9).
async function storeProxy(hash: string, bytes: Uint8Array, rate: number, meta: Partial<Meta>): Promise<boolean> {
  const head = proxyHeader(bytes);
  if (!head) return false;
  const path = `cache/${hash}@${rate}.pxy`;
  // Opened before the decode: nothing may await while the decoded audio sits in the heap.
  const w = await store.write(path);
  const p = mod._malloc(bytes.length);
  const out = mod._malloc(8);
  mod.HEAPU8.set(bytes, p);
  const data = mod._media_proxy_decode(p, bytes.length, rate, out, out + 4);
  mod._free(p);
  const ch = mod.HEAPU32[out >> 2];
  const frames = mod.HEAPU32[(out >> 2) + 1];
  mod._free(out);
  if (data) {
    const end = data + frames * ch * 4;
    for (let at = data; at < end; at += 8 << 20) w.write(mod.HEAPU8.subarray(at, Math.min(end, at + (8 << 20))));
    mod._free(data);
  }
  w.close();
  if (!data || !frames) {
    await store.remove(path);
    return false;
  }
  const old = await readMeta(hash);
  await writeMeta({
    format: "", bits: 0, float: false, bwf: -1, name: "", size: 0, decoded: [],
    ...meta,
    ...old,
    // A proxy stored before this fix left rate 0 and no length.
    rate: old?.rate || head.rate,
    frames: old?.rate && Number.isFinite(old.frames) ? old.frames : head.frames,
    hash,
    channels: ch,
    proxies: [...new Set([...(old?.proxies ?? []), rate])],
  });
  return true;
}

// A warped clip rendered from `blob` (media_warp): interleaved float at
// `rate` and its channel count.
function warp(blob: Blob, rate: number, map: number[], progress: (d: number) => void): { pcm: Float32Array; channels: number } {
  const src = nextSource++;
  sources.set(src, blob);
  const points = map.length / 2;
  const mp = mod._malloc(map.length * 8);
  const out = mod._malloc(8);
  let error = "";
  new Float64Array(mod.HEAPU8.buffer, mp, map.length).set(map);
  current = { onInfo() {}, onPcm() {}, onPeaks() {}, onError: (m) => (error = m), onProgress: progress };
  try {
    const p = mod._media_warp(src, blob.size, rate, mp, points, out, out + 4);
    if (!p) throw new Error(error || "could not render the warped clip");
    const channels = mod.HEAPU32[out >> 2], frames = mod.HEAPU32[(out >> 2) + 1];
    const pcm = mod.HEAPF32.slice(p >> 2, (p >> 2) + frames * channels);
    mod._free(p);
    return { pcm, channels };
  } finally {
    current = null;
    sources.delete(src);
    mod._free(mp);
    mod._free(out);
  }
}

function flac(rate: number, channels: number, pcmData: Float32Array): Blob {
  const enc = mod._media_flac_new(rate, channels);
  const block = 65536 * channels;
  const buf = mod._malloc(block * 4);
  let error = "";
  current = { onInfo() {}, onPcm() {}, onPeaks() {}, onError: (m) => (error = m), onProgress() {} };
  try {
    for (let at = 0; at < pcmData.length; at += block) {
      const part = pcmData.subarray(at, at + block);
      mod.HEAPF32.set(part, buf >> 2);
      if (mod._media_flac_add(enc, buf, part.length / channels)) break;
    }
    const sizePtr = mod._malloc(4);
    const data = mod._media_flac_finish(enc, sizePtr);
    const size = mod.HEAPU32[sizePtr >> 2];
    mod._free(sizePtr);
    if (!data) throw new Error(`FLAC: ${error}`);
    const bytes = mod.HEAPU8.slice(data, data + size);
    mod._free(data);
    return new Blob([bytes], { type: "audio/flac" });
  } finally {
    current = null;
    mod._free(buf);
  }
}

function calSignal(rate: number): Float32Array {
  const out = mod._malloc(4);
  const p = mod._media_cal_signal(rate, out);
  const frames = mod.HEAPU32[out >> 2];
  mod._free(out);
  const s = mod.HEAPF32.slice(p >> 2, (p >> 2) + frames);
  mod._free(p);
  return s;
}

function calibrate(rec: Float32Array, rate: number) {
  const p = mod._malloc(rec.length * 4);
  const out = mod._malloc(16);
  mod.HEAPF32.set(rec, p >> 2);
  const status = mod._media_calibrate(p, rec.length, rate, out);
  const r = new Float64Array(mod.HEAPU8.slice(out, out + 16).buffer);
  mod._free(p);
  mod._free(out);
  return { status: (["ok", "no-signal", "unreliable"] as const)[status], latencyFrames: r[0], spreadMs: r[1] };
}

function post(reply: Reply, transfer: Transferable[] = []): void {
  (self as unknown as Worker).postMessage(reply, transfer);
}

// Writes run one at a time (one sync handle owner, ENG-122); reads do not
// wait behind a long import.
let chain: Promise<unknown> = Promise.resolve();
/** Runs `f` in turn with the writes. */
function exclusive<T>(f: () => Promise<T>): Promise<T> {
  const r = chain.then(f);
  chain = r.catch(() => {});
  return r;
}
const writes = new Set(["import", "take", "warp", "storePeaks", "storeProxy"]);

self.onmessage = (ev: MessageEvent<Request>) => {
  const req = ev.data;
  const run = async () => {
    try {
      switch (req.op) {
        case "import":
          return post(await importBlob(req.id, req.blob, req.name, req.rate, req.hash, req.check));
        case "hash":
          return post({ id: req.id, result: hashBlob(req.blob, () => {}) });
        case "take": {
          const blob = flac(req.rate, req.channels, req.pcm);
          return post(await importBlob(req.id, blob, req.name, req.rate));
        }
        case "warp": {
          const r = warp(req.blob, req.rate, req.map, (done) => post({ id: req.id, progress: { phase: "decode", done } }));
          const blob = flac(req.rate, r.channels, r.pcm);
          return post(await importBlob(req.id, blob, req.name, req.rate));
        }
        case "pcm": {
          const r = await pcm(req.hash, req.rate, req.start, req.frames);
          return post({ id: req.id, result: r }, r ? r.channels.map((c) => c.buffer) : []);
        }
        case "peaks": {
          const b = await store.read(`cache/${req.hash}.peaks-v1`);
          return post({ id: req.id, result: b }, b ? [b.buffer] : []);
        }
        case "storePeaks": {
          const w = await store.write(`cache/${req.hash}.peaks-v1`);
          try { w.write(req.bytes); } finally { w.close(); }
          return post({ id: req.id, result: true });
        }
        case "storeProxy":
          return post({ id: req.id, result: await storeProxy(req.hash, req.bytes, req.rate, req.meta) });
        case "meta":
          return post({ id: req.id, result: await readMeta(req.hash) });
        case "original":
          return post({ id: req.id, result: await store.file(`originals/${req.hash}`) });
        case "calSignal": {
          const s = calSignal(req.rate);
          return post({ id: req.id, result: s }, [s.buffer]);
        }
        case "calibrate":
          return post({ id: req.id, result: calibrate(req.rec, req.rate) });
      }
    } catch (e) {
      post({ id: req.id, error: e instanceof Error ? e.message : String(e) });
    }
  };
  if (writes.has(req.op)) chain = chain.then(run);
  else void run();
};

post({ id: 0, result: "ready" });
