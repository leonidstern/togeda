// Streaming from disk (native engine spec, step 5): long files play from
// their decoded copy in this browser's storage (web/src/media/worker.ts
// layout, interleaved float32) instead of the engine holding them whole.
// This worker reads them several files at once, a few pages of a file in
// each read, into a fixed page cache in the engine's shared heap, ahead of what plays, and
// publishes each page in its source's page table once the samples are in;
// the audio thread reads only what is published (engine/src/player.cpp). The
// page asked for first is read first; a page nobody wants for a while (or,
// when slots run short, at once) gives its slot back, and a slot is reused
// only some time after it left its table, so the audio thread is never
// reading a slot that is being filled.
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

// Reads in flight, for several files at once, and RUN pages of one file in
// one read (the page wanted and the ones after it, while slots are free):
// reading from disk costs per read more than per byte (on Leo's Mac, 16
// reads at a time: 117 MB/s in 128 KB reads, 354 MB/s in 384 KB, 2.4 GB/s
// in 1 MB), so a page at a time kept up with about 64 stereo files but not
// 128 or 256, which need 49 and 98 MB/s (Ardour comparison 2026-10-29,
// option 11).
const READS = 16;
const RUN = 4;
const COOL_MS = 100;      // a slot out of its table rests this long before it is filled again
const KEEP_MS = 2000;     // a page nobody asked for this long gives its slot back
// Free or cooling slots kept in hand: pages nobody wants now (the ones just
// played) give their slots back early to keep this many, so a read never
// waits for one (it used to: one slot freed, then 125 ms idle).
const RESERVE = 96;

let u32: Uint32Array, f32: Float32Array;
let pool = 0, slotFloats = 0, slotCount = 0;
const files = new Map<string, Promise<File | null>>();
type Src = { key: string; stride: number; channels: number; frames: number; table: number; pages: Map<number, number>; broken: boolean };
const sources = new Map<number, Src>();
let free: number[] = [];
const cooling: { slot: number; at: number }[] = [];
const owner = new Map<number, { id: number; p: number; wanted: number }>(); // slot -> page in it
/** One number per page of a source (pages per file stay below 2^20). */
const pk = (id: number, p: number) => id * 1048576 + p;
const loading = new Set<number>();
let order: number[] = [];  // [id, page, id, page, ...], the most urgent first
let waiters: { ready: number; need: number[]; keys: Set<number> }[] = [];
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

/** A slot to fill: a free one or one that has cooled; null when none is ready yet. */
function slot(now: number): number | null {
  const s = free.pop();
  if (s !== undefined) return s;
  if (cooling.length && now - cooling[0].at >= COOL_MS) return cooling.shift()!.slot;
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
/** Keeps RESERVE slots free or cooling: pages nobody wants now go first, the ones wanted longest ago first. */
function reserve(now: number) {
  let short = RESERVE - free.length - cooling.length;
  if (short <= 0) return;
  const spare: [number, number][] = []; // [wanted, slot]
  for (const [sl, o] of owner) if (!wantedNow.has(pk(o.id, o.p)) && !waitedFor(pk(o.id, o.p))) spare.push([o.wanted, sl]);
  spare.sort((a, b) => a[0] - b[0]);
  for (const [, sl] of spare) { if (short-- <= 0) break; evict(sl, now); }
}

let wantedNow = new Set<number>();
let later: ReturnType<typeof setTimeout> | null = null;
function pump() {
  const now = performance.now();
  // What an export or a Play is waiting for first, then the playing window.
  const lists = [...waiters.map((w) => w.need), order];
  for (const list of lists) {
    // A Play, a locate or an export waits for its pages, and each file's
    // nearest page plays first: those come a page a read, the soonest done.
    const nearest = new Set<number>();
    for (let i = 0; i + 1 < list.length && inflight < READS; i += 2) {
      const id = list[i], p = list[i + 1];
      const run = list === order && nearest.has(id) ? RUN : 1;
      nearest.add(id);
      const s = sources.get(id);
      if (!s || s.broken || s.pages.has(p) || loading.has(pk(id, p))) continue;
      let sl = slot(now);
      if (sl === null) { reserve(now); sl = slot(now); }
      if (sl === null) {
        // Every slot is busy or cooling: try again once the first one has cooled.
        if (!later) later = setTimeout(() => { later = null; pump(); }, cooling.length ? Math.max(5, COOL_MS - (now - cooling[0].at)) : COOL_MS);
        return;
      }
      // The pages after it come in the same read, wanted yet or not: playing on, they soon are.
      const slots = [sl];
      for (let q = p + 1; q < p + run && q * PAGE_FRAMES < s.frames; q++) {
        if (s.pages.has(q) || loading.has(pk(id, q))) break;
        const more = slot(now);
        if (more === null) break;
        slots.push(more);
      }
      void read(id, s, p, slots);
    }
    if (inflight >= READS) return;
  }
}

/** Pages p, p + 1, ... of source `id` in one read, one slot each. */
async function read(id: number, s: Src, p: number, slots: number[]) {
  const keys = slots.map((_, i) => pk(id, p + i));
  keys.forEach((k) => loading.add(k));
  inflight++;
  const t0 = performance.now();
  try {
    const f = await files.get(s.key);
    if (!f) throw new Error("file gone");
    const first = p * PAGE_FRAMES, n = Math.min(slots.length * PAGE_FRAMES, s.frames - first);
    const bytes = await f.slice(first * s.stride * 4, (first + n) * s.stride * 4).arrayBuffer();
    if (sources.get(id) !== s) { free.push(...slots); return; } // dropped while reading
    const src = new Float32Array(bytes), all = src.length / s.stride;
    slots.forEach((sl, j) => {
      const from = j * PAGE_FRAMES, got = Math.min(PAGE_FRAMES, all - from);
      if (got <= 0) { free.push(sl); return; }
      const base = (pool >>> 2) + sl * slotFloats, o = from * s.stride;
      if (s.channels === 1 || s.stride === 1) for (let i = 0; i < got; i++) f32[base + i] = src[o + i * s.stride];
      else for (let i = 0; i < got; i++) { f32[base + 2 * i] = src[o + i * s.stride]; f32[base + 2 * i + 1] = src[o + i * s.stride + 1]; }
      // Published only now, with the samples in: slot + 1 (0 is "not here").
      Atomics.store(u32, (s.table >>> 2) + p + j, sl + 1);
      s.pages.set(p + j, sl);
      owner.set(sl, { id, p: p + j, wanted: performance.now() });
    });
    stats.reads++; stats.bytes += bytes.byteLength; stats.ms += performance.now() - t0;
  } catch {
    stats.failed++;
    s.broken = true; // plays silent; the page asks for it again after a reload
    free.push(...slots);
  } finally {
    keys.forEach((k) => loading.delete(k));
    inflight--;
    answer();
    pump();
  }
}

const waitedFor = (k: number) => waiters.some((w) => w.keys.has(k));

/** Waiters whose pages are all in. */
function answer() {
  waiters = waiters.filter((w) => {
    let done = true;
    for (let i = 0; i + 1 < w.need.length && done; i += 2) { const s = sources.get(w.need[i]); done = !s || s.broken || s.pages.has(w.need[i + 1]); }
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
      slotCount = m.slots;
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
      answer(); // a wait that was only on this source is over (a missing source counts as done)
      pump();
      return;
    }
    case "want": {
      const now = performance.now();
      const list: number[] = [];
      const seen = new Set<number>();
      for (let i = 0; i + 2 < m.runs.length; i += 3) {
        const [id, p0, p1] = [m.runs[i], m.runs[i + 1], m.runs[i + 2]];
        const s = sources.get(id);
        if (!s) continue;
        for (let p = p0; p <= p1; p++) {
          const k = pk(id, p);
          if (seen.has(k)) continue;
          seen.add(k);
          list.push(id, p);
          const sl = s.pages.get(p);
          if (sl !== undefined) owner.get(sl)!.wanted = now;
        }
      }
      // Waited for (Play, a locate, an export): first in line, but the playing window stays as it was.
      if (m.ready !== undefined) {
        // More pages than the cache can hold besides its reserve would never all be in: the most urgent ones are what it waits for.
        const cap = Math.max(1, slotCount - RESERVE);
        if (list.length / 2 > cap) {
          list.length = cap * 2;
          seen.clear();
          for (let i = 0; i + 1 < list.length; i += 2) seen.add(pk(list[i], list[i + 1]));
        }
        // The window that plays now still holds its pages: when both together don't fit, the new place takes over.
        let extra = 0;
        for (const k of wantedNow) if (!seen.has(k)) extra++;
        if (seen.size + extra > cap) { wantedNow = seen; order = list; }
        waiters.push({ ready: m.ready, need: list, keys: seen });
        answer(); pump();
        return;
      }
      order = list;
      wantedNow = seen;
      // Pages nobody wants any more give their slots back after a while, or at once when slots run short.
      for (const [sl, o] of owner) if (!seen.has(pk(o.id, o.p)) && now - o.wanted > KEEP_MS && !waitedFor(pk(o.id, o.p))) evict(sl, now);
      reserve(now);
      while (cooling.length && now - cooling[0].at >= COOL_MS) free.push(cooling.shift()!.slot);
      pump();
      return;
    }
  }
};
