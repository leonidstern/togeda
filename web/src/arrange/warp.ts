// Warped clips at the project tempo (warping step 1, ENG-81). A warped clip's
// audio is rendered whole at the speed the tempo asks for (project BPM / Seg.
// BPM) in a stretch worker, then the engine plays that render like any other
// source. Renders are local: never synced or uploaded, and the same on every
// machine (fixed-seed Signalsmith Stretch), so everyone hears the same and
// export matches playback. While a new render is made (after a tempo change),
// the clip keeps playing the last one it had. Real-time stretching in
// render-ahead workers replaces this later; renders then become "freeze".

import type { Clip, WarpMode } from "./model";
import type { Media } from "./media";
import { RATE } from "./media";

/** What a clip plays: the audio by key, and the speed that audio was rendered at (1: the source itself). */
export type WarpPlay = { key: string; speed: number };

const MODE_CODE: Record<WarpMode, number> = { complex: 0, repitch: 1 };
const renderKey = (blob: string, mode: WarpMode, speed: number) => `warp:${blob}:${mode}:${speed.toFixed(9)}`;
type Job = { key: string; blob: string; mode: WarpMode; speed: number };

export class Warps {
  private ready = new Map<string, Job>();      // renders the media store holds
  private latest = new Map<string, Job>();     // per source and mode: the newest render, played until the wanted one is ready
  private queue: Job[] = [];
  private busy: Job | null = null;
  private wanted = new Map<string, Job>();     // asked for in the current pass
  private worker: Worker | null = null;
  private idleWaiters: (() => void)[] = [];
  private failed = new Set<string>();

  /** Call before a pass over the clips (Engine.fill). */
  begin() { this.wanted.clear(); }

  /**
   * What clip `c` plays at `speed` source frames per project frame: its
   * render when ready, else the last render of the same source and mode,
   * else the source as it is.
   */
  play(media: Media, c: Pick<Clip, "blob" | "warp">, speed: number): WarpPlay | null {
    if (!c.blob || !c.warp || Math.abs(speed - 1) < 1e-9) return null;
    const job = { key: renderKey(c.blob, c.warp.mode, speed), blob: c.blob, mode: c.warp.mode, speed };
    this.wanted.set(job.key, job);
    if (this.ready.has(job.key) && media.get(job.key)) return { key: job.key, speed };
    this.request(media, job);
    const last = this.latest.get(`${job.blob}|${job.mode}`);
    return last && media.get(last.key) ? { key: last.key, speed: last.speed } : null;
  }

  /**
   * Call after the pass: frees renders nothing plays any more (the engine
   * frees its copy through `release`), keeping a group's last render while
   * its new one is on the way.
   */
  end(media: Media, release: (key: string) => void) {
    const waiting = new Set([...this.wanted.values()].filter((j) => !this.ready.has(j.key)).map((j) => `${j.blob}|${j.mode}`));
    for (const [key, job] of this.ready) {
      const group = `${job.blob}|${job.mode}`;
      if (this.wanted.has(key) || (waiting.has(group) && this.latest.get(group)?.key === key)) continue;
      this.ready.delete(key);
      if (this.latest.get(group)?.key === key) this.latest.delete(group);
      media.dropRender(key);
      release(key);
    }
    this.queue = this.queue.filter((j) => this.wanted.has(j.key));
  }

  /** Whether a clip's wanted render is still on the way. */
  pending(c: Clip, speed: number): boolean {
    if (!c.blob || !c.warp || Math.abs(speed - 1) < 1e-9) return false;
    const key = renderKey(c.blob, c.warp.mode, speed);
    return !this.ready.has(key) && !this.failed.has(key);
  }
  /** Renders queued or running. */
  working(): boolean { return !!this.busy || this.queue.length > 0; }
  /** Resolves when nothing is queued or running (export waits for this). */
  idle(): Promise<void> {
    return this.working() ? new Promise((done) => this.idleWaiters.push(done)) : Promise.resolve();
  }

  private request(media: Media, job: Job) {
    if (this.failed.has(job.key) || this.busy?.key === job.key || this.queue.some((j) => j.key === job.key)) return;
    if (!media.get(job.blob)) { void media.ensure(job.blob); return; } // asked again once the source arrives
    this.queue.push(job);
    this.next(media);
  }

  private next(media: Media) {
    if (this.busy) return;
    const job = this.queue.shift();
    if (!job) { const w = this.idleWaiters; this.idleWaiters = []; w.forEach((f) => f()); return; }
    const src = media.get(job.blob);
    if (!src) { this.next(media); return; }
    this.busy = job;
    if (!this.worker) this.worker = new Worker(new URL("./stretch-worker.ts", import.meta.url), { type: "module" });
    // A copy: the source may live in the engine's shared heap.
    const channels = src.channels.map((ch) => ch.slice(0, src.frames));
    this.worker.onmessage = (e: MessageEvent<{ key: string; channels: Float32Array[] | null; error?: string }>) => {
      const { key, channels: out, error } = e.data;
      this.busy = null;
      if (out) {
        this.ready.set(key, job);
        this.latest.set(`${job.blob}|${job.mode}`, job);
        media.putRender(key, out);
      } else {
        console.warn("warp render failed", key, error);
        this.failed.add(key);
      }
      this.next(media);
    };
    this.worker.postMessage({ key: job.key, channels, rate: RATE, speed: job.speed, mode: MODE_CODE[job.mode] }, channels.map((c) => c.buffer));
  }
}
