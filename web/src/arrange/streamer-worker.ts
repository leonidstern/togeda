// Streaming from disk (native engine spec, step 5): long files play from
// their decoded copy in this browser's storage (web/src/media/worker.ts
// layout, interleaved float32) instead of the engine holding them whole.
// This worker reads them a page at a time into a fixed page cache in the
// engine's shared heap, ahead of what plays, and publishes each page in its
// source's page table once the samples are in; the audio thread reads only
// what is published (engine/src/player.cpp). The page asked for first is
// read first; a page nobody wants for a while gives its slot back, and a
// slot is reused only some time after it left its table, so the audio thread
// is never reading a slot that is being filled.
//
// File reads are async File slices: no sync access handle, so the media
// worker can still write and read the same folder.

/** Frames per page, as ./streamer.ts PAGE_FRAMES (not imported: the page must not load this file's handler). */
const PAGE_FRAMES = 1 << 14;

export type StreamerIn =
  | { t: "init"; heap: SharedArrayBuffer; pool: number; slots: number; channels: number }
  | { t: "heap"; heap: SharedArrayBuffer }
  | { t: "open"; key: string; path: string; bytes: number }
  | { t: "add"; id: number; key: string; stride: number; channels: number; frames: number; table: number }
  | { t: "drop"; id: number }
  /** Pages wanted, the most urgent first: [source id, first page, last page] runs. `ready` answers once all of them are in. */
  | { t: "want"; runs: number[]; ready?: number };
export type StreamerOut =
  | { t: "opened"; key: string; ok: boolean }
  | { t: "dropped"; id: number }
  | { t: "ready"; ready: number }
  | { t: "stats"; reads: number; bytes: number; ms: number; failed: number; broken: number };

const READS = 4;          // reads in flight
const COOL_MS = 250;      // a slot out of its table rests this long before it is filled again
const KEEP_MS = 2000;     // a page nobody asked for this long gives its slot back

let u32: Uint32Array, f32: Float32Array;
let pool = 0, slotFloats = 0;
const files = new Map<string, Promise<File | null>>();
type Src = { key: string; stride: number; channels: number; frames: number; table: number; pages: Map<number, number>; broken: boolean };
const sources = new Map<number, Src>();
let free: number[] = [];
const cooling: { slot: number; at: number }[] = [];
const owner = new Map<number, { id: number; p: number; wanted: number }>(); // slot -> page in it
const loading = new Set<string>(); // `${id}:${p}`
let order: [number, number][] = [];
let waiters: { ready: number; need: [number, number][] }[] = [];
let inflight = 0;
const stats = { reads: 0, bytes: 0, ms: 0, failed: 0 };

const post = (m: StreamerOut) => (self as unknown as Worker).postMessage(m);
function views(b: SharedArrayBuffer) {
  u32 = new Uint32Array(b);
  f32 = new Float32Array(b);
}

function file(key: string, path: string): Promise<File | null> {
  let f = files.get(key);
  if (!f) {
    f = (async () => {
      try {
        const root = await navigator.storage.getDirectory();
        const [dir, name] = [path.slice(0, path.indexOf("/")), path.slice(path.indexOf("/") + 1)];
        return await (await (await root.getDirectoryHandle(dir)).getFileHandle(name)).getFile();
      } catch { return null; }
    })();
    files.set(key, f);
  }
  return f;
}

/** A slot to fill: a free one, one that has cooled, or (none left) the page wanted longest ago sent to cool. */
function slot(now: number): number | null {
  const s = free.pop();
  if (s !== undefined) return s;
  if (cooling.length && now - cooling[0].at >= COOL_MS) return cooling.shift()!.slot;
  let old: number | null = null, oldAt = Infinity;
  for (const [sl, o] of owner) if (o.wanted < oldAt && !wantedNow.has(`${o.id}:${o.p}`) && !waitedFor(o.id, o.p)) { old = sl; oldAt = o.wanted; }
  if (old !== null) evict(old, now);
  return null;
}
function evict(sl: number, now: number) {
  const o = owner.get(sl);
  if (!o) return;
  owner.delete(sl);
  const s = sources.get(o.id);
  if (s) { Atomics.store(u32, (s.table >>> 2) + o.p, 0); s.pages.delete(o.p); }
  cooling.push({ slot: sl, at: now });
}

let wantedNow = new Set<string>();
function pump() {
  const now = performance.now();
  // What an export or a Play is waiting for first, then the playing window.
  for (const [id, p] of [...waiters.flatMap((w) => w.need), ...order]) {
    if (inflight >= READS) break;
    const s = sources.get(id);
    if (!s || s.broken || s.pages.has(p) || loading.has(`${id}:${p}`)) continue;
    const sl = slot(now);
    if (sl === null) { setTimeout(pump, COOL_MS / 2); break; }
    void read(id, s, p, sl);
  }
}

async function read(id: number, s: Src, p: number, sl: number) {
  const k = `${id}:${p}`;
  loading.add(k);
  inflight++;
  const t0 = performance.now();
  try {
    const f = await files.get(s.key);
    if (!f) throw new Error("file gone");
    const first = p * PAGE_FRAMES, n = Math.min(PAGE_FRAMES, s.frames - first);
    const bytes = await f.slice(first * s.stride * 4, (first + n) * s.stride * 4).arrayBuffer();
    if (sources.get(id) !== s) { free.push(sl); return; } // dropped while reading
    const src = new Float32Array(bytes), got = src.length / s.stride;
    const base = (pool >>> 2) + sl * slotFloats;
    if (s.channels === 1 || s.stride === 1) for (let i = 0; i < got; i++) f32[base + i] = src[i * s.stride];
    else for (let i = 0; i < got; i++) { f32[base + 2 * i] = src[i * s.stride]; f32[base + 2 * i + 1] = src[i * s.stride + 1]; }
    // Published only now, with the samples in: slot + 1 (0 is "not here").
    Atomics.store(u32, (s.table >>> 2) + p, sl + 1);
    s.pages.set(p, sl);
    owner.set(sl, { id, p, wanted: performance.now() });
    stats.reads++; stats.bytes += bytes.byteLength; stats.ms += performance.now() - t0;
  } catch {
    stats.failed++;
    s.broken = true; // plays silent; the page asks for it again after a reload
    free.push(sl);
  } finally {
    loading.delete(k);
    inflight--;
    answer();
    pump();
  }
}

const waitedFor = (id: number, p: number) => waiters.some((w) => w.need.some(([i, q]) => i === id && q === p));

/** Waiters whose pages are all in. */
function answer() {
  waiters = waiters.filter((w) => {
    const done = w.need.every(([id, p]) => { const s = sources.get(id); return !s || s.broken || s.pages.has(p); });
    if (done) post({ t: "ready", ready: w.ready });
    return !done;
  });
}

self.onmessage = async (e: MessageEvent<StreamerIn>) => {
  const m = e.data;
  switch (m.t) {
    case "init":
      views(m.heap);
      pool = m.pool;
      slotFloats = PAGE_FRAMES * m.channels;
      free = Array.from({ length: m.slots }, (_, i) => m.slots - 1 - i);
      setInterval(() => { post({ t: "stats", ...stats, broken: [...sources.values()].filter((x) => x.broken).length }); stats.reads = stats.bytes = stats.ms = stats.failed = 0; }, 1000);
      return;
    case "heap":
      views(m.heap);
      return;
    case "open": {
      const f = await file(m.key, m.path);
      if (!f || f.size < m.bytes) files.delete(m.key);
      post({ t: "opened", key: m.key, ok: !!f && f.size >= m.bytes });
      return;
    }
    case "add":
      sources.set(m.id, { key: m.key, stride: m.stride, channels: m.channels, frames: m.frames, table: m.table, pages: new Map(), broken: false });
      return;
    case "drop": {
      const s = sources.get(m.id);
      if (s) {
        const now = performance.now();
        for (const sl of s.pages.values()) evict(sl, now);
        sources.delete(m.id);
      }
      post({ t: "dropped", id: m.id });
      return;
    }
    case "want": {
      const now = performance.now();
      const list: [number, number][] = [];
      const seen = new Set<string>();
      for (let i = 0; i + 2 < m.runs.length; i += 3) {
        const [id, p0, p1] = [m.runs[i], m.runs[i + 1], m.runs[i + 2]];
        const s = sources.get(id);
        if (!s) continue;
        for (let p = p0; p <= p1; p++) {
          const k = `${id}:${p}`;
          if (seen.has(k)) continue;
          seen.add(k);
          list.push([id, p]);
          const sl = s.pages.get(p);
          if (sl !== undefined) owner.get(sl)!.wanted = now;
        }
      }
      // Waited for (Play, an export): first in line, but the playing window stays as it was.
      if (m.ready !== undefined) { waiters.push({ ready: m.ready, need: list }); answer(); pump(); return; }
      order = list;
      wantedNow = seen;
      // Pages nobody wants any more give their slots back after a while.
      for (const [sl, o] of owner) if (!seen.has(`${o.id}:${o.p}`) && now - o.wanted > KEEP_MS && !waitedFor(o.id, o.p)) evict(sl, now);
      while (cooling.length && now - cooling[0].at >= COOL_MS) free.push(cooling.shift()!.slot);
      pump();
      return;
    }
  }
};
