// The window's player for a cut list (./cutList.ts): plays the shots straight from their files (the proxies the
// app made in Picture/Proxies when there are any, else the sources), one <video> per file, and draws the frame
// into a canvas each time it is given a time: the shots (a crossfade as two at once, fit or fill, the zoom) and
// the layers over them, with their effects, masks, mattes and blend modes. Nothing is rendered: an edit to the
// list shows on the next frame. The app draws stills and exports by the same rules (bridge mac/CutRender.mm);
// the window's grade and glow are the browser's filters, close to Core Image's, and a LUT shows only there.
import type { CodeKind } from "./codeInfo";
import { cutAt, cutLength, cutMarks, parseCut, pieceLook, placeShots, rgba, shotBox, shapeLines, textPieces, trimLines,
  type At, type CutList, type Effect, type Layer, type LayerNow, type Placed, type TextLayer } from "./cutList";

/** The canvas is at most this wide (the window shows the picture smaller than this; stills and exports use the app). */
const DRAW_W = 1280;
/** A shot starting within this many seconds has its file opened and parked on its first frame, so the cut is clean. */
const AHEAD = 3;

type Source = { el: HTMLVideoElement; url: string | null; failed: boolean };
type Img = { el: HTMLImageElement | null; url: string | null };
type G = CanvasRenderingContext2D;

const css = (c: string | undefined, fb: [number, number, number, number]) => { const [r, g, b, a] = rgba(c, fb); return `rgba(${Math.round(r * 255)},${Math.round(g * 255)},${Math.round(b * 255)},${a})`; };
const BLEND: Record<string, GlobalCompositeOperation> = { normal: "source-over", multiply: "multiply", screen: "screen", overlay: "overlay", add: "lighter" };

/** The browser's filter for a layer's blur and grade (glow, vignette and temperature are drawn on their own). */
function filterOf(fx: Effect[] | undefined, H: number): string {
  const out: string[] = [];
  for (const f of fx ?? []) {
    if (f.kind === "blur" && f.radius) out.push(`blur(${f.radius * H}px)`);
    if (f.kind === "grade") {
      if (f.exposure) out.push(`brightness(${2 ** f.exposure})`);
      if (f.contrast !== undefined && f.contrast !== 1) out.push(`contrast(${f.contrast})`);
      if (f.saturation !== undefined && f.saturation !== 1) out.push(`saturate(${f.saturation})`);
    }
  }
  return out.join(" ") || "none";
}

/** One cut list playing, with the same calls as ./codePicture.ts CodeFrame. */
export class CutPlayer {
  readonly el: HTMLDivElement;
  private readonly canvas: HTMLCanvasElement;
  private readonly g: G;
  /** Scratch canvases: a layer drawn alone (effects, masks, mattes), its matte, and a copy for adjustment layers. */
  private readonly scratch = [0, 1, 2].map(() => document.createElement("canvas"));
  private list: CutList | null = null;
  private placed: Placed[] = [];
  private sources = new Map<string, Source>();
  private images = new Map<string, Img>();
  private last: { t: number; playing: boolean } | null = null;
  onLoaded: (r: { duration: number | null; cuts: number[] | null }) => void = () => {};
  onError: (text: string) => void = () => {};

  /** `open` gives a file of the project folder's Picture/ (its proxy when `proxy` and there is one), or null. */
  constructor(private open: (name: string, proxy: boolean) => Promise<File | null>) {
    const box = this.el = document.createElement("div");
    box.className = "relative w-full h-full overflow-hidden bg-black pointer-events-none";
    const c = this.canvas = document.createElement("canvas");
    c.className = "block w-full h-full object-contain";
    box.append(c);
    this.g = c.getContext("2d")!;
  }

  size(w: number, h: number) {
    if (!w || !h) return;
    const k = Math.min(1, DRAW_W / w);
    for (const c of [this.canvas, ...this.scratch]) { c.width = Math.round(w * k); c.height = Math.round(h * k); }
    this.draw();
  }

  load(_kind: CodeKind, text: string) {
    const r = parseCut(text);
    if ("error" in r) { this.onError(r.error); return; }
    this.list = r.list;
    this.placed = placeShots(r.list);
    this.size(r.list.w, r.list.h);
    // Files nothing uses any more let go.
    const used = new Set([...r.list.shots.map((s) => s.src), ...r.list.layers.flatMap((l) => (l.kind === "image" ? [l.src] : []))]);
    for (const [name, s] of this.sources) if (!used.has(name)) { this.drop(s); this.sources.delete(name); }
    for (const [name, m] of this.images) if (!used.has(name)) { if (m.url) URL.revokeObjectURL(m.url); this.images.delete(name); }
    this.onLoaded({ duration: cutLength(r.list, this.placed), cuts: cutMarks(r.list, this.placed) });
    if (this.last) this.time(this.last.t, this.last.playing);
  }

  private source(name: string): Source {
    let s = this.sources.get(name);
    if (s) return s;
    const el = document.createElement("video");
    el.muted = true; el.playsInline = true; el.preload = "auto"; el.disablePictureInPicture = true;
    s = { el, url: null, failed: false };
    this.sources.set(name, s);
    const mine = s;
    el.addEventListener("loadeddata", () => this.draw());
    el.addEventListener("seeked", () => this.draw());
    void (async () => {
      const f = await this.open(name, true).catch(() => null) ?? await this.open(name, false).catch(() => null);
      if (this.sources.get(name) !== mine) return;
      if (!f) { mine.failed = true; this.onError(`${name} isn't in the project's Picture folder`); return; }
      mine.url = URL.createObjectURL(f);
      el.src = mine.url;
    })();
    return s;
  }
  private image(name: string): HTMLImageElement | null {
    let m = this.images.get(name);
    if (!m) {
      const mine: Img = m = { el: null, url: null };
      this.images.set(name, m);
      void this.open(name, false).catch(() => null).then((f) => {
        if (this.images.get(name) !== mine) return;
        if (!f) { this.onError(`${name} isn't in the project's Picture folder`); return; }
        const el = new Image();
        mine.url = el.src = URL.createObjectURL(f);
        el.onload = () => { mine.el = el; this.draw(); };
      });
    }
    return m.el;
  }
  private drop(s: Source) {
    s.el.pause();
    s.el.removeAttribute("src");
    s.el.load();
    if (s.url) URL.revokeObjectURL(s.url);
  }

  /** The picture at `t` seconds of the cut list: the files follow, and the frame is drawn. */
  time(t: number, playing: boolean) {
    this.last = { t, playing };
    const c = this.list;
    if (!c) return;
    const at = cutAt(c, t, this.placed), fps = c.fps;
    const live = new Set<string>();
    for (const s of at.shots) {
      const src = this.source(s.p.shot.src), el = src.el;
      live.add(s.p.shot.src);
      if (!src.url) continue;
      if (el.playbackRate !== (playing ? s.p.speed : 1)) el.playbackRate = playing ? s.p.speed : 1;
      if (playing) {
        // Played by the browser, pulled back when it drifts more than three frames (a jump, a slow start).
        if (el.paused) { el.currentTime = s.src; void el.play().catch(() => {}); }
        else if (!el.seeking && Math.abs(el.currentTime - s.src) > 3 / fps) el.currentTime = s.src;
      } else {
        if (!el.paused) el.pause();
        const target = s.src + 0.5 / fps; // the middle of the frame, so rounding never shows the one before
        if (!el.seeking && Math.abs(el.currentTime - target) > 0.5 / fps) el.currentTime = target;
      }
    }
    // The next shots: opened and parked on their first frame.
    for (const p of this.placed) {
      if (p.start <= t || p.start > t + AHEAD || live.has(p.shot.src)) continue;
      const src = this.source(p.shot.src);
      live.add(p.shot.src);
      if (src.url && !src.el.seeking && Math.abs(src.el.currentTime - p.srcIn) > 0.5 / fps) { src.el.pause(); src.el.currentTime = p.srcIn; }
    }
    for (const [name, s] of this.sources) if (!live.has(name) && !s.el.paused) s.el.pause();
    this.draw(at);
  }

  private draw(at: At | null = this.list && this.last ? cutAt(this.list, this.last.t, this.placed) : null) {
    const c = this.list, g = this.g, W = this.canvas.width, H = this.canvas.height;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.globalAlpha = 1;
    g.globalCompositeOperation = "source-over";
    g.filter = "none";
    g.fillStyle = "#000"; // ds-ok: the picture's own black, not UI
    g.fillRect(0, 0, W, H);
    if (!c || !at) return;
    for (const s of at.shots) {
      const el = this.sources.get(s.p.shot.src)?.el;
      if (!el || el.readyState < 2 || !el.videoWidth) continue;
      const [x, y, w, h] = shotBox(s.p.fit, s.scale, el.videoWidth, el.videoHeight, W, H);
      g.globalAlpha = s.opacity;
      g.drawImage(el, x, y, w, h);
    }
    g.globalAlpha = 1;
    const t = this.last?.t ?? 0;
    for (const l of at.layers) this.layer(l.l, l, l.matte, t, W, H);
  }

  /** One layer onto the frame: drawn alone first when it has effects, a mask or a matte, then composited. */
  private layer(l: Layer, now: LayerNow, matte: Layer | null, t: number, W: number, H: number) {
    const g = this.g, [one, two, copy] = this.scratch;
    const blend = BLEND[l.blend ?? "normal"];
    if (l.kind === "adjust") {
      // Everything under it, through its effects, faded in by its opacity (and only inside its mask).
      const k = copy.getContext("2d")!;
      k.globalCompositeOperation = "copy";
      k.filter = filterOf(l.fx, H);
      k.drawImage(this.canvas, 0, 0);
      k.filter = "none";
      k.globalCompositeOperation = "source-over";
      finish(k, l.fx, W, H, copy);
      if (l.mask) maskTo(k, l.mask, W, H);
      g.globalAlpha = now.opacity;
      g.globalCompositeOperation = blend;
      g.drawImage(copy, 0, 0);
      g.globalAlpha = 1;
      g.globalCompositeOperation = "source-over";
      return;
    }
    const alone = !!(l.fx?.length || l.mask || matte || l.matte);
    if (!alone) {
      g.save();
      g.globalAlpha = now.opacity;
      g.globalCompositeOperation = blend;
      this.content(g, l, now, t, W, H);
      g.restore();
      return;
    }
    const k = one.getContext("2d")!;
    k.setTransform(1, 0, 0, 1, 0, 0);
    k.clearRect(0, 0, W, H);
    this.content(k, l, now, t, W, H);
    if (l.mask) maskTo(k, l.mask, W, H);
    if (l.matte) {
      const m = two.getContext("2d")!;
      m.setTransform(1, 0, 0, 1, 0, 0);
      m.clearRect(0, 0, W, H);
      if (matte) { const mn = cutAtLayer(this.list!, matte, t); m.globalAlpha = mn.opacity; this.content(m, matte, mn, t, W, H); m.globalAlpha = 1; }
      k.setTransform(1, 0, 0, 1, 0, 0);
      k.globalCompositeOperation = l.matte === "alpha" ? "destination-in" : "destination-out";
      k.drawImage(two, 0, 0);
      k.globalCompositeOperation = "source-over";
    }
    g.save();
    g.globalAlpha = now.opacity;
    g.globalCompositeOperation = blend;
    g.filter = filterOf(l.fx, H);
    g.drawImage(one, 0, 0);
    g.filter = "none";
    // Glow: the layer blurred, added over itself.
    for (const f of l.fx ?? []) if (f.kind === "glow") {
      g.globalCompositeOperation = "lighter";
      g.globalAlpha = now.opacity * Math.min(1, f.amount ?? 0.8);
      g.filter = `blur(${(f.radius ?? 0.02) * H}px)`;
      g.drawImage(one, 0, 0);
      g.filter = "none";
    }
    g.restore();
  }

  /** A layer's own drawing at its place, rotation and scale (opacity and blend are the caller's). */
  private content(g: G, l: Layer, now: LayerNow, t: number, W: number, H: number) {
    g.save();
    g.translate(now.x * W, now.y * H);
    g.rotate((now.rotation * Math.PI) / 180);
    g.scale(now.scale, now.scale);
    if (l.kind === "box") {
      const w = l.w * W, h = l.h * H, [ax, ay] = l.anchor ?? [0, 0];
      g.fillStyle = css(l.color, [0, 0, 0, 1]);
      g.beginPath();
      g.roundRect(-ax * w, -ay * h, w, h, (l.round ?? 0) * H);
      g.fill();
    } else if (l.kind === "text") drawText(g, l, H, t - l.from);
    else if (l.kind === "shape") {
      const lines = shapeLines(l, W, H);
      if (l.fill) {
        g.fillStyle = css(l.fill, [1, 1, 1, 1]);
        g.beginPath();
        for (const q of lines) { g.moveTo(q.pts[0], q.pts[1]); for (let k = 2; k < q.pts.length; k += 2) g.lineTo(q.pts[k], q.pts[k + 1]); g.closePath(); }
        g.fill("evenodd");
      }
      if (l.stroke) {
        g.strokeStyle = css(l.stroke, [1, 1, 1, 1]);
        g.lineWidth = (l.width ?? 0.005) * H;
        g.lineJoin = g.lineCap = "round";
        g.beginPath();
        for (const p of trimLines(lines, now.trim[0], now.trim[1])) { g.moveTo(p[0], p[1]); for (let k = 2; k < p.length; k += 2) g.lineTo(p[k], p[k + 1]); }
        g.stroke();
      }
    } else if (l.kind === "image") {
      const img = this.image(l.src);
      if (img?.naturalWidth) {
        const w = l.w * W, h = (w * img.naturalHeight) / img.naturalWidth, [ax, ay] = l.anchor ?? [0.5, 0.5];
        g.drawImage(img, -ax * w, -ay * h, w, h);
      }
    }
    g.restore();
  }

  close() {
    for (const s of this.sources.values()) this.drop(s);
    this.sources.clear();
    for (const m of this.images.values()) if (m.url) URL.revokeObjectURL(m.url);
    this.images.clear();
    this.el.remove();
  }
}

const cutAtLayer = (c: CutList, l: Layer, t: number) => {
  const found = cutAt({ ...c, layers: [{ ...l, matte: undefined }] }, t, []).layers[0];
  return found ?? { x: 0, y: 0, scale: 1, rotation: 0, opacity: 0, trim: [0, 1] as [number, number] };
};

/** Keeps only what's inside (or with invert, outside) the mask in `k`'s picture. */
function maskTo(k: G, m: NonNullable<Layer["mask"]>, W: number, H: number) {
  k.save();
  k.setTransform(1, 0, 0, 1, 0, 0);
  k.globalCompositeOperation = m.invert ? "destination-out" : "destination-in";
  k.fillStyle = "#000"; // ds-ok: a mask's paint, only its alpha counts
  k.beginPath();
  if (m.shape === "ellipse") k.ellipse((m.x + m.w / 2) * W, (m.y + m.h / 2) * H, (m.w / 2) * W, (m.h / 2) * H, 0, 0, 2 * Math.PI);
  else k.rect(m.x * W, m.y * H, m.w * W, m.h * H);
  k.fill();
  k.restore();
}

/** What the browser's filter can't do: temperature (a warm or cool wash), vignette and glow, drawn over `k`'s picture. */
function finish(k: G, fx: Effect[] | undefined, W: number, H: number, src: HTMLCanvasElement) {
  for (const f of fx ?? []) {
    if (f.kind === "grade" && f.temperature) {
      k.save();
      k.globalCompositeOperation = "soft-light";
      k.globalAlpha = Math.abs(f.temperature) * 0.5;
      k.fillStyle = f.temperature > 0 ? "#ff8a00" : "#0070ff"; // ds-ok: the grade's warm and cool tints, part of the picture
      k.fillRect(0, 0, W, H);
      k.restore();
    }
    if (f.kind === "vignette") {
      const r = Math.hypot(W, H) / 2, gr = k.createRadialGradient(W / 2, H / 2, r * 0.45, W / 2, H / 2, r);
      gr.addColorStop(0, "rgba(0,0,0,0)");
      gr.addColorStop(1, `rgba(0,0,0,${Math.min(1, f.amount ?? 0.6)})`);
      k.save();
      k.fillStyle = gr;
      k.fillRect(0, 0, W, H);
      k.restore();
    }
    if (f.kind === "glow") {
      k.save();
      k.globalCompositeOperation = "lighter";
      k.globalAlpha = Math.min(1, f.amount ?? 0.8);
      k.filter = `blur(${(f.radius ?? 0.02) * H}px)`;
      k.drawImage(src, 0, 0);
      k.restore();
    }
  }
}

/**
 * A text layer around (0, 0): lines centered on it top to bottom, aligned left, center or right of it, piece by
 * piece when it is animated. The same rules as the app's drawing (bridge mac/CutRender.mm drawText).
 */
export function drawText(g: G, l: TextLayer, H: number, u: number) {
  const px = (l.size ?? 0.06) * H, lh = px * 1.2;
  g.font = `${l.weight === "regular" ? 400 : 500} ${px}px Inter, -apple-system, "Helvetica Neue", sans-serif`;
  g.textBaseline = "middle";
  g.textAlign = "left";
  const lines = l.text.split("\n"), align = l.align ?? "center";
  const widths = lines.map((s) => g.measureText(s).width), maxW = Math.max(...widths), top = -((lines.length - 1) * lh) / 2;
  const left = (i: number) => (align === "left" ? 0 : align === "right" ? -widths[i] : -widths[i] / 2);
  if (l.box) {
    const pad = px / 3, bx = align === "left" ? 0 : align === "right" ? -maxW : -maxW / 2;
    g.fillStyle = css(l.box, [0, 0, 0, 0.6]);
    g.fillRect(bx - pad, top - px / 2 - pad, maxW + 2 * pad, (lines.length - 1) * lh + px + 2 * pad);
  }
  g.fillStyle = css(l.color, [1, 1, 1, 1]);
  const base = g.globalAlpha;
  for (const p of textPieces(l, u)) {
    const look = pieceLook(l.anim, p.inAmt, p.outAmt);
    if (look.opacity <= 0) continue;
    const before = g.measureText(lines[p.line].slice(0, p.start)).width, w = g.measureText(p.text).width;
    const cx = left(p.line) + before + w / 2 + look.dx * px, cy = top + p.line * lh + look.dy * px;
    g.save();
    g.globalAlpha = base * look.opacity;
    g.translate(cx, cy);
    g.scale(look.scale, look.scale);
    g.fillText(p.text, -w / 2, 0);
    g.restore();
  }
}
