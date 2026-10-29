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
/** How far ahead of what plays the pages are read, in seconds. */
export const AHEAD_S = 4;
/** While stopped: how much of what would play from the playhead is read, in seconds. */
export const CUE_S = 1;

/** A stretch of the timeline that plays a source from disk: [source id, start frame, length, source frame at start]. */
export type DiskSpan = [number, number, number, number];

/** The last second's reads; `broken`: files that couldn't be read (they play silent until a reload). */
export type DiskStats = { reads: number; mbs: number; msPerRead: number; failed: number; broken: number };

export class Streamer {
  private worker: Worker | null = null;
  private heap: SharedArrayBuffer | null = null;
  private opened = new Map<string, (ok: boolean) => void>();
  private dropped = new Map<number, () => void>();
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
      if (m.t === "opened") { this.opened.get(m.key)?.(m.ok); this.opened.delete(m.key); }
      else if (m.t === "dropped") { this.dropped.get(m.id)?.(); this.dropped.delete(m.id); }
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
      this.opened.set(key, ok);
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
      this.dropped.set(id, ok);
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
    const runs = [...windowRuns(spans, from, from + seconds * rate), ...(alsoFrom === null ? [] : windowRuns(spans, alsoFrom, alsoFrom + seconds * rate))];
    if (!wait) { this.post({ t: "want", runs }); return Promise.resolve(); }
    const ready = ++this.seq;
    return new Promise((ok) => {
      this.ready.set(ready, ok);
      this.post({ t: "want", runs, ready });
    });
  }

  private post(m: StreamerIn) { this.worker?.postMessage(m); }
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
