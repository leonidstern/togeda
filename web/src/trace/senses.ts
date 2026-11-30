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

import { contrast, drawnWord, hexOf, over, parseColor, type Trace } from "./trace";
import { behind, nameOf, ownId, pressName, regionOf } from "./browser";

// ---------- Timing ----------

type Script = { invoker?: string; sourceURL?: string; sourceFunctionName?: string; sourceCharPosition?: number; duration: number; startTime?: number };
type FrameEntry = PerformanceEntry & { blockingDuration?: number; scripts?: Script[] };
type EventEntry = PerformanceEntry & { interactionId?: number; processingStart: number; processingEnd: number; target?: Node | null };

/** The script that ran longest in some long frames: "fill canvas.ts:1234 from FrameRequestCallback". */
function topScript(list: FrameEntry[], only?: (s: Script) => boolean): string | undefined {
  let best: Script | undefined;
  for (const f of list) for (const s of f.scripts ?? []) if ((!only || only(s)) && (!best || s.duration > best.duration)) best = s;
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
    const pending = new Map<number, EventEntry[]>(); // per interaction, its events (keydown and keyup, pointerdown, pointerup and click share one)
    let timer = 0;
    const tell = () => {
      timer = 0;
      for (const all of pending.values()) {
        // the longest names it; the page's code is every handler's time together (round 10: a slow click handler
        // read as paint after the quick pointerdown's)
        const e = all.reduce((a, b) => (b.duration > a.duration ? b : a));
        const from = Math.min(...all.map((x) => x.startTime)), end = Math.max(...all.map((x) => x.startTime + x.duration));
        const ran = all.reduce((s, x) => s + Math.max(0, x.processingEnd - x.processingStart), 0), lastEnd = Math.max(...all.map((x) => x.processingEnd));
        waits.push({ from, to: end });
        if (waits.length > 30) waits.shift();
        const el = e.target instanceof Element ? e.target.closest("[id],button,[role]") ?? e.target : null;
        const what = el ? pressName(el) : "";
        // After the page's handler, the browser counts everything as "paint" (round 10: a 780 ms timer after a
        // click read as "the screen redraw"). The long frames say which part of that was script still running
        // (a timer, a promise, an animation frame callback) and which was drawing.
        const list = during(from, end);
        const later = (x: Script) => (x.startTime ?? 0) >= lastEnd - 1 && (x.startTime ?? 0) < end;
        let block = 0;
        for (const f of list) for (const x of f.scripts ?? []) if (later(x)) block += Math.min(x.duration, end - (x.startTime ?? 0));
        const wait = Math.max(0, Math.round(Math.min(...all.map((x) => x.processingStart)) - from)), run = Math.round(ran);
        const after = Math.max(0, Math.round(end - from) - wait - run);
        block = Math.min(after, Math.round(block));
        t.event("lag", {
          on: `${e.name}${what ? ` ${what}` : ""}`, ms: Math.round(end - from),
          wait, run, block: block || undefined, paint: after - block,
          // the script that held it: of those after the handlers when they took most of it, else of all
          in: block * 2 >= after && block ? topScript(list, later) : topScript(list),
        }, at(from));
      }
      pending.clear();
    };
    const po = new PerformanceObserver((list) => {
      for (const e of list.getEntries() as EventEntry[]) {
        if (!e.interactionId || e.duration < minMs) continue;
        const had = pending.get(e.interactionId) ?? [];
        had.push(e);
        pending.set(e.interactionId, had);
      }
      if (pending.size && !timer) timer = window.setTimeout(tell, 300); // the long frames come in a moment after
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
type Box = [number, number, number, number];
type Rgba = [number, number, number, number]; // 0-255, alpha 0-1
type Group = { n: number; box: Box | null; ys: [number, number][] };
/**
 * A shape that isn't a solid fill (a line, a thin bar, words, a path, a
 * waveform's mesh), whether a solid fill drawn after it covers it wholly, and
 * for thin ones and words the solid fill it was drawn on.
 */
type Thin = { key: string; b: Box; c: Rgba | null; under?: Rgba; hid?: boolean; thin: boolean };
type Drawn = { at: number; n: number; groups: Map<string, Group>; words: { x: number; y: number; w: string }[]; fills: { b: Box; c: Rgba }[]; thin: Thin[] };
const drawn = new WeakMap<object, Drawn>(); // per canvas element (or a CanvasKit surface's element)
const canvases = new Set<WeakRef<HTMLCanvasElement>>();
const remember = (el: HTMLCanvasElement, d: Drawn) => {
  if (!drawn.has(el)) canvases.add(new WeakRef(el));
  drawn.set(el, d);
};
const fresh = (): Drawn => ({ at: Date.now(), n: 0, groups: new Map(), words: [], fills: [], thin: [] });
/**
 * Whether what's drawn can be seen (round 10: a playhead drawn in its
 * background's color was a guess for a reader without eyes). Solid fills
 * over 3 px are what later shapes sit on (the last 64 kept); a thin shape or
 * words keep the newest solid fill under their middle, and a solid fill drawn
 * later over the whole of them hides them. drawLines says which ones a person
 * can't see. See-through on purpose (alpha under 0.3: grid lines, shadows) is
 * left alone.
 */
const seen = (d: Drawn, key: string, b: Box | null, c: Rgba | null, how: "solid" | "under" | "line" | "text" | "shape") => {
  if (!b) return;
  const w = b[2] - b[0], h = b[3] - b[1];
  // "under": a filled path. Its box is not its shape, so it is a background for what is drawn on it, never a cover.
  if (how === "under") {
    if (c && c[3] >= 0.95 && w > 3 && h > 3) { d.fills.push({ b, c }); if (d.fills.length > 64) d.fills.shift(); }
    return;
  }
  if (how === "solid" && w > 3 && h > 3) {
    if (!c || c[3] < 0.95) return;
    for (const x of d.thin) if (!x.hid && x.b[0] >= b[0] - 0.5 && x.b[2] <= b[2] + 0.5 && x.b[1] >= b[1] - 0.5 && x.b[3] <= b[3] + 0.5) x.hid = true;
    d.fills.push({ b, c });
    if (d.fills.length > 64) d.fills.shift();
    return;
  }
  if ((c && c[3] < 0.3) || d.thin.length >= 1500) return;
  // faint is asked only of thin shapes and words (a waveform or a path is only checked for being covered)
  const thin = !!c && (how === "text" || (how !== "shape" && Math.min(w, h) <= 3));
  let under: Rgba | undefined;
  if (thin) {
    const cx = (b[0] + b[2]) / 2, cy = (b[1] + b[3]) / 2;
    for (let i = d.fills.length - 1; i >= 0 && !under; i--) { const f = d.fills[i].b; if (cx >= f[0] && cx <= f[2] && cy >= f[1] && cy <= f[3]) under = d.fills[i].c; }
  }
  d.thin.push({ key, b, c, under, thin });
};
const rgbaOf = (s: unknown): Rgba | null => (typeof s === "string" ? parseColor(s) ?? hexToRgb(s) : null);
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

// A pointer held down (a drag): no frame is sampled then, so a drag's frames stay as quick as they can.
let held = 0;
if (typeof window !== "undefined") {
  addEventListener("pointerdown", (e) => { held = e.buttons; }, true);
  for (const t of ["pointerup", "pointercancel"]) addEventListener(t, (e) => { held = (e as PointerEvent).buttons; }, true);
  addEventListener("blur", () => { held = 0; });
}
const free = (busy: () => boolean) => { try { return !held && !busy(); } catch { return !held; } };
/**
 * When a frame may be sampled next: `every` ms on, once the page is idle (requestIdleCallback), and only
 * while the app isn't busy (its `busy()`, playing in a music app) and no pointer is held down; else it
 * tries again `every` ms later.
 */
function sampler(every: number, busy: () => boolean, start: () => void): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined, idle = 0;
  const plan = () => { timer = setTimeout(() => { if (typeof requestIdleCallback === "function") idle = requestIdleCallback(go, { timeout: every }); else go(); }, every); };
  const go = () => { idle = 0; if (free(busy)) start(); plan(); };
  plan();
  return () => { clearTimeout(timer); if (idle) cancelIdleCallback(idle); };
}

/**
 * Canvas 2D, watched once for the whole page: every canvas's words are kept
 * for the images made from it; about every 3 s, when the page is idle and
 * not `busy()` (playing) or dragged, each on-screen canvas's next frame
 * that draws (within 1.5 s) has its fills, lines, images and words counted
 * with their colors and boxes. Off a sampled frame a draw costs one extra check.
 */
export function watchCanvas2D(every = 3000, busy: () => boolean = () => false): () => void {
  if (typeof CanvasRenderingContext2D === "undefined") return () => {};
  const P = CanvasRenderingContext2D.prototype as unknown as Record<string, (...a: unknown[]) => unknown>;
  const was: Record<string, (...a: unknown[]) => unknown> = {};
  // The sample, per canvas: its first frame that draws after the sample starts.
  // A canvas that draws only when something changes (a chart on a new price) is caught whenever it next draws.
  let on: Map<HTMLCanvasElement, Drawn> | null = null, done = new WeakSet<HTMLCanvasElement>(), from = 0, raf = 0;
  const tick = () => {
    raf = 0;
    if (!on) return;
    // after this frame: what each canvas drew in it; the sample stays open 1.5 s for canvases that haven't
    // drawn yet, and ends at once when a drag or play starts
    setTimeout(() => {
      for (const [el, d] of on ?? []) if (d.n) { remember(el, d); done.add(el); on!.delete(el); }
      if (Date.now() - from > 1500 || !free(busy)) on = null;
      else if (!raf) raf = requestAnimationFrame(tick);
    }, 0);
  };
  const stopSampler = sampler(every, busy, () => {
    if (on) return;
    from = Date.now(); on = new Map(); done = new WeakSet();
    raf = requestAnimationFrame(tick);
  });
  const rec = (ctx: CanvasRenderingContext2D) => {
    if (!on) return null;
    const el = ctx.canvas;
    if (!(el instanceof HTMLCanvasElement) || !el.isConnected || done.has(el)) return null;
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
  const alpha = (c: CanvasRenderingContext2D, x: Rgba | null): Rgba | null => (x ? [x[0], x[1], x[2], x[3] * c.globalAlpha] : null);
  wrap("fillRect", (c, a) => { const d = rec(c); if (!d) return; const k = `fill rect ${style(c.fillStyle)}`, b = boxIn(c, +a[0]!, +a[1]!, +a[2]!, +a[3]!); grow(d, k, b); seen(d, k, b, alpha(c, rgbaOf(c.fillStyle)), "solid"); });
  wrap("strokeRect", (c, a) => { const d = rec(c); if (!d) return; const k = `line rect ${style(c.strokeStyle)}`, b = boxIn(c, +a[0]!, +a[1]!, +a[2]!, +a[3]!); grow(d, k, b); seen(d, k, b, alpha(c, rgbaOf(c.strokeStyle)), "line"); });
  // Where the path being built is, so a filled path counts as the background of what is drawn on it (a price tag under its words).
  const paths = new WeakMap<CanvasRenderingContext2D, [number, number, number, number] | null>();
  const pt = (c: CanvasRenderingContext2D, x: number, y: number) => {
    if (!isFinite(x) || !isFinite(y)) return;
    const p = paths.get(c) ?? null;
    paths.set(c, p ? [Math.min(p[0], x), Math.min(p[1], y), Math.max(p[2], x), Math.max(p[3], y)] : [x, y, x, y]);
  };
  const pts = (n: number) => (c: CanvasRenderingContext2D, a: unknown[]) => { for (let i = 0; i + 1 < n; i += 2) pt(c, +a[i]!, +a[i + 1]!); };
  wrap("beginPath", (c) => paths.set(c, null));
  wrap("moveTo", pts(2));
  wrap("lineTo", pts(2));
  wrap("bezierCurveTo", pts(6));
  wrap("quadraticCurveTo", pts(4));
  wrap("arcTo", pts(4));
  wrap("rect", (c, a) => { pt(c, +a[0]!, +a[1]!); pt(c, +a[0]! + +a[2]!, +a[1]! + +a[3]!); });
  wrap("roundRect", (c, a) => { pt(c, +a[0]!, +a[1]!); pt(c, +a[0]! + +a[2]!, +a[1]! + +a[3]!); });
  wrap("arc", (c, a) => { pt(c, +a[0]! - +a[2]!, +a[1]! - +a[2]!); pt(c, +a[0]! + +a[2]!, +a[1]! + +a[2]!); });
  wrap("ellipse", (c, a) => { pt(c, +a[0]! - +a[2]!, +a[1]! - +a[3]!); pt(c, +a[0]! + +a[2]!, +a[1]! + +a[3]!); });
  const pathBox = (c: CanvasRenderingContext2D) => { const p = paths.get(c); return p ? boxIn(c, p[0], p[1], p[2] - p[0], p[3] - p[1]) : null; };
  wrap("fill", (c) => { const d = rec(c); if (!d) return; const k = `fill path ${style(c.fillStyle)}`; grow(d, k, null); seen(d, k, pathBox(c), alpha(c, rgbaOf(c.fillStyle)), "under"); });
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
    const b = boxIn(c, +a[1]!, +a[2]!, 0, 0), k = `${stroke ? "line" : "fill"} text ${style(stroke ? c.strokeStyle : c.fillStyle)}`;
    grow(d, k, null);
    word(d, s, b[0], b[1]);
    // the middle of the words, from where the baseline is
    const em = (parseFloat(c.font.replace(/^.*?(\d+(\.\d+)?)px.*$/, "$1")) || 10) * ((c.canvas as HTMLCanvasElement).getBoundingClientRect().height / ((c.canvas as HTMLCanvasElement).height || 1));
    const mid = c.textBaseline === "middle" ? b[1] : /top|hanging/.test(c.textBaseline) ? b[1] + em / 2 : b[1] - em * 0.35;
    seen(d, k, [b[0] + 1, mid - 1, b[0] + 2, mid + 1], alpha(c, rgbaOf(stroke ? c.strokeStyle : c.fillStyle)), "text");
  };
  wrap("fillText", text(false));
  wrap("strokeText", text(true));
  return () => { stopSampler(); if (raf) cancelAnimationFrame(raf); on = null; for (const [k, f] of Object.entries(was)) P[k] = f; };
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
 * about every 3 s, once the page is idle and not `busy()` (playing) or
 * dragged, the next frame drawn is sampled: each shape's kind, fill or line
 * (from the paint's setStyle), color (the paint's) and box (through the
 * canvas's matrix, in window px), and the words of images made from Canvas
 * 2D labels, or of drawText.
 */
export function watchCanvasKit(ck: any, every = 3000, busy: () => boolean = () => false): () => void {
  if (!ck?.Canvas?.prototype || ck.__traced) return () => {};
  ck.__traced = true;
  // set when the page was last idle and free; the next frame drawn after it is sampled
  let want = false;
  const C = ck.Canvas.prototype, S = ck.Surface?.prototype, Pt = ck.Paint?.prototype;
  const undo: (() => void)[] = [sampler(every, busy, () => { want = true; })];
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
    // a play or drag started since the idle moment: wait for the next one
    if (!cur && want) { want = false; if (free(busy)) cur = { d: fresh(), el: elOf.get(this) ?? null, canvas: c }; }
    return c;
  });
  patch(S, "flush", (o) => function (this: any, ...a: any[]) {
    if (cur && (!cur.el || elOf.get(this) === cur.el)) { if (cur.el && cur.d.n) remember(cur.el, cur.d); cur = null; }
    return o.call(this, ...a);
  });
  // clear(color): the whole canvas, the fill everything else sits on
  patch(C, "clear", (o) => function (this: any, ...a: any[]) {
    if (cur?.el) try { const c = a[0], r = cur.el.getBoundingClientRect(); if (c && c[3] > 0.95) seen(cur.d, "clear", [r.left, r.top, r.right, r.bottom], [c[0] * 255, c[1] * 255, c[2] * 255, c[3]], "solid"); } catch { /* never break drawing */ }
    return o.apply(this, a);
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
  const rgba = (paint: any): Rgba | null => { try { const c = paint?.getColor?.(); return !c || paint.getShader?.() ? null : [c[0] * 255, c[1] * 255, c[2] * 255, c[3]]; } catch { return null; } };
  const kind = (paint: any) => (paint?.__line ? "line" : "fill");
  const shape = (name: string, what: string, boxOf: (a: any[]) => [number, number, number, number] | null, paintAt: (a: any[]) => any, solid = false) =>
    patch(C, name, (o) => function (this: any, ...a: any[]) {
      // a busy frame: past 2000 shapes only counted, so a sampled frame stays cheap
      if (cur && cur.d.n >= 2000) cur.d.n++;
      else if (cur) try {
        const p = paintAt(a), b = boxOf(a), k = `${kind(p)} ${what} ${color(p)}`, at = b ? place(this, ...b) : null;
        grow(cur.d, k, at);
        if (what !== "points") seen(cur.d, k, at, rgba(p), kind(p) === "line" || what === "line" ? "line" : solid ? "solid" : what === "mesh" || what === "path" ? "shape" : "line");
      } catch { /* never break drawing */ }
      return o.apply(this, a);
    });
  const r4 = (r: ArrayLike<number>): [number, number, number, number] => [r[0], r[1], r[2], r[3]];
  shape("drawRect", "rect", (a) => r4(a[0]), (a) => a[1], true);
  shape("drawRRect", "rounded rect", (a) => r4(a[0]), (a) => a[1], true);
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
        if (w !== undefined) { grow(cur.d, `text ${w.color}`, p); if (p) word(cur.d, w.w, p[0], p[3]); seen(cur.d, `text ${w.color}`, p, hexToRgb(w.color), "text"); }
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
const FAINT_DRAWN = 1.5;
/**
 * Drawn shapes a person can't see, as layout problems (round 10, Fable's
 * option 1): "faint-drawn #timeline: fill rect #1c1c1e 715,146 1x386 on
 * #1c1c1e, contrast 1.0:1" (words, or one to three thin shapes, in nearly
 * the color they sit on: a long run of them is a grid, subtle on purpose;
 * so is anything half see-through), "hidden-drawn #timeline: fill mesh
 * #1c1c1e ×4 at 40,90 120x50, covered by a solid fill drawn after it". Only
 * when every shape of that kind and color is unseen: grid lines that vanish
 * under clips but show between them are drawn as meant. At most 4 a canvas.
 */
function unseen(d: Drawn, on: string, r: DOMRect, bg?: Rgba): string[] {
  const by = new Map<string, Thin[]>();
  for (const x of d.thin) {
    if (x.b[2] < r.left || x.b[0] > r.right || x.b[3] < r.top || x.b[1] > r.bottom) continue; // not on screen
    const list = by.get(x.key) ?? [];
    list.push(x);
    by.set(x.key, list);
  }
  const out: string[] = [];
  const where = (x: Thin) => {
    const l = Math.max(x.b[0], r.left), t = Math.max(x.b[1], r.top), rr = Math.min(x.b[2], r.right), bb = Math.min(x.b[3], r.bottom);
    return `${px(l)},${px(t)} ${Math.max(1, px(rr - l))}x${Math.max(1, px(bb - t))}`;
  };
  const more = (n: number) => (n > 1 ? ` (and ${n - 1} more like it)` : "");
  for (const [key, list] of by) {
    if (out.length >= 4) break;
    // thin shapes: only when all of them are covered (a grid under clips); words and shapes (a waveform): any that are
    const hid = list.filter((x) => x.hid);
    if (hid.length && (hid.length === list.length || hid.some((x) => !x.thin || key.includes("text")))) {
      const shown = hid.filter((x) => !x.thin || key.includes("text"));
      const x = (hid.length === list.length ? hid : shown)[0], n = hid.length === list.length ? hid.length : shown.length;
      out.push(`hidden-drawn ${on}: ${key} ${where(x)}, covered by a solid fill drawn after it${n === list.length ? more(n) : ` (${n} of the ${list.length} like it)`}`);
      continue;
    }
    // what a shape sits on: the fill drawn under it, else the canvas's own background from CSS
    const sits = (x: Thin) => x.under ?? bg;
    const ratio = (x: Thin) => { const u = sits(x); return x.thin && x.c && u ? contrast(over(x.c, u), u) : Infinity; };
    const words = key.includes(" text ") || key.startsWith("text ");
    if (!words && (list.length > 3 || list.some((x) => (x.c?.[3] ?? 1) < 0.5))) continue;
    if (!list.every((x) => x.hid || ratio(x) < FAINT_DRAWN)) continue;
    const x = list.find((y) => !y.hid)!;
    out.push(`faint-drawn ${on}: ${key} ${where(x)} on ${hexOf([...sits(x)!.slice(0, 3), 255])}, contrast ${ratio(x).toFixed(1)}:1${more(list.length)}`);
  }
  return out;
}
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
    out.push(...unseen(d, nameOf(el), r, behind(el)));
    out.push(`canvas ${nameOf(el)}${ownId(el) ? "" : regionOf(el) ? ` in ${regionOf(el)}` : ""} ${px(r.left)},${px(r.top)} ${px(r.width)}x${px(r.height)}, ${ago} s before: ${d.n} shapes`);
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
