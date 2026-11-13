// More senses for a reader that can't see the screen (Leo 2026-11-13, "goal
// to make blind claude better than with eyes", picks 2-5 of the universal
// senses): what any web app gets from the browser's own APIs, no pixels, no
// recordings, nothing typed. Like the rest of trace/, nothing here imports
// from a Togeda page.
//
// - watchTiming(): how long a key or click took to show anything (the
//   browser's Event Timing: waiting, running, painting) and the script that
//   held it (Long Animation Frames); stutter while dragging; freezes with the
//   script in them. Chromium has all of it; elsewhere watchSlow stays.
// - The draw sense: what each canvas drew in a sampled frame, by kind of
//   shape, fill or line, color and where, and the words it wrote (numbers as
//   they are, other words hidden until a bundle is made). Canvas 2D is
//   watched by itself; a CanvasKit app hands its CanvasKit over once
//   (watchCanvasKit). drawLines() writes it as text for the layout.

import { drawnWord, hexOf, parseColor, type Trace } from "./trace";
import { nameOf, pressName, regionOf } from "./browser";

// ---------- Timing ----------

type Script = { invoker?: string; sourceURL?: string; sourceFunctionName?: string; sourceCharPosition?: number; duration: number };
type FrameEntry = PerformanceEntry & { blockingDuration?: number; scripts?: Script[] };
type EventEntry = PerformanceEntry & { interactionId?: number; processingStart: number; processingEnd: number; target?: Node | null };

/** The script that ran longest in some long frames: "fill canvas.ts:1234 from FrameRequestCallback". */
function topScript(list: FrameEntry[]): string | undefined {
  let best: Script | undefined;
  for (const f of list) for (const s of f.scripts ?? []) if (!best || s.duration > best.duration) best = s;
  if (!best) return undefined;
  const file = (best.sourceURL ?? "").split(/[?#]/)[0].split("/").pop()?.replace(/-[\w-]{6,}(?=\.\w+$)/, "") ?? "";
  const invoker = (best.invoker ?? "").replace(/#[\w-]{12,}/g, "#…").slice(0, 60);
  return `${best.sourceFunctionName || "?"}${file ? ` ${file}${best.sourceCharPosition && best.sourceCharPosition > 0 ? `:${best.sourceCharPosition}` : ""}` : ""}${invoker ? ` from ${invoker}` : ""}`.slice(0, 140);
}

/**
 * Lag, stutter and freezes, as lines: "lag press #split 640ms wait 20 run
 * 580 paint 40 in fill canvas.ts:88" (a key or click that took 200 ms or more
 * to show anything), "stutter 8 frames over 50 ms in a 2 s drag", "slow
 * 420ms in …" (a freeze nobody's key or click was waiting on).
 */
export function watchTiming(t: Trace, minMs = 200): () => void {
  if (typeof PerformanceObserver === "undefined") return () => {};
  const types = PerformanceObserver.supportedEntryTypes ?? [];
  if (!types.includes("long-animation-frame") && !types.includes("event")) return () => {};
  const at = (ms: number) => Math.round(performance.timeOrigin + ms);
  const frames: FrameEntry[] = []; // long frames, the last 60
  const waits: { from: number; to: number }[] = []; // interactions told as lag lines, so a freeze inside one isn't said twice
  const stops: (() => void)[] = [];
  const during = (from: number, to: number) => frames.filter((f) => f.startTime < to && f.startTime + f.duration > from);

  if (types.includes("long-animation-frame")) {
    const po = new PerformanceObserver((list) => {
      for (const e of list.getEntries() as FrameEntry[]) {
        frames.push(e);
        if (frames.length > 60) frames.shift();
        if (e.duration < minMs) continue;
        // Said as a freeze only if no key or click was waiting on it (that one's lag line says it); event entries come a moment later.
        setTimeout(() => {
          if (waits.some((w) => w.from < e.startTime + e.duration && w.to > e.startTime)) return;
          t.event("slow", { ms: Math.round(e.duration), in: topScript([e]) }, at(e.startTime));
        }, 1000);
      }
    });
    po.observe({ type: "long-animation-frame", buffered: false });
    stops.push(() => po.disconnect());
  }

  if (types.includes("event")) {
    const pending = new Map<number, EventEntry>(); // per interaction: its longest event (keydown and keyup, pointerdown and click share one)
    let timer = 0;
    const tell = () => {
      timer = 0;
      for (const e of pending.values()) {
        waits.push({ from: e.startTime, to: e.startTime + e.duration });
        if (waits.length > 30) waits.shift();
        const el = e.target instanceof Element ? e.target.closest("[id],button,[role]") ?? e.target : null;
        const what = el ? pressName(el) : "";
        t.event("lag", {
          on: `${e.name}${what ? ` ${what}` : ""}`, ms: Math.round(e.duration),
          wait: Math.round(e.processingStart - e.startTime), run: Math.round(e.processingEnd - e.processingStart),
          paint: Math.max(0, Math.round(e.startTime + e.duration - e.processingEnd)),
          in: topScript(during(e.startTime, e.startTime + e.duration)),
        }, at(e.startTime));
      }
      pending.clear();
    };
    const po = new PerformanceObserver((list) => {
      for (const e of list.getEntries() as EventEntry[]) {
        if (!e.interactionId || e.duration < minMs) continue;
        const had = pending.get(e.interactionId);
        if (!had || e.duration > had.duration) pending.set(e.interactionId, e);
      }
      if (pending.size && !timer) timer = window.setTimeout(tell, 100);
    });
    po.observe({ type: "event", durationThreshold: Math.max(16, minMs - 16), buffered: false } as PerformanceObserverInit);
    stops.push(() => { po.disconnect(); clearTimeout(timer); });
  }

  // Stutter: a drag (pointer down to up, 300 ms or more) with three or more frames over 50 ms.
  let down: { at: number; on: string } | null = null;
  const onDown = (e: PointerEvent) => {
    const el = e.target instanceof Element ? e.target.closest("[id]") ?? e.target : null;
    down = { at: performance.now(), on: el ? (el.tagName === "CANVAS" ? nameOf(el) : pressName(el)) : "" };
  };
  const onUp = () => {
    const d = down;
    down = null;
    if (!d || performance.now() - d.at < 300) return;
    const end = performance.now();
    setTimeout(() => {
      const long = during(d.at, end).filter((f) => f.duration > 50);
      if (long.length < 3) return;
      t.event("stutter", { on: d.on || undefined, n: long.length, secs: Math.round((end - d.at) / 100) / 10, worst: Math.round(Math.max(...long.map((f) => f.duration))), in: topScript(long) }, at(d.at));
    }, 500);
  };
  addEventListener("pointerdown", onDown, true);
  addEventListener("pointerup", onUp, true);
  stops.push(() => { removeEventListener("pointerdown", onDown, true); removeEventListener("pointerup", onUp, true); });
  return () => { for (const s of stops) s(); };
}

// ---------- The draw sense ----------

/** One sampled frame of one canvas: shapes grouped by kind, fill or line, and color, each with how many and the box they cover; the words it wrote and where. */
type Group = { n: number; box: [number, number, number, number] | null; ys: [number, number][] };
type Drawn = { at: number; n: number; groups: Map<string, Group>; words: { x: number; y: number; w: string }[] };
const drawn = new WeakMap<object, Drawn>(); // per canvas element (or a CanvasKit surface's element)
const canvases = new Set<WeakRef<HTMLCanvasElement>>();
const remember = (el: HTMLCanvasElement, d: Drawn) => {
  if (!drawn.has(el)) canvases.add(new WeakRef(el));
  drawn.set(el, d);
};
const fresh = (): Drawn => ({ at: Date.now(), n: 0, groups: new Map(), words: [] });
const grow = (d: Drawn, key: string, b: [number, number, number, number] | null) => {
  d.n++;
  let g = d.groups.get(key);
  if (!g) { if (d.groups.size >= 400) return; g = { n: 0, box: null, ys: [] }; d.groups.set(key, g); }
  g.n++;
  if (!b) return;
  g.box = g.box ? [Math.min(g.box[0], b[0]), Math.min(g.box[1], b[1]), Math.max(g.box[2], b[2]), Math.max(g.box[3], b[3])] : b;
  // the rows they're in (spans of height that touch merge): which rows have one and which don't
  const hit = g.ys.find((y) => b[1] <= y[1] + 1 && b[3] >= y[0] - 1);
  if (hit) { hit[0] = Math.min(hit[0], b[1]); hit[1] = Math.max(hit[1], b[3]); } else if (g.ys.length < 24) g.ys.push([b[1], b[3]]);
};
const word = (d: Drawn, text: string, x: number, y: number) => { if (d.words.length < 400 && text.trim()) d.words.push({ x, y, w: text.trim() }); };

/** Words written on a canvas that isn't on screen (a label made once, then drawn as an image), so the image's words are known where it's drawn. */
const textOf = new WeakMap<object, { w: string; color: string }[]>();
const imageText = new WeakMap<object, { w: string; color: string }>();

/**
 * Canvas 2D, watched once for the whole page: every canvas's words are kept
 * for the images made from it; in a sampled frame (one every 3 s) each
 * on-screen canvas's fills, lines, images and words are counted with their
 * colors and boxes. Off a sampled frame a draw costs one extra check.
 */
export function watchCanvas2D(every = 3000): () => void {
  if (typeof CanvasRenderingContext2D === "undefined") return () => {};
  let wantAt = 0;
  const P = CanvasRenderingContext2D.prototype as unknown as Record<string, (...a: unknown[]) => unknown>;
  const was: Record<string, (...a: unknown[]) => unknown> = {};
  let on: Map<HTMLCanvasElement, Drawn> | null = null; // the sampled frame going on, per canvas
  const frame = () => {
    if (Date.now() < wantAt) return;
    wantAt = Date.now() + every;
    on = new Map();
    requestAnimationFrame(() => setTimeout(() => {
      // what each canvas drew in that frame (only canvases on screen that drew)
      for (const [el, d] of on ?? []) if (d.n) remember(el, d);
      on = null;
    }, 0));
  };
  const tick = () => { frame(); raf = requestAnimationFrame(tick); };
  let raf = requestAnimationFrame(tick);
  const rec = (ctx: CanvasRenderingContext2D) => {
    if (!on) return null;
    const el = ctx.canvas;
    if (!(el instanceof HTMLCanvasElement) || !el.isConnected) return null;
    let d = on.get(el);
    if (!d) on.set(el, (d = fresh()));
    return d;
  };
  const boxIn = (ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number): [number, number, number, number] => {
    const m = ctx.getTransform(), el = ctx.canvas as HTMLCanvasElement, r = el.getBoundingClientRect();
    const sx = r.width / (el.width || 1), sy = r.height / (el.height || 1);
    const xs = [x, x + w].flatMap((px) => [y, y + h].map((py) => m.a * px + m.c * py + m.e)), ys = [x, x + w].flatMap((px) => [y, y + h].map((py) => m.b * px + m.d * py + m.f));
    return [r.left + Math.min(...xs) * sx, r.top + Math.min(...ys) * sy, r.left + Math.max(...xs) * sx, r.top + Math.max(...ys) * sy];
  };
  const style = (s: unknown) => (typeof s === "string" ? (() => { const c = parseColor(s) ?? hexToRgb(s); return c ? hexOf(c.map((v, i) => (i === 3 ? v * 255 : v))) : s.slice(0, 24); })() : "gradient");
  const wrap = (name: string, f: (ctx: CanvasRenderingContext2D, a: unknown[]) => void) => {
    const orig = P[name];
    if (typeof orig !== "function") return;
    was[name] = orig;
    P[name] = function (this: CanvasRenderingContext2D, ...a: unknown[]) {
      try { f(this, a); } catch { /* a trace that fails mustn't break drawing */ }
      return orig.apply(this, a);
    };
  };
  wrap("fillRect", (c, a) => { const d = rec(c); if (d) grow(d, `fill rect ${style(c.fillStyle)}`, boxIn(c, +a[0]!, +a[1]!, +a[2]!, +a[3]!)); });
  wrap("strokeRect", (c, a) => { const d = rec(c); if (d) grow(d, `line rect ${style(c.strokeStyle)}`, boxIn(c, +a[0]!, +a[1]!, +a[2]!, +a[3]!)); });
  wrap("fill", (c) => { const d = rec(c); if (d) grow(d, `fill path ${style(c.fillStyle)}`, null); });
  wrap("stroke", (c) => { const d = rec(c); if (d) grow(d, `line path ${style(c.strokeStyle)}`, null); });
  wrap("drawImage", (c, a) => {
    const d = rec(c);
    if (!d) return;
    const n = a.length, b = n >= 9 ? boxIn(c, +a[5]!, +a[6]!, +a[7]!, +a[8]!) : n >= 5 ? boxIn(c, +a[1]!, +a[2]!, +a[3]!, +a[4]!) : null;
    grow(d, "image", b);
  });
  const text = (stroke: boolean) => (c: CanvasRenderingContext2D, a: unknown[]) => {
    const s = String(a[0] ?? "");
    // every canvas's last words, for an image made from it (a label drawn once, then as a picture)
    const list = textOf.get(c.canvas) ?? [];
    list.push({ w: s, color: style(stroke ? c.strokeStyle : c.fillStyle) });
    if (list.length > 4) list.shift();
    textOf.set(c.canvas, list);
    const d = rec(c);
    if (!d) return;
    const b = boxIn(c, +a[1]!, +a[2]!, 0, 0);
    grow(d, `${stroke ? "line" : "fill"} text ${style(stroke ? c.strokeStyle : c.fillStyle)}`, null);
    word(d, s, b[0], b[1]);
  };
  wrap("fillText", text(false));
  wrap("strokeText", text(true));
  return () => { cancelAnimationFrame(raf); for (const [k, f] of Object.entries(was)) P[k] = f; };
}
const hexToRgb = (s: string): [number, number, number, number] | null => {
  const m = s.match(/^#([0-9a-f]{3,8})$/i);
  if (!m) return null;
  const h = m[1].length <= 4 ? [...m[1]].map((x) => x + x).join("") : m[1];
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16), h.length === 8 ? parseInt(h.slice(6, 8), 16) / 255 : 1];
};

/**
 * A CanvasKit app (Skia in WebAssembly, drawing with WebGL) hands its
 * CanvasKit over once. A frame is a surface's getCanvas() to its flush();
 * one every 3 s is sampled: each shape's kind, fill or line (from the
 * paint's setStyle), color (the paint's) and box (through the canvas's
 * matrix, in window px), and the words of images made from Canvas 2D
 * labels, or of drawText.
 */
export function watchCanvasKit(ck: any, every = 3000): () => void {
  if (!ck?.Canvas?.prototype || ck.__traced) return () => {};
  ck.__traced = true;
  let wantAt = 0;
  const C = ck.Canvas.prototype, S = ck.Surface?.prototype, Pt = ck.Paint?.prototype;
  const undo: (() => void)[] = [];
  const patch = (proto: any, name: string, make: (orig: (...a: any[]) => any) => (...a: any[]) => any) => {
    const orig = proto?.[name];
    if (typeof orig !== "function") return;
    proto[name] = make(orig);
    undo.push(() => { proto[name] = orig; });
  };
  const patchK = (name: string, make: (orig: (...a: any[]) => any) => (...a: any[]) => any) => {
    const orig = ck[name];
    if (typeof orig !== "function") return;
    ck[name] = make(orig);
    undo.push(() => { ck[name] = orig; });
  };
  // Which element each surface draws into.
  const elOf = new WeakMap<object, HTMLCanvasElement>(), glEl = new Map<number, HTMLCanvasElement>();
  const asEl = (x: unknown) => (typeof x === "string" ? document.getElementById(x) : x) as HTMLCanvasElement | null;
  patchK("GetWebGLContext", (o) => function (this: any, el: unknown, ...a: any[]) { const h = o.call(this, el, ...a); const e = asEl(el); if (e && typeof h === "number") glEl.set(h, e); return h; });
  patchK("MakeWebGLContext", (o) => function (this: any, h: number, ...a: any[]) { const gr = o.call(this, h, ...a); const e = glEl.get(h); if (gr && e) elOf.set(gr, e); return gr; });
  patchK("MakeOnScreenGLSurface", (o) => function (this: any, gr: object, ...a: any[]) { const s = o.call(this, gr, ...a); const e = gr && elOf.get(gr); if (s && e) elOf.set(s, e); return s; });
  for (const name of ["MakeWebGLCanvasSurface", "MakeSWCanvasSurface", "MakeCanvasSurface"])
    patchK(name, (o) => function (this: any, el: unknown, ...a: any[]) { const s = o.call(this, el, ...a); const e = asEl(el); if (s && e) elOf.set(s, e); return s; });
  // Words of an image made from a Canvas 2D label.
  patchK("MakeImageFromCanvasImageSource", (o) => function (this: any, src: object, ...a: any[]) {
    const img = o.call(this, src, ...a);
    const w = textOf.get(src);
    if (img && w?.length) { imageText.set(img, w[w.length - 1]); textOf.delete(src); }
    return img;
  });
  // Fill or line, kept on the paint.
  const stroke = ck.PaintStyle?.Stroke;
  patch(Pt, "setStyle", (o) => function (this: any, s: any) { this.__line = s === stroke || s?.value === stroke?.value; return o.call(this, s); });

  let cur: { d: Drawn; el: HTMLCanvasElement | null; canvas: any } | null = null;
  patch(S, "getCanvas", (o) => function (this: any) {
    const c = o.call(this);
    if (!cur && Date.now() >= wantAt) { wantAt = Date.now() + every; cur = { d: fresh(), el: elOf.get(this) ?? null, canvas: c }; }
    return c;
  });
  patch(S, "flush", (o) => function (this: any, ...a: any[]) {
    if (cur && (!cur.el || elOf.get(this) === cur.el)) { if (cur.el && cur.d.n) remember(cur.el, cur.d); cur = null; }
    return o.call(this, ...a);
  });
  /** A box in the canvas's own units, through its matrix, in window px. */
  const place = (canvas: any, l: number, t: number, r: number, b: number): [number, number, number, number] | null => {
    const el = cur?.el;
    if (!el) return null;
    const m = canvas.getTotalMatrix?.() as number[] | undefined;
    const er = el.getBoundingClientRect(), sx = er.width / (el.width || 1), sy = er.height / (el.height || 1);
    const tx = (x: number, y: number) => (m ? [m[0] * x + m[1] * y + m[2], m[3] * x + m[4] * y + m[5]] : [x, y]);
    const pts = [tx(l, t), tx(r, t), tx(l, b), tx(r, b)];
    return [er.left + Math.min(...pts.map((p) => p[0])) * sx, er.top + Math.min(...pts.map((p) => p[1])) * sy, er.left + Math.max(...pts.map((p) => p[0])) * sx, er.top + Math.max(...pts.map((p) => p[1])) * sy];
  };
  const color = (paint: any) => { try { const c = paint?.getColor?.(); if (!c) return "?"; return paint.getShader?.() ? "shader" : hexOf(c, 1); } catch { return "?"; } };
  const kind = (paint: any) => (paint?.__line ? "line" : "fill");
  const shape = (name: string, what: string, boxOf: (a: any[]) => [number, number, number, number] | null, paintAt: (a: any[]) => any) =>
    patch(C, name, (o) => function (this: any, ...a: any[]) {
      // a busy frame: past 2000 shapes only counted, so a sampled frame stays cheap
      if (cur && cur.d.n >= 2000) cur.d.n++;
      else if (cur) try {
        const p = paintAt(a), b = boxOf(a);
        grow(cur.d, `${kind(p)} ${what} ${color(p)}`, b ? place(this, ...b) : null);
      } catch { /* never break drawing */ }
      return o.apply(this, a);
    });
  const r4 = (r: ArrayLike<number>): [number, number, number, number] => [r[0], r[1], r[2], r[3]];
  shape("drawRect", "rect", (a) => r4(a[0]), (a) => a[1]);
  shape("drawRRect", "rounded rect", (a) => r4(a[0]), (a) => a[1]);
  shape("drawDRRect", "ring", (a) => r4(a[0]), (a) => a[2]);
  shape("drawOval", "oval", (a) => r4(a[0]), (a) => a[1]);
  shape("drawCircle", "circle", (a) => [a[0] - a[2], a[1] - a[2], a[0] + a[2], a[1] + a[2]], (a) => a[3]);
  shape("drawLine", "line", (a) => [Math.min(a[0], a[2]), Math.min(a[1], a[3]), Math.max(a[0], a[2]), Math.max(a[1], a[3])], (a) => a[4]);
  shape("drawPath", "path", (a) => { const b = a[0]?.getBounds?.(); return b ? r4(b) : null; }, (a) => a[1]);
  shape("drawVertices", "mesh", (a) => { const b = a[0]?.bounds?.(); return b ? r4(b) : null; }, (a) => a[2]);
  shape("drawArc", "arc", (a) => r4(a[0]), (a) => a[4]);
  shape("drawPoints", "points", () => null, (a) => a[2]);
  // Images, and the words of the ones made from labels.
  const image = (name: string, dst: (a: any[]) => [number, number, number, number] | null) =>
    patch(C, name, (o) => function (this: any, ...a: any[]) {
      if (cur) try {
        const b = dst(a), w = imageText.get(a[0]), p = b ? place(this, ...b) : null;
        if (w !== undefined) { grow(cur.d, `text ${w.color}`, p); if (p) word(cur.d, w.w, p[0], p[3]); }
        else grow(cur.d, "image", p);
      } catch { /* never break drawing */ }
      return o.apply(this, a);
    });
  image("drawImage", (a) => { const i = a[0]; return [a[1], a[2], a[1] + (i?.width?.() ?? 0), a[2] + (i?.height?.() ?? 0)]; });
  image("drawImageRect", (a) => r4(a[2]));
  image("drawImageRectOptions", (a) => r4(a[2]));
  image("drawImageRectCubic", (a) => r4(a[2]));
  patch(C, "drawText", (o) => function (this: any, ...a: any[]) {
    if (cur) try { const p = place(this, a[1], a[2], a[1], a[2]); grow(cur.d, `fill text ${color(a[3])}`, null); if (p) word(cur.d, String(a[0]), p[0], p[1]); } catch { /* never break drawing */ }
    return o.apply(this, a);
  });
  patch(C, "drawParagraph", (o) => function (this: any, ...a: any[]) { if (cur) grow(cur.d, "paragraph", null); return o.apply(this, a); });
  return () => { for (const u of undo.reverse()) u(); ck.__traced = false; };
}

const px = (n: number) => Math.round(n);
/**
 * What the canvases on screen drew in their last sampled frame, as lines
 * for the layout: "canvas #timeline 0,52 1440x700, 3 s before: 1204 shapes",
 * then its groups, most first ("fill rect #2c2c2e ×120 in 0,52 1440x700",
 * "line path #8e8e93 ×38 in …"), then its words by row, left to right
 * ("words y 61: 1 5 9 13"), where words other than numbers wait as ‹…› for
 * the bundle to hide or show (canvasWords).
 */
export function drawLines(maxGroups = 30, maxRows = 14): string[] {
  const out: string[] = [];
  for (const ref of canvases) {
    const el = ref.deref();
    if (!el) { canvases.delete(ref); continue; }
    const d = drawn.get(el);
    const r = el.getBoundingClientRect();
    if (!d || !el.isConnected || r.width < 8 || r.height < 8) continue;
    const ago = Math.round((Date.now() - d.at) / 1000);
    if (ago > 120) continue;
    out.push(`canvas ${nameOf(el)}${el.id ? "" : regionOf(el) ? ` in ${regionOf(el)}` : ""} ${px(r.left)},${px(r.top)} ${px(r.width)}x${px(r.height)}, ${ago} s before: ${d.n} shapes`);
    // what shows: boxes cut to the canvas, shapes and words wholly outside it left out
    const cut = (b: [number, number, number, number]) => { const l = Math.max(b[0], r.left), t = Math.max(b[1], r.top), rr = Math.min(b[2], r.right), bb = Math.min(b[3], r.bottom); return rr >= l && bb >= t ? [l, t, rr, bb] : null; };
    const groups = [...d.groups].filter(([, g]) => !g.box || cut(g.box)).sort((a, b) => b[1].n - a[1].n);
    for (const [k, g] of groups.slice(0, maxGroups)) {
      const b = g.box && cut(g.box);
      const ys = g.ys.map(([t, bb]) => [Math.max(t, r.top), Math.min(bb, r.bottom)]).filter(([t, bb]) => bb >= t).sort((x, y) => x[0] - y[0]);
      out.push(`  ${k} ×${g.n}${b ? ` in ${px(b[0])},${px(b[1])} ${px(b[2] - b[0])}x${px(b[3] - b[1])}` : ""}${ys.length > 1 ? `, rows y ${ys.slice(0, 10).map(([t, bb]) => `${px(t)}-${px(bb)}`).join(" ")}${ys.length > 10 ? " …" : ""}` : ""}`);
    }
    if (groups.length > maxGroups) out.push(`  +${groups.length - maxGroups} more kinds (${groups.slice(maxGroups).reduce((s, g) => s + g[1].n, 0)} shapes)`);
    // words by row (4 px apart), left to right
    const rows = new Map<number, { x: number; w: string }[]>();
    for (const w of d.words) { if (w.x < r.left - 2 || w.x > r.right || w.y < r.top || w.y > r.bottom + 2) continue; const y = Math.round(w.y / 4) * 4; const row = rows.get(y) ?? []; row.push(w); rows.set(y, row); }
    const ys = [...rows.keys()].sort((a, b) => a - b);
    for (const y of ys.slice(0, maxRows)) {
      const row = rows.get(y)!.sort((a, b) => a.x - b.x);
      out.push(`  words y ${y} x ${px(row[0].x)}-${px(row[row.length - 1].x)}: ${row.slice(0, 16).map((w) => drawnWord(w.w)).join(" ")}${row.length > 16 ? ` +${row.length - 16}` : ""}`);
    }
    if (ys.length > maxRows) out.push(`  +${ys.length - maxRows} more rows of words`);
    if (!d.words.length) out.push("  no words");
  }
  return out;
}
