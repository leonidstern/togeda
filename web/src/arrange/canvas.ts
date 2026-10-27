// Arrangement canvas on Skia CanvasKit (WebGL2, ENG-101): ruler, lanes,
// clips with waveforms, take lanes, loop, markers, playheads, collaborators'
// cursors and selections. The shell builds a Scene; this draws it and answers
// hit tests (ENG-107). Waveform paths are cached per clip and zoom, so scroll
// and playback only re-issue draws (toward ENG-105, ENG-106).
//
// For now CanvasKit is driven from TypeScript; moving the drawing into
// render.wasm (C++ against Skia) is a later step of ENG-101.

import CanvasKitInit, { type Canvas, type CanvasKit, type Font, type GrDirectContext, type Paint, type Path, type Surface } from "canvaskit-wasm";
import ckWasm from "canvaskit-wasm/bin/canvaskit.wasm?url";
import { C } from "../palette";
import { SIZE } from "../ui/sizes";

/** As tall as the bar above the track headers (the bar size token). */
export const RULER_H = SIZE.bar;
const MARKERS_H = 18;
const CLIP_HEAD = 15;
const EDGE_PX = 6;

export type Row = { key: string; kind: "track" | "lane" | "master"; trackId: string; laneId?: string; y: number; h: number; color: string };
export type DrawClip = {
  key: string; clipId: string; row: number; s: number; e: number; name: string; color: string;
  muted: boolean; pending: boolean;
  /** Audio overview for the waveform: peaks, frames per peak, and the source frame at `s`. */
  wave: { peaks: Float32Array; perPeak: number; frameAtS: number; framesPerTick: number; gain: number } | null;
  ring: string | null; tag: { text: string; color: string } | null;
  dim?: boolean;                                   // take-lane clip
  highlights?: { s: number; e: number; label: string }[]; // used parts of a take lane
  editable: boolean;                               // comp pieces are not dragged
  top?: boolean;                                   // being dragged: drawn over the others (N3)
};
export type Scene = {
  rows: Row[]; clips: DrawClip[];
  ticksPerBeat: number; ticksPerBar: number;
  markers: { tick: number; name: string }[];
  loop: { on: boolean; s: number; e: number };
  playhead: number;
  others: { tick: number; color: string; initial: string }[];
  cursors: { tick: number; y: number; color: string; name: string }[];
  ghosts: { row: number; s: number; e: number; color: string }[];
  accent: string;
  dropRow: number | null;
  /** While moving or trimming (C3): a line at the edge that snaps and a tag with where it is. */
  guide: { tick: number; row: number; text: string } | null;
  /** A take being recorded: drawn from where it started to the playhead (F4). */
  recording: { row: number; s: number } | null;
};
export type View = { pxPerTick: number; scrollTick: number; scrollY: number; width: number; height: number };
export type Hit =
  | { area: "markers" | "bars"; tick: number }
  | { area: "lane"; tick: number; row: number | null; clip: DrawClip | null; part: "body" | "left" | "right" | null };

const hex = (ck: CanvasKit, c: string, a = 1) => {
  const n = parseInt(c.slice(1), 16);
  return ck.Color((n >> 16) & 255, (n >> 8) & 255, n & 255, a);
};

export class ArrangeCanvas {
  private surface: Surface | null = null;
  /** One GL context for the canvas's life; each resize makes only a new surface. */
  private gr: GrDirectContext | null = null;
  private noGl = false;
  private paint: Paint;
  private font: Font;
  private smallFont: Font;
  private waves = new Map<string, { sig: string; px: number; path: Path }>();
  // While the zoom changes, waveforms are stretched from their last build and
  // rebuilt once it settles (S5: rebuilding every path each frame of a zoom).
  private zoomPx = 0;
  private zoomAt = 0;
  private settle: number | null = null;
  /** Asked for a redraw once a zoom has settled. */
  onSettled: () => void = () => {};
  private dpr = 1;
  private constructor(private ck: CanvasKit, private el: HTMLCanvasElement, typeface: ArrayBuffer) {
    this.paint = new ck.Paint();
    this.paint.setAntiAlias(true);
    const face = ck.Typeface.MakeTypefaceFromData(typeface);
    this.font = new ck.Font(face, 11);
    this.smallFont = new ck.Font(face, 10);
  }

  static async create(el: HTMLCanvasElement): Promise<ArrangeCanvas> {
    const [ck, font] = await Promise.all([
      CanvasKitInit({ locateFile: () => ckWasm }),
      fetch("/fonts/Inter-Medium.ttf").then((r) => r.arrayBuffer()),
    ]);
    return new ArrangeCanvas(ck, el, font);
  }

  resize(width: number, height: number) {
    this.dpr = window.devicePixelRatio || 1;
    this.el.width = Math.round(width * this.dpr);
    this.el.height = Math.round(height * this.dpr);
    this.el.style.width = `${width}px`;
    this.el.style.height = `${height}px`;
    this.surface?.delete();
    this.surface = null;
    if (!this.gr && !this.noGl) {
      const gl = this.ck.GetWebGLContext(this.el);
      this.gr = gl ? this.ck.MakeWebGLContext(gl) : null;
      this.noGl = !this.gr;
    }
    this.surface = (this.gr && this.ck.MakeOnScreenGLSurface(this.gr, this.el.width, this.el.height, this.ck.ColorSpace.SRGB))
      ?? this.ck.MakeSWCanvasSurface(this.el);
  }

  // ---------- Hit testing (ENG-107) ----------

  hit(scene: Scene, view: View, x: number, y: number): Hit {
    const tick = view.scrollTick + x / view.pxPerTick;
    if (y < MARKERS_H) return { area: "markers", tick };
    if (y < RULER_H) return { area: "bars", tick };
    const ly = y - RULER_H + view.scrollY;
    const row = scene.rows.findIndex((r) => ly >= r.y && ly < r.y + r.h);
    if (row < 0) return { area: "lane", tick, row: null, clip: null, part: null };
    // Topmost first: later clips draw on top.
    for (let i = scene.clips.length - 1; i >= 0; i--) {
      const c = scene.clips[i];
      if (c.row !== row || tick < c.s || tick > c.e) continue;
      const x0 = (c.s - view.scrollTick) * view.pxPerTick, x1 = (c.e - view.scrollTick) * view.pxPerTick;
      const w = x1 - x0;
      const edge = Math.min(EDGE_PX, w / 4);
      const part = x - x0 < edge ? "left" : x1 - x < edge ? "right" : "body";
      return { area: "lane", tick, row, clip: c, part };
    }
    return { area: "lane", tick, row, clip: null, part: null };
  }

  // ---------- Drawing ----------

  draw(scene: Scene, view: View) {
    const s = this.surface;
    if (!s) return;
    if (view.pxPerTick !== this.zoomPx) { this.zoomPx = view.pxPerTick; this.zoomAt = performance.now(); }
    const c = s.getCanvas();
    c.save();
    c.scale(this.dpr, this.dpr);
    c.clear(hex(this.ck, C.arrange));
    this.drawLanes(c, scene, view);
    this.drawRuler(c, scene, view);
    this.drawOverlay(c, scene, view);
    c.restore();
    s.flush();
  }

  private x(view: View, tick: number) { return (tick - view.scrollTick) * view.pxPerTick; }

  private gridStep(scene: Scene, view: View): { minor: number; major: number } {
    const barPx = scene.ticksPerBar * view.pxPerTick;
    if (barPx < 24) return { minor: scene.ticksPerBar * 4, major: scene.ticksPerBar * 16 };
    if (barPx < 60) return { minor: scene.ticksPerBar, major: scene.ticksPerBar * 4 };
    const beatPx = scene.ticksPerBeat * view.pxPerTick;
    if (beatPx < 40) return { minor: scene.ticksPerBeat, major: scene.ticksPerBar };
    return { minor: scene.ticksPerBeat / 4, major: scene.ticksPerBar };
  }

  private drawLanes(c: Canvas, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint;
    const top = RULER_H, w = view.width;
    c.save();
    c.clipRect(ck.LTRBRect(0, top, w, view.height), ck.ClipOp.Intersect, false);
    c.translate(0, top - view.scrollY);
    const visibleTop = view.scrollY, visibleBottom = view.scrollY + view.height - top;
    const { minor, major } = this.gridStep(scene, view);
    const t0 = Math.floor(view.scrollTick / minor) * minor;
    const t1 = view.scrollTick + w / view.pxPerTick;

    for (const [i, r] of scene.rows.entries()) {
      if (r.y + r.h < visibleTop || r.y > visibleBottom) continue;
      p.setStyle(ck.PaintStyle.Fill);
      p.setColor(hex(ck, scene.dropRow === i ? C.drop : r.kind === "lane" ? C.lane : r.kind === "master" ? C.master : C.track));
      c.drawRect(ck.XYWHRect(0, r.y, w, r.h), p);
      for (let t = t0; t <= t1; t += minor) {
        const x = Math.round(this.x(view, t)) + 0.5;
        p.setColor(hex(ck, Math.abs(t % major) < 1e-6 ? C.bar : C.beat));
        c.drawRect(ck.XYWHRect(x, r.y, 1, r.h), p);
      }
      p.setColor(hex(ck, r.kind === "lane" ? C.master : C.line));
      c.drawRect(ck.XYWHRect(0, r.y + r.h - 1, w, 1), p);
    }
    // Space under the last row.
    const last = scene.rows[scene.rows.length - 1];
    const below = last ? last.y + last.h : 0;
    if (scene.dropRow === scene.rows.length) {
      p.setColor(hex(ck, C.drop));
      c.drawRect(ck.XYWHRect(0, below, w, 64), p);
    }

    // Dragged clips last, so they show over what they would cover (N3).
    for (const clip of scene.clips.some((c) => c.top) ? [...scene.clips.filter((c) => !c.top), ...scene.clips.filter((c) => c.top)] : scene.clips) {
      const r = scene.rows[clip.row];
      if (!r || r.y + r.h < visibleTop || r.y > visibleBottom) continue;
      const x0 = this.x(view, clip.s), x1 = this.x(view, clip.e);
      if (x1 < 0 || x0 > w) continue;
      this.drawClip(c, clip, r, x0, x1, view);
    }
    for (const g of scene.ghosts) {
      // Past the last row: a drop that makes a new track.
      const r = scene.rows[g.row] ?? (g.row === scene.rows.length ? { y: below, h: 64 } : null);
      if (!r) continue;
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(2);
      p.setColor(hex(ck, g.color));
      const dash = ck.PathEffect.MakeDash([6, 4]);
      p.setPathEffect(dash);
      c.drawRRect(ck.RRectXY(ck.LTRBRect(this.x(view, g.s), r.y + 3, this.x(view, g.e), r.y + r.h - 3), 5, 5), p);
      p.setPathEffect(null);
      dash.delete();
    }
    p.setStyle(ck.PaintStyle.Fill);
    const rc = scene.recording, rcr = rc && scene.rows[rc.row];
    if (rc && rcr && scene.playhead > rc.s) {
      const x0 = this.x(view, rc.s), x1 = this.x(view, scene.playhead);
      const rr = ck.RRectXY(ck.LTRBRect(x0, rcr.y + 3, x1, rcr.y + rcr.h - 3), 5, 5);
      p.setColor(hex(ck, C.red, 0.28));
      c.drawRRect(rr, p);
      p.setColor(hex(ck, C.red));
      c.drawRect(ck.LTRBRect(x0, rcr.y + 3, x1, rcr.y + 3 + CLIP_HEAD), p);
      p.setColor(hex(ck, C.text));
      this.text(c, "Recording", Math.max(x0, 0) + 6, rcr.y + 14, x1 - Math.max(x0, 0) - 12, this.smallFont);
    }
    const g = scene.guide, gr = g && scene.rows[g.row];
    if (g && gr) {
      const x = Math.round(this.x(view, g.tick)) + 0.5;
      p.setColor(hex(ck, scene.accent, 0.9));
      c.drawRect(ck.XYWHRect(x - 0.5, visibleTop, 1, visibleBottom - visibleTop), p);
      const tw = this.width(g.text, this.smallFont) + 12;
      const tx = Math.max(2, Math.min(w - tw - 2, x + 4)), ty = Math.max(visibleTop + 2, gr.y - 16);
      p.setColor(hex(ck, C.ink, 0.92));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(tx, ty, tw, 15), 4, 4), p);
      p.setColor(hex(ck, C.text));
      c.drawText(g.text, tx + 6, ty + 11, p, this.smallFont);
    }
    c.restore();
  }

  private wavePath(clip: DrawClip, width: number, height: number, view: View): { path: Path; sx: number } | null {
    const wv = clip.wave;
    if (!wv || width < 2 || height < 4) return null;
    const sig = `${clip.s}|${clip.e}|${wv.frameAtS}|${height}|${wv.peaks.length}|${wv.gain}`;
    const cached = this.waves.get(clip.key);
    if (cached && cached.sig === sig) {
      if (cached.px === view.pxPerTick) return { path: cached.path, sx: 1 };
      if (performance.now() - this.zoomAt < 200) {
        this.settle ??= window.setTimeout(() => { this.settle = null; this.onSettled(); }, 220);
        return { path: cached.path, sx: view.pxPerTick / cached.px };
      }
    }
    cached?.path.delete();
    const ck = this.ck;
    const b = new ck.PathBuilder();
    const mid = height / 2;
    const framesPerPx = wv.framesPerTick / view.pxPerTick;
    const cols = Math.min(Math.ceil(width), 20000);
    const top: number[] = [];
    for (let x = 0; x <= cols; x++) {
      const f0 = wv.frameAtS + x * framesPerPx, f1 = f0 + Math.max(framesPerPx, wv.perPeak);
      let m = 0;
      for (let i = Math.floor(f0 / wv.perPeak); i < Math.ceil(f1 / wv.perPeak) && i < wv.peaks.length; i++) {
        if (i >= 0 && wv.peaks[i] > m) m = wv.peaks[i];
      }
      top.push(Math.min(1, m * wv.gain) * mid * 0.95);
    }
    b.moveTo(0, mid - top[0]);
    for (let x = 1; x <= cols; x++) b.lineTo(x, mid - top[x]);
    for (let x = cols; x >= 0; x--) b.lineTo(x, mid + top[x]);
    b.close();
    const path = b.detachAndDelete();
    this.waves.set(clip.key, { sig, px: view.pxPerTick, path });
    return { path, sx: 1 };
  }

  private drawClip(c: Canvas, clip: DrawClip, r: Row, x0: number, x1: number, view: View) {
    const ck = this.ck, p = this.paint;
    const y0 = r.y + 3, y1 = r.y + r.h - 3;
    const lane = r.kind === "lane";
    const head = lane ? 0 : CLIP_HEAD;
    const rect = ck.LTRBRect(x0, y0, x1, y1);
    const rr = ck.RRectXY(rect, 5, 5);
    p.setStyle(ck.PaintStyle.Fill);
    const a = clip.muted ? 0.4 : 1;
    c.save();
    c.clipRRect(rr, ck.ClipOp.Intersect, true);
    if (clip.top) { p.setColor(hex(ck, C.track)); c.drawRect(rect, p); } // hides what it covers
    if (clip.pending) {
      p.setColor(hex(ck, C.section));
      c.drawRect(rect, p);
      p.setColor(hex(ck, C.marker));
      for (let x = Math.floor(x0 / 12) * 12 - (y1 - y0); x < x1; x += 12) {
        const path = this.poly([x, y1, x + 6, y1, x + 6 + (y1 - y0), y0, x + (y1 - y0), y0]);
        c.drawPath(path, p);
        path.delete();
      }
    } else {
      p.setColor(hex(ck, clip.color, (clip.dim ? 0.1 : 0.26) * a));
      c.drawRect(rect, p);
    }
    for (const h of clip.highlights ?? []) {
      p.setColor(hex(ck, clip.color, 0.3));
      c.drawRect(ck.LTRBRect(this.x(view, h.s), y0, this.x(view, h.e), y1), p);
    }
    const wave = this.wavePath(clip, x1 - x0, y1 - y0 - head, view);
    if (wave) {
      const { path, sx } = wave;
      c.save();
      c.translate(x0, y0 + head);
      c.scale(sx, 1);
      p.setColor(hex(ck, clip.color, (clip.dim ? 0.35 : 0.9) * a));
      c.drawPath(path, p);
      if (clip.highlights?.length) {
        for (const h of clip.highlights) {
          c.save();
          c.clipRect(ck.LTRBRect((this.x(view, h.s) - x0) / sx, 0, (this.x(view, h.e) - x0) / sx, y1 - y0), ck.ClipOp.Intersect, false);
          p.setColor(hex(ck, clip.color, 0.95));
          c.drawPath(path, p);
          c.restore();
        }
      }
      c.restore();
    }
    // The name stays at the visible left edge when the clip starts offscreen (C2).
    const nx = Math.max(x0, 0);
    if (head) {
      p.setColor(clip.pending ? hex(ck, C.ctl) : hex(ck, clip.color, clip.muted ? 0.35 : 1));
      c.drawRect(ck.LTRBRect(x0, y0, x1, y0 + head), p);
      p.setColor(hex(ck, clip.pending || clip.muted ? C.text : C.ink));
      this.text(c, clip.pending ? `Waiting for audio · ${clip.name}` : clip.name, nx + 6, y0 + 11, x1 - nx - 12, this.smallFont);
    } else if (!clip.highlights?.length) {
      p.setColor(hex(ck, C.text, 0.75));
      this.text(c, clip.name, nx + 6, y0 + 12, x1 - nx - 12, this.font);
    }
    for (const h of clip.highlights ?? []) {
      const hx = Math.max(x0, this.x(view, h.s)) + 4;
      const label = `Used in ${h.label}`;
      const tw = this.width(label, this.smallFont) + 20;
      p.setColor(hex(ck, C.ink, 0.85));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(hx, y0 + 3, tw, 15), 7.5, 7.5), p);
      p.setColor(hex(ck, C.green));
      c.drawCircle(hx + 8, y0 + 10.5, 3, p);
      p.setColor(hex(ck, C.text));
      this.text(c, label, hx + 15, y0 + 14, tw, this.smallFont);
    }
    c.restore();
    if (clip.ring) {
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(2);
      p.setColor(hex(ck, clip.ring));
      c.drawRRect(ck.RRectXY(ck.LTRBRect(x0 + 1, y0 + 1, x1 - 1, y1 - 1), 5, 5), p);
      p.setStyle(ck.PaintStyle.Fill);
    }
    if (clip.tag) {
      const tw = this.width(clip.tag.text, this.smallFont) + 12;
      p.setColor(hex(ck, clip.tag.color));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x1 - tw, y0, tw, 15), 5, 5), p);
      p.setColor(hex(ck, C.ink));
      this.text(c, clip.tag.text, x1 - tw + 6, y0 + 11, tw, this.smallFont);
    }
  }

  private drawRuler(c: Canvas, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint, w = view.width;
    p.setStyle(ck.PaintStyle.Fill);
    p.setColor(hex(ck, C.ruler));
    c.drawRect(ck.XYWHRect(0, 0, w, MARKERS_H), p);
    p.setColor(hex(ck, C.markers));
    c.drawRect(ck.XYWHRect(0, MARKERS_H, w, RULER_H - MARKERS_H), p);
    p.setColor(hex(ck, C.line));
    c.drawRect(ck.XYWHRect(0, RULER_H - 1, w, 1), p);

    // Loop brace (local, PUX-76).
    if (scene.loop.e > scene.loop.s) {
      p.setColor(scene.loop.on ? hex(ck, scene.accent, 0.85) : hex(ck, C.tickBar));
      c.drawRRect(ck.RRectXY(ck.LTRBRect(this.x(view, scene.loop.s), MARKERS_H + 1, this.x(view, scene.loop.e), MARKERS_H + 5), 2, 2), p);
    }
    // Bar numbers.
    const { minor } = this.gridStep(scene, view);
    const step = scene.ticksPerBar * Math.max(1, Math.ceil(36 / (scene.ticksPerBar * view.pxPerTick)));
    const t0 = Math.floor(view.scrollTick / minor) * minor;
    const t1 = view.scrollTick + w / view.pxPerTick;
    for (let t = t0; t <= t1; t += minor) {
      const x = Math.round(this.x(view, t)) + 0.5;
      const isBar = Math.abs(t % scene.ticksPerBar) < 1e-6;
      p.setColor(hex(ck, isBar ? C.tickBar : C.tick));
      c.drawRect(ck.XYWHRect(x, isBar ? MARKERS_H + 6 : RULER_H - 6, 1, isBar ? RULER_H - MARKERS_H - 6 : 5), p);
    }
    for (let t = Math.floor(view.scrollTick / step) * step; t <= t1; t += step) {
      if (t < 0) continue;
      p.setColor(hex(ck, C.text2));
      c.drawText(String(Math.round(t / scene.ticksPerBar) + 1), this.x(view, t) + 4, RULER_H - 9, p, this.smallFont);
    }
    // Markers (PUX-77) as pills.
    for (const m of scene.markers) {
      const x = this.x(view, m.tick);
      if (x > w) continue;
      const tw = this.width(m.name, this.smallFont) + 12;
      if (x + tw < 0) continue;
      p.setColor(hex(ck, C.marker));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x + 1, 2, tw, 14), 7, 7), p);
      p.setColor(hex(ck, C.text));
      c.drawText(m.name, x + 7, 13, p, this.smallFont);
    }
    // Others' playheads on the ruler only (PUX-44).
    for (const o of scene.others) {
      const x = this.x(view, o.tick);
      if (x < 0 || x > w) continue;
      p.setColor(hex(ck, o.color));
      c.drawRect(ck.XYWHRect(x, MARKERS_H, 2, RULER_H - MARKERS_H), p);
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x + 3, MARKERS_H, 11, 11), 3, 3), p);
      p.setColor(hex(ck, C.ink));
      c.drawText(o.initial, x + 5, MARKERS_H + 9, p, this.smallFont);
    }
  }

  private drawOverlay(c: Canvas, scene: Scene, view: View) {
    const ck = this.ck, p = this.paint;
    p.setStyle(ck.PaintStyle.Fill);
    // My playhead.
    const px = Math.round(this.x(view, scene.playhead)) + 0.5;
    if (px >= 0 && px <= view.width) {
      p.setColor(hex(ck, C.white));
      const tri = this.poly([px - 5, MARKERS_H, px + 5, MARKERS_H, px, MARKERS_H + 7]);
      c.drawPath(tri, p);
      tri.delete();
      const last = scene.rows[scene.rows.length - 1];
      const bottom = Math.min(view.height, RULER_H - view.scrollY + (last ? last.y + last.h : 0));
      c.drawRect(ck.LTRBRect(px - 0.5, MARKERS_H, px + 0.5, Math.max(RULER_H, bottom)), p);
    }
    // Collaborators' cursors (PUX-41).
    for (const u of scene.cursors) {
      const x = this.x(view, u.tick), y = RULER_H + u.y - view.scrollY;
      if (x < 0 || x > view.width || y < RULER_H || y > view.height) continue;
      const arrow = this.poly([x, y, x + 12, y + 6.5, x + 6.5, y + 8, x + 4, y + 14]);
      p.setColor(hex(ck, u.color));
      c.drawPath(arrow, p);
      p.setStyle(ck.PaintStyle.Stroke);
      p.setStrokeWidth(1.2);
      p.setColor(hex(ck, C.white));
      c.drawPath(arrow, p);
      p.setStyle(ck.PaintStyle.Fill);
      arrow.delete();
      const tw = this.width(u.name, this.smallFont) + 14;
      p.setColor(hex(ck, u.color));
      c.drawRRect(ck.RRectXY(ck.XYWHRect(x + 10, y + 13, tw, 17), 8.5, 8.5), p);
      p.setColor(hex(ck, C.ink));
      c.drawText(u.name, x + 17, y + 25, p, this.smallFont);
    }
  }

  /** Closed polygon from flat x,y pairs; caller deletes it. */
  private poly(xy: number[]): Path {
    const b = new this.ck.PathBuilder();
    b.moveTo(xy[0], xy[1]);
    for (let i = 2; i < xy.length; i += 2) b.lineTo(xy[i], xy[i + 1]);
    b.close();
    return b.detachAndDelete();
  }

  private width(text: string, font: Font): number {
    const ids = font.getGlyphIDs(text);
    let w = 0;
    for (const v of font.getGlyphWidths(ids)) w += v;
    return w;
  }

  /** Draws text cut to maxWidth with an ellipsis. */
  private text(c: Canvas, text: string, x: number, y: number, maxWidth: number, font: Font) {
    if (maxWidth < 8) return;
    let t = text;
    if (this.width(t, font) > maxWidth) {
      while (t.length > 1 && this.width(t + "…", font) > maxWidth) t = t.slice(0, -1);
      t += "…";
    }
    c.drawText(t, x, y, this.paint, font);
  }
}
