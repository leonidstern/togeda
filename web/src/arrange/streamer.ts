// The page side of streaming from disk (./streamer-worker.ts does the
// reading). The engine keeps a fixed page cache in its heap and a page table
// per long file; this says which pages to read: what plays in the next few
// seconds, nearest first, and, while stopped, the start of what would play
// from the playhead, so Play starts at once. Play itself waits (up to a
// moment) for those pages, as Pro Tools fills its disk buffer before it rolls.

import type { StreamerIn, StreamerOut } from "./streamer-worker";
import type { DiskFile } from "./media";

/** Frames per page (about a third of a second at 48 kHz), as engine/include/daw/player.h kPageFrames. */
export const PAGE_FRAMES = 1 << 14;
/** Page slots in the cache: 1536 stereo pages, 192 MB, about 8 minutes of stereo audio in all. */
export const SLOTS = 1536;
/** How far ahead of what plays the pages are read, in seconds: less when many files play at once (WINDOW_PAGES). */
export const AHEAD_S = 4;
/** While stopped: how much of what would play from the playhead is read, in seconds. */
export const CUE_S = 1;
/** A locate while playing waits for this much at the new place (the rest follows as it plays): about a page of every file there. */
export const LOCATE_CUE_S = 0.35;
/**
 * The most pages the playing window may ask for, so it fits the cache with
 * room for a Play's or a locate's cue and the pages just played (Ardour
 * comparison 2026-10-29, option 11): 4 s ahead for 64 stereo files, about
 * 2.4 s for 128 and 1.2 s for 256 (at 4 s, 128 files wanted 2,400 pages of
 * 1,536 and every track went silent 3.5 s in 30).
 */
export const WINDOW_PAGES = Math.round(SLOTS * 0.6);

/** A stretch of the timeline that plays a source from disk: [source id, start frame, length, source frame at start]. */
export type DiskSpan = [number, number, number, number];

/** The last second's reads; `broken`: files that couldn't be read (they play silent until a reload). */
export type DiskStats = { reads: number; mbs: number; msPerRead: number; failed: number; broken: number };

export class Streamer {
  private worker: Worker | null = null;
  private heap: SharedArrayBuffer | null = null;
  // Every call waiting on the same file or source: one answer settles them all (the worker's replies are alike).
  private opened = new Map<string, ((ok: boolean) => void)[]>();
  private dropped = new Map<number, (() => void)[]>();
  private ready = new Map<number, () => void>();
  private seq = 0;
  /** The last second's reads, for the Audio menu. */
  stats: DiskStats = { reads: 0, mbs: 0, msPerRead: 0, failed: 0, broken: 0 };

  get started(): boolean { return !!this.worker; }

  /** Starts with the engine's heap and its page cache (`pool`, SLOTS pages of `channels`). */
  start(heap: SharedArrayBuffer, pool: number, channels: number) {
    this.heap = heap;
    this.worker = new Worker(new URL("./streamer-worker.ts", import.meta.url), { type: "module" });
    this.worker.onmessage = (e: MessageEvent<StreamerOut>) => {
      const m = e.data;
      if (m.t === "opened") { for (const f of this.opened.get(m.key) ?? []) f(m.ok); this.opened.delete(m.key); }
      else if (m.t === "dropped") { for (const f of this.dropped.get(m.id) ?? []) f(); this.dropped.delete(m.id); }
      else if (m.t === "ready") { this.ready.get(m.ready)?.(); this.ready.delete(m.ready); }
      else if (m.t === "stats") this.stats = { reads: m.reads, mbs: m.bytes / 1048576, msPerRead: m.reads ? m.ms / m.reads : 0, failed: m.failed, broken: m.broken };
    };
    this.post({ t: "init", heap, pool, slots: SLOTS, channels });
  }

  /** The heap grew: the worker's view of it (a table can sit past the old end). */
  grew(heap: SharedArrayBuffer) {
    if (heap === this.heap || !this.worker) return;
    this.heap = heap;
    this.post({ t: "heap", heap });
  }

  /** Whether `f` can be read here (it is in this browser's storage, `frames` long). */
  open(hash: string, f: DiskFile, frames: number): Promise<boolean> {
    if (!this.worker) return Promise.resolve(false);
    const key = `${hash}|${f.path}`;
    return new Promise((ok) => {
      this.opened.set(key, [...(this.opened.get(key) ?? []), ok]);
      this.post({ t: "open", key, path: f.path, bytes: frames * f.stride * 4 });
    });
  }

  /** The engine made source `id` with page table `table`: its pages come from `f`. */
  add(id: number, hash: string, f: DiskFile, frames: number, channels: number, table: number) {
    this.post({ t: "add", id, key: `${hash}|${f.path}`, stride: f.stride, channels, frames, table });
  }

  /** Stops filling source `id`'s table; the engine may free it once this resolves. */
  drop(id: number): Promise<void> {
    if (!this.worker) return Promise.resolve();
    return new Promise((ok) => {
      this.dropped.set(id, [...(this.dropped.get(id) ?? []), ok]);
      this.post({ t: "drop", id });
    });
  }

  /**
   * Asks for the pages the spans play from `from` (timeline frames) for
   * `seconds`, at `rate`, nearest first; `alsoFrom`: another place that
   * plays soon (the loop's start). Resolves once they are all in when
   * `wait`, else at once.
   */
  want(spans: DiskSpan[], from: number, seconds: number, rate: number, alsoFrom: number | null = null, wait = false): Promise<void> {
    if (!this.worker) return Promise.resolve();
    const runs = fitRuns(spans, from, seconds * rate, alsoFrom, wait ? Infinity : WINDOW_PAGES);
    if (!wait) { this.post({ t: "want", runs }); return Promise.resolve(); }
    const ready = ++this.seq;
    return new Promise((ok) => {
      this.ready.set(ready, ok);
      this.post({ t: "want", runs, ready });
    });
  }

  private post(m: StreamerIn) { this.worker?.postMessage(m); }
}

/** Pages in runs of [source id, first, last]. */
export const pageCount = (runs: number[]) => { let n = 0; for (let i = 0; i + 2 < runs.length; i += 3) n += runs[i + 2] - runs[i + 1] + 1; return n; };

/**
 * windowRuns from `from` for `frames` (and from `alsoFrom`, the loop's
 * start, as long), shortened until it asks for at most `max` pages; never
 * below a page's length, so every file still gets its next page.
 */
export function fitRuns(spans: DiskSpan[], from: number, frames: number, alsoFrom: number | null, max: number): number[] {
  const runs = (f: number) => [...windowRuns(spans, from, from + f), ...(alsoFrom === null ? [] : windowRuns(spans, alsoFrom, alsoFrom + f))];
  let r = runs(frames), n = pageCount(r);
  for (let f = frames; n > max && f > PAGE_FRAMES;) {
    f = Math.max(PAGE_FRAMES, Math.floor(f * Math.min(0.9, max / n)));
    r = runs(f);
    n = pageCount(r);
  }
  // A page's length can still touch two pages of every file (and the loop's start as many again): over the budget, the nearest pages stay and the later ones wait.
  return n > max ? firstPages(r, max) : r;
}

/** The first `max` distinct pages of runs, in the order they are asked for. */
function firstPages(runs: number[], max: number): number[] {
  const out: number[] = [], seen = new Set<number>();
  for (let i = 0; i + 2 < runs.length && seen.size < max; i += 3) {
    for (let p = runs[i + 1]; p <= runs[i + 2] && seen.size < max; p++) {
      const k = runs[i] * 1048576 + p;
      if (!seen.has(k)) { seen.add(k); out.push(runs[i], p, p); }
    }
  }
  return out;
}

/**
 * The pages [source id, first, last] that the spans play between timeline
 * frames a and b, the ones heard first first: each span's pages in order,
 * spans by where they start being heard.
 */
export function windowRuns(spans: DiskSpan[], a: number, b: number): number[] {
  const hits: [number, number, number, number][] = []; // heard at, id, first page, last page
  for (const [id, start, length, offset] of spans) {
    const lo = Math.max(a, start), hi = Math.min(b, start + length);
    if (lo >= hi) continue;
    const f0 = offset + (lo - start), f1 = offset + (hi - start) - 1;
    if (f1 < 0) continue;
    hits.push([lo, id, Math.floor(Math.max(0, f0) / PAGE_FRAMES), Math.floor(f1 / PAGE_FRAMES)]);
  }
  hits.sort((x, y) => x[0] - y[0]);
  // Interleaved a page at a time across spans, so no track waits behind another's whole window.
  const out: number[] = [];
  const next = hits.map((h) => h[2]);
  for (let more = true; more;) {
    more = false;
    hits.forEach((h, i) => {
      if (next[i] > h[3]) return;
      out.push(h[1], next[i], next[i]);
      next[i]++;
      more = true;
    });
  }
  return out;
}
