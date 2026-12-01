// A cut list as the picture (Leo 2026-12-01, "do recs" 1-5 on the agent video page, then "do recs" on the After
// Effects list): video edited like code. The picture is a list of shots (a source file in the project folder's
// Picture/, its in and out points, where it lands, a crossfade, speed, fit and a slow zoom) and layers over them:
// text (animated by letter, word or line), boxes, shapes (drawn on with trim), images, and adjustment layers, each
// with keyframes (position, scale, rotation, opacity, trim; an ease per key), effects (blur, glow, grade,
// vignette, a LUT), a blend mode, a mask or a track matte, and values that follow the music (loudness or a band
// of the mix, kept in the list as envelopes).
//
// The list's JSON is the picture's text in the project (model.ts videoCode, like an .svg or .html code picture), so
// a change shows on the same frame: the window plays the shots straight from the sources (their proxies when
// there are any) and draws the layers itself (cutPlayer.ts), and `togeda cut` reads stills from the same list with
// AVFoundation and Core Image (bridge mac/CutRender.mm). Nothing is rendered until an export, which renders once
// and keeps each stretch it rendered by a key of what it shows, so a later export renders only what changed.
//
// Plain TypeScript, no zod: the command line, the window and the app read the same rules from here. Times are
// seconds of the picture (its first frame is 0); places on the frame are parts of it from its top left (0 to 1),
// sizes of type, strokes and blur parts of the frame's height.

export const isCutName = (name: string) => /\.cut$/i.test(name);
/** At most this many shots and layers in one list (a feature film has ~2,000 shots). */
export const MAX_SHOTS = 5000;
export const MAX_LAYERS = 2000;

export type Fit = "fill" | "fit";
/** One shot: `src` a file in the project folder's Picture/, `in` and `out` seconds of it. */
export type Shot = {
  src: string;
  in: number;
  out: number;
  /** Where it starts in the picture; by default where the shot before it ends (less this shot's crossfade). */
  at?: number;
  /** Crossfade from the shot before, in seconds (0: a cut). */
  xf?: number;
  /** 0.25 to 4; the shot lasts (out - in) / speed. */
  speed?: number;
  /** fill: covers the frame, cropping; fit: whole, with black bars. Fill by default. */
  fit?: Fit;
  /** A slow zoom across the shot: the scale at its start and its end (1 = as fit makes it). */
  zoom?: [number, number];
  name?: string;
};

/** How a key is reached from the one before: ease (gentle at both ends, the default), linear, in, out, hold, or a cubic bezier. */
export type Ease = "ease" | "linear" | "in" | "out" | "hold" | [number, number, number, number];
export const KEY_PROPS = ["x", "y", "scale", "rotation", "opacity", "trim"] as const;
export type KeyProp = (typeof KEY_PROPS)[number];
/** A keyframe: `t` seconds from the layer's start; what it gives is reached there from the key before. */
export type Key = { t: number; ease?: Ease } & Partial<Record<KeyProp, number>>;
export const EFFECTS = ["blur", "glow", "grade", "vignette", "lut"] as const;
/**
 * An effect: blur (radius), glow (radius, amount), grade (exposure in stops, contrast, saturation: 1 is as it was,
 * temperature -1 cool to 1 warm), vignette (amount), lut (a .cube file in Picture/; stills and exports only).
 */
export type Effect = { kind: (typeof EFFECTS)[number]; radius?: number; amount?: number; exposure?: number; contrast?: number; saturation?: number; temperature?: number; file?: string };
export const BLENDS = ["normal", "multiply", "screen", "overlay", "add"] as const;
export type Blend = (typeof BLENDS)[number];
/** A mask: the layer shows only inside (or with `invert`, outside) this rect or ellipse, parts of the frame. */
export type Mask = { shape: "rect" | "ellipse"; x: number; y: number; w: number; h: number; invert?: boolean };
/** What follows the music: a property moves by `amount` × the envelope `by` (0 to 1) of the mix. */
export type Follow = { prop: KeyProp; by: string; amount: number };
/** Text animated piece by piece: each letter, word or line comes in (and goes out) `stagger` seconds after the one before. */
export type TextAnim = { by: "letter" | "word" | "line"; in?: "fade" | "type" | "slide" | "rise" | "scale"; out?: "fade" | "slide" | "rise" | "scale"; stagger?: number; dur?: number };

type LayerBase = {
  from: number; to: number;
  x?: number; y?: number; scale?: number; rotation?: number; opacity?: number;
  /** Seconds of fade in and out. */
  fade?: number;
  keys?: Key[];
  fx?: Effect[];
  blend?: Blend;
  mask?: Mask;
  /** Track matte: this layer shows only where the layer before it in the list is opaque (alpha) or isn't (inverted); that layer isn't drawn itself. */
  matte?: "alpha" | "inverted";
  follow?: Follow[];
  name?: string;
};
/** Text: `size` its type's height; `x`, `y` where its middle is; lines by "\n". */
export type TextLayer = LayerBase & { kind: "text"; text: string; size?: number; color?: string; align?: "left" | "center" | "right"; weight?: "regular" | "medium";
  /** A box behind the text in this color ("#000a"), with a padding of a third of the type's size. */
  box?: string; anim?: TextAnim };
/** A filled box: `x`, `y` where its anchor is (its top left by default), `w`, `h` its size. */
export type BoxLayer = LayerBase & { kind: "box"; w: number; h: number; color?: string; round?: number; anchor?: [number, number] };
/**
 * A shape at `x`, `y`: rect or ellipse (`w`, `h`, from its middle), a line (to `x + w`, `y + h`), or a path `d` (SVG
 * path letters M L H V C Q Z, absolute or relative, in parts of the frame from `x`, `y`). Filled and stroked;
 * `trim` [start, end] draws only that part of the stroke (keys on trim draw it on).
 */
export type ShapeLayer = LayerBase & { kind: "shape"; shape: "rect" | "ellipse" | "line" | "path"; w?: number; h?: number; d?: string; fill?: string; stroke?: string; width?: number; round?: number; trim?: [number, number] };
/** An image (PNG or JPEG in Picture/) centered on `x`, `y` (or its `anchor`), `w` wide (its height keeps its shape). */
export type ImageLayer = LayerBase & { kind: "image"; src: string; w: number; anchor?: [number, number] };
/** An adjustment layer: its effects apply to everything under it, faded by its opacity. */
export type AdjustLayer = LayerBase & { kind: "adjust" };
export type Layer = TextLayer | BoxLayer | ShapeLayer | ImageLayer | AdjustLayer;
/** Envelopes of the mix, 0 to 1 at `rate` values a second (loudness, low, mid, high, …), for follow. */
export type Envelope = { rate: number; v: number[] };
export type CutList = { w: number; h: number; fps: number; shots: Shot[]; layers: Layer[]; env?: Record<string, Envelope> };

/** A shot where it plays: [start, end) of the picture, from `srcIn` of its source at `speed`, crossfading in for `xf`. */
export type Placed = { i: number; shot: Shot; start: number; end: number; srcIn: number; srcOut: number; speed: number; xf: number; fit: Fit; zoom: [number, number] };
export type LayerNow = { x: number; y: number; scale: number; rotation: number; opacity: number; trim: [number, number] };
/** What shows at one moment: each shot playing (two in a crossfade, the later on top) and each layer. */
export type At = { shots: { p: Placed; src: number; opacity: number; scale: number }[]; layers: ({ l: Layer; i: number; matte: Layer | null } & LayerNow)[] };

const fin = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
const r6 = (x: number) => Math.round(x * 1e6) / 1e6;
const clamp = (x: number, a: number, b: number) => Math.min(b, Math.max(a, x));
/** A file name directly in Picture/: no folders, no dot files. */
export const plainSrc = (s: string) => !!s && s.length <= 255 && !/[/\\]/.test(s) && !s.startsWith(".") && s !== "..";
const COLOR = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const IMAGE = /\.(png|jpe?g)$/i;

/** What's wrong with a part of the list: thrown inside parseCut, said with the shot's or layer's number. */
class Bad extends Error {}
const need = (ok: unknown, why: string) => { if (!ok) throw new Bad(why); };
/** A number in [lo, hi], or undefined when not given. */
function n(o: Record<string, unknown>, k: string, lo: number, hi: number, why: string): number | undefined {
  const v = o[k];
  if (v === undefined) return undefined;
  need(fin(v) && v >= lo && v <= hi, `${k} ${why}`);
  return v as number;
}
const color = (o: Record<string, unknown>, k: string) => {
  const v = o[k];
  if (v === undefined) return undefined;
  need(typeof v === "string" && COLOR.test(v), `${k} is #rgb, #rgba, #rrggbb or #rrggbbaa`);
  return v as string;
};
const oneOf = <T extends string>(o: Record<string, unknown>, k: string, list: readonly T[]) => {
  const v = o[k];
  if (v === undefined) return undefined;
  need(typeof v === "string" && (list as readonly string[]).includes(v), `${k} is ${list.join(", ")}`);
  return v as T;
};
const pair = (o: Record<string, unknown>, k: string, lo: number, hi: number) => {
  const v = o[k];
  if (v === undefined) return undefined;
  need(Array.isArray(v) && v.length === 2 && v.every((x) => fin(x) && x >= lo && x <= hi), `${k} is [a, b], each ${lo} to ${hi}`);
  const a = v as number[];
  return [a[0], a[1]] as [number, number];
};
const obj = (v: unknown, what: string) => { need(v && typeof v === "object" && !Array.isArray(v), `${what} is an object`); return v as Record<string, unknown>; };
/** Drops undefined, so the kept JSON holds only what was given. */
const clean = <T extends object>(o: T): T => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined)) as T;

function ease(v: unknown): Ease | undefined {
  if (v === undefined) return undefined;
  if (Array.isArray(v)) { need(v.length === 4 && v.every(fin) && v[0] >= 0 && v[0] <= 1 && v[2] >= 0 && v[2] <= 1, "ease as a bezier is [x1, y1, x2, y2], x in 0 to 1"); return v as Ease; }
  need(typeof v === "string" && ["ease", "linear", "in", "out", "hold"].includes(v), "ease is ease, linear, in, out, hold or [x1, y1, x2, y2]");
  return v === "ease" ? undefined : v as Ease;
}
function effect(v: unknown): Effect {
  const o = obj(v, "an effect");
  const kind = oneOf(o, "kind", EFFECTS);
  need(kind, `an effect's kind is ${EFFECTS.join(", ")}`);
  if (kind === "lut") need(typeof o.file === "string" && plainSrc(o.file) && /\.cube$/i.test(o.file), "a lut's file is a .cube in the project's Picture folder");
  return clean({ kind: kind!, radius: n(o, "radius", 0, 0.5, "is 0 to 0.5 of the frame's height"), amount: n(o, "amount", 0, 4, "is 0 to 4"),
    exposure: n(o, "exposure", -4, 4, "is -4 to 4 stops"), contrast: n(o, "contrast", 0, 4, "is 0 to 4 (1: as it was)"),
    saturation: n(o, "saturation", 0, 4, "is 0 to 4 (1: as it was)"), temperature: n(o, "temperature", -1, 1, "is -1 (cool) to 1 (warm)"),
    file: kind === "lut" ? o.file as string : undefined });
}
function base(x: Record<string, unknown>): LayerBase {
  need(fin(x.from) && fin(x.to) && x.from >= 0 && x.to > x.from, "from and to are seconds of the picture, to after from");
  const keys = x.keys === undefined ? undefined : (() => {
    need(Array.isArray(x.keys) && x.keys.length <= 500, "keys is a list of at most 500");
    return (x.keys as unknown[]).map((k) => {
      const o = obj(k, "a key");
      need(fin(o.t) && o.t >= 0, "each key has t, seconds from the layer's start");
      const key: Key = { t: o.t as number };
      for (const f of KEY_PROPS) if (o[f] !== undefined) { need(fin(o[f]), `a key's ${f} is a number`); key[f] = o[f] as number; }
      const e = ease(o.ease);
      if (e !== undefined) key.ease = e;
      return key;
    }).sort((a, b) => a.t - b.t);
  })();
  const fx = x.fx === undefined ? undefined : (need(Array.isArray(x.fx) && x.fx.length <= 8, "fx is a list of at most 8 effects"), (x.fx as unknown[]).map(effect));
  const mask = x.mask === undefined ? undefined : (() => {
    const o = obj(x.mask, "mask");
    const shape = oneOf(o, "shape", ["rect", "ellipse"] as const) ?? "rect";
    for (const k of ["x", "y", "w", "h"]) need(fin(o[k]), `mask has x, y, w and h, parts of the frame`);
    return clean({ shape, x: o.x as number, y: o.y as number, w: o.w as number, h: o.h as number, invert: o.invert === true ? true : undefined });
  })();
  const follow = x.follow === undefined ? undefined : (() => {
    need(Array.isArray(x.follow) && x.follow.length <= 6, "follow is a list of at most 6");
    return (x.follow as unknown[]).map((f) => {
      const o = obj(f, "a follow");
      const prop = oneOf(o, "prop", KEY_PROPS);
      need(prop && typeof o.by === "string" && /^[a-z0-9-]{1,24}$/.test(o.by) && fin(o.amount), "a follow has prop, by (an envelope's name) and amount");
      return { prop: prop!, by: o.by as string, amount: o.amount as number };
    });
  })();
  return clean({ from: r6(x.from as number), to: r6(x.to as number),
    x: n(x, "x", -2, 3, "is a part of the frame"), y: n(x, "y", -2, 3, "is a part of the frame"),
    scale: n(x, "scale", 0, 20, "is 0 to 20"), rotation: n(x, "rotation", -36000, 36000, "is degrees"),
    opacity: n(x, "opacity", 0, 1, "is 0 to 1"), fade: n(x, "fade", 0, 3600, "is seconds"),
    keys: keys?.length ? keys : undefined, fx: fx?.length ? fx : undefined,
    blend: oneOf(x, "blend", BLENDS) === "normal" ? undefined : oneOf(x, "blend", BLENDS), mask,
    matte: oneOf(x, "matte", ["alpha", "inverted"] as const), follow: follow?.length ? follow : undefined,
    name: typeof x.name === "string" && x.name ? x.name.slice(0, 120) : undefined });
}
function layer(v: unknown): Layer {
  const x = obj(v, "it");
  const b = base(x), kind = x.kind ?? "text";
  if (kind === "text") {
    need(typeof x.text === "string" && x.text.trim() && x.text.length <= 2000, "text is the words to show");
    const anim = x.anim === undefined ? undefined : (() => {
      const o = obj(x.anim, "anim");
      const by = oneOf(o, "by", ["letter", "word", "line"] as const);
      need(by, "anim.by is letter, word or line");
      return clean({ by: by!, in: oneOf(o, "in", ["fade", "type", "slide", "rise", "scale"] as const), out: oneOf(o, "out", ["fade", "slide", "rise", "scale"] as const),
        stagger: n(o, "stagger", 0, 10, "is seconds"), dur: n(o, "dur", 0, 10, "is seconds") });
    })();
    const align = oneOf(x, "align", ["left", "center", "right"] as const), weight = oneOf(x, "weight", ["regular", "medium"] as const);
    return clean({ kind: "text", ...b, text: x.text as string, size: n(x, "size", 0.005, 1, "is the type's height as a part of the frame's (0.06 is a title)"),
      color: color(x, "color"), box: color(x, "box"), align: align === "center" ? undefined : align, weight: weight === "medium" ? undefined : weight, anim });
  }
  if (kind === "box") {
    need(fin(x.w) && fin(x.h) && x.w > 0 && x.h > 0 && x.w <= 4 && x.h <= 4, "a box has w and h, parts of the frame");
    return clean({ kind: "box", ...b, w: x.w as number, h: x.h as number, color: color(x, "color"), round: n(x, "round", 0, 1, "is a part of the frame's height"), anchor: pair(x, "anchor", 0, 1) });
  }
  if (kind === "shape") {
    const shape = oneOf(x, "shape", ["rect", "ellipse", "line", "path"] as const);
    need(shape, "shape is rect, ellipse, line or path");
    if (shape === "path") { need(typeof x.d === "string" && x.d.length <= 20000, "a path has d, SVG path letters in parts of the frame"); const p = pathPoints(x.d as string); need(!("error" in p), "error" in p ? `d: ${p.error}` : ""); }
    else need(fin(x.w) && fin(x.h), `a ${shape} has w and h, parts of the frame`);
    const fill = color(x, "fill"), stroke = color(x, "stroke");
    need(fill || stroke, "a shape has a fill, a stroke or both");
    return clean({ kind: "shape", ...b, shape: shape!, w: shape === "path" ? undefined : x.w as number, h: shape === "path" ? undefined : x.h as number,
      d: shape === "path" ? x.d as string : undefined, fill, stroke, width: n(x, "width", 0, 0.5, "is the stroke's width, a part of the frame's height"),
      round: n(x, "round", 0, 1, "is a part of the frame's height"), trim: pair(x, "trim", 0, 1) });
  }
  if (kind === "image") {
    need(typeof x.src === "string" && plainSrc(x.src) && IMAGE.test(x.src), "src is a PNG or JPEG in the project's Picture folder");
    need(fin(x.w) && x.w > 0 && x.w <= 4, "w is the image's width, a part of the frame's");
    return clean({ kind: "image", ...b, src: x.src as string, w: x.w as number, anchor: pair(x, "anchor", 0, 1) });
  }
  need(kind === "adjust", "kind is text, box, shape, image or adjust");
  need(b.fx?.length, "an adjust layer has fx");
  return { kind: "adjust", ...b };
}

/** Reads a list (its JSON text), checks it and fills what it leaves out; an error says what's wrong, by shot or layer. */
export function parseCut(text: string): { list: CutList } | { error: string } {
  if (text.length > 2_000_000) return { error: "a cut list can be at most 2 MB" };
  let j: unknown;
  try { j = JSON.parse(text); } catch (e) { return { error: `it isn't JSON (${(e as Error).message})` }; }
  if (!j || typeof j !== "object" || Array.isArray(j)) return { error: "it should be an object with shots and layers" };
  const o = j as Record<string, unknown>;
  const w = fin(o.w) ? Math.round(o.w) : 1920, h = fin(o.h) ? Math.round(o.h) : 1080, fps = fin(o.fps) ? o.fps : 25;
  if (w < 16 || h < 16 || w > 8192 || h > 8192) return { error: "w and h are 16 to 8192 pixels" };
  if (fps < 10 || fps > 120) return { error: "fps is 10 to 120" };
  const shotsIn = o.shots ?? [], layersIn = o.layers ?? [];
  if (!Array.isArray(shotsIn) || !Array.isArray(layersIn)) return { error: "shots and layers are lists" };
  if (shotsIn.length > MAX_SHOTS) return { error: `at most ${MAX_SHOTS} shots` };
  if (layersIn.length > MAX_LAYERS) return { error: `at most ${MAX_LAYERS} layers` };
  const shots: Shot[] = [];
  for (const [i, s] of shotsIn.entries()) {
    try {
      const x = obj(s, "it");
      need(typeof x.src === "string" && plainSrc(x.src), "src is a file name in the project's Picture folder");
      need(fin(x.in) && fin(x.out) && x.in >= 0 && x.out > x.in, "in and out are seconds of the file, out after in");
      const speed = n(x, "speed", 0.25, 4, "is 0.25 to 4"), zoom = pair(x, "zoom", 0.5, 4);
      shots.push(clean({ src: x.src as string, in: r6(x.in as number), out: r6(x.out as number), at: n(x, "at", 0, 86400, "is seconds of the picture"),
        xf: n(x, "xf", 0, 60, "is seconds of crossfade") || undefined, speed: speed === 1 ? undefined : speed,
        fit: oneOf(x, "fit", ["fill", "fit"] as const) === "fit" ? "fit" as const : undefined,
        zoom: zoom && (zoom[0] !== 1 || zoom[1] !== 1) ? zoom : undefined, name: typeof x.name === "string" && x.name ? x.name.slice(0, 120) : undefined }));
    } catch (e) { if (e instanceof Bad) return { error: `shot ${i + 1}: ${e.message}` }; throw e; }
  }
  const layers: Layer[] = [];
  for (const [i, l] of layersIn.entries()) {
    try { layers.push(layer(l)); } catch (e) { if (e instanceof Bad) return { error: `layer ${i + 1}: ${e.message}` }; throw e; }
  }
  let env: Record<string, Envelope> | undefined;
  if (o.env !== undefined) {
    if (!o.env || typeof o.env !== "object" || Array.isArray(o.env)) return { error: "env is an object of envelopes" };
    env = {};
    for (const [k, v] of Object.entries(o.env as Record<string, unknown>)) {
      const e = v as Record<string, unknown> | null;
      if (!/^[a-z0-9-]{1,24}$/.test(k) || !e || !fin(e.rate) || e.rate <= 0 || e.rate > 240 || !Array.isArray(e.v) || !e.v.every(fin)) return { error: `env ${k}: rate and v (values 0 to 1)` };
      env[k] = { rate: e.rate, v: e.v as number[] };
    }
  }
  for (const [i, l] of layers.entries()) for (const f of l.follow ?? []) if (!env?.[f.by]) return { error: `layer ${i + 1}: follows ${f.by}, which isn't in env (togeda video … env --mix makes it from the mix)` };
  if (layers[0]?.matte) return { error: "layer 1: a matte uses the layer before it, and there's none" };
  return { list: clean({ w: w - (w % 2), h: h - (h % 2), fps, shots, layers, env }) };
}

/** The list as it is kept: one shot or layer a line, so a diff reads as edits. */
export function cutText(c: CutList): string {
  const line = (x: unknown) => `    ${JSON.stringify(x)}`;
  const list = (a: unknown[]) => (a.length ? `\n${a.map(line).join(",\n")}\n  ` : "");
  const env = c.env && Object.keys(c.env).length ? `,\n  "env": {\n${Object.entries(c.env).map(([k, e]) => `    ${JSON.stringify(k)}: {"rate": ${e.rate}, "v": [${e.v.map((x) => Math.round(x * 1000) / 1000).join(",")}]}`).join(",\n")}\n  }` : "";
  return `{\n  "w": ${c.w}, "h": ${c.h}, "fps": ${c.fps},\n  "shots": [${list(c.shots)}],\n  "layers": [${list(c.layers)}]${env}\n}\n`;
}

/** Every shot where it plays, in order of its start. A shot with no `at` follows the one before it, less its crossfade. */
export function placeShots(c: CutList): Placed[] {
  const out: Placed[] = [];
  let end = 0;
  c.shots.forEach((shot, i) => {
    const speed = shot.speed ?? 1, len = (shot.out - shot.in) / speed;
    const prev = out[out.length - 1];
    const xf = i === 0 || !prev ? 0 : Math.min(shot.xf ?? 0, len / 2, (prev.end - prev.start) / 2);
    const start = r6(shot.at ?? Math.max(0, end - xf));
    const p: Placed = { i, shot, start, end: r6(start + len), srcIn: shot.in, srcOut: shot.out, speed, xf: shot.at !== undefined && start >= end ? 0 : xf, fit: shot.fit ?? "fill", zoom: shot.zoom ?? [1, 1] };
    out.push(p);
    end = Math.max(end, p.end);
  });
  return out.sort((a, b) => a.start - b.start || a.i - b.i);
}

/** How long the picture is: to the last shot's or layer's end. */
export function cutLength(c: CutList, placed = placeShots(c)): number {
  return r6(Math.max(0, ...placed.map((p) => p.end), ...c.layers.map((l) => l.to)));
}
/** The cut marks: where each shot after the first starts (a crossfade's middle). */
export function cutMarks(c: CutList, placed = placeShots(c)): number[] {
  return placed.slice(1).map((p) => r6(p.start + p.xf / 2)).filter((t, i, l) => t > 0 && (i === 0 || t - l[i - 1] > 1e-3));
}

// ---------- Motion ----------

const smooth = (x: number) => x * x * (3 - 2 * x);
/** A cubic bezier's y at x (CSS's cubic-bezier), by bisection: no surprises at the ends. */
function bezier(x1: number, y1: number, x2: number, y2: number, x: number): number {
  const at = (a: number, b: number, s: number) => 3 * a * s * (1 - s) ** 2 + 3 * b * s * s * (1 - s) + s ** 3;
  let lo = 0, hi = 1;
  for (let i = 0; i < 40; i++) { const m = (lo + hi) / 2; if (at(x1, x2, m) < x) lo = m; else hi = m; }
  return at(y1, y2, (lo + hi) / 2);
}
/** `s` (0 to 1 of the way to a key) through that key's ease. */
export function eased(e: Ease | undefined, s: number): number {
  if (e === "linear") return s;
  if (e === "hold") return s >= 1 ? 1 : 0;
  if (e === "in") return s * s * s;
  if (e === "out") return 1 - (1 - s) ** 3;
  if (Array.isArray(e)) return bezier(e[0], e[1], e[2], e[3], s);
  return smooth(s);
}
/** An envelope's value at picture time `t` (0 outside it), between its samples. */
export function envAt(e: Envelope | undefined, t: number): number {
  if (!e || !e.v.length) return 0;
  const p = t * e.rate, i = Math.floor(p);
  if (i < 0 || i >= e.v.length) return 0;
  const a = e.v[i], b = e.v[Math.min(e.v.length - 1, i + 1)];
  return a + (b - a) * (p - i);
}
const DEFAULT_AT: Record<Layer["kind"], [number, number]> = { text: [0.5, 0.85], box: [0, 0], shape: [0.5, 0.5], image: [0.5, 0.5], adjust: [0, 0] };

/** A layer at picture time `t` (inside from..to): its place, scale, rotation, opacity and trim (fades, keys, follow). */
export function layerAt(l: Layer, t: number, env?: Record<string, Envelope>): LayerNow {
  const u = t - l.from;
  const start: Record<KeyProp, number> = { x: l.x ?? DEFAULT_AT[l.kind][0], y: l.y ?? DEFAULT_AT[l.kind][1], scale: l.scale ?? 1, rotation: l.rotation ?? 0,
    opacity: l.opacity ?? 1, trim: l.kind === "shape" ? l.trim?.[1] ?? 1 : 1 };
  const v = { ...start };
  if (l.keys?.length) for (const f of KEY_PROPS) {
    const ks = l.keys.filter((k) => k[f] !== undefined);
    if (!ks.length) continue;
    if (u <= ks[0].t) { v[f] = ks[0][f]!; continue; }
    let set = false;
    for (let j = 1; j < ks.length; j++) if (u <= ks[j].t) {
      const a = ks[j - 1], b = ks[j], s = b.t > a.t ? (u - a.t) / (b.t - a.t) : 1;
      v[f] = a[f]! + (b[f]! - a[f]!) * eased(b.ease, s);
      set = true;
      break;
    }
    if (!set) v[f] = ks[ks.length - 1][f]!;
  }
  for (const f of l.follow ?? []) v[f.prop] += f.amount * envAt(env?.[f.by], t);
  const fade = l.fade ?? 0;
  const opacity = clamp(v.opacity, 0, 1) * (fade > 0 ? smooth(clamp(Math.min(t - l.from, l.to - t) / fade, 0, 1)) : 1);
  const trim0 = l.kind === "shape" ? l.trim?.[0] ?? 0 : 0;
  return { x: v.x, y: v.y, scale: Math.max(0, v.scale), rotation: v.rotation, opacity, trim: [clamp(trim0, 0, 1), clamp(v.trim, 0, 1)] };
}

/** What shows at picture time `t`. A layer used as another's matte isn't drawn itself: it comes with the layer it mattes. */
export function cutAt(c: CutList, t: number, placed = placeShots(c)): At {
  const shots: At["shots"] = [];
  for (const p of placed) {
    if (t < p.start || t >= p.end) continue;
    const u = t - p.start, len = p.end - p.start;
    const opacity = p.xf > 0 && u < p.xf ? u / p.xf : 1; // linear, as AVFoundation's opacity ramp in exports
    const scale = p.zoom[0] + (p.zoom[1] - p.zoom[0]) * (len > 0 ? u / len : 0);
    shots.push({ p, src: r6(p.srcIn + u * p.speed), opacity, scale });
  }
  // A crossfade shows the later shot over the one before; a shot fully over another hides it.
  const lastFull = shots.map((s) => s.opacity >= 1).lastIndexOf(true);
  const layers: At["layers"] = [];
  c.layers.forEach((l, i) => {
    if (t < l.from || t >= l.to || c.layers[i + 1]?.matte) return;
    const now = layerAt(l, t, c.env);
    if (now.opacity <= 0) return;
    const m = l.matte ? c.layers[i - 1] : null, mOn = !!m && t >= m.from && t < m.to;
    if (l.matte === "alpha" && !mOn) return; // nothing to show through
    layers.push({ l, i, matte: mOn ? m : null, ...now });
  });
  return { shots: lastFull > 0 ? shots.slice(lastFull) : shots, layers };
}

/** Where the shot's source frame goes in a w×h frame: its box (x, y, width, height), for fill or fit and a zoom. */
export function shotBox(fit: Fit, scale: number, sw: number, sh: number, w: number, h: number): [number, number, number, number] {
  const k = (fit === "fit" ? Math.min(w / sw, h / sh) : Math.max(w / sw, h / sh)) * scale;
  const bw = sw * k, bh = sh * k;
  return [(w - bw) / 2, (h - bh) / 2, bw, bh];
}

/** A color as r, g, b, a in 0..1 (#rgb, #rgba, #rrggbb, #rrggbbaa). */
export function rgba(c: string | undefined, fallback: [number, number, number, number]): [number, number, number, number] {
  if (!c || !COLOR.test(c)) return fallback;
  let h = c.slice(1);
  if (h.length <= 4) h = [...h].map((x) => x + x).join("");
  const p = (i: number) => parseInt(h.slice(i, i + 2), 16) / 255;
  return [p(0), p(2), p(4), h.length === 8 ? p(6) : 1];
}

// ---------- Shapes ----------

/**
 * A path's d as polylines (each a list of x, y pairs; `closed` when it ends with Z), curves flattened to 16 steps,
 * in the path's own units: the window and the app both draw and trim these, so a draw-on matches to the point.
 */
export function pathPoints(d: string): { lines: { pts: number[]; closed: boolean }[] } | { error: string } {
  const toks = d.match(/[MLHVCQZmlhvcqz]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g) ?? [];
  const lines: { pts: number[]; closed: boolean }[] = [];
  let i = 0, cmd = "", x = 0, y = 0, sx = 0, sy = 0, cur: number[] | null = null;
  const numAt = () => { const v = Number(toks[i++]); if (!Number.isFinite(v)) throw new Bad("a number is missing"); return v; };
  try {
    while (i < toks.length) {
      if (/[a-z]/i.test(toks[i])) cmd = toks[i++];
      else if (!cmd) throw new Bad("it starts with M");
      const rel = cmd === cmd.toLowerCase(), C = cmd.toUpperCase();
      const ox = rel ? x : 0, oy = rel ? y : 0;
      if (C === "Z") { if (cur) { lines[lines.length - 1].closed = true; x = sx; y = sy; cur = null; } cmd = ""; continue; }
      if (C === "M") { x = ox + numAt(); y = oy + numAt(); sx = x; sy = y; cur = [x, y]; lines.push({ pts: cur, closed: false }); cmd = rel ? "l" : "L"; continue; }
      if (!cur) { cur = [x, y]; lines.push({ pts: cur, closed: false }); }
      if (C === "L") { x = ox + numAt(); y = oy + numAt(); cur.push(x, y); }
      else if (C === "H") { x = ox + numAt(); cur.push(x, y); }
      else if (C === "V") { y = oy + numAt(); cur.push(x, y); }
      else if (C === "C" || C === "Q") {
        const ps = C === "C" ? [ox + numAt(), oy + numAt(), ox + numAt(), oy + numAt()] : [ox + numAt(), oy + numAt()];
        const ex = ox + numAt(), ey = oy + numAt();
        for (let s = 1; s <= 16; s++) {
          const u = s / 16, v = 1 - u;
          if (C === "C") cur.push(v ** 3 * x + 3 * v * v * u * ps[0] + 3 * v * u * u * ps[2] + u ** 3 * ex, v ** 3 * y + 3 * v * v * u * ps[1] + 3 * v * u * u * ps[3] + u ** 3 * ey);
          else cur.push(v * v * x + 2 * v * u * ps[0] + u * u * ex, v * v * y + 2 * v * u * ps[1] + u * u * ey);
        }
        x = ex; y = ey;
      } else throw new Bad(`${cmd} isn't one of M L H V C Q Z`);
      if (lines.length > 500) throw new Bad("at most 500 parts");
    }
  } catch (e) { if (e instanceof Bad) return { error: e.message }; throw e; }
  if (!lines.length) return { error: "it's empty" };
  return { lines };
}
/** A shape's outline as polylines in pixels around its point (rect and ellipse from their middle). */
export function shapeLines(l: ShapeLayer, W: number, H: number): { pts: number[]; closed: boolean }[] {
  const w = (l.w ?? 0) * W, h = (l.h ?? 0) * H;
  if (l.shape === "line") return [{ pts: [0, 0, w, h], closed: false }];
  if (l.shape === "ellipse") {
    const pts: number[] = [];
    for (let s = 0; s < 96; s++) { const a = (s / 96) * 2 * Math.PI - Math.PI / 2; pts.push((Math.cos(a) * w) / 2, (Math.sin(a) * h) / 2); }
    return [{ pts, closed: true }];
  }
  if (l.shape === "rect") return [{ pts: [-w / 2, -h / 2, w / 2, -h / 2, w / 2, h / 2, -w / 2, h / 2], closed: true }];
  const p = pathPoints(l.d ?? "");
  return "error" in p ? [] : p.lines.map((q) => ({ closed: q.closed, pts: q.pts.map((v, k) => (k % 2 ? v * H : v * W)) }));
}
/** The part [a, b] (0 to 1 of the whole length) of these polylines, for a trimmed stroke. */
export function trimLines(lines: { pts: number[]; closed: boolean }[], a: number, b: number): number[][] {
  const segs = lines.map((q) => (q.closed ? [...q.pts, q.pts[0], q.pts[1]] : q.pts));
  const lens = segs.map((p) => { let s = 0; for (let k = 2; k < p.length; k += 2) s += Math.hypot(p[k] - p[k - 2], p[k + 1] - p[k - 1]); return s; });
  const total = lens.reduce((s, x) => s + x, 0);
  if (total <= 0 || b <= a) return [];
  const from = a * total, to = b * total, out: number[][] = [];
  let at = 0;
  segs.forEach((p) => {
    let cur: number[] | null = null;
    for (let k = 2; k < p.length; k += 2) {
      const x0 = p[k - 2], y0 = p[k - 1], x1 = p[k], y1 = p[k + 1], len = Math.hypot(x1 - x0, y1 - y0);
      const s0 = Math.max(from, at), s1 = Math.min(to, at + len);
      if (s1 > s0 && len > 0) {
        const u0 = (s0 - at) / len, u1 = (s1 - at) / len;
        if (!cur) { cur = [x0 + (x1 - x0) * u0, y0 + (y1 - y0) * u0]; out.push(cur); }
        cur.push(x0 + (x1 - x0) * u1, y0 + (y1 - y0) * u1);
      } else if (cur) cur = null;
      at += len;
    }
  });
  return out;
}

// ---------- Text animation ----------

/** A text layer's pieces (letters, words or lines) with what each shows at `u` seconds into the layer: how far in (0 to 1) and out. */
export function textPieces(l: TextLayer, u: number): { text: string; line: number; start: number; end: number; inAmt: number; outAmt: number }[] {
  const lines = l.text.split("\n"), a = l.anim;
  const out: { text: string; line: number; start: number; end: number; inAmt: number; outAmt: number }[] = [];
  lines.forEach((s, li) => {
    const parts = !a || a.by === "line" ? [s] : a.by === "word" ? s.split(/(\s+)/).filter((x) => x) : [...s];
    let at = 0;
    for (const p of parts) { out.push({ text: p, line: li, start: at, end: at + p.length, inAmt: 1, outAmt: 0 }); at += p.length; }
  });
  if (!a) return out;
  const stagger = a.stagger ?? (a.by === "letter" ? 0.03 : a.by === "word" ? 0.1 : 0.25), dur = a.dur ?? (a.in === "type" ? 0 : 0.4);
  const len = l.to - l.from, count = out.filter((p) => p.text.trim()).length;
  let k = 0;
  for (const p of out) {
    if (!p.text.trim()) continue;
    if (a.in) { const t0 = k * stagger; p.inAmt = dur > 0 ? clamp((u - t0) / dur, 0, 1) : u >= t0 ? 1 : 0; }
    // Out in the same order, the last piece gone at the layer's end.
    if (a.out) { const od = a.dur ?? 0.4, t0 = len - od - (count - 1 - k) * stagger; p.outAmt = od > 0 ? clamp((u - t0) / od, 0, 1) : u >= len ? 1 : 0; }
    k++;
  }
  return out;
}
/** A piece's look from how far in and out it is: opacity, a shift (parts of the type's size) and a scale. */
export function pieceLook(a: TextAnim | undefined, inAmt: number, outAmt: number): { opacity: number; dx: number; dy: number; scale: number } {
  let opacity = 1, dx = 0, dy = 0, scale = 1;
  const i = smooth(inAmt), o = smooth(outAmt);
  if (a?.in) {
    opacity *= a.in === "type" ? (inAmt >= 1 ? 1 : 0) : i;
    if (a.in === "slide") dx -= (1 - i) * 0.6;
    if (a.in === "rise") dy += (1 - i) * 0.5;
    if (a.in === "scale") scale *= 0.6 + 0.4 * i;
  }
  if (a?.out) {
    opacity *= 1 - o;
    if (a.out === "slide") dx += o * 0.6;
    if (a.out === "rise") dy -= o * 0.5;
    if (a.out === "scale") scale *= 1 - 0.4 * o;
  }
  return { opacity, dx, dy, scale };
}

// ---------- Export ----------

/**
 * The stretches an export renders and keeps (rec 4): one per shot, from its start to the next shot's start, with a
 * key of everything that can change its frames (the shots in it, the layers over it with the envelopes they
 * follow, the size and rate); `files` maps a source or image name to what identifies its file now (size and time),
 * so a replaced file renders again. The same key next time is the same frames, so the kept file is used as it is.
 */
export function segments(c: CutList, files: Record<string, string>, hash: (s: string) => string, placed = placeShots(c)): { from: number; to: number; key: string; shots: number[] }[] {
  const fd = 1 / c.fps, snap = (t: number) => Math.round(t * c.fps) * fd;
  const len = snap(cutLength(c, placed));
  const bounds = [...new Set([0, ...placed.map((p) => snap(p.start)), len])].filter((t) => t <= len).sort((a, b) => a - b);
  const out: { from: number; to: number; key: string; shots: number[] }[] = [];
  for (let j = 0; j + 1 < bounds.length; j++) {
    const from = bounds[j], to = bounds[j + 1];
    if (to - from < fd / 2) continue;
    const inside = placed.filter((p) => p.start < to && p.end > from);
    const layers = c.layers.filter((l) => l.from < to && l.to > from);
    const envs = [...new Set(layers.flatMap((l) => (l.follow ?? []).map((f) => f.by)))].map((k) => {
      const e = c.env![k], a = Math.floor(from * e.rate), b = Math.ceil(to * e.rate) + 1;
      return [k, e.rate, e.v.slice(Math.max(0, a), b)];
    });
    const imgs = layers.flatMap((l) => [...(l.kind === "image" ? [l.src] : []), ...(l.fx ?? []).flatMap((f) => (f.file ? [f.file] : []))]);
    const what = JSON.stringify({ v: 1, w: c.w, h: c.h, fps: c.fps, from: r6(from), to: r6(to),
      shots: inside.map((p) => ({ ...p.shot, start: p.start, end: p.end, xf: p.xf, file: files[p.shot.src] ?? "" })), layers, envs, imgs: imgs.map((s) => [s, files[s] ?? ""]) });
    out.push({ from: r6(from), to: r6(to), key: hash(what), shots: inside.map((p) => p.i) });
  }
  return out;
}

// ---------- The plan the Mac draws ----------

/**
 * The list as the Mac draws it (bridge mac/CutRender.h readCutPlan): shots placed, each file through `path` (a full
 * path for togeda-picture, the plain name for the window's export, which the app finds in the project's Picture),
 * shapes as polylines in parts of the frame from their point, the envelopes as they are.
 */
export function cutPlan(c: CutList, path: (name: string) => string, fonts: { font?: string; fontRegular?: string } = {}, placed = placeShots(c)) {
  return {
    w: c.w, h: c.h, fps: c.fps, dur: cutLength(c, placed), font: fonts.font ?? "", fontRegular: fonts.fontRegular ?? "",
    shots: placed.map((p) => ({ path: path(p.shot.src), start: p.start, end: p.end, srcIn: p.srcIn, speed: p.speed, xf: p.xf, fit: p.fit, zoom: p.zoom })),
    layers: c.layers.map((l) => ({
      ...l, ...(l.kind === "image" ? { path: path(l.src) } : {}),
      ...(l.kind === "shape" ? { lines: shapeLines(l, 1, 1) } : {}),
      ...(l.fx ? { fx: l.fx.map((f) => (f.file ? { ...f, path: path(f.file) } : f)) } : {}),
    })),
    env: c.env ?? {},
  };
}
