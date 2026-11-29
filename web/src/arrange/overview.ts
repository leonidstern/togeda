// The song overview above the ruler, as Live's (Leo 2026-10-28, "go"):
// the whole song with one thin line per track and its clips as bars, the
// sections, the loop, comment pins, the playhead, and boxes for what I and
// each collaborator are looking at. Drag my box sideways to scroll, up or
// down to zoom (Live), or by an edge to set the zoom; click outside it to
// go there, on a collaborator's box to see what they see; double-click to
// fit the song. Drawn with a 2D canvas, and only when something in it moved.
// As Ardour's editor summary: the tracks and clips are drawn once into an
// image kept aside, again only when they, the sections, the width or the
// song's length change; a redraw copies it and draws the loop, the comment
// pins, my box and the playhead on top. With more tracks than pixel rows,
// tracks share a row (device pixels), so every track shows.
// The strip's length is the song's or my view's end, whichever is later. It
// keeps its scale while the pointer is on it or drags it (Leo 2026-11-28,
// "acts weird"): with my view past the song, dragging the box left shrank
// the strip under it, so the box moved half as far as the pointer and the
// clips slid; an end dragged past the song grew the strip, so the box grew
// away from the pointer. It settles to the song's length once the pointer
// leaves, as Live's overview.

import { C } from "../palette";

export const OVERVIEW_H = 38;

export type OverviewData = {
  total: number;                                   // ticks across the strip
  tracks: { color: string; clips: [number, number][] }[];
  sections: [number, number][];
  loop: { s: number; e: number; on: boolean } | null;
  playhead: number;
  pins: number[];
  view: [number, number];                          // mine, in ticks
};

export type OverviewHost = {
  /** Shows ticks s to e; `keep` is the end that stays put if the zoom can't go that far. */
  setView(s: number, e: number, keep?: "s" | "e"): void;
  fit(): void;
};

const EDGE = 5; // px each side of my box's ends that resize it
const BOX = C.accent;

export class Overview {
  private c: CanvasRenderingContext2D;
  private d: OverviewData | null = null;
  private sig = "";
  private drag: { kind: "move" | "l" | "r"; x: number; view: [number, number]; total: number } | null = null;
  // The strip's length held while the pointer is on it (it only grows then), null when it's elsewhere.
  private held: number | null = null;
  // The width from a ResizeObserver: reading clientWidth each frame forced a layout after the frame's DOM writes.
  private w = 0;
  // The tracks, clips and sections at this size, and what they were drawn from.
  private base = document.createElement("canvas");
  private baseOf: { tracks: OverviewData["tracks"] | null; sections: OverviewData["sections"] | null; w: number; dpr: number; total: number; n: number } =
    { tracks: null, sections: null, w: 0, dpr: 0, total: 0, n: 0 };
  // The pins in pixels, made again only with new pins, width or length.
  private pinsOf: { pins: number[] | null; w: number; total: number; key: string } = { pins: null, w: 0, total: 0, key: "" };

  constructor(private el: HTMLCanvasElement, private h: OverviewHost) {
    this.c = el.getContext("2d")!;
    el.addEventListener("pointerdown", (e) => this.down(e));
    el.addEventListener("pointermove", (e) => this.move(e));
    el.addEventListener("pointerenter", () => { this.held ??= this.d?.total ?? null; });
    el.addEventListener("pointerleave", () => { if (!this.drag) this.held = null; });
    el.addEventListener("pointerup", (e) => this.up(e));
    el.addEventListener("pointercancel", (e) => this.up(e));
    el.addEventListener("dblclick", () => this.h.fit());
    this.w = el.clientWidth;
    new ResizeObserver(() => { this.w = el.clientWidth; }).observe(el);
  }

  private width() { return this.w; }
  private x(t: number) { return this.d ? (t / this.d.total) * this.width() : 0; }
  private t(x: number) { return this.d ? (x / this.width()) * this.d.total : 0; }

  /** Redraws when the data or the size changed. */
  draw(d: OverviewData) {
    if (this.held !== null) { this.held = Math.max(this.held, d.total); d = { ...d, total: this.held }; }
    const w = this.width(), dpr = window.devicePixelRatio || 1;
    if (!w) return;
    const px = (t: number) => Math.round((t / d.total) * w);
    const b = this.baseOf;
    if (b.tracks !== d.tracks || b.sections !== d.sections || b.w !== w || b.dpr !== dpr || b.total !== d.total) this.drawBase(d, w, dpr);
    const p = this.pinsOf;
    if (p.pins !== d.pins || p.w !== w || p.total !== d.total) this.pinsOf = { pins: d.pins, w, total: d.total, key: d.pins.map(px).join() };
    // What can be seen at this size: ticks rounded to pixels, so playing doesn't redraw every frame.
    const sig = [this.baseOf.n, px(d.playhead), d.view.map(px), d.loop && [px(d.loop.s), px(d.loop.e), d.loop.on], this.pinsOf.key].join("|");
    this.d = d;
    if (sig === this.sig) return;
    this.sig = sig;
    const c = this.c, H = OVERVIEW_H;
    c.setTransform(1, 0, 0, 1, 0, 0);
    c.drawImage(this.base, 0, 0);
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    // The loop along the top, light blue while on.
    if (d.loop && d.loop.e > d.loop.s) {
      c.fillStyle = d.loop.on ? C.selTime : C.sel;
      c.fillRect(this.x(d.loop.s), 2, this.x(d.loop.e) - this.x(d.loop.s), 2); // under my box's edge, not behind it
    }
    // Comment pins along the bottom.
    c.fillStyle = C.white;
    for (const t of d.pins) c.fillRect(Math.round(this.x(t)) - 1, H - 4, 3, 3);
    // My view.
    const a = Math.round(this.x(d.view[0])), e = Math.round(this.x(d.view[1]));
    c.fillStyle = "rgba(255,255,255,0.07)";
    c.fillRect(a, 0, Math.max(2, e - a), H);
    c.strokeStyle = BOX;
    c.lineWidth = 2;
    c.strokeRect(a + 1, 1, Math.max(2, e - a - 2), H - 2);
    // The playhead.
    c.fillStyle = C.white;
    c.fillRect(Math.round(this.x(d.playhead)), 0, 1, H);
  }

  /** The background, sections and every track's clips, into the image kept aside (and the strip's size). */
  private drawBase(d: OverviewData, w: number, dpr: number) {
    const W = Math.round(w * dpr), Hd = Math.round(OVERVIEW_H * dpr);
    for (const cv of [this.el, this.base]) if (cv.width !== W || cv.height !== Hd) { cv.width = W; cv.height = Hd; }
    this.baseOf = { tracks: d.tracks, sections: d.sections, w, dpr, total: d.total, n: this.baseOf.n + 1 };
    const c = this.base.getContext("2d")!, H = OVERVIEW_H, x = (t: number) => (t / d.total) * w;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.fillStyle = C.panel;
    c.fillRect(0, 0, w, H);
    // Sections, every other one a little lighter.
    d.sections.forEach(([s, e], i) => {
      if (i % 2) return;
      c.fillStyle = "rgba(255,255,255,0.07)";
      c.fillRect(x(s), 0, x(e) - x(s), H);
    });
    // One line per track, squeezed down to a pixel each when there are many.
    const top = 6, room = H - 11, n = d.tracks.length;
    if (n <= room) {
      const pitch = Math.max(1, Math.min(5, room / Math.max(1, n))), line = pitch >= 3 ? pitch - 1 : pitch;
      d.tracks.forEach((t, i) => {
        c.fillStyle = t.color;
        for (const [s, e] of t.clips) c.fillRect(x(s), top + i * pitch, Math.max(1, x(e) - x(s)), line);
      });
      return;
    }
    // More tracks than pixel rows: rows of device pixels, and tracks that land in one row share it.
    c.setTransform(1, 0, 0, 1, 0, 0);
    const rows = Math.floor(room * dpr), y0 = Math.round(top * dpr);
    d.tracks.forEach((t, i) => {
      const r0 = Math.floor((i * rows) / n), r1 = Math.max(r0 + 1, Math.floor(((i + 1) * rows) / n));
      c.fillStyle = t.color;
      for (const [s, e] of t.clips) c.fillRect(x(s) * dpr, y0 + r0, Math.max(1, (x(e) - x(s)) * dpr), r1 - r0);
    });
  }

  private hit(x: number): "l" | "r" | "move" | null {
    if (!this.d) return null;
    const a = this.x(this.d.view[0]), b = this.x(this.d.view[1]);
    if (Math.abs(x - a) <= EDGE && b - a > 2 * EDGE) return "l";
    if (Math.abs(x - b) <= EDGE) return "r";
    return x > a && x < b ? "move" : null;
  }

  private down(e: PointerEvent) {
    if (!this.d || e.button !== 0) return;
    const x = e.offsetX;
    let kind = this.hit(x);
    if (!kind) {
      // Elsewhere: my view, centred there. (Collaborators' views aren't drawn: Leo 2026-10-28.)
      const span = this.d.view[1] - this.d.view[0], at = this.t(x);
      this.h.setView(at - span / 2, at + span / 2);
      this.d = { ...this.d, view: [at - span / 2, at + span / 2] };
      kind = "move";
    }
    this.held = this.d.total;
    this.drag = { kind, x, view: [...this.d.view], total: this.d.total };
    this.el.setPointerCapture(e.pointerId);
  }

  private up(e: PointerEvent) {
    this.drag = null;
    // Released outside the strip (captured): it settles now, as on leaving.
    const r = this.el.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) this.held = null;
  }

  private move(e: PointerEvent) {
    if (!this.d) return;
    const g = this.drag;
    if (!g) {
      const k = this.hit(e.offsetX);
      this.el.style.cursor = k === "l" || k === "r" ? "ew-resize" : k === "move" ? "grab" : "pointer";
      return;
    }
    // In the strip's scale as the drag began: the strip grows as the box goes past the song's end,
    // and reading the new scale made the box change size while it moved (Leo 2026-10-28).
    const dt = ((e.offsetX - g.x) / this.width()) * g.total;
    // Its ends stay inside the strip too: past its end the box can't follow the pointer.
    const [s0, e0] = g.view, min = g.total / 2000;
    if (g.kind === "l") this.h.setView(Math.max(0, Math.min(s0 + dt, e0 - min)), e0, "e");
    else if (g.kind === "r") this.h.setView(s0, Math.min(g.total, Math.max(e0 + dt, s0 + min)), "s");
    else {
      // Moving keeps the box's size (Leo 2026-10-28: up and down zooming as in Live read as a bug); its edges resize it.
      // ...and stays inside the strip, which would otherwise grow and redraw the box smaller.
      const d = Math.max(-s0, Math.min(dt, Math.max(0, g.total - e0)));
      this.h.setView(s0 + d, e0 + d);
      this.el.style.cursor = "grabbing";
    }
  }
}
