// Printed plug-ins (Pro Tools' Commit and bounce with plug-ins, Leo
// 2026-10-27): every plug-in chain an export or a Commit needs runs through
// Togeda Bridge offline (BridgeClient.render), in the order the audio flows,
// and the engine then plays those prints in place of the chains
// (engine daw::Prints). A chain's input is made by the engine with the prints
// made so far in it, so a bus hears its tracks' plug-ins and Main hears
// everything.

import type { BridgeClient } from "./bridge/client";
import type { DawArrange } from "./engine";
import { fxOff, type Model, type Track } from "./model";
import { RATE } from "./media";
export { ringOut, SILENT } from "./ringout";

/** Frames the engine renders or reads per call: export.ts CHUNK. */
export const PRINT_CHUNK = 1 << 16;
/** Audio fed in before a range starts, so reverbs, delays and compressors are already going (dropped). */
const PREROLL = 2 * RATE;

// Commit Track and an export share the engine's one export snapshot
// (engine.prepareExport), so only one of them runs at a time.
let engineJob: string | null = null;
/** What holds the export snapshot now ("An export", "Commit Track"), or null. */
export const exportJob = () => engineJob;
export async function withExportEngine<T>(what: string, fn: () => Promise<T>): Promise<T> {
  if (engineJob) throw new Error(`${engineJob} is still running. Try again when it's done.`);
  engineJob = what;
  try { return await fn(); } finally { engineJob = null; }
}

/** Tracks, returns and Main (by id) whose plug-ins play: what an export prints. */
export function chains(model: Model): Track[] {
  return model.fxTracks().filter((t) => t.fx.some((s) => !fxOff(t, s)));
}

/** Prints by engine track index, -1 for Main: planar (left, then right), `frames` each, from timeline frame `at`. */
export type PrintSet = { at: number; frames: number; prints: Map<number, Float32Array> };

/**
 * Connects a set of prints to the engine's export: a Wasm buffer per print,
 * refilled with the window each render or input call covers.
 */
export class PrintFeed {
  private bufs = new Map<number, number>();
  constructor(private m: DawArrange, private set: PrintSet) {}
  /** A print made after the feed was set up (prints are made in order). */
  add(index: number) {
    if (this.bufs.has(index)) return;
    const ptr = this.m._malloc(PRINT_CHUNK * 2 * 4);
    this.bufs.set(index, ptr);
    this.m._daw_export_print(index, ptr);
  }
  /** The window [at, at + n) of every print into the engine (n <= PRINT_CHUNK). */
  window(at: number, n: number) {
    const heap = this.m.HEAPF32; // read here: memory may have grown
    const k = at - this.set.at;
    for (const [i, ptr] of this.bufs) {
      const p = this.set.prints.get(i)!, f = this.set.frames, base = ptr >> 2;
      const take = Math.max(0, Math.min(n, f - k));
      heap.fill(0, base, base + 2 * n);
      if (take > 0 && k >= 0) {
        heap.set(p.subarray(k, k + take), base);
        heap.set(p.subarray(f + k, f + k + take), base + n);
      }
    }
    this.m._daw_export_print_window(at, n);
  }
  /** The engine track indices printed (-1 for Main). */
  indices(): number[] { return [...this.bufs.keys()]; }
  free() {
    for (const ptr of this.bufs.values()) this.m._free(ptr);
    this.bufs.clear();
  }
}

export type PrintOptions = {
  model: Model; bridge: BridgeClient; engine: { exportIndexOf(id: string): number | undefined; cueExport(from: number, frames: number): Promise<void> };
  /** The export snapshot, already prepared (engine.prepareExport). */
  m: DawArrange;
  /** Timeline frames to print: [start, end). The prints start PREROLL earlier when they can. */
  start: number; end: number;
  /** Only these chains (track ids, Main's id for Main); all that play when left out. */
  only?: string[];
  /** Main's plug-ins too (the mix); a stem export or a Commit leaves them out. */
  main: boolean;
  /** Frames rendered after the end so tails ring out (Commit, an export's Tail). */
  tail?: number;
  signal?: AbortSignal;
  progress?(done: number): void;
};

/**
 * Prints every chain that plays (or `only` those) through Togeda Bridge, in
 * the order the audio flows. Rejects with Bridge's message when a plug-in is
 * missing or Bridge isn't connected.
 */
/** The most audio the printed chains of one export may hold at once. */
const MAX_PRINT_BYTES = 4 * 2 ** 30;
/** Chains printing at once (a level's): each loads its own copy of the plug-ins next to the ones playing, one after another. */
const PRINT_AT_ONCE = 4;

export async function printChains(o: PrintOptions): Promise<{ set: PrintSet; feed: PrintFeed }> {
  const { model, m } = o;
  const mainId = model.masterTrack()?.id ?? null;
  const want = chains(model).filter((t) => !o.only || o.only.includes(t.id));
  const byIndex = new Map<number, Track>();
  for (const t of want) {
    if (t.id === mainId) continue;
    const i = o.engine.exportIndexOf(t.id);
    if (i !== undefined) byIndex.set(i, t);
  }
  const main = o.main && mainId ? want.find((t) => t.id === mainId) : undefined;

  const at = Math.max(0, o.start - PREROLL);
  const frames = o.end - at + (o.tail ?? 0);
  // Every printed chain stays in memory (stereo floats) until the passes are done: past this much, say so before any chain renders.
  const bytes = (byIndex.size + (main ? 1 : 0)) * frames * 8;
  if (bytes > MAX_PRINT_BYTES) throw new Error(`Printing ${byIndex.size + (main ? 1 : 0)} plug-in chains over this length needs about ${(bytes / 2 ** 30).toFixed(1)} GB of memory, more than the ${MAX_PRINT_BYTES / 2 ** 30} GB it can hold. Export a shorter range, or fewer tracks at a time.`);
  const set: PrintSet = { at, frames, prints: new Map() };
  const feed = new PrintFeed(m, set);
  const orderPtr = m._malloc(256 * 4);
  const count = m._daw_export_order(orderPtr);
  const order = Array.from(new Int32Array(m.HEAPU8.buffer, orderPtr, count));
  m._free(orderPtr);
  // Chains of one routing level don't hear each other: they print side by side, a few at a time, as headless
  // bounces do (togeda-render --order). An engine build from before daw_export_levels prints one after another.
  const levelPtr = m._malloc(256 * 4);
  const nLevels = m._daw_export_levels?.(levelPtr) ?? 0;
  const levels = Array.from(new Int32Array(m.HEAPU8.buffer, levelPtr, nLevels));
  m._free(levelPtr);
  const levelOf = (i: number) => (i < 0 ? Infinity : nLevels ? levels[i] ?? 0 : order.indexOf(i));
  const jobs: [number, Track][] = [...order.filter((i) => byIndex.has(i)).map((i) => [i, byIndex.get(i)!] as [number, Track])];
  if (main) jobs.push([-1, main]);
  jobs.sort((x, y) => levelOf(x[0]) - levelOf(y[0])); // stable: the flow's order within a level
  // One chain that fails stops the others printing beside it.
  const stop = new AbortController();
  const stopAll = () => stop.abort();
  o.signal?.addEventListener("abort", stopAll);
  if (o.signal?.aborted) stop.abort();
  const done = new Map<number, number>(); // frames printed so far, by job
  const tell = () => { let d = 0; for (const v of done.values()) d += v; o.progress?.(d / frames / jobs.length); };
  // Chains load one at a time, then print side by side: two copies of a plug-in starting at once can clash
  // (Omnisphere's STEAM check file popped a dialog when 4 hosts loaded together, 2026-11-28).
  let gate: Promise<void> = Promise.resolve();
  const printOne = async (index: number, t: Track) => {
    const out = new Float32Array(frames * 2);
    const turn = gate;
    let release = () => {};
    gate = new Promise<void>((r) => { release = r; });
    const inPtr = m._malloc(4096 * 2 * 4), evPtr = m._malloc(1024 * 8);
    try {
      await turn;
      await o.bridge.render(t.id, frames, {
        tail: 0, timeline: at, bpm: model.bpmAt(model.framesToTicks(at)), sigNum: model.sigAt(model.framesToTicks(at))[0], sigDen: model.sigAt(model.framesToTicks(at))[1], signal: stop.signal,
        read: async (pos, k) => {
          await o.engine.cueExport(at + pos, k);
          // From here to the copy nothing awaits, so the window is this chain's even with others printing.
          feed.window(at + pos, k);
          m._daw_export_input(index, at + pos, k, inPtr);
          const h = m.HEAPF32, b = inPtr >> 2;
          return [h.slice(b, b + k), h.slice(b + k, b + 2 * k)];
        },
        // An instrument's notes for the block (Leo 2026-11-28): the chain's first plug-in plays them.
        events: index < 0 ? undefined : (pos, k) => {
          const n = m._daw_export_events(index, at + pos, k, evPtr, 1024);
          return n ? m.HEAPU8.slice(evPtr, evPtr + n * 8) : null;
        },
        write: (pos, l, r) => { out.set(l, pos); out.set(r, frames + pos); },
        onProgress: (d) => { done.set(index, d); tell(); },
        onLoaded: release,
      });
    } finally {
      release();
      m._free(inPtr);
      m._free(evPtr);
    }
    return out;
  };
  try {
    for (let a = 0; a < jobs.length;) {
      let b = a;
      while (b < jobs.length && levelOf(jobs[b][0]) === levelOf(jobs[a][0])) b++;
      const level = jobs.slice(a, b);
      // A level's prints go into the feed together, once all of them are made: the next level hears them all.
      const made = new Map<number, Float32Array>();
      let next = 0, failed: unknown = null;
      const worker = async () => {
        while (next < level.length && failed === null) {
          const [index, t] = level[next++];
          try { made.set(index, await printOne(index, t)); } catch (e) { failed ??= e; stop.abort(); }
        }
      };
      // Outboard gear prints in real time: nothing beside it, so no block misses its moment.
      const gear = level.some(([, t]) => t.fx.some((x) => x.plugin.startsWith("Hardware:")));
      await Promise.all(Array.from({ length: gear ? 1 : Math.min(PRINT_AT_ONCE, level.length) }, worker));
      if (failed !== null) throw failed;
      for (const [index] of level) { set.prints.set(index, made.get(index)!); feed.add(index); }
      a = b;
    }
  } catch (e) {
    feed.free();
    throw e;
  } finally {
    o.signal?.removeEventListener("abort", stopAll);
  }
  return { set, feed };
}
