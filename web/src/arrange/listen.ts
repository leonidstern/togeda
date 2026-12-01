// The listen view (Leo 2026-11-30, "lets say that browser will be now just for
// listening mostly or reviewing", "do it" on B2): in a browser a project opens
// as a player first. One mix plays through the browser's own <audio> (no
// engine, no tracks loading), with the project's comments, versions and Notes
// beside it (./ui/Listen.tsx draws it; ./collab.ts is the same as the editor's).
// A browser only listens and comments; Open in Togeda is the way to edit (Edit
// in Browser was removed 2026-11-30). The Togeda window always opens the
// editor: making is the app's job.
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
import { peaksOf, sectionsOf } from "../review/data";
import { signal } from "../ui/store";

export type ListenMix = NonNullable<z.output<typeof newestMixReply>["mix"]>;

/** The local stack: the only place a dev user's editor is allowed (a production address with ?dev_user= still listens). */
function localStack(): boolean {
  const h = location.hostname;
  return h === "localhost" || h === "127.0.0.1" || h === "[::1]" || h.endsWith(".localhost");
}

/**
 * Whether this page is the listen view. A browser always listens (Leo 2026-11-30, "1,2" on the Wasm picks: Edit in
 * Browser is gone, no address parameter or stored key opens the editor). Never in the Togeda window, a review or a
 * version's preview. TEST ONLY: a dev user (`?dev_user=`, the local stack's sign-in, on localhost only) keeps the
 * editor, because the local e2e tests drive it; there `?listen` shows this view. The arguments after `o` are kept for
 * main.tsx's callers (the early ask before the project is known); the answer is the same.
 */
export function listenFirst(_project: string | null, o: { review: boolean; version: string | null; dev: boolean }, _peek = false): boolean {
  if (inApp || o.review || o.version) return false;
  if (o.dev && localStack()) return new URL(location.href).searchParams.has("listen");
  return true;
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
        this.peaks = peaksOf(r.mix);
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
  sections(): { s: number; name: string }[] { return sectionsOf({ info: this.mix?.info ?? null }); }
}

/** The page's listen view, or null in the editor (set by main.tsx before the panels render). */
export let LISTEN: ListenPlayer | null = null;
export function setListen(p: ListenPlayer | null): void { LISTEN = p; }
