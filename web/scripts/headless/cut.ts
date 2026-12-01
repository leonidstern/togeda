/**
 * togeda video (Leo 2026-12-01, agent video at code speed, "do recs" 1-5 and the After Effects list 1-7): the
 * project's picture as a cut list (web/src/arrange/cutList.ts), edited a shot or layer at a time, looked at as stills,
 * contact sheets and words, checked, and exported once with the Mac's AVFoundation (togeda-picture --cut, which keeps
 * each stretch it rendered by its key, so the next export renders only what changed).
 *
 * Times are seconds of the picture ("12.5" or "12.5s"), a bar of the project ("bar 9", "bar9.3"), or a beat
 * ("beat 33", counted from the project's start); the picture's place on the timeline (videoAt) is taken off.
 */
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, extname, join, resolve } from "node:path";
import type { LoroDoc } from "loro-crdt";
import type { Model } from "../../src/arrange/model";
import { BLENDS, cutAt, cutPlan, cutLength, cutText, EFFECTS, KEY_PROPS, parseCut, placeShots, segments, shapeLines, textPieces, type CutList, type Envelope, type Key, type Layer, type Placed, type TextLayer } from "../../src/arrange/cutList";
import { readCode } from "../../src/arrange/codeInfo";
import { nearestRate } from "../../src/arrange/timecode";
import { readWav } from "./wav";
import { getPlan } from "./score";

export type CutOpen = { model: Model; doc: LoroDoc; dir: string; readOnly?: boolean };
export type CutArgs = { pos: string[]; flags: Record<string, string | true> };
export type CutEnv = { agent: string; dry: boolean; tool: () => string | null; newKey: () => string; root: string };

const RATE = 48000;
const r3 = (x: number) => Math.round(x * 1000) / 1000;
const VIDEO = /\.(mov|mp4|m4v)$/i;

export const CUT_USAGE = "video <project> [show | shots [<video>…] [--min s] | grid [<from> <to>] [--by bar|beat|half|cue] | snap [--to bar|beat|half|cue] [--what cuts|layers|keys|all] [--max s] | fit <shot> <from> <to> [--stretch] | spot <t> <x>,<y>[,<w>,<h>] | file <list.cut> | add <video> [--in s] [--out s] [--at t] [--xf s] [--fit] [--zoom a,b] [--speed n] | set shot|layer <n> <key>=<value>… | remove shot|layer <n> | move shot|layer <n> <to> | layer <text|box|shape|image|adjust> <key>=<value>… | title \"<words>\" --from t --to t [<key>=<value>…] | key <layer> t=<s> <prop>=<v>… [ease=…] | follow <layer> <prop> <loudness|low|mid|high> <amount> [--mix <wav>] | env --mix <wav> | frames --at t,t… [--out dir] | sheet [--at t,t… | --every s] [--cols n] [--out jpg] | strip <from> <to> [--n 8] [--out jpg] | describe <t> | check [--mix <wav>] | diff [<other.cut>] | proxies | export [<out.mov>] [--codec h264|prores] [--mix <wav>]]";
export const CUT_HELP = "the picture as a cut list an agent edits like code (Mac draws it): shots from Picture/ (crossfades, fit or fill, zoom, speed) and layers over them (text by letter or word, boxes, shapes drawn on, images, effects: blur, glow, grade, vignette, LUT; blend modes, masks, track mattes; keys with easing; values following the mix); frames, sheet and strip are JPEGs to look at, describe says what's on screen in words, check finds black and flash frames, text off frame, too small or hard to read, and cuts off the beat; export renders once and keeps each stretch, so the next one renders only what changed. shots finds the shots in raw footage (still, brightness, moving or not); grid, snap and fit cut to the music (bars, beats, the score plan's cues); spot says what's at a point of the frame (as a pin on it means). Times: seconds, \"bar 9\", \"beat 33\" or \"cue <name>\". togeda schema video for the format";

/** The format for agents (togeda schema video): fields, units and defaults, as cutList.ts reads them. */
export const cutSchema = {
  file: "Picture/<name>.cut, JSON; the project keeps its text (everyone has it) and the window plays it live",
  top: { w: "pixels (1920)", h: "pixels (1080)", fps: "frames a second (25)", shots: "list", layers: "list, drawn in order over the shots", env: "{name: {rate, v: [0..1]}} envelopes of the mix (togeda video … env)" },
  shot: { src: "a video's file name in Picture/", in: "seconds of the file", out: "seconds of the file", at: "where it starts in the picture (seconds); left out: after the one before, less its crossfade", xf: "seconds of crossfade from the shot before", speed: "0.25 to 4", fit: "\"fit\" shows all of it (bars); fill by default", zoom: "[start, end] scale over the shot (1 is none)", name: "words" },
  layer: {
    all: { kind: "text | box | shape | image | adjust", from: "seconds of the picture", to: "seconds", x: "part of the frame's width from the left", y: "part of the height from the top", scale: "1", rotation: "degrees, clockwise", opacity: "0 to 1", fade: "seconds in and out", keys: "[{t: seconds from the layer's start, x|y|scale|rotation|opacity|trim: value, ease: ease|linear|in|out|hold|[x1,y1,x2,y2]}]", fx: `[{kind: ${EFFECTS.join("|")}, radius, amount, exposure, contrast, saturation, temperature, file (lut: a .cube in Picture/)}]`, blend: BLENDS.join(" | "), mask: "{shape: rect|ellipse, x, y, w, h, invert}", matte: "alpha | inverted: shows only where the layer before is (or isn't) opaque; that layer isn't drawn", follow: "[{prop, by: an env name, amount}]: adds amount × the envelope", name: "words" },
    text: { text: "words, lines by \\n", size: "type height as a part of the frame's (0.06 a title)", color: "#rgb, #rrggbb or #rrggbbaa (white)", box: "a color behind the text", align: "left | center | right", weight: "regular | medium", anim: "{by: letter|word|line, in: fade|type|slide|rise|scale, out: fade|slide|rise|scale, stagger: s, dur: s}", at: "x, y is the text's middle; (0.5, 0.85) by default" },
    box: { w: "part of the frame", h: "part of the frame", color: "#000a", round: "part of the height", anchor: "[0..1, 0..1] of the box at x, y (top left)" },
    shape: { shape: "rect | ellipse | line | path", w: "part of the frame", h: "part of the frame", d: "a path: SVG letters M L H V C Q Z in parts of the frame from x, y", fill: "color", stroke: "color", width: "stroke width, part of the height", round: "corner radius", trim: "[start, end] of the stroke drawn: key trim from 0 to 1 to draw it on" },
    image: { src: "a PNG or JPEG in Picture/", w: "width, part of the frame's", anchor: "[0.5, 0.5]" },
    adjust: { fx: "effects on everything under it, faded by its opacity" },
  },
};

// ---------- The project's cut list ----------

type Cur = { id: string | null; name: string; list: CutList };
function current(o: CutOpen): Cur | null {
  const v = o.model.video();
  if (!v) return null;
  if (v.code !== "cut") return null;
  const text = o.model.videoCode(v.id) ?? "";
  const r = parseCut(text);
  if ("error" in r) throw new Error(`the picture's cut list doesn't read: ${r.error}`);
  return { id: v.id, name: v.name, list: r.list };
}
function need(o: CutOpen): Cur {
  const v = o.model.video();
  if (v && v.code !== "cut") throw new Error(`the picture is ${v.name}, not a cut list: togeda video … add <video> on a project with no picture starts one (or file <list.cut>)`);
  const c = current(o);
  if (!c) throw new Error("the project has no cut list yet: togeda video <project> add <video> starts one");
  return c;
}
/** Writes the list into the project (one text, the window plays it on the same frame) and its copy into Picture/. */
function store(o: CutOpen, e: CutEnv, cur: Cur | null, list: CutList, name = cur?.name ?? "Cut.cut") {
  const text = cutText(list);
  const r = readCode(name, text);
  if ("error" in r) throw new Error(r.error);
  const m = o.model, rate = nearestRate(r.fps);
  const now = m.video();
  if (cur?.id && now?.id === cur.id) {
    m.setVideoCode(cur.id, text);
    m.updateVideo({ ...now, dur: r.dur, w: r.w, h: r.h, size: text.length });
    m.setVideoRate(rate);
    m.setVideoCuts(cur.id, r.cuts);
  } else {
    const id = e.newKey(), v = { id, name, size: text.length, dur: r.dur, w: r.w, h: r.h, tc: 0, by: e.agent, code: "cut" as const };
    m.setVideoCode(id, text);
    if (now) m.addVideoVersion(v, rate); else m.setVideo(v, rate);
    if (r.cuts.length) m.setVideoCuts(id, r.cuts);
  }
  o.doc.commit();
  if (!e.dry) {
    const dest = join(o.dir, "Picture", name), before = join(o.dir, "Picture", "Looks", `before ${name}`);
    mkdirSync(dirname(before), { recursive: true });
    // What it was, for `diff` with nothing to compare with: the change this run made.
    if (cur) writeFileSync(before, cutText(cur.list));
    writeFileSync(`${dest}.part`, text);
    renameSync(`${dest}.part`, dest);
  }
}

// ---------- Times and values ----------

/** A time as seconds of the picture: "12.5", "12.5s", "bar 9", "bar9.3", "beat 33". */
export function timeOf(o: CutOpen, s: string): number {
  const t = s.trim().toLowerCase(), m = o.model;
  const sec = /^(-?\d+(?:\.\d+)?)s?$/.exec(t);
  if (sec) return Number(sec[1]);
  const bar = /^bar\s*([\d.]+)$/.exec(t);
  if (bar) {
    const tick = m.parseBarsText(bar[1]);
    if (tick === null) throw new Error(`no bar ${bar[1]}`);
    return r3(m.ticksToFrames(tick) / RATE - m.videoAt());
  }
  const beat = /^beat\s*(\d+(?:\.\d+)?)$/.exec(t);
  if (beat) {
    const b = Number(beat[1]) - 1, tick = b * m.beatTicksAt(0);
    return r3(m.ticksToFrames(tick) / RATE - m.videoAt());
  }
  const cue = /^cue\s*(.+)$/.exec(t);
  if (cue) {
    const cues = getPlan(m)?.cues ?? [], k = cue[1].trim();
    const c = cues.find((x) => (x.label ?? "").toLowerCase() === k) ?? (/^\d+$/.test(k) ? cues[Number(k) - 1] : undefined);
    if (!c) throw new Error(`no cue ${cue[1]} in the score plan (${cues.map((x, i) => x.label ?? String(i + 1)).join(", ") || "it has none: togeda score --cues"})`);
    return r3(c.at - m.videoAt());
  }
  throw new Error(`"${s}" isn't a time: seconds (12.5), "bar 9", "beat 33" or "cue <name>"`);
}
const TIME_KEYS = new Set(["from", "to", "at", "t"]);
/** key=value: a JSON value when it reads as one (numbers, [..], {..}, true), else words; times take bars and beats. */
function valueOf(o: CutOpen, k: string, v: string): unknown {
  if (TIME_KEYS.has(k) && /^(bar|beat|cue)/i.test(v.trim())) return timeOf(o, v);
  if (TIME_KEYS.has(k) && /^-?\d+(\.\d+)?s$/.test(v.trim())) return Number(v.trim().slice(0, -1));
  try { return JSON.parse(v); } catch { return v; }
}
function pairs(o: CutOpen, words: string[]): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const w of words) {
    const i = w.indexOf("=");
    if (i < 1) throw new Error(`"${w}": key=value, like x=0.5 or text="Hello"`);
    const k = w.slice(0, i), v = w.slice(i + 1);
    out[k] = v === "" ? undefined : valueOf(o, k, v);
  }
  return out;
}
/** Checks a changed list by reading its text back, so every error says which shot or layer and why. */
function checked(list: unknown): CutList {
  const r = parseCut(JSON.stringify(list));
  if ("error" in r) throw new Error(r.error);
  return r.list;
}
function index(n: string | undefined, len: number, what: string): number {
  const i = Number(n) - 1;
  if (!Number.isInteger(i) || i < 0 || i >= len) throw new Error(`no ${what} ${n ?? ""}: there ${len === 1 ? "is 1" : `are ${len}`}`);
  return i;
}

// ---------- Lines for people and agents ----------

const sec = (x: number) => `${r3(x)} s`;
function layerLine(l: Layer, i: number): string {
  const what = l.kind === "text" ? JSON.stringify(l.text.length > 60 ? `${l.text.slice(0, 60)}…` : l.text)
    : l.kind === "shape" ? l.shape : l.kind === "image" ? l.src : l.kind === "box" ? `${r3(l.w)}x${r3(l.h)}` : (l.fx ?? []).map((f) => f.kind).join("+");
  const extra = [l.keys?.length ? `${l.keys.length} keys` : "", l.fx?.length && l.kind !== "adjust" ? `fx ${l.fx.map((f) => f.kind).join("+")}` : "",
    l.blend ? `blend ${l.blend}` : "", l.mask ? `mask ${l.mask.shape}` : "", l.matte ? `matte ${l.matte}` : "",
    l.follow?.length ? `follows ${l.follow.map((f) => `${f.by}→${f.prop}`).join(", ")}` : "", l.kind === "text" && l.anim ? `by ${l.anim.by}` : ""].filter(Boolean);
  return `layer ${i + 1}  ${l.kind} ${what}  ${sec(l.from)}-${sec(l.to)}${l.name ? `  "${l.name}"` : ""}${extra.length ? `  (${extra.join(", ")})` : ""}`;
}
function shotLine(p: Placed): string {
  return `shot ${p.i + 1}  ${p.shot.src} ${r3(p.srcIn)}-${r3(p.srcOut)} s  plays ${sec(p.start)}-${sec(p.end)}${p.xf ? `  xf ${p.xf} s` : ""}${p.speed !== 1 ? `  speed ${p.speed}` : ""}${p.fit === "fit" ? "  fit" : ""}${p.zoom[0] !== 1 || p.zoom[1] !== 1 ? `  zoom ${p.zoom[0]}→${p.zoom[1]}` : ""}${p.shot.name ? `  "${p.shot.name}"` : ""}`;
}
function show(c: Cur): string {
  const placed = placeShots(c.list);
  return [`${c.name}  ${c.list.w}x${c.list.h}  ${c.list.fps} fps  ${sec(cutLength(c.list, placed))}  ${placed.length} shots, ${c.list.layers.length} layers${c.list.env ? `, envelopes ${Object.keys(c.list.env).join(", ")}` : ""}`,
    ...placed.map(shotLine), ...c.list.layers.map(layerLine)].join("\n");
}

/** What is on screen at `t`, in words (togeda video … describe). */
function describe(c: Cur, t: number): string {
  const at = cutAt(c.list, t);
  const out = [`at ${sec(t)} of ${sec(cutLength(c.list))}`];
  if (!at.shots.length) out.push("no shot: black");
  for (const s of at.shots) out.push(`shot ${s.p.i + 1}: ${s.p.shot.src} at ${r3(s.src)} s${s.opacity < 1 ? `, fading in (${Math.round(s.opacity * 100)}%)` : ""}${s.scale !== 1 ? `, zoom ${r3(s.scale)}` : ""}${s.p.fit === "fit" ? ", fit" : ""}`);
  for (const l of at.layers) {
    const L = l.l, where = `at ${r3(l.x)}, ${r3(l.y)}${l.scale !== 1 ? ` scale ${r3(l.scale)}` : ""}${l.rotation ? ` turned ${r3(l.rotation)}°` : ""}, ${Math.round(l.opacity * 100)}% opaque`;
    let what = layerLine(L, l.i).replace(/^layer \d+ {2}/, "");
    if (L.kind === "text") {
      const ps = textPieces(L, t - L.from).filter((p) => p.text.trim());
      const shown = ps.filter((p) => p.inAmt > 0 && p.outAmt < 1);
      if (L.anim && shown.length < ps.length) what += `, ${shown.length} of ${ps.length} ${L.anim.by}s showing: "${shown.map((p) => p.text).join(L.anim.by === "letter" ? "" : " ")}"`;
    }
    if (L.kind === "shape" && (l.trim[0] > 0 || l.trim[1] < 1)) what += `, drawn ${Math.round(l.trim[0] * 100)}-${Math.round(l.trim[1] * 100)}%`;
    out.push(`layer ${l.i + 1}: ${what}, ${where}${l.matte ? `, through layer ${l.i}'s ${L.matte} matte` : ""}`);
  }
  return out.join("\n");
}

/** Every line that differs between two lists, by shot and layer (togeda video … diff). */
function diff(a: CutList, b: CutList): string {
  const out: string[] = [];
  for (const k of ["w", "h", "fps"] as const) if (a[k] !== b[k]) out.push(`${k} ${a[k]} → ${b[k]}`);
  const side = (what: "shot" | "layer", x: unknown[], y: unknown[]) => {
    const n = Math.max(x.length, y.length);
    for (let i = 0; i < n; i++) {
      const p = x[i] as Record<string, unknown> | undefined, q = y[i] as Record<string, unknown> | undefined;
      if (!p) { out.push(`+ ${what} ${i + 1} ${JSON.stringify(q)}`); continue; }
      if (!q) { out.push(`- ${what} ${i + 1} ${JSON.stringify(p)}`); continue; }
      const keys = [...new Set([...Object.keys(p), ...Object.keys(q)])];
      const ch = keys.filter((k) => JSON.stringify(p[k]) !== JSON.stringify(q[k])).map((k) => `${k} ${p[k] === undefined ? "(none)" : JSON.stringify(p[k])} → ${q[k] === undefined ? "(none)" : JSON.stringify(q[k])}`);
      if (ch.length) out.push(`~ ${what} ${i + 1}: ${ch.join(", ")}`);
    }
  };
  side("shot", a.shots, b.shots);
  side("layer", a.layers, b.layers);
  const ea = Object.keys(a.env ?? {}), eb = Object.keys(b.env ?? {});
  for (const k of eb) if (!ea.includes(k)) out.push(`+ env ${k}`); else if (JSON.stringify(a.env![k]) !== JSON.stringify(b.env![k])) out.push(`~ env ${k}`);
  for (const k of ea) if (!eb.includes(k)) out.push(`- env ${k}`);
  return out.join("\n") || "no difference";
}

// ---------- The Mac's drawing (togeda-picture --cut) ----------

function inter(e: CutEnv, weight: string): string {
  const f = join(e.root, "web", "public", "fonts", `Inter-${weight}.ttf`);
  return existsSync(f) ? f : "";
}
/** The plan the Mac draws: shots placed with full paths, layers with full paths and shapes as polylines, envelopes. */
function plan(o: CutOpen, e: CutEnv, list: CutList) {
  const pic = join(o.dir, "Picture");
  return cutPlan(list, (s) => {
    const f = join(pic, s);
    if (!existsSync(f)) throw new Error(`${s} isn't in the project's Picture folder`);
    return f;
  }, { font: inter(e, "Medium"), fontRegular: inter(e, "Regular") });
}
function draw(o: CutOpen, e: CutEnv, list: CutList, args: string[]): Record<string, unknown> {
  const exe = e.tool();
  if (!exe) throw new Error("no togeda-picture (Mac only): cmake --build build-bridge --target togeda-picture");
  const tmp = join(tmpdir(), `togeda-cut-${process.pid}-${Date.now()}.json`);
  writeFileSync(tmp, JSON.stringify(plan(o, e, list)));
  try {
    let raw = "";
    try { raw = execFileSync(exe, ["--cut", tmp, ...args], { encoding: "utf8", maxBuffer: 64 << 20 }); } catch (x) { raw = String((x as { stdout?: string }).stdout ?? ""); }
    const v = JSON.parse(raw.trim() || "{}");
    if (v.error) throw new Error(v.error);
    return v;
  } finally { rmSync(tmp, { force: true }); }
}
const looks = (o: CutOpen, ...p: string[]) => join(o.dir, "Picture", "Looks", ...p);
const stamp = () => new Date().toISOString().slice(11, 19).replace(/:/g, "");

// ---------- Envelopes of the mix ----------

/** Loudness and three bands of a bounce (from the project's start), 30 a second over the picture's time, 0 to 1. */
function envelopes(o: CutOpen, wav: string, len: number): Record<string, Envelope> {
  const { rate, ch } = readWav(resolve(wav));
  const n = ch[0].length, mono = new Float32Array(n);
  for (const c of ch) for (let i = 0; i < n; i++) mono[i] += c[i] / ch.length;
  const lp = (x: Float32Array, hz: number) => { const a = 1 - Math.exp((-2 * Math.PI * hz) / rate), y = new Float32Array(x.length); let s = 0; for (let i = 0; i < x.length; i++) { s += a * (x[i] - s); y[i] = s; } return y; };
  const low = lp(mono, 150), l250 = lp(mono, 250), l2k = lp(mono, 2000), l4k = lp(mono, 4000);
  const mid = new Float32Array(n), high = new Float32Array(n);
  for (let i = 0; i < n; i++) { mid[i] = l2k[i] - l250[i]; high[i] = mono[i] - l4k[i]; }
  const R = 30, off = o.model.videoAt(), count = Math.max(1, Math.ceil(len * R));
  const rms = (x: Float32Array) => {
    const v: number[] = [];
    for (let k = 0; k < count; k++) {
      const a = Math.floor((k / R + off) * rate), b = Math.min(n, a + Math.floor(rate / R));
      let s = 0;
      for (let i = Math.max(0, a); i < b; i++) s += x[i] * x[i];
      v.push(b > a ? Math.sqrt(s / (b - a)) : 0);
    }
    return v;
  };
  const db = (v: number[]) => v.map((x) => Math.max(0, Math.min(1, (20 * Math.log10(x + 1e-9) + 50) / 50)));
  const norm = (v: number[]) => { const top = Math.max(1e-9, ...v); return v.map((x) => x / top); };
  const r = (v: number[]) => v.map((x) => Math.round(x * 1000) / 1000);
  return { loudness: { rate: R, v: r(db(rms(mono))) }, low: { rate: R, v: r(norm(rms(low))) }, mid: { rate: R, v: r(norm(rms(mid))) }, high: { rate: R, v: r(norm(rms(high))) } };
}

// ---------- Checks ----------

const lum = (hex: string | undefined, fallback: number) => {
  if (!hex) return fallback;
  const h = hex.replace("#", ""), f = h.length <= 4 ? h.split("").map((x) => x + x).join("") : h;
  const c = [0, 2, 4].map((i) => parseInt(f.slice(i, i + 2), 16) / 255).map((x) => (x <= 0.03928 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
};
const ratio = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

function check(o: CutOpen, e: CutEnv, c: Cur, out: string[]) {
  const list = c.list, placed = placeShots(list), len = cutLength(list, placed), fd = 1 / list.fps;
  // Text: off the frame or out of title safe (5%), too small, hard to read on its box.
  list.layers.forEach((l, i) => {
    if (l.kind !== "text") return;
    const lines = l.text.split("\n"), size = l.size ?? 0.06, mid = l.from + (l.to - l.from) / 2;
    const now = cutAt(list, mid, placed).layers.find((x) => x.i === i);
    const x = now?.x ?? l.x ?? 0.5, y = now?.y ?? l.y ?? 0.85, sc = now?.scale ?? 1;
    const w = Math.max(...lines.map((s) => s.length)) * size * 0.55 * sc * (list.h / list.w), h = lines.length * size * 1.25 * sc;
    const x0 = l.align === "left" ? x : l.align === "right" ? x - w : x - w / 2, y0 = y - h / 2;
    if (x0 < 0 || y0 < 0 || x0 + w > 1 || y0 + h > 1) out.push(`layer ${i + 1}: the text runs off the frame (about ${r3(x0)}-${r3(x0 + w)} wide, ${r3(y0)}-${r3(y0 + h)} high)`);
    else if (x0 < 0.05 || y0 < 0.05 || x0 + w > 0.95 || y0 + h > 0.95) out.push(`layer ${i + 1}: the text is outside title safe (5% from each edge)`);
    if (size * sc * list.h < 0.025 * 1080 * (list.h / 1080)) out.push(`layer ${i + 1}: the text is small (${Math.round(size * sc * list.h)} px of ${list.h}); 0.025 or more reads on a phone`);
    if (l.box) {
      const r = ratio(lum(l.color, 1), lum(l.box.slice(0, 7), 0));
      if (r < 4.5) out.push(`layer ${i + 1}: the text on its box is hard to read (contrast ${r.toFixed(1)}:1, 4.5:1 or more)`);
    }
    if (l.to - l.from < Math.max(1.2, l.text.split(/\s+/).length * 0.25)) out.push(`layer ${i + 1}: on screen ${r3(l.to - l.from)} s, short for ${l.text.split(/\s+/).length} words`);
  });
  if (!placed.length) return;
  if (!e.tool()) { out.push("(black frames, flashes and text on the picture not checked: togeda-picture runs on a Mac)"); return; }
  // Brightness: black frames, flashes, and text with no box on a picture like it.
  const at: number[] = [];
  for (let t = fd; t < len; t += Math.max(0.5, len / 400)) at.push(r3(t));
  for (const p of placed) for (const t of [p.start - fd, p.start + fd]) if (t > 0 && t < len) at.push(r3(t));
  const texts = list.layers.map((l, i) => [l, i] as const).filter(([l]) => l.kind === "text" && !(l as TextLayer).box);
  for (const [l] of texts) at.push(r3(l.from + (l.to - l.from) / 2));
  const when = [...new Set(at)].sort((a, b) => a - b);
  const v = draw(o, e, list, ["--luma", when.join(",")]) as { frame: number[]; shots: number[] };
  let black: number | null = null;
  when.forEach((t, k) => {
    if (v.shots[k] < 0.02 && v.frame[k] < 0.03) { if (black === null) black = t; }
    else if (black !== null) { out.push(`black from ${sec(black)} to ${sec(t)}`); black = null; }
    if (k > 0 && t - when[k - 1] <= 2 * fd + 1e-6 && Math.abs(v.frame[k] - v.frame[k - 1]) > 0.45) out.push(`a flash at ${sec(t)} (brightness ${r3(v.frame[k - 1])} → ${r3(v.frame[k])})`);
  });
  if (black !== null) out.push(`black from ${sec(black)} to the end${black >= placed[placed.length - 1].end - 2 * fd ? ` (layers run on past the last shot, which ends at ${sec(placed[placed.length - 1].end)})` : ""}`);
  for (const [l, i] of texts) {
    const k = when.indexOf(r3(l.from + (l.to - l.from) / 2)), back = v.shots[k] ?? 0.5;
    const r = ratio(lum((l as TextLayer).color, 1), back * back);
    if (r < 3) out.push(`layer ${i + 1}: the text has no box and the picture under it is about as bright (contrast ${r.toFixed(1)}:1): give it a box or a darker grade`);
  }
}
/** Cuts more than a frame off the project's beats. */
function offBeat(o: CutOpen, list: CutList, out: string[]) {
  const m = o.model, off = m.videoAt(), fd = 1 / list.fps;
  placeShots(list).slice(1).forEach((p) => {
    const frames = (p.start + off) * RATE, tick = m.framesToTicks(frames), bt = m.beatTicksAt(tick), near = Math.round(tick / bt) * bt;
    const d = (frames - m.ticksToFrames(near)) / RATE;
    if (Math.abs(d) > fd) out.push(`the cut to shot ${p.i + 1} at ${sec(p.start)} is ${r3(Math.abs(d))} s ${d > 0 ? "after" : "before"} the beat at bar ${m.barsText(near)}`);
  });
}

// ---------- The music's grid (cut to the music, pick 5) ----------

type Grid = "bar" | "beat" | "half" | "cue";
/** Grid points in picture seconds from 0 to `len` (and a little past): bars, beats, half beats or the plan's cues. */
function gridOf(o: CutOpen, by: Grid, len: number): { t: number; name: string }[] {
  const m = o.model, off = m.videoAt(), out: { t: number; name: string }[] = [];
  if (by === "cue") return (getPlan(m)?.cues ?? []).map((c, i) => ({ t: r3(c.at - off), name: `cue ${c.label ?? i + 1}` })).filter((x) => x.t >= 0 && x.t <= len + 1);
  const end = m.framesToTicks((len + off + 4) * RATE);
  let tick = 0;
  for (let n = 0; tick <= end && n < 20000; n++) {
    const t = r3(m.ticksToFrames(tick) / RATE - off);
    if (t >= -1e-6) out.push({ t: Math.max(0, t), name: `bar ${m.barsText(tick)}` });
    const step = by === "bar" ? m.ticksPerBarAt(tick) : by === "beat" ? m.beatTicksAt(tick) : m.beatTicksAt(tick) / 2;
    tick += step;
  }
  return out;
}
const nearest = (g: { t: number; name: string }[], t: number) => g.reduce((a, b) => (Math.abs(b.t - t) < Math.abs(a.t - t) ? b : a), g[0]);

/** Cuts, layer edges and keys moved onto the grid when they're within `max` seconds of it; the moves as lines. */
function snap(o: CutOpen, list: CutList, by: Grid, what: string, max: number): string[] {
  const g = gridOf(o, by, cutLength(list) + 2);
  if (!g.length) throw new Error(by === "cue" ? "no cues in the score plan (togeda score --cues …)" : "no grid");
  const lines: string[] = [];
  const near = (t: number) => { const x = nearest(g, t); return Math.abs(x.t - t) <= max && Math.abs(x.t - t) > 1e-4 ? x : null; };
  if (what === "cuts" || what === "all") {
    for (let i = 1; i < list.shots.length; i++) {
      const placed = placeShots(list), p = placed.find((x) => x.i === i)!, prev = placed.find((x) => x.i === i - 1)!;
      const to = near(p.start);
      if (!to) continue;
      const sh = list.shots[i], ps = list.shots[i - 1];
      const out = r3(ps.in + (to.t + p.xf - prev.start) * prev.speed);
      if (out <= ps.in + 0.04) continue;
      sh.at = to.t;
      if (out !== ps.out) ps.out = out;
      lines.push(`cut to shot ${i + 1}: ${sec(p.start)} → ${sec(to.t)} (${to.name}); shot ${i} now ends at ${r3(out)} s of ${ps.src}`);
    }
  }
  if (what === "layers" || what === "all") list.layers.forEach((l, i) => {
    const a = near(l.from), b = near(l.to);
    const from = a?.t ?? l.from, to = b && b.t > from ? b.t : l.to;
    if (from !== l.from || to !== l.to) { lines.push(`layer ${i + 1}: ${sec(l.from)}-${sec(l.to)} → ${sec(from)}-${sec(to)}${a ? ` (${a.name})` : ""}`); l.from = from; l.to = to; }
  });
  if (what === "keys" || what === "all") list.layers.forEach((l, i) => {
    // A key moves only between its neighbours, so a fade or a move keeps its keys apart.
    const ks = l.keys ?? [];
    ks.forEach((k, j) => {
      const x = near(l.from + k.t), t = x ? r3(x.t - l.from) : k.t;
      if (!x || t < 0 || (j > 0 && t <= ks[j - 1].t + 1e-3) || (j + 1 < ks.length && t >= ks[j + 1].t - 1e-3)) return;
      lines.push(`layer ${i + 1} key ${sec(k.t)} → ${sec(t)} (${x.name})`);
      k.t = t;
    });
    l.keys?.sort((a, b) => a.t - b.t);
  });
  return lines;
}

// ---------- Shots in raw footage (pick 4) ----------

type FoundShot = { start: number; end: number; bright: number; motion: number; still: string };
/** Every shot of a video (as the app's cut marks find them) with a still, its brightness and how much moves in it. */
function shotsOf(o: CutOpen, e: CutEnv, file: string): FoundShot[] {
  const st = statSync(file), key = `${st.size}:${Math.round(st.mtimeMs)}`;
  const kept = looks(o, "shots", `${basename(file)}.json`);
  try { const k = JSON.parse(readFileSync(kept, "utf8")); if (k.key === key) return k.shots; } catch { /* read it */ }
  const exe = e.tool();
  if (!exe) throw new Error("no togeda-picture (Mac only): cmake --build build-bridge --target togeda-picture");
  const dir = looks(o, "shots", basename(file).replace(/\.[^.]+$/, ""));
  mkdirSync(dir, { recursive: true });
  const prints = join(tmpdir(), `togeda-shots-${process.pid}.prints`);
  try {
    let raw = "";
    try { raw = execFileSync(exe, [file, "--frames", dir, "--prints", prints], { encoding: "utf8", maxBuffer: 64 << 20 }); } catch (x) { raw = String((x as { stdout?: string }).stdout ?? ""); }
    const v = JSON.parse(raw.trim() || "{}");
    if (v.error) throw new Error(`${basename(file)}: ${v.error}`);
    const buf = readFileSync(prints), rec = 8 + 144, n = Math.floor(buf.length / rec);
    const at = (i: number) => buf.readDoubleLE(i * rec);
    const px = (i: number, k: number) => buf[i * rec + 8 + k];
    const bounds = [0, ...(v.cuts as number[]), v.dur as number];
    const shots: FoundShot[] = [];
    for (let s = 0; s + 1 < bounds.length; s++) {
      let b = 0, mo = 0, cnt = 0, pairs = 0;
      for (let i = 0; i < n; i++) {
        const t = at(i);
        if (t < bounds[s] || t >= bounds[s + 1]) continue;
        let sum = 0, diff = 0;
        for (let k = 0; k < 144; k++) { sum += px(i, k); if (i > 0 && at(i - 1) >= bounds[s]) diff += Math.abs(px(i, k) - px(i - 1, k)); }
        b += sum / 144 / 255; cnt++;
        if (i > 0 && at(i - 1) >= bounds[s]) { mo += diff / 144 / 255; pairs++; }
      }
      shots.push({ start: r3(bounds[s]), end: r3(bounds[s + 1]), bright: r3(cnt ? b / cnt : 0), motion: r3(pairs ? mo / pairs : 0), still: (v.frames as string[])[s] ?? "" });
    }
    mkdirSync(dirname(kept), { recursive: true });
    writeFileSync(kept, JSON.stringify({ key, shots }));
    return shots;
  } finally { rmSync(prints, { force: true }); }
}
const moves = (m: number) => (m < 0.008 ? "still" : m < 0.03 ? "moving" : "fast");

// ---------- What's at a spot (pick 3: a pin on the picture) ----------

/** About where a layer is drawn at `t`, as [x0, y0, x1, y1] in parts of the frame (rotation left out). */
function boxOf(list: CutList, l: Layer, now: { x: number; y: number; scale: number }): [number, number, number, number] {
  const s = now.scale, x = now.x, y = now.y, A = list.w / list.h;
  if (l.kind === "adjust") return [0, 0, 1, 1];
  if (l.kind === "text") {
    const lines = l.text.split("\n"), size = (l.size ?? 0.06) * s;
    const w = Math.max(...lines.map((q) => q.length)) * size * 0.55 / A, h = lines.length * size * 1.25, pad = l.box ? size / 3 : 0;
    const x0 = l.align === "left" ? x : l.align === "right" ? x - w : x - w / 2;
    return [x0 - pad / A, y - h / 2 - pad, x0 + w + pad / A, y + h / 2 + pad];
  }
  if (l.kind === "box") { const [ax, ay] = l.anchor ?? [0, 0], w = l.w * s, h = l.h * s; return [x - ax * w, y - ay * h, x - ax * w + w, y - ay * h + h]; }
  if (l.kind === "image") { const [ax, ay] = l.anchor ?? [0.5, 0.5], w = l.w * s, h = w * A * 0.6; return [x - ax * w, y - ay * h, x - ax * w + w, y - ay * h + h]; }
  const pts = shapeLines(l, 1, 1).flatMap((q) => q.pts);
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (let i = 0; i + 1 < pts.length; i += 2) { x0 = Math.min(x0, pts[i]); x1 = Math.max(x1, pts[i]); y0 = Math.min(y0, pts[i + 1]); y1 = Math.max(y1, pts[i + 1]); }
  if (!Number.isFinite(x0)) return [x, y, x, y];
  return [x + x0 * s, y + y0 * s, x + x1 * s, y + y1 * s];
}
/** What the picture shows at a point or box of its frame at `t`: the layers over it, topmost first, then the shot. */
export function under(list: CutList, t: number, x: number, y: number, w = 0, h = 0): string[] {
  const at = cutAt(list, t), out: string[] = [];
  for (const l of [...at.layers].reverse()) {
    const [x0, y0, x1, y1] = boxOf(list, l.l, l);
    if (x + w < x0 || x > x1 || y + h < y0 || y > y1) continue;
    out.push(`${layerLine(l.l, l.i)}, drawn about ${r3(x0)}-${r3(x1)} across, ${r3(y0)}-${r3(y1)} down`);
  }
  const s = at.shots[at.shots.length - 1];
  out.push(s ? `shot ${s.p.i + 1}: ${s.p.shot.src} at ${r3(s.src)} s of the file` : "no shot: black");
  return out;
}
/** For `togeda comments`: what a pin on a cut list's frame points at (null for a picture that isn't one). */
export function underPin(m: Model, videoSeconds: number, x: number, y: number, w: number, h: number): string[] | null {
  const v = m.video();
  if (!v || v.code !== "cut") return null;
  const r = parseCut(m.videoCode(v.id) ?? "");
  return "error" in r ? null : under(r.list, videoSeconds, x, y, w, h);
}

// ---------- The command ----------

export async function cutCommand(o: CutOpen, a: CutArgs, e: CutEnv): Promise<string> {
  const [sub = "show", ...args] = a.pos;
  const f = a.flags;
  const read = () => { o.readOnly = true; };
  if (sub === "show") { read(); const c = current(o); return c ? show(c) : "no cut list yet: togeda video <project> add <video> starts one"; }
  if (sub === "schema") { read(); return JSON.stringify(cutSchema, null, 2); }
  if (sub === "file") {
    const p = args[0] ?? (typeof f.file === "string" ? f.file : "");
    if (!p || !existsSync(resolve(p))) throw new Error("usage: togeda video <project> file <list.cut>");
    const list = checked(JSON.parse(readFileSync(resolve(p), "utf8")));
    const cur = current(o);
    store(o, e, cur, list, cur?.name ?? (extname(p).toLowerCase() === ".cut" ? basename(p) : "Cut.cut"));
    return show(need(o));
  }
  if (sub === "add") {
    const src = args[0] ? resolve(args[0]) : "";
    if (!src || !existsSync(src) || !VIDEO.test(src)) throw new Error("usage: togeda video <project> add <video.mov|mp4> [--in s] [--out s] [--at t] [--xf s]");
    const name = basename(src), dest = join(o.dir, "Picture", name);
    if (!e.dry && resolve(src) !== resolve(dest) && !(existsSync(dest) && statSync(dest).size === statSync(src).size)) {
      mkdirSync(dirname(dest), { recursive: true });
      copyFileSync(src, `${dest}.part`);
      renameSync(`${dest}.part`, dest);
    }
    const cur = current(o);
    if (o.model.video() && !cur) need(o);
    const list: CutList = cur?.list ?? { w: 1920, h: 1080, fps: 25, shots: [], layers: [] };
    const exe = e.tool();
    let dur = Infinity;
    if (exe) {
      try { const v = JSON.parse(execFileSync(exe, [src, "--no-cuts"], { encoding: "utf8" }).trim()); if (v.dur) dur = v.dur; if (!cur && v.w && v.h) { list.w = v.w - (v.w % 2); list.h = v.h - (v.h % 2); list.fps = Math.min(120, Math.max(10, Math.round(v.fps * 1000) / 1000)); } } catch { /* read on the Mac */ }
    }
    const inS = f.in !== undefined ? Number(f.in) : 0, outS = f.out !== undefined ? Number(f.out) : Number.isFinite(dur) ? dur : inS + 5;
    const shot: Record<string, unknown> = { src: name, in: inS, out: Math.min(outS, dur) };
    if (f.at !== undefined) shot.at = timeOf(o, String(f.at));
    if (f.xf !== undefined) shot.xf = Number(f.xf);
    if (f.speed !== undefined) shot.speed = Number(f.speed);
    if (f.fit) shot.fit = "fit";
    if (typeof f.zoom === "string") shot.zoom = f.zoom.split(",").map(Number);
    if (typeof f.name === "string") shot.name = f.name;
    store(o, e, cur, checked({ ...list, shots: [...list.shots, shot] }));
    // A proxy to play and seek in (Picture/Proxies), made once.
    let proxy = "";
    if (exe && !e.dry) {
      const p = join(o.dir, "Picture", "Proxies", `${name.replace(/\.[^.]+$/, "")}.mp4`);
      if (!existsSync(p)) { mkdirSync(dirname(p), { recursive: true }); try { execFileSync(exe, ["--proxy", dest, p], { encoding: "utf8" }); proxy = "  (proxy made)"; } catch { proxy = "  (no proxy: the window plays the file)"; } }
    }
    return `${show(need(o))}${proxy}`;
  }
  if (sub === "shots") {
    read();
    const files = args.length ? args.map((x) => resolve(x)) : (() => {
      const pic = join(o.dir, "Picture");
      return existsSync(pic) ? readdirSync(pic).filter((n) => VIDEO.test(n) && !n.startsWith(".")).map((n) => join(pic, n)) : [];
    })();
    if (!files.length) throw new Error("no videos in the project's Picture folder: togeda video <project> shots <video>…");
    const min = f.min !== undefined ? Number(f.min) : 0;
    const out: string[] = [];
    for (const file of files) {
      if (!existsSync(file)) throw new Error(`no ${file}`);
      const found = shotsOf(o, e, file).filter((x) => x.end - x.start >= min);
      out.push(`${basename(file)}: ${found.length} shot${found.length === 1 ? "" : "s"}`);
      found.forEach((x, k) => out.push(`  shot ${k + 1}  ${x.start.toFixed(2)}-${x.end.toFixed(2)} s (${(x.end - x.start).toFixed(1)} s)  brightness ${x.bright.toFixed(2)}  ${moves(x.motion)}${x.still ? `  ${x.still}` : ""}`));
    }
    out.push("add one: togeda video <project> add <video> --in <start> --out <end>");
    return out.join("\n");
  }
  const c = need(o);
  const list = JSON.parse(JSON.stringify(c.list)) as CutList;
  const write = (l: CutList) => { store(o, e, c, checked(l)); return show(need(o)); };
  if (sub === "set" || sub === "remove" || sub === "move") {
    const what = args[0];
    if (what !== "shot" && what !== "layer") throw new Error(`usage: togeda video <project> ${sub} shot|layer <n> …`);
    const arr = (what === "shot" ? list.shots : list.layers) as unknown[];
    const i = index(args[1], arr.length, what);
    if (sub === "remove") arr.splice(i, 1);
    else if (sub === "move") { const to = index(args[2], arr.length, what); arr.splice(to, 0, ...arr.splice(i, 1)); }
    else {
      const kv = pairs(o, args.slice(2));
      if (!Object.keys(kv).length) throw new Error("set: key=value, like x=0.5 or in=3.2");
      const next = { ...(arr[i] as Record<string, unknown>), ...kv };
      for (const k of Object.keys(kv)) if (kv[k] === undefined) delete next[k];
      arr[i] = next;
    }
    return write(list);
  }
  if (sub === "layer" || sub === "title") {
    const kv = sub === "title"
      ? { kind: "text", text: args[0], ...pairs(o, args.slice(1)) }
      : { kind: args[0], ...pairs(o, args.slice(1)) };
    if (sub === "title" && !args[0]) throw new Error('usage: togeda video <project> title "<words>" --from t --to t');
    if (f.from !== undefined) kv.from = timeOf(o, String(f.from));
    if (f.to !== undefined) kv.to = timeOf(o, String(f.to));
    if (kv.from === undefined) kv.from = 0;
    if (kv.to === undefined) kv.to = Math.max(Number(kv.from) + 3, 0);
    list.layers.push(kv as unknown as Layer);
    if (f.at !== undefined) { const to = index(String(f.at), list.layers.length, "layer"); list.layers.splice(to, 0, list.layers.pop()!); }
    return write(list);
  }
  if (sub === "key") {
    const i = index(args[0], list.layers.length, "layer");
    const kv = pairs(o, args.slice(1));
    if (kv.t === undefined) throw new Error("key: t=<seconds from the layer's start> and the values, like t=0 opacity=0 then t=0.5 opacity=1");
    for (const k of Object.keys(kv)) if (k !== "t" && k !== "ease" && !(KEY_PROPS as readonly string[]).includes(k)) throw new Error(`key: ${k} isn't keyable (${KEY_PROPS.join(", ")})`);
    const l = list.layers[i];
    const keys = (l.keys ?? []).filter((k) => Math.abs(k.t - Number(kv.t)) > 1e-6);
    const old = (l.keys ?? []).find((k) => Math.abs(k.t - Number(kv.t)) <= 1e-6);
    keys.push({ ...(old ?? {}), ...kv } as Key);
    l.keys = keys.sort((x, y) => x.t - y.t);
    return write(list);
  }
  if (sub === "env" || sub === "follow") {
    const mix = typeof f.mix === "string" ? f.mix : "";
    if (sub === "env" || (mix && !list.env?.[args[2]])) {
      if (!mix) throw new Error(`${sub}: --mix <wav>, a bounce of the whole project (togeda bounce)`);
      list.env = { ...(list.env ?? {}), ...envelopes(o, mix, cutLength(list)) };
    }
    if (sub === "follow") {
      const i = index(args[0], list.layers.length, "layer"), prop = args[1], by = args[2], amount = Number(args[3]);
      if (!(KEY_PROPS as readonly string[]).includes(prop) || !by || !Number.isFinite(amount)) throw new Error(`usage: togeda video <project> follow <layer> <${KEY_PROPS.join("|")}> <loudness|low|mid|high> <amount> [--mix <wav>]`);
      if (!list.env?.[by]) throw new Error(`no envelope ${by} yet: --mix <wav> makes loudness, low, mid and high`);
      const l = list.layers[i];
      l.follow = [...(l.follow ?? []).filter((x) => !(x.prop === prop && x.by === by)), { prop: prop as (typeof KEY_PROPS)[number], by, amount }];
    }
    return write(list);
  }
  if (sub === "grid") {
    read();
    const by = (typeof f.by === "string" ? f.by : "bar") as Grid;
    if (!["bar", "beat", "half", "cue"].includes(by)) throw new Error("--by bar, beat, half or cue");
    const a = args[0] ? timeOf(o, args[0]) : 0, b = args[1] ? timeOf(o, args[1]) : cutLength(list);
    const g = gridOf(o, by, b).filter((x) => x.t >= a - 1e-6 && x.t <= b + 1e-6);
    return g.slice(0, 400).map((x) => `${x.name.padEnd(12)} ${x.t.toFixed(3)} s`).join("\n") || "nothing in that stretch";
  }
  if (sub === "snap") {
    const by = (typeof f.to === "string" ? f.to : "beat") as Grid, what = typeof f.what === "string" ? f.what : "all";
    if (!["bar", "beat", "half", "cue"].includes(by)) throw new Error("--to bar, beat, half or cue");
    if (!["cuts", "layers", "keys", "all"].includes(what)) throw new Error("--what cuts, layers, keys or all");
    const lines = snap(o, list, by, what, f.max !== undefined ? Math.max(0, Number(f.max)) : by === "bar" || by === "cue" ? 0.5 : 0.25);
    if (!lines.length) { read(); return `everything is on the ${by === "cue" ? "cues" : `${by}s`} already (or further than --max from them)`; }
    store(o, e, c, checked(list));
    return lines.join("\n");
  }
  if (sub === "fit") {
    const i = index(args[0], list.shots.length, "shot");
    if (!args[1] || !args[2]) throw new Error('usage: togeda video <project> fit <shot> <from> <to> [--stretch]: "bar 5" "bar 9" plays the shot over those bars');
    const a = timeOf(o, args[1]), b = timeOf(o, args[2]), sh = list.shots[i];
    if (b <= a) throw new Error("fit: <to> after <from>");
    sh.at = a;
    if (f.stretch) {
      const sp = (sh.out - sh.in) / (b - a);
      if (sp < 0.25 || sp > 4) throw new Error(`fit --stretch: that needs speed ${r3(sp)}; 0.25 to 4`);
      sh.speed = r3(sp);
    } else sh.out = r3(sh.in + (b - a) * (sh.speed ?? 1));
    return write(list);
  }
  if (sub === "spot") {
    read();
    const xy = (args[1] ?? "").split(",").map(Number);
    if (!args[0] || xy.length < 2 || xy.some((n) => !Number.isFinite(n))) throw new Error("usage: togeda video <project> spot <time> <x>,<y>[,<w>,<h>] (parts of the frame from its top left)");
    return under(list, timeOf(o, args[0]), xy[0], xy[1], xy[2] ?? 0, xy[3] ?? 0).join("\n");
  }
  if (sub === "diff") {
    read();
    const other = args[0] ? resolve(args[0]) : join(o.dir, "Picture", "Looks", `before ${c.name}`);
    if (!existsSync(other)) throw new Error(args[0] ? `no ${other}` : "no change to show yet: diff shows the last video edit, or diff <other.cut>");
    const r = parseCut(readFileSync(other, "utf8"));
    if ("error" in r) throw new Error(`${basename(other)}: ${r.error}`);
    return args[0] ? diff(c.list, r.list) : diff(r.list, c.list);
  }
  if (sub === "describe") {
    read();
    if (!args[0]) throw new Error("usage: togeda video <project> describe <time>");
    return describe(c, timeOf(o, args.join(" ")));
  }
  if (sub === "frames" || sub === "sheet" || sub === "strip") {
    read();
    const len = cutLength(list);
    const times = (s: string) => s.split(",").map((x) => Math.min(len - 1 / list.fps, Math.max(0, timeOf(o, x))));
    if (sub === "frames") {
      if (typeof f.at !== "string") throw new Error("usage: togeda video <project> frames --at 1.5,bar 9,… [--out dir]");
      const dir = typeof f.out === "string" ? resolve(f.out) : looks(o, `frames-${stamp()}`);
      const ts = times(f.at);
      const v = draw(o, e, list, ["--stills", ...ts.map((t) => `${t}=${join(dir, `frame-${t.toFixed(2).padStart(7, "0")}s.jpg`)}`), "--max-w", String(f["max-w"] ?? 960)]);
      return (v.stills as string[]).join("\n");
    }
    let ts: number[], labels: string[];
    if (sub === "strip") {
      if (!args[0] || !args[1]) throw new Error("usage: togeda video <project> strip <from> <to> [--n 8]");
      const a0 = timeOf(o, args[0]), a1 = timeOf(o, args[1]), n = Math.max(2, Math.min(24, Number(f.n ?? 8)));
      ts = Array.from({ length: n }, (_, k) => r3(a0 + ((a1 - a0) * k) / (n - 1))).map((t) => Math.min(len - 1 / list.fps, Math.max(0, t)));
      labels = ts.map((t) => `${t.toFixed(2)} s`);
    } else if (typeof f.at === "string") { ts = times(f.at); labels = ts.map((t) => `${t.toFixed(2)} s`); }
    else if (f.every !== undefined) { const s = Math.max(0.1, Number(f.every)); ts = []; for (let t = 0; t < len; t += s) ts.push(r3(t)); ts = ts.slice(0, 120); labels = ts.map((t) => `${t.toFixed(2)} s`); }
    else {
      // Each shot's middle, and each layer's when it has no shot of its own.
      const placed = placeShots(list);
      ts = placed.map((p) => r3(p.start + (p.end - p.start) / 2));
      labels = placed.map((p) => `shot ${p.i + 1} · ${(p.start + (p.end - p.start) / 2).toFixed(2)} s`);
      if (!ts.length) { ts = list.layers.map((l) => r3(l.from + (l.to - l.from) / 2)); labels = ts.map((t, k) => `layer ${k + 1} · ${t.toFixed(2)} s`); }
    }
    const out = typeof f.out === "string" ? resolve(f.out) : looks(o, `${sub}-${stamp()}.jpg`);
    mkdirSync(dirname(out), { recursive: true });
    draw(o, e, list, ["--sheet", out, "--at", ts.join(","), "--labels", labels.join("|"), "--cols", String(f.cols ?? (sub === "strip" ? ts.length : 4))]);
    return out;
  }
  if (sub === "check") {
    read();
    const out: string[] = [];
    check(o, e, c, out);
    offBeat(o, list, out);
    return out.length ? out.join("\n") : "nothing found: no black or flash frames, text in title safe and readable, cuts on the beat";
  }
  if (sub === "proxies") {
    read();
    const exe = e.tool();
    if (!exe) throw new Error("no togeda-picture (Mac only)");
    const made: string[] = [];
    for (const s of new Set(list.shots.map((x) => x.src))) {
      const p = join(o.dir, "Picture", "Proxies", `${s.replace(/\.[^.]+$/, "")}.mp4`);
      if (existsSync(p) || e.dry) continue;
      mkdirSync(dirname(p), { recursive: true });
      execFileSync(exe, ["--proxy", join(o.dir, "Picture", s), p], { encoding: "utf8" });
      made.push(p);
    }
    return made.length ? `made ${made.join("\n")}` : "every shot has its proxy";
  }
  if (sub === "export") {
    read();
    const out = args[0] ? resolve(args[0]) : join(o.dir, "Bounced Files", `${c.name.replace(/\.cut$/i, "")}.mov`);
    const files: Record<string, string> = {};
    for (const s of new Set([...list.shots.map((x) => x.src), ...list.layers.flatMap((l) => [...(l.kind === "image" ? [l.src] : []), ...(l.fx ?? []).flatMap((x) => (x.file ? [x.file] : []))])])) {
      const p = join(o.dir, "Picture", s);
      if (existsSync(p)) { const st = statSync(p); files[s] = `${st.size}:${Math.round(st.mtimeMs)}`; }
    }
    const segs = segments(list, files, (s) => createHash("sha256").update(s).digest("hex").slice(0, 32));
    if (e.dry) return `would render ${segs.length} stretches into ${out}`;
    const cache = join(o.dir, "Picture", "Render Cache");
    const sf = join(tmpdir(), `togeda-cut-segs-${process.pid}.json`);
    writeFileSync(sf, JSON.stringify(segs.map((s) => ({ from: s.from, to: s.to, key: s.key }))));
    mkdirSync(dirname(out), { recursive: true });
    const t0 = Date.now();
    try {
      const v = draw(o, e, list, ["--render", out, "--cache", cache, "--segments", sf, "--codec", String(f.codec ?? "h264"), ...(typeof f.mix === "string" ? ["--audio", resolve(f.mix)] : [])]);
      return `${out}  ${segs.length} stretches, ${v.rendered} rendered now, ${segs.length - Number(v.rendered)} kept (${((Date.now() - t0) / 1000).toFixed(1)} s)`;
    } finally { rmSync(sf, { force: true }); }
  }
  throw new Error(`no video ${sub}: togeda help video`);
}
