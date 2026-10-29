// The song overview above the ruler, as Live's (Leo 2026-10-28, "go"):
// the whole song with one thin line per track and its clips as bars, the
// sections, the loop, comment pins, the playhead, and boxes for what I and
// each collaborator are looking at. Drag my box sideways to scroll, up or
// down to zoom (Live), or by an edge to set the zoom; click outside it to
// go there, on a collaborator's box to see what they see; double-click to
// fit the song. Drawn with a 2D canvas, and only when something in it moved.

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
  setView(s: number, e: number): void;
  fit(): void;
};

const EDGE = 5; // px each side of my box's ends that resize it
const BOX = C.accent;

export class Overview {
  private c: CanvasRenderingContext2D;
  private d: OverviewData | null = null;
  private sig = "";
  private drag: { kind: "move" | "l" | "r"; x: number; view: [number, number]; total: number } | null = null;
  // The width from a ResizeObserver: reading clientWidth each frame forced a layout after the frame's DOM writes.
  private w = 0;
  // The clips' part of the redraw test, made again only when the tracks or the width change.
  private tracksSig: { tracks: OverviewData["tracks"] | null; w: number; total: number; sig: string } = { tracks: null, w: 0, total: 0, sig: "" };

  constructor(private el: HTMLCanvasElement, private h: OverviewHost) {
    this.c = el.getContext("2d")!;
    el.addEventListener("pointerdown", (e) => this.down(e));
    el.addEventListener("pointermove", (e) => this.move(e));
    el.addEventListener("pointerup", () => { this.drag = null; });
    el.addEventListener("pointercancel", () => { this.drag = null; });
    el.addEventListener("dblclick", () => this.h.fit());
    this.w = el.clientWidth;
    new ResizeObserver(() => { this.w = el.clientWidth; }).observe(el);
  }

  private width() { return this.w; }
  private x(t: number) { return this.d ? (t / this.d.total) * this.width() : 0; }
  private t(x: number) { return this.d ? (x / this.width()) * this.d.total : 0; }

  /** Redraws when the data or the size changed. */
  draw(d: OverviewData) {
    const w = this.width(), dpr = window.devicePixelRatio || 1;
    if (!w) return;
    const px = (t: number) => Math.round((t / d.total) * w);
    // What can be seen at this size: ticks rounded to pixels, so playing doesn't redraw every frame.
    const ts = this.tracksSig;
    if (ts.tracks !== d.tracks || ts.w !== w || ts.total !== d.total)
      this.tracksSig = { tracks: d.tracks, w, total: d.total, sig: d.tracks.map((t) => [t.color, t.clips.map((c) => c.map(px))]).join("|") + JSON.stringify(d.tracks.length) };
    const sig = [w, dpr, d.total, px(d.playhead), d.view.map(px), d.loop && [px(d.loop.s), px(d.loop.e), d.loop.on],
      d.pins.map(px), d.sections.map((s) => s.map(px))].join("|") + this.tracksSig.sig;
    this.d = d;
    if (sig === this.sig) return;
    this.sig = sig;
    if (this.el.width !== Math.round(w * dpr)) { this.el.width = Math.round(w * dpr); this.el.height = Math.round(OVERVIEW_H * dpr); }
    const c = this.c, H = OVERVIEW_H;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.fillStyle = C.panel;
    c.fillRect(0, 0, w, H);
    // Sections, every other one a little lighter.
    d.sections.forEach(([s, e], i) => {
      if (i % 2) return;
      c.fillStyle = "rgba(255,255,255,0.07)";
      c.fillRect(this.x(s), 0, this.x(e) - this.x(s), H);
    });
    // One line per track, squeezed down to a pixel each when there are many.
    const top = 6, room = H - 11, n = Math.max(1, d.tracks.length);
    const pitch = Math.max(1, Math.min(5, room / n)), line = pitch >= 3 ? pitch - 1 : pitch;
    d.tracks.forEach((t, i) => {
      const y = top + i * pitch;
      if (y + line > top + room) return;
      c.fillStyle = t.color;
      for (const [s, e] of t.clips) c.fillRect(this.x(s), y, Math.max(1, this.x(e) - this.x(s)), line);
    });
    // The loop along the top, light blue while on.
    if (d.loop && d.loop.e > d.loop.s) {
      c.fillStyle = d.loop.on ? C.selTime : C.sel;
      c.fillRect(this.x(d.loop.s), 2, this.x(d.loop.e) - this.x(d.loop.s), 2); // under my box's edge, not behind it
    }
    // Comment pins along the bottom.
    c.fillStyle = C.white;
    for (const p of d.pins) c.fillRect(Math.round(this.x(p)) - 1, H - 4, 3, 3);
    // My view.
    const a = Math.round(this.x(d.view[0])), b = Math.round(this.x(d.view[1]));
    c.fillStyle = "rgba(255,255,255,0.07)";
    c.fillRect(a, 0, Math.max(2, b - a), H);
    c.strokeStyle = BOX;
    c.lineWidth = 2;
    c.strokeRect(a + 1, 1, Math.max(2, b - a - 2), H - 2);
    // The playhead.
    c.fillStyle = C.white;
    c.fillRect(Math.round(this.x(d.playhead)), 0, 1, H);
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
    this.drag = { kind, x, view: [...this.d.view], total: this.d.total };
    this.el.setPointerCapture(e.pointerId);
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
    const [s0, e0] = g.view, min = g.total / 2000;
    if (g.kind === "l") this.h.setView(Math.min(s0 + dt, e0 - min), e0);
    else if (g.kind === "r") this.h.setView(s0, Math.max(e0 + dt, s0 + min));
    else {
      // Moving keeps the box's size (Leo 2026-10-28: up and down zooming as in Live read as a bug); its edges resize it.
      // ...and stays inside the strip, which would otherwise grow and redraw the box smaller.
      const d = Math.max(-s0, Math.min(dt, Math.max(0, g.total - e0)));
      this.h.setView(s0 + d, e0 + d);
      this.el.style.cursor = "grabbing";
    }
  }
}
