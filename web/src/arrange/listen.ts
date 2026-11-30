// The listen view (Leo 2026-11-30, "lets say that browser will be now just for
// listening mostly or reviewing", "do it" on B2): in a browser a project opens
// as a player first. One mix plays through the browser's own <audio> (no
// engine, no tracks loading), with the project's comments, versions and Notes
// beside it (./ui/Listen.tsx draws it; ./collab.ts is the same as the editor's).
// Edit in Browser opens the full editor and is remembered per person and
// project; Listen in the editor's toolbar comes back here. The Togeda window
// always opens the editor: making is the app's job.
//
// The mix is the newest one (GET /v1/projects/<id>/mix): the Togeda app makes
// one with each named version, Put Online and Send for Review (B4). Versions'
// Listen plays an older one (`?version=`). A project with neither has none,
// and the view says so.

import type * as z from "zod/mini";
import { api } from "../account";
import { inApp } from "../app";
import type { MediaPipeline } from "../media";
import { newestMixReply } from "../replies";
import { signal } from "../ui/store";

export type ListenMix = NonNullable<z.output<typeof newestMixReply>["mix"]>;

const EDIT_KEY = "togeda.editIn";
function editing(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(EDIT_KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch { return []; }
}
/** Edit in Browser (on) or Listen (off): which this project opens in next time, in this browser. */
export function openInEditor(project: string, on: boolean): void {
  const list = editing().filter((x) => x !== project);
  if (on) list.push(project);
  try { localStorage.setItem(EDIT_KEY, JSON.stringify(list.slice(-500))); } catch { /* this visit only */ }
}

/**
 * Whether this page is the listen view. Never in the Togeda window, a review or a version's preview. `?edit` and
 * `?listen` pick (and remember); otherwise the last pick for this project, listen first. With a dev user (the local
 * stack and its tests) the editor stays first, so `?listen` shows this view there. `peek`: the answer only, nothing
 * remembered or taken off the address (main.tsx asks before the project is known, to load the engine early or
 * not; a share link's project, null then, is taken as listen first).
 */
export function listenFirst(project: string | null, o: { review: boolean; version: string | null; dev: boolean }, peek = false): boolean {
  if (inApp || o.review || o.version) return false;
  const url = new URL(location.href);
  for (const [k, on] of [["edit", true], ["listen", false]] as const) {
    if (!url.searchParams.has(k)) continue;
    if (peek || !project) return !on;
    openInEditor(project, on);
    url.searchParams.delete(k);
    history.replaceState(history.state, "", url);
    return !on;
  }
  return !o.dev && !(project && editing().includes(project));
}

/** The mix and its <audio>: what the listen view plays, and where the comments' Listen and the keys go. */
export class ListenPlayer {
  readonly changed = signal();
  mix: ListenMix | null = null;
  peaks: Float32Array = new Float32Array(0);
  /** The mix's answer came (with or without a mix). */
  loaded = false;
  problem = "";
  readonly audio = new Audio();
  private resume: { t: number; play: boolean } | null = null;

  constructor(private project: string, private pipe: MediaPipeline) {
    this.audio.preload = "metadata";
    for (const e of ["play", "pause", "ended", "durationchange", "waiting", "playing", "seeked"]) this.audio.addEventListener(e, () => this.changed.bump());
    this.audio.addEventListener("loadedmetadata", () => {
      const r = this.resume;
      this.resume = null;
      if (r) { this.audio.currentTime = r.t; if (r.play) void this.audio.play().catch(() => {}); }
    });
    // A stream whose token ran out (a long pause): a new address, at the same place.
    this.audio.addEventListener("error", () => { if (this.mix) void this.reopen(); });
  }

  /** Counts asks, then mixes taken: only the last one asked for changes what plays. */
  private asked = 0;
  private serial = 0;
  /** The newest mix, or a named version's (Versions › Listen). False when a later load took over. */
  async load(version?: string): Promise<boolean> {
    const ask = ++this.asked;
    let n = this.serial;
    try {
      const r = await api(`/v1/projects/${this.project}/mix${version ? `?version=${version}` : ""}`, { project: this.project, schema: newestMixReply });
      if (ask !== this.asked) return false;
      // That version has no mix (any more): whatever plays or is still loading stays.
      if (version && !r.mix) return false;
      n = ++this.serial;
      if (this.mix) { this.audio.pause(); this.audio.removeAttribute("src"); }
      this.problem = "";
      this.resume = null;
      this.mix = r.mix;
      if (r.mix) {
        const b = atob(r.mix.peaks);
        this.peaks = Float32Array.from(b, (c) => c.charCodeAt(0) / 255);
        const url = await this.pipe.streamUrl(r.mix.hash);
        if (n !== this.serial) return false;
        if (url) this.audio.src = url;
        else this.problem = "The mix can't be played: it isn't readable for you.";
      }
    } catch (e) {
      if (ask !== this.asked || n !== this.serial) return false;
      console.warn("listen mix", e);
      this.problem = "Couldn't load the mix. Check your connection and reload the page.";
    }
    this.loaded = true;
    this.changed.bump();
    return true;
  }

  private reopenAt = 0;
  private async reopen(): Promise<void> {
    if (!this.mix || Date.now() - this.reopenAt < 10_000) return; // once in a while, not a loop on a file that can't play
    this.reopenAt = Date.now();
    const n = this.serial, hash = this.mix.hash;
    const url = await this.pipe.streamUrl(hash).catch(() => null);
    if (!url || n !== this.serial) return; // another mix was picked meanwhile
    this.resume = { t: this.audio.currentTime, play: false };
    this.audio.src = url;
  }

  duration(): number { return this.mix?.duration ?? 0; }
  time(): number { return this.audio.currentTime; }
  playing(): boolean { return !this.audio.paused && !this.audio.ended; }
  play(): void { if (this.audio.src) void this.audio.play().catch(() => {}); }
  pause(): void { this.audio.pause(); }
  toggle(): void { if (this.playing()) this.pause(); else this.play(); }
  seek(s: number): void {
    if (!this.mix) return;
    this.audio.currentTime = Math.max(0, Math.min(this.mix.duration, s));
    this.changed.bump();
  }
  /** The song's sections as the mix was made (seconds), from what the review sent. */
  sections(): { s: number; name: string }[] {
    const list = (this.mix?.info ?? {}).sections;
    if (!Array.isArray(list)) return [];
    return list.flatMap((x: unknown) => {
      const o = x as { s?: unknown; name?: unknown } | null;
      return o && typeof o.s === "number" && typeof o.name === "string" ? [{ s: o.s, name: o.name }] : [];
    }).sort((a, b) => a.s - b.s);
  }
}

/** The page's listen view, or null in the editor (set by main.tsx before the panels render). */
export let LISTEN: ListenPlayer | null = null;
export function setListen(p: ListenPlayer | null): void { LISTEN = p; }
