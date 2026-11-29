// Animation and code as the picture (Leo 2026-11-29, "what about svg animation
// and code", recs 14-17 of the picture pins page). An animated .svg (SMIL or
// CSS) or an .html page (CSS, Web Animations, GSAP, canvas reading
// togeda.time) is the picture track's video. Its text is in the project
// (model.ts videoCode, a LoroText per cut), so it goes to everyone the project
// is shared with and into the .togeda, and an edit to it (in an editor, by an
// agent's `togeda picture --attach`) reloads the picture on the same frame.
//
// It plays in a sandboxed iframe: no allow-same-origin, so it is another
// origin with no access to this page, the account or its storage; a
// Content-Security-Policy in the frame lets it load nothing from the network.
// The frame's script (public/picture-frame.js) pauses every animation and sets
// it to the time this page sends each frame.

import { z } from "zod/mini";

/** The largest code picture kept in a project: 2 MB of text (pictures and fonts inline as data: URLs count). */
export const CODE_MAX = 2_000_000;
export type CodeKind = "svg" | "html";
/** What a code file says about itself: its length, size, frame rate and cut marks, where it declares them. */
export type CodeInfo = { kind: CodeKind; dur: number; w: number; h: number; fps: number; cuts: number[]; text: string };

export const isCodeName = (name: string) => /\.(svg|html?)$/i.test(name);
export const codeKind = (name: string): CodeKind => (/\.svg$/i.test(name) ? "svg" : "html");

const num = (v: string | null | undefined) => { const n = Number(v); return Number.isFinite(n) && n > 0 ? n : null; };
const cutsOf = (v: string | null | undefined) => (v ? v.split(/[\s,]+/).map(Number).filter((x) => Number.isFinite(x) && x > 0).sort((a, b) => a - b) : []);
/** An element's attributes from its start tag's text (`<svg viewBox="0 0 10 10" data-cuts="1 2">`). */
function attrs(tag: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const m of tag.matchAll(/([\w:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/g)) out.set(m[1].toLowerCase(), m[2] ?? m[3] ?? m[4] ?? "");
  return out;
}
const tags = (text: string, name: string) => [...text.matchAll(new RegExp(`<${name}\\b[^>]*>`, "gi"))].map((m) => attrs(m[0]));
/** Seconds from a SMIL clock value: "2s", "500ms", "1.5min", "0:01:30", plain seconds. */
function clock(v: string | undefined): number | null {
  if (!v) return null;
  const m = /^\s*([\d.]+)\s*(ms|s|min|h)?\s*$/.exec(v);
  if (m) return Number(m[1]) * ({ ms: 0.001, s: 1, min: 60, h: 3600 }[m[2] ?? "s"] ?? 1);
  const c = /^\s*(?:(\d+):)?(\d+):([\d.]+)\s*$/.exec(v);
  return c ? Number(c[1] ?? 0) * 3600 + Number(c[2]) * 60 + Number(c[3]) : null;
}
/** The longest SMIL animation (begin + dur × repeats) when every one ends; null when one repeats forever or none does. */
function smilEnd(text: string): number | null {
  let end = 0;
  for (const name of ["animate", "animateTransform", "animateMotion", "set"]) for (const a of tags(text, name)) {
    if (a.get("repeatcount") === "indefinite" || a.get("repeatdur") === "indefinite") continue;
    const d = clock(a.get("dur")), b = clock(a.get("begin")) ?? 0;
    if (d !== null) end = Math.max(end, b + d * (num(a.get("repeatcount")) ?? 1));
  }
  return end > 0 ? end : null;
}

/**
 * Reads a code picture's text: <meta name="togeda:duration|fps|size|cuts"> in an HTML page, or data-duration,
 * data-fps, data-size and data-cuts on the root (<html> or the first <svg>); an SVG's size from its viewBox or width
 * and height. A length not given comes from SMIL animations that end, else 30 seconds (the frame says more once it
 * ran: CSS and script animations). Plain text matching, so the command line reads it the same way.
 */
export function readCode(name: string, text: string): CodeInfo | { error: string } {
  if (text.length > CODE_MAX) return { error: `it's ${(text.length / 1e6).toFixed(1)} MB of text, and a code picture can be at most 2 MB` };
  const kind = codeKind(name);
  const svg = tags(text, "svg")[0];
  if (kind === "svg" && !svg) return { error: "it isn't an SVG file" };
  const root = kind === "svg" ? svg : tags(text, "html")[0] ?? new Map<string, string>();
  const metas = new Map(tags(text, "meta").flatMap((m) => (m.get("name")?.startsWith("togeda:") ? [[m.get("name")!.slice(7), m.get("content") ?? ""] as const] : [])));
  const data = (n: string) => root.get(`data-${n}`) ?? svg?.get(`data-${n}`);
  const get = (n: string) => metas.get(n) ?? data(n);
  let w = 0, h = 0;
  const size = /^(\d+)\s*[x×]\s*(\d+)$/.exec(get("size") ?? "");
  if (size) { w = Number(size[1]); h = Number(size[2]); }
  if (!w && svg) {
    const vb = (svg.get("viewbox") ?? "").trim().split(/[\s,]+/).map(Number);
    if (vb.length === 4 && vb[2] > 0 && vb[3] > 0) { w = vb[2]; h = vb[3]; }
    else { w = num(svg.get("width")?.replace(/px$/, "")) ?? 0; h = num(svg.get("height")?.replace(/px$/, "")) ?? 0; }
  }
  if (!w || !h) { w = 1920; h = 1080; }
  // Even sizes at most 4096 a side, keeping the shape (the timeline and the window expect a video's numbers).
  const k = Math.min(1, 4096 / Math.max(w, h));
  w = Math.max(2, Math.round((w * k) / 2) * 2); h = Math.max(2, Math.round((h * k) / 2) * 2);
  const dur = Math.min(86400, num(get("duration")) ?? smilEnd(text) ?? 30);
  const fps = Math.min(120, Math.max(10, num(get("fps")) ?? 30));
  return { kind, dur, w, h, fps, cuts: cutsOf(get("cuts")).filter((c) => c < dur), text };
}

const fromFrame = z.discriminatedUnion("togeda", [
  z.object({ togeda: z.literal("ready") }),
  z.object({ togeda: z.literal("loaded"), duration: z.nullable(z.optional(z.number())), cuts: z.nullable(z.optional(z.array(z.number()).check(z.maxLength(5000)))) }),
  z.object({ togeda: z.literal("error"), text: z.string().check(z.maxLength(400)) }),
]);

/** One sandboxed frame that plays a code picture at the time it is given. */
export class CodeFrame {
  readonly el: HTMLIFrameElement;
  private ready = false;
  private pending: { kind: CodeKind; code: string } | null = null;
  private sent = -1;
  private sentPlaying = false;
  /** What the code reported once it ran: its length and cut marks, when it says. */
  onLoaded: (r: { duration: number | null; cuts: number[] | null }) => void = () => {};
  onError: (text: string) => void = () => {};

  constructor() {
    const f = this.el = document.createElement("iframe");
    // Scripts, but not this page's origin: the code can't reach Togeda, the account or its storage.
    f.setAttribute("sandbox", "allow-scripts");
    f.setAttribute("referrerpolicy", "no-referrer");
    f.setAttribute("title", "Picture");
    f.tabIndex = -1;
    f.className = "block w-full h-full border-0 bg-black pointer-events-none";
    const runtime = `${location.origin}/picture-frame.js`;
    // No network: only the frame's own script, and what the code carries inline (blob: and data: URLs).
    const csp = `default-src 'none'; script-src ${runtime} blob:; style-src 'unsafe-inline' data: blob:; img-src data: blob:; font-src data: blob:; media-src data: blob:`;
    f.srcdoc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><script src="${runtime}"></script></head><body style="margin:0;background:#000"></body></html>`;
    addEventListener("message", this.listen);
  }

  private listen = (e: MessageEvent) => {
    if (e.source !== this.el.contentWindow) return;
    const m = fromFrame.safeParse(e.data);
    if (!m.success) return;
    const d = m.data;
    if (d.togeda === "ready") {
      this.ready = true;
      if (this.pending) this.post({ togeda: "load", ...this.pending });
      this.sent = -1;
    } else if (d.togeda === "loaded") this.onLoaded({ duration: d.duration ?? null, cuts: d.cuts ?? null });
    else this.onError(d.text);
  };
  private post(m: object) { this.el.contentWindow?.postMessage(m, "*"); }

  /** Plays `code` (again: the frame starts over, then goes to the last time it was given). */
  load(kind: CodeKind, code: string) {
    this.pending = { kind, code };
    this.sent = -1;
    if (this.ready) this.post({ togeda: "load", kind, code });
  }
  /** The picture at `t` seconds of the code's own clock; sent only when it changed. */
  time(t: number, playing: boolean) {
    if (!this.ready || !this.pending) return;
    if (Math.abs(t - this.sent) < 1e-4 && playing === this.sentPlaying) return;
    this.sent = t;
    this.sentPlaying = playing;
    this.post({ togeda: "time", t, playing });
  }
  close() { removeEventListener("message", this.listen); this.el.remove(); }
}
