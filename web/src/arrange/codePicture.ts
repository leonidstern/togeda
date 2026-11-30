// The frame that plays a code picture (see codeInfo.ts for what the files are).
import { z } from "zod/mini";
import type { CodeKind } from "./codeInfo";

export { CODE_MAX, codeKind, isCodeName, readCode } from "./codeInfo";
export type { CodeInfo, CodeKind } from "./codeInfo";

const fromFrame = z.discriminatedUnion("togeda", [
  z.object({ togeda: z.literal("ready") }),
  z.object({ togeda: z.literal("loaded"), duration: z.nullable(z.optional(z.number())), cuts: z.nullable(z.optional(z.array(z.number()).check(z.maxLength(5000)))) }),
  z.object({ togeda: z.literal("error"), text: z.string().check(z.maxLength(400)) }),
]);

/** One sandboxed frame that plays a code picture at the time it is given. */
export class CodeFrame {
  /** What goes where the picture shows: the frame inside, laid out at the code's own size and scaled to fit. */
  readonly el: HTMLDivElement;
  private readonly frame: HTMLIFrameElement;
  private readonly fit: ResizeObserver;
  private w = 0;
  private h = 0;
  private ready = false;
  private pending: { kind: CodeKind; code: string } | null = null;
  private sent = -1;
  private sentPlaying = false;
  private last: { t: number; playing: boolean } | null = null;
  private doc = "";
  private loaded = false;
  /** What the code reported once it ran: its length and cut marks, when it says. */
  onLoaded: (r: { duration: number | null; cuts: number[] | null }) => void = () => {};
  onError: (text: string) => void = () => {};

  /** `w`×`h`: the code's own size (its viewBox, togeda:size): a page made for 1920×1080 lays out at that size, then scales. */
  constructor(w = 0, h = 0) {
    const box = this.el = document.createElement("div");
    box.className = "relative w-full h-full overflow-hidden bg-black pointer-events-none";
    const f = this.frame = document.createElement("iframe");
    box.append(f);
    // Scripts, but not this page's origin: the code can't reach Togeda, the account or its storage.
    f.setAttribute("sandbox", "allow-scripts");
    f.setAttribute("referrerpolicy", "no-referrer");
    f.setAttribute("title", "Picture");
    f.tabIndex = -1;
    this.fit = new ResizeObserver(() => this.place());
    this.fit.observe(box);
    this.size(w, h);
    const runtime = `${location.origin}/picture-frame.js`;
    // No network: only the frame's own script, and what the code carries inline (blob: and data: URLs).
    const csp = `default-src 'none'; script-src ${runtime} blob:; style-src 'unsafe-inline' data: blob:; img-src data: blob:; font-src data: blob:; media-src data: blob:`;
    f.srcdoc = this.doc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><script src="${runtime}"></script></head><body style="margin:0;background:#000"></body></html>`;
    addEventListener("message", this.listen);
  }

  /** The code's own size; 0×0 fills the box. A live reload that changes it calls this again. */
  size(w: number, h: number) {
    const f = this.frame;
    this.w = w > 0 && h > 0 ? w : 0;
    this.h = this.w ? h : 0;
    if (this.w) {
      f.className = "absolute left-0 top-0 block border-0 bg-black origin-top-left";
      f.style.width = `${this.w}px`;
      f.style.height = `${this.h}px`;
    } else {
      f.className = "block w-full h-full border-0 bg-black";
      f.style.width = f.style.height = f.style.transform = "";
    }
    this.place();
  }
  /** Fit (letterboxed, as a video shows) in the box, at whatever size the window is. */
  private place() {
    const box = this.el, f = this.frame, w = this.w, h = this.h;
    const bw = box.clientWidth, bh = box.clientHeight;
    if (!w || !bw || !bh) return;
    const s = Math.min(bw / w, bh / h);
    f.style.transform = `translate(${(bw - w * s) / 2}px, ${(bh - h * s) / 2}px) scale(${s})`;
  }

  private listen = (e: MessageEvent) => {
    if (e.source !== this.frame.contentWindow) return;
    const m = fromFrame.safeParse(e.data);
    if (!m.success) return;
    const d = m.data;
    if (d.togeda === "ready") {
      this.ready = true;
      this.sent = -1;
      if (this.pending) {
        this.post({ togeda: "load", ...this.pending });
        this.loaded = true;
        if (this.last) this.time(this.last.t, this.last.playing);
      }
    } else if (d.togeda === "loaded") this.onLoaded({ duration: d.duration ?? null, cuts: d.cuts ?? null });
    else this.onError(d.text);
  };
  private post(m: object) { this.frame.contentWindow?.postMessage(m, "*"); }

  /** Plays `code` (again: the frame starts over, then goes to the last time it was given). */
  load(kind: CodeKind, code: string) {
    this.pending = { kind, code };
    this.sent = -1;
    if (!this.loaded) { if (this.ready) { this.post({ togeda: "load", kind, code }); this.loaded = true; } return; }
    // Again: a fresh document, so the code's own declarations, timers and onFrame callbacks start over
    // (a classic script's `const` can't run twice in one page). Ready loads it and goes to the last time.
    this.ready = false;
    this.loaded = false;
    this.frame.srcdoc = this.doc;
  }
  /** The picture at `t` seconds of the code's own clock; sent only when it changed. */
  time(t: number, playing: boolean) {
    this.last = { t, playing };
    if (!this.ready || !this.pending) return;
    if (Math.abs(t - this.sent) < 1e-4 && playing === this.sentPlaying) return;
    this.sent = t;
    this.sentPlaying = playing;
    this.post({ togeda: "time", t, playing });
  }
  close() { removeEventListener("message", this.listen); this.fit?.disconnect(); this.el.remove(); }
}
