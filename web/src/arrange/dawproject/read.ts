// Reads a DAWproject file (https://github.com/bitwig/dawproject, MIT) into an
// import plan for our project model: audio tracks, return tracks, group
// tracks (as tracks their tracks play into with Audio To), audio clips with
// fades and warp mode, volume, pan, mute, sends, volume and pan automation,
// plug-ins with their settings (Main's too), Session View scenes and clip
// slots, markers, tempo and time signature. Everything Togeda can't play
// (MIDI, the source DAW's own effects, VCAs, video...) is listed in the
// plan's report instead of being dropped silently.
//
// Times: DAWproject nests timelines (arrangement lanes, clips, clips inside
// clips, warp maps) in beats or seconds. We walk the tree carrying, for each
// timeline, how its local time maps to absolute seconds through the source's
// tempo map, so every clip lands where it was heard. Our project then uses one
// tempo (the source's first), and absolute seconds become ticks at that tempo.
// A clip whose audio doesn't play at its natural speed (warped, or stretched
// to the tempo) gets a warp map, which ./apply.ts turns into warp markers.

import type { WarpMode } from "../model";
import { checkPlan } from "./check";
import { BUILTIN_TAGS, PLUGIN_TAGS, auIdFrom, auPresetId, deviceOff, devices, toBase64, vst3Uid, vstPreset } from "./plugins";
import { kid, kids, parseXml, xsBool, type El } from "./xml";
import { LIMIT_PRESET, Zip, normPath } from "./zip";
import { BRIDGE } from "../bridge/name";

export type Unit = "beats" | "seconds";

export type PlanFx = { key: string; plugin: string; name: string; vendor: string; format: string; bypass: boolean; state: string | null;
  /** Parameters the file holds with a value (parameter id -> 0..1); played only when the plug-in has no saved settings, since the settings already hold them. */
  params: Record<string, number> };
/** One automation lane: `target` is "vol", "pan" or "fx:<slot key>:<param id>" (automation.md AUT-3). */
export type PlanAuto = { target: string; name: string; points: { sec: number; value: number; hold: boolean }[] };
export type PlanClip = {
  file: string;
  name: string;
  /** Absolute seconds. */
  start: number;
  length: number;
  /** Source seconds at the clip's start. */
  offset: number;
  fadeIn: number;
  fadeOut: number;
  /** For audio that doesn't play at its natural speed: (seconds from start, source seconds) points. */
  warp: [number, number][] | null;
  /** The warp mode its audio's `algorithm` names (Complex when it names none we know). */
  mode: WarpMode;
};
/** A Session View clip: `scene` indexes Plan.scenes; `clip` starts at 0; `len` is its loop length (or, played once, its length) in seconds. */
export type PlanSlot = { scene: number; clip: PlanClip; loop: boolean; len: number };
export type PlanTrack = {
  key: string;
  kind: "audio" | "return";
  name: string;
  color: string | null;
  volumeDb: number;
  pan: number;
  mute: boolean;
  fx: PlanFx[];
  clips: PlanClip[];
  auto: PlanAuto[];
  sends: { to: string; db: number; pre: boolean }[];
  /** Audio To: the key of the track or return this one plays into; absent for Main (or its group). */
  out?: string;
  /** A group (a Track with Tracks inside): it sums them and holds no clips. */
  group?: boolean;
  /** The key of the group this track sits in. */
  parent?: string;
  slots: PlanSlot[];
};
export type Report = { changed: string[]; skipped: string[] };
export type Plan = {
  app: string;
  bpm: number;
  sig: [number, number];
  /** The source's tempo map (./apply.ts keeps it in an empty project): points in beats, and signature changes. */
  tempo: { beat: number; bpm: number; linear: boolean }[];
  sigs: { beat: number; n: number; d: number }[];
  tracks: PlanTrack[];
  master: { volumeDb: number; auto: PlanAuto[]; fx: PlanFx[] };
  markers: { sec: number; name: string }[];
  /** Session View scene names, in order. */
  scenes: string[];
  report: Report;
};

/** Plug-in settings above this many base64 characters stay behind: one sync message is capped at 256 KiB (CD-50). */
export const MAX_IMPORT_STATE = 180_000;
/** Return tracks the engine will have (ENG-24). */
export const MAX_RETURNS = 4;
const MIN_DB = -200; // -inf (CD-4)
/** Most points a file's tempo ramps are sampled at (a ramp over thousands of beats would fill the tab's memory). */
export const MAX_RAMP_SAMPLES = 20_000;

const num = (s: string | undefined): number | undefined => {
  if (s === undefined || s === "") return undefined;
  if (s === "inf") return Infinity;
  if (s === "-inf") return -Infinity;
  const v = Number(s);
  return Number.isFinite(v) ? v : undefined;
};
const unitOf = (s: string | undefined): Unit | undefined => (s === "beats" || s === "seconds" ? s : undefined);
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

/** A warp mode from an audio `algorithm`: ours (write.ts WARP_ALGORITHM) and other DAWs' names for the same ideas. */
export function warpMode(algorithm: string | undefined): WarpMode {
  const a = (algorithm ?? "").toLowerCase().replace(/[^a-z]/g, "");
  if (/repitch|varispeed|resample|tape|raw/.test(a)) return "repitch";
  if (/beats|slice|slicing|drum|rhythm|transient/.test(a)) return "beats";
  return "complex";
}

// ---------- Tempo map ----------

type TempoPoint = { beat: number; bpm: number; linear: boolean; sec: number };

/** Beats and seconds through the source's tempo, constant or with automation (hold or linear ramps). */
export class Tempo {
  private p: TempoPoint[];
  constructor(base: number, auto: { beat: number; bpm: number; linear: boolean }[]) {
    const pts = auto.filter((a) => a.bpm > 0 && Number.isFinite(a.beat)).sort((a, b) => a.beat - b.beat);
    if (!pts.length) pts.push({ beat: 0, bpm: base, linear: false });
    this.p = pts.map((a) => ({ ...a, sec: 0 }));
    for (let i = 1; i < this.p.length; i++) {
      const a = this.p[i - 1], b = this.p[i];
      b.sec = a.sec + this.span(a, b, b.beat);
    }
    // Shift so that beat 0 is second 0.
    const zero = this.sec(0);
    for (const q of this.p) q.sec -= zero;
  }
  get constant(): boolean { return this.p.every((q) => q.bpm === this.p[0].bpm); }
  get first(): number { return this.p[0].bpm; }
  get changes(): number { return this.p.filter((q, i) => i > 0 && q.bpm !== this.p[i - 1].bpm).length; }
  /** The points, in order: from `beat` the tempo is `bpm`, gliding to the next point's when `linear`. */
  get points(): { beat: number; bpm: number; linear: boolean }[] { return this.p.map(({ beat, bpm, linear }) => ({ beat, bpm, linear })); }

  // Seconds from point a to beat x inside the segment a..b (b may be absent).
  private span(a: TempoPoint, b: TempoPoint | undefined, x: number): number {
    if (b && a.linear && b.bpm !== a.bpm) {
      const k = (b.bpm - a.bpm) / (b.beat - a.beat);
      return (60 / k) * Math.log((a.bpm + k * (x - a.beat)) / a.bpm);
    }
    return (60 * (x - a.beat)) / a.bpm;
  }
  private seg(key: "beat" | "sec", v: number): number {
    let lo = 0, hi = this.p.length - 1;
    while (lo < hi) { const m = (lo + hi + 1) >> 1; if (this.p[m][key] <= v) lo = m; else hi = m - 1; }
    return lo;
  }
  sec(beat: number): number {
    const i = this.seg("beat", beat), a = this.p[i];
    if (beat < a.beat) return a.sec + (60 * (beat - a.beat)) / a.bpm;
    return a.sec + this.span(a, this.p[i + 1], beat);
  }
  beat(sec: number): number {
    const i = this.seg("sec", sec), a = this.p[i], b = this.p[i + 1];
    if (sec < a.sec || !(b && a.linear && b.bpm !== a.bpm)) return a.beat + ((sec - a.sec) * a.bpm) / 60;
    const k = (b.bpm - a.bpm) / (b.beat - a.beat);
    return a.beat + (a.bpm * (Math.exp((k * (sec - a.sec)) / 60) - 1)) / k;
  }
  /** True when `breaks()` had to sample ramps farther apart than a quarter beat to stay inside MAX_RAMP_SAMPLES. */
  coarse = false;
  /** Absolute seconds where beats-to-seconds bends: tempo points, and every quarter beat on ramps (farther apart on very long ones). */
  breaks(): number[] {
    if (this.constant) return [];
    let ramp = 0;
    this.p.forEach((a, i) => { const b = this.p[i + 1]; if (b && a.linear && b.bpm !== a.bpm) ramp += b.beat - a.beat; });
    const step = Math.max(0.25, ramp / MAX_RAMP_SAMPLES);
    this.coarse = step > 0.25;
    const out: number[] = [];
    this.p.forEach((a, i) => {
      out.push(a.sec);
      const b = this.p[i + 1];
      if (b && a.linear && b.bpm !== a.bpm) for (let x = a.beat + step; x < b.beat; x += step) out.push(this.sec(x));
    });
    return out;
  }
}

// ---------- Walking the timelines ----------

type Fade = { at: number; len: number; out: boolean };
type Ctx = {
  track: string | null;
  unit: Unit;
  /** Local time in unit u to absolute seconds, and back. */
  abs(t: number, u: Unit): number;
  inv(a: number, u: Unit): number;
  /** The audible window, absolute seconds. */
  from: number;
  to: number;
  /** Absolute seconds where abs() bends (warp points, tempo changes). */
  breaks: number[];
  fades: Fade[];
  inClip: boolean;
  name: string;
  /** Where audio goes instead of its track's arrangement clips (a Session View slot). */
  sink?: PlanClip[];
  mode?: WarpMode;
};

type RawAuto = { param: string; unit: string | undefined; points: { sec: number; value: number; hold: boolean }[] };
type Tally = { notes: number; clipAuto: number; video: number; disabled: number; audio: PlanClip[]; auto: RawAuto[] };

type Param = { el: El; channel: El; kind: "vol" | "pan" | "mute" | "send" | "fx" | "other"; device?: El };

export async function readDawproject(file: Blob): Promise<{ plan: Plan; zip: Zip }> {
  const zip = await Zip.open(file);
  const entry = zip.find("project.xml");
  if (!entry) throw new Error("This file has no project.xml, so it isn't a DAWproject file");
  const project = parseXml(await zip.text(entry));
  if (project.name !== "Project") throw new Error("project.xml doesn't hold a DAWproject project");
  const plan = checkPlan(await buildPlan(project, zip));
  return { plan, zip };
}

/** Builds the plan from a parsed project.xml; `zip` supplies plug-in settings and tells which audio is inside. */
export async function buildPlan(project: El, zip: Zip): Promise<Plan> {
  const report: Report = { changed: [], skipped: [] };
  const skip = (s: string) => report.skipped.push(s);
  const change = (s: string) => report.changed.push(s);

  // Every element with an id, for references (alias clips, parameters, channels).
  const byId = new Map<string, El>();
  (function index(el: El) {
    if (el.attrs.id) byId.set(el.attrs.id, el);
    el.children.forEach(index);
  })(project);

  const app = kid(project, "Application");
  const appName = app ? `${app.attrs.name ?? ""} ${app.attrs.version ?? ""}`.trim() : "";

  // ----- Tempo and time signature -----
  const transport = kid(project, "Transport");
  const baseBpm = num(kid(transport ?? project, "Tempo")?.attrs.value) ?? 120;
  const ts = transport && kid(transport, "TimeSignature");
  const sig: [number, number] = [Math.round(num(ts?.attrs.numerator) ?? 4), Math.round(num(ts?.attrs.denominator) ?? 4)];
  if (!(sig[0] >= 1 && sig[0] <= 32) || ![1, 2, 4, 8, 16, 32].includes(sig[1])) { sig[0] = 4; sig[1] = 4; }
  const arrangement = kid(project, "Arrangement");
  const lanes = arrangement && kid(arrangement, "Lanes");
  const arrUnit = unitOf(lanes?.attrs.timeUnit) ?? "beats";
  const tempoAuto = arrangement && kid(arrangement, "TempoAutomation");
  const tempoPts: { beat: number; bpm: number; linear: boolean }[] = [];
  if (tempoAuto) {
    const u = unitOf(tempoAuto.attrs.timeUnit) ?? arrUnit;
    let lastSec = 0, lastBeat = 0, lastBpm = baseBpm, lastLinear = false;
    const pts = kids(tempoAuto, "RealPoint").map((p) => ({ t: num(p.attrs.time), v: num(p.attrs.value), linear: p.attrs.interpolation === "linear" }))
      .filter((p): p is { t: number; v: number; linear: boolean } => p.t !== undefined && p.v !== undefined && p.v > 0)
      .sort((a, b) => a.t - b.t);
    for (const p of pts) {
      // Points in seconds: a hold counts beats at its tempo; a ramp takes the beats that make the glide last exactly until the point
      // (the mean of its two tempos on the log scale, as Tempo.span glides).
      const dt = p.t - lastSec;
      const beat = u === "beats" ? p.t
        : lastBeat + (lastLinear && lastBpm !== p.v ? (dt * (p.v - lastBpm)) / (60 * Math.log(p.v / lastBpm)) : (dt * lastBpm) / 60);
      tempoPts.push({ beat, bpm: p.v, linear: p.linear });
      lastSec = p.t; lastBeat = beat; lastBpm = p.v; lastLinear = p.linear;
    }
  }
  const tempo = new Tempo(baseBpm, tempoPts);
  const bpm = Math.min(999, Math.max(20, tempo.first));
  const sigAuto = arrangement && kid(arrangement, "TimeSignatureAutomation");
  const sigs: Plan["sigs"] = [];
  if (sigAuto) {
    const u = unitOf(sigAuto.attrs.timeUnit) ?? arrUnit;
    for (const p of kids(sigAuto, "TimeSignaturePoint")) {
      const t = num(p.attrs.time), n = Math.round(num(p.attrs.numerator) ?? 0), d = Math.round(num(p.attrs.denominator) ?? 0);
      if (t === undefined || !(n >= 1 && n <= 32) || ![1, 2, 4, 8, 16, 32].includes(d)) continue;
      sigs.push({ beat: u === "beats" ? t : tempo.beat(t), n, d });
    }
    sigs.sort((a, b) => a.beat - b.beat);
  }

  // ----- Structure: tracks, channels, parameters -----
  type Info = { el: El; channel: El | null; role: string; name: string; group: boolean; depth: number; parent: Info | null };
  const infos: Info[] = [];
  const byChannel = new Map<string, Info>();
  const params = new Map<string, Param>();
  const structure = kid(project, "Structure");
  (function walkStructure(parent: El | undefined, depth: number, up: Info | null) {
    for (const el of parent?.children ?? []) {
      // A Channel on its own (outside a Track) is a track too; a Track's own Channel isn't another one.
      if (el.name !== "Track" && (el.name !== "Channel" || up)) continue;
      const channel = el.name === "Channel" ? el : kid(el, "Channel") ?? null;
      const children = el.name === "Track" ? kids(el, "Track") : [];
      const role = channel?.attrs.role ?? "regular";
      const info: Info = {
        el, channel, role, depth, parent: up,
        name: (el.attrs.name ?? channel?.attrs.name ?? "Track").slice(0, 64),
        group: children.length > 0 || role === "submix",
      };
      infos.push(info);
      if (channel) {
        if (channel.attrs.id) byChannel.set(channel.attrs.id, info);
        const p = (name: string, kind: Param["kind"]) => {
          const e = kid(channel, name);
          if (e?.attrs.id) params.set(e.attrs.id, { el: e, channel, kind });
        };
        p("Volume", "vol"); p("Pan", "pan"); p("Mute", "mute");
        for (const s of kids(kid(channel, "Sends") ?? channel, "Send")) {
          for (const c of s.children) if (c.attrs.id) params.set(c.attrs.id, { el: c, channel, kind: "send" });
        }
        for (const d of devices(channel)) {
          for (const c of kid(d, "Parameters")?.children ?? []) if (c.attrs.id) params.set(c.attrs.id, { el: c, channel, kind: "fx", device: d });
          for (const c of kids(d, "Enabled")) if (c.attrs.id) params.set(c.attrs.id, { el: c, channel, kind: "other", device: d });
        }
      }
      if (children.length) walkStructure(el, depth + 1, info);
    }
  })(structure, 0, null);
  // Tracks are referenced by the Track's id; map them to their info too.
  const byTrack = new Map<string, Info>();
  for (const i of infos) if (i.el.attrs.id) byTrack.set(i.el.attrs.id, i);
  const infoOf = (id: string | null) => (id ? byTrack.get(id) ?? byChannel.get(id) : undefined);

  // ----- Arrangement: clips, notes, automation per track -----
  const tallies = new Map<Info, Tally>();
  const tally = (id: string | null): Tally | null => {
    const info = infoOf(id);
    if (!info) return null;
    let t = tallies.get(info);
    if (!t) tallies.set(info, (t = { notes: 0, clipAuto: 0, video: 0, disabled: 0, audio: [], auto: [] }));
    return t;
  };
  const missing = new Set<string>();
  const warpedRatios: { track: string | null; ratio: number }[] = [];
  let launcher = 0;

  const root: Ctx = {
    track: null, unit: arrUnit,
    abs: (t, u) => (u === "beats" ? tempo.sec(t) : t),
    inv: (a, u) => (u === "beats" ? tempo.beat(a) : a),
    from: -Infinity, to: Infinity, breaks: tempo.breaks(), fades: [], inClip: false, name: "",
  };

  if (tempo.coarse) change(`The file's tempo ramps are very long, so they're followed at up to ${MAX_RAMP_SAMPLES.toLocaleString("en-US")} points; clips on a steep ramp may sit a little off.`);

  const CONTENT = new Set(["Timeline", "Lanes", "Notes", "Clips", "ClipSlot", "Markers", "Warps", "Audio", "Video", "Points"]);

  function walk(el: El, parent: Ctx) {
    let ctx = parent;
    if (el.attrs.track) ctx = { ...ctx, track: el.attrs.track };
    const u = unitOf(el.attrs.timeUnit);
    if (u) ctx = { ...ctx, unit: u };
    switch (el.name) {
      case "Lanes":
      case "Timeline":
        for (const c of el.children) if (CONTENT.has(c.name)) walk(c, ctx);
        break;
      case "Clips":
        for (const c of kids(el, "Clip")) clip(c, ctx);
        break;
      case "Notes": {
        const t = tally(ctx.track);
        if (t) t.notes += kids(el, "Note").length;
        break;
      }
      case "Audio":
        audio(el, ctx);
        break;
      case "Warps":
        warps(el, ctx);
        break;
      case "Points":
        if (ctx.inClip) { const t = tally(ctx.track); if (t) t.clipAuto++; }
        else automation(el, ctx);
        break;
      case "Video": {
        const t = tally(ctx.track);
        if (t) t.video++;
        break;
      }
      case "ClipSlot":
        if (!ctx.sink) launcher++; // only Scenes hold Session View slots
        break;
    }
  }

  function clip(c: El, ctx: Ctx) {
    if (xsBool(c.attrs.enable) === false) { const t = tally(ctx.track); if (t) t.disabled++; return; }
    const T = num(c.attrs.time) ?? 0;
    const P = num(c.attrs.playStart) ?? 0;
    const playStop = num(c.attrs.playStop);
    const U = unitOf(c.attrs.contentTimeUnit) ?? ctx.unit;
    const S = ctx.abs(T, ctx.unit);
    const Sb = tempo.beat(S);
    // Offsets from the clip's start, in either unit, to absolute seconds and back.
    // In the timeline's own unit they go through the parent's time (a warp on it stretches what's inside too).
    const base = (d: number, u: Unit) => (u === ctx.unit ? ctx.abs(T + d, u) : u === "seconds" ? S + d : tempo.sec(Sb + d));
    const binv = (a: number, u: Unit) => (u === ctx.unit ? ctx.inv(a, u) - T : u === "seconds" ? a - S : tempo.beat(a) - Sb);
    const dur = num(c.attrs.duration);
    const E = dur !== undefined ? ctx.abs(T + dur, ctx.unit) : playStop !== undefined ? base(playStop - P, U) : Infinity;

    const fu = unitOf(c.attrs.fadeTimeUnit) ?? ctx.unit;
    const fadeLen = (v: number | undefined, at: number) => {
      const x = Math.abs(v ?? 0);
      return fu === "seconds" ? x : Math.abs(tempo.sec(tempo.beat(at) + x) - at);
    };
    const fi = num(c.attrs.fadeInTime) ?? 0;
    const fiSec = fadeLen(fi, S);
    const foSec = fadeLen(num(c.attrs.fadeOutTime), E);
    // A negative fade-in makes the clip start that much earlier (a crossfade).
    const startWin = fi < 0 ? S - fiSec : S;

    let content: El | undefined = c.children.find((k) => CONTENT.has(k.name));
    if (!content && c.attrs.reference) content = byId.get(c.attrs.reference);
    if (!content) return;

    const Ls = num(c.attrs.loopStart), Le = num(c.attrs.loopEnd);
    const segs: { cs: number; ce: number; d0: number }[] = [];
    if (Ls !== undefined && Le !== undefined && Le > Ls) {
      if (P < Le) segs.push({ cs: P, ce: Le, d0: 0 });
      let d = Math.max(0, Le - P);
      for (let k = 0; k < 10000 && base(d, U) < E - 1e-9; k++, d += Le - Ls) segs.push({ cs: Ls, ce: Le, d0: d });
    } else {
      segs.push({ cs: P, ce: playStop ?? Infinity, d0: 0 });
    }
    segs.forEach((g, k) => {
      const from = Math.max(ctx.from, k === 0 ? startWin : base(g.d0, U));
      const to = Math.min(ctx.to, E, Number.isFinite(g.ce) ? base(g.d0 + g.ce - g.cs, U) : Infinity);
      if (!(to > from + 1e-6)) return;
      const fades = [...ctx.fades, { at: E, len: foSec, out: true }];
      if (k === 0) fades.push({ at: startWin, len: fiSec, out: false });
      walk(content!, {
        ...ctx, unit: U, from, to, fades, inClip: true,
        name: c.attrs.name || ctx.name,
        abs: (t, u) => base(t - g.cs + g.d0, u),
        inv: (a, u) => binv(a, u) - g.d0 + g.cs,
      });
    });
  }

  function warps(w: El, ctx: Ctx) {
    const outer = unitOf(w.attrs.timeUnit) ?? ctx.unit;
    const inner = unitOf(w.attrs.contentTimeUnit) ?? "seconds";
    const pts = kids(w, "Warp")
      .map((p) => ({ t: num(p.attrs.time), c: num(p.attrs.contentTime) }))
      .filter((p): p is { t: number; c: number } => p.t !== undefined && p.c !== undefined)
      .sort((a, b) => a.t - b.t);
    const content = w.children.filter((k) => CONTENT.has(k.name));
    if (pts.length < 2) {
      // Not a usable map: one point is an offset, none plays the content as is.
      const off = pts[0] ? pts[0].t - pts[0].c : 0;
      for (const k of content) walk(k, { ...ctx, unit: inner, abs: (t, u) => ctx.abs(t + off, u), inv: (a, u) => ctx.inv(a, u) - off });
      return;
    }
    // Piecewise linear both ways, extended past the ends by the end segments.
    const lerp = (x: number, xs: number[], ys: number[]) => {
      let i = 1;
      while (i < xs.length - 1 && xs[i] < x) i++;
      const x0 = xs[i - 1], x1 = xs[i];
      return x1 === x0 ? ys[i] : ys[i - 1] + ((x - x0) * (ys[i] - ys[i - 1])) / (x1 - x0);
    };
    const ts = pts.map((p) => p.t), cs = pts.map((p) => p.c);
    const toOuter = (c: number) => lerp(c, cs, ts);
    const toInner = (t: number) => lerp(t, ts, cs);
    const breaks = [...ctx.breaks, ...ts.map((t) => ctx.abs(t, outer))];
    for (const k of content) {
      walk(k, {
        ...ctx, unit: inner, breaks,
        abs: (c) => ctx.abs(toOuter(c), outer),
        inv: (a) => toInner(ctx.inv(a, outer)),
      });
    }
  }

  function audio(a: El, ctx: Ctx) {
    const t = tally(ctx.track);
    const list = ctx.sink ?? t?.audio;
    const f = kid(a, "File");
    if (!t || !list || !f?.attrs.path) return;
    const path = normPath(f.attrs.path);
    const duration = num(a.attrs.duration) ?? Infinity;
    const from = Math.max(ctx.from, ctx.abs(0, "seconds"));
    const to = Math.min(ctx.to, ctx.abs(duration, "seconds"));
    if (!(to - from > 0.001) || !Number.isFinite(from) || !Number.isFinite(to)) return;
    if (xsBool(f.attrs.external) === true || !zip.find(path)) { missing.add(f.attrs.path); return; }

    const src0 = ctx.inv(from, "seconds"), src1 = ctx.inv(to, "seconds");
    const inside = [...new Set(ctx.breaks.filter((b) => b > from + 1e-6 && b < to - 1e-6))].sort((x, y) => x - y);
    const ratio = (src1 - src0) / (to - from);
    const straight = Math.abs(ratio - 1) < 0.001 && [...inside, (from + to) / 2].every((b) => Math.abs(ctx.inv(b, "seconds") - (src0 + b - from)) < 0.0005);
    let warp: [number, number][] | null = null;
    if (!straight) {
      warp = [];
      for (const b of [from, ...inside, to]) {
        const p: [number, number] = [b - from, Math.min(duration, Math.max(0, ctx.inv(b, "seconds")))];
        if (!warp.length || p[0] > warp[warp.length - 1][0] + 1e-6) warp.push(p);
      }
      if (!ctx.sink) warpedRatios.push({ track: ctx.track, ratio });
    }
    const fade = (out: boolean, at: number) => Math.max(0, ...ctx.fades.filter((x) => x.out === out && Math.abs(x.at - at) < 0.002).map((x) => x.len));
    const base = path.split("/").pop()!.replace(/\.[^.]+$/, "");
    list.push({
      file: path, name: (ctx.name || base).slice(0, 64), start: from, length: to - from, offset: src0,
      fadeIn: Math.min(fade(false, from), to - from), fadeOut: Math.min(fade(true, to), to - from), warp,
      mode: warpMode(a.attrs.algorithm),
    });
  }

  function automation(points: El, ctx: Ctx) {
    const target = kid(points, "Target");
    const t = tally(ctx.track);
    if (!target?.attrs.parameter) {
      if (target?.attrs.expression && t) t.clipAuto++; // MIDI expression lanes go with the MIDI
      return;
    }
    const p = params.get(target.attrs.parameter);
    const owner = tally(p?.channel.attrs.id ?? null) ?? t;
    if (!p || !owner) return;
    const out: RawAuto = { param: target.attrs.parameter, unit: points.attrs.unit, points: [] };
    for (const e of points.children) {
      const time = num(e.attrs.time), value = num(e.attrs.value) ?? (e.attrs.value === "true" ? 1 : e.attrs.value === "false" ? 0 : undefined);
      if (time === undefined || value === undefined) continue;
      out.points.push({ sec: ctx.abs(time, ctx.unit), value, hold: e.attrs.interpolation !== "linear" });
    }
    out.points.sort((x, y) => x.sec - y.sec);
    if (out.points.length) owner.auto.push(out);
  }

  if (lanes) walk(lanes, root);
  for (const c of arrangement?.children ?? []) if (c.name !== "Lanes" && c.name !== "Markers" && CONTENT.has(c.name) && c !== tempoAuto && c !== sigAuto) walk(c, root);

  // ----- Session View: each scene's clip slots -----
  // A slot's clip plays from its loop start (or play start) for one loop,
  // or once to its end; we read it as a clip at 0 with no loop and keep the
  // first audio in it.
  const sceneNames: string[] = [];
  const slotsOf = new Map<Info, PlanSlot[]>();
  let slotsLeft = 0;
  const MAX_SCENES = 256;
  for (const sc of kids(kid(project, "Scenes") ?? project, "Scene")) {
    if (sceneNames.length >= MAX_SCENES) { slotsLeft++; continue; }
    const scene = sceneNames.push((sc.attrs.name ?? "").slice(0, 64)) - 1;
    const found: { clip: El; track: string | null; unit: Unit }[] = [];
    (function find(el: El, track: string | null, unit: Unit) {
      const tr = el.attrs.track ?? track, u = unitOf(el.attrs.timeUnit) ?? unit;
      if (el.name === "Clip") { found.push({ clip: el, track: tr, unit: u }); return; }
      for (const c of el.children) if (c.name === "Clip" || CONTENT.has(c.name)) find(c, tr, u);
    })(sc, null, arrUnit);
    const seen = new Set<Info>();
    for (const f of found) {
      const info = infoOf(f.track);
      if (!info || seen.has(info)) continue;
      const a = f.clip.attrs;
      const loop = a.loopStart !== undefined && a.loopEnd !== undefined && Number(a.loopEnd) > Number(a.loopStart);
      const once: El = {
        ...f.clip,
        attrs: { ...a, time: "0", duration: "", loopStart: "", loopEnd: "",
          ...(loop ? { playStart: a.loopStart, playStop: a.loopEnd } : a.playStop === undefined && a.duration !== undefined ? { duration: a.duration } : {}) },
      };
      const sink: PlanClip[] = [];
      clip(once, { ...root, track: f.track, unit: f.unit, sink });
      const c = sink.find((x) => x.start < 0.001);
      if (!c) continue;
      c.start = 0;
      // The loop (or the clip) can run past its audio: its length counts, not the audio's.
      const secs = (v: number | undefined, u: Unit) => (v === undefined || !(v > 0) ? undefined : u === "beats" ? tempo.sec(v) - tempo.sec(0) : v);
      const len = (loop ? secs(Number(a.loopEnd) - Number(a.loopStart), unitOf(a.contentTimeUnit) ?? f.unit) : secs(num(a.duration), f.unit)) ?? c.length;
      seen.add(info);
      slotsOf.set(info, [...(slotsOf.get(info) ?? []), { scene, clip: c, loop, len: Math.min(len, 3600) }]);
    }
  }
  if (slotsLeft) skip(`${plural(slotsLeft, "scene")} past the first ${MAX_SCENES}`);

  // ----- Markers -----
  const markers: Plan["markers"] = [];
  const mk = arrangement && kid(arrangement, "Markers");
  if (mk) {
    const u = unitOf(mk.attrs.timeUnit) ?? arrUnit;
    for (const m of kids(mk, "Marker")) {
      const time = num(m.attrs.time);
      if (time !== undefined) markers.push({ sec: root.abs(time, u), name: (m.attrs.name ?? "").slice(0, 64) });
    }
  }

  // ----- Values -----
  const toDb = (v: number, unit: string | undefined, el: El): number => {
    let x = v;
    let u = unit ?? el.attrs.unit;
    if (u === "normalized" && el.attrs.unit && el.attrs.unit !== "normalized") {
      const lo = num(el.attrs.min) ?? 0, hi = num(el.attrs.max) ?? 1;
      x = lo + v * (hi - lo);
      u = el.attrs.unit;
    }
    const db = u === "decibel" ? x : x <= 0 ? -Infinity : 20 * Math.log10(x); // linear gain otherwise
    return Math.min(6, Math.max(MIN_DB, db));
  };
  const toPan = (v: number, unit: string | undefined, el: El): number => {
    const u = unit ?? el.attrs.unit;
    let lo = num(el.attrs.min), hi = num(el.attrs.max);
    if (u === "normalized") { lo = 0; hi = 1; }
    else if (u === "percent" && (lo === undefined || hi === undefined)) { lo = -100; hi = 100; }
    if (lo === undefined || hi === undefined || hi <= lo) { lo = -1; hi = 1; }
    return Math.min(1, Math.max(-1, ((v - lo) / (hi - lo)) * 2 - 1));
  };
  const toNorm = (v: number, unit: string | undefined, el: El): number => {
    if (el.name === "BoolParameter") return v >= 0.5 ? 1 : 0;
    if (el.name === "EnumParameter") { const n = num(el.attrs.count) ?? 2; return n > 1 ? Math.min(1, Math.max(0, Math.round(v) / (n - 1))) : 0; }
    if ((unit ?? el.attrs.unit) === "normalized") return Math.min(1, Math.max(0, v));
    const lo = num(el.attrs.min) ?? 0, hi = num(el.attrs.max) ?? 1;
    return hi > lo ? Math.min(1, Math.max(0, (v - lo) / (hi - lo))) : 0;
  };
  const value = (ch: El | null, name: string) => (ch ? kid(ch, name) : undefined);
  const volOf = (ch: El | null) => {
    const e = value(ch, "Volume");
    const v = num(e?.attrs.value);
    return e && v !== undefined ? toDb(v, undefined, e) : 0;
  };
  const panOf = (ch: El | null) => {
    const e = value(ch, "Pan");
    const v = num(e?.attrs.value);
    return e && v !== undefined ? toPan(v, undefined, e) : 0;
  };
  const muteOf = (ch: El | null) => xsBool(value(ch, "Mute")?.attrs.value) === true;


  // ----- Plug-ins -----
  const slotOf = new Map<El, string>();
  let slotN = 0;
  const newKey = () => `dp${Date.now().toString(36)}${(slotN++).toString(36)}${Math.random().toString(36).slice(2, 8)}`;
  async function plugins(info: Info): Promise<PlanFx[]> {
    const out: PlanFx[] = [];
    const left: string[] = [];
    for (const d of info.channel ? devices(info.channel) : []) {
      const name = (d.attrs.deviceName || d.attrs.name || d.name).slice(0, 64);
      const role = d.attrs.deviceRole ?? "audioFX";
      if ((BUILTIN_TAGS as readonly string[]).includes(d.name)) { left.push(name); continue; }
      if (!(PLUGIN_TAGS as readonly string[]).includes(d.name)) continue;
      if (role !== "audioFX") { left.push(`${name} (${role === "instrument" ? "instrument" : "MIDI effect"})`); continue; }
      const statePath = kid(d, "State")?.attrs.path;
      const stateEntry = statePath ? zip.find(statePath) : undefined;
      let bytes: Uint8Array | null = null;
      if (stateEntry) {
        try { bytes = new Uint8Array(await (await zip.read(stateEntry, LIMIT_PRESET)).arrayBuffer()); }
        catch { change(`${info.name}: the settings of ${name} couldn't be read from the file; it loads with its defaults.`); }
      }
      let plugin: string | null = null, format = "", state: Uint8Array | null = null;
      if (d.name === "Vst3Plugin") {
        format = "VST3";
        const preset = bytes ? vstPreset(bytes) : null;
        const uid = preset?.uid ?? vst3Uid(d.attrs.deviceID ?? "");
        plugin = uid ? `VST3:${uid}` : null;
        state = preset?.blob ?? null;
        if (bytes && !preset) change(`${info.name}: the settings of ${name} weren't readable; it loads with its defaults.`);
      } else if (d.name === "AuPlugin") {
        format = "AU";
        plugin = (bytes && auPresetId(bytes)) || auIdFrom(d.attrs.deviceID ?? "");
        state = bytes;
      } else {
        format = d.name === "ClapPlugin" ? "CLAP" : "VST2";
        plugin = d.attrs.deviceID ? `${format}:${d.attrs.deviceID}` : null;
        state = bytes;
        // CLAP state is the plug-in's own stream, which Togeda Bridge loads as is.
        if (plugin && format === "VST2") change(`${info.name}: ${name} is a VST2 plug-in. It's kept with its settings but ${BRIDGE} doesn't run VST2.`);
      }
      if (!plugin) { left.push(`${name} (no plug-in id)`); continue; }
      let b64 = state ? toBase64(state) : null;
      if (b64 && b64.length > MAX_IMPORT_STATE) {
        change(`${info.name}: the settings of ${name} are too large to sync (${Math.round(state!.length / 1024)} KB); it loads with its defaults.`);
        b64 = null;
      }
      const key = newKey();
      slotOf.set(d, key);
      const params: Record<string, number> = {};
      if (!b64) {
        for (const q of kid(d, "Parameters")?.children ?? []) {
          const id = q.attrs.parameterID, raw = q.name === "BoolParameter" ? xsBool(q.attrs.value) : num(q.attrs.value);
          if (id === undefined || !/^-?\d+$/.test(id) || raw === undefined) continue;
          params[id] = toNorm(typeof raw === "boolean" ? (raw ? 1 : 0) : raw, undefined, q);
        }
      }
      out.push({ key, plugin, name, vendor: (d.attrs.deviceVendor ?? "").slice(0, 64), format, bypass: deviceOff(d), state: b64, params });
    }
    if (left.length) skip(`${info.name}: ${left.join(", ")} (built-in devices and instruments from the other DAW can't be imported)`);
    return out;
  }

  // ----- Automation lanes for one channel -----
  const MAX_POINTS = 10_000; // per lane (AUT-14)
  function lanesFor(info: Info, raw: RawAuto[], master = false): PlanAuto[] {
    const out: PlanAuto[] = [];
    const dropped = new Set<string>();
    for (const r of raw) {
      const p = params.get(r.param)!;
      let lane: PlanAuto | null = null;
      if (p.kind === "vol") lane = { target: "vol", name: "Volume", points: r.points.map((q) => ({ ...q, value: toDb(q.value, r.unit, p.el) })) };
      else if (p.kind === "pan" && !master) lane = { target: "pan", name: "Pan", points: r.points.map((q) => ({ ...q, value: toPan(q.value, r.unit, p.el) })) };
      else if (p.kind === "fx" && p.device && slotOf.has(p.device) && p.el.attrs.parameterID !== undefined) {
        lane = {
          target: `fx:${slotOf.get(p.device)}:${p.el.attrs.parameterID}`, name: (p.el.attrs.name || `Parameter ${p.el.attrs.parameterID}`).slice(0, 64),
          points: r.points.map((q) => ({ ...q, value: toNorm(q.value, r.unit, p.el) })),
        };
      } else {
        dropped.add(p.kind === "mute" ? "mute" : p.kind === "send" ? "send levels" : p.kind === "fx" ? "device parameters" : p.kind);
      }
      if (!lane) continue;
      if (lane.points.length > MAX_POINTS) {
        const step = Math.ceil(lane.points.length / MAX_POINTS);
        lane.points = lane.points.filter((_, i) => i % step === 0 || i === lane!.points.length - 1);
        change(`${info.name}: ${lane.name} automation thinned to ${lane.points.length} points (limit ${MAX_POINTS}).`);
      }
      out.push(lane);
    }
    if (dropped.size) skip(`${info.name}: automation of ${[...dropped].join(", ")}`);
    return out;
  }

  // ----- Tracks -----
  const tracks: PlanTrack[] = [];
  const master = { volumeDb: 0, auto: [] as PlanAuto[], fx: [] as PlanFx[] };
  const returnKey = new Map<string, string>(); // channel id -> plan key
  const planOf = new Map<Info, PlanTrack>();
  const midi: string[] = [];
  let returns = 0;

  for (const info of infos) {
    const t = tallies.get(info);
    if (info.role === "master") {
      master.volumeDb = volOf(info.channel);
      master.fx = await plugins({ ...info, name: "Main" });
      master.auto = lanesFor({ ...info, name: "Main" }, t?.auto ?? [], true);
      if (panOf(info.channel) !== 0) change("Main pan was left out (Main has no pan).");
      continue;
    }
    if (info.role === "vca") { skip(`${info.name}: VCA fader`); continue; }
    const isReturn = info.role === "effect";
    // A Track with Tracks inside comes in as a group; a submix channel on its
    // own comes in as a track that its tracks play into (Audio To below).
    const isGroup = info.group && !isReturn;
    const nested = isGroup && infos.some((x) => x.parent === info);
    if (isGroup && !nested) {
      const n = infos.filter((x) => x.channel?.attrs.destination && x.channel.attrs.destination === info.channel?.attrs.id).length;
      change(`Group “${info.name}” comes in as a track that its ${plural(n, "track")} play into (their Output), with its volume, pan, plug-ins and automation.`);
    }
    const audioClips = nested ? [] : t?.audio ?? [];
    if (nested && t?.audio.length) skip(`${info.name}: ${plural(t.audio.length, "clip")} on a group track`);
    const content = info.el.attrs.contentType ?? "";
    if (!isReturn && !isGroup && !audioClips.length && !slotsOf.has(info) && (t?.notes || (content && !content.includes("audio")))) {
      const inst = info.channel ? devices(info.channel).filter((d) => d.attrs.deviceRole === "instrument").map((d) => d.attrs.deviceName || d.attrs.name).filter(Boolean) : [];
      midi.push(`${info.name} (${plural(t?.notes ?? 0, "note")}${inst.length ? `, ${inst.join(", ")}` : ""})`);
      continue;
    }
    if (isReturn && returns >= MAX_RETURNS) { skip(`${info.name}: return track (up to ${MAX_RETURNS} returns)`); continue; }
    const key = newKey();
    const plan: PlanTrack = {
      key, kind: isReturn ? "return" : "audio", name: info.name, color: info.el.attrs.color ?? info.channel?.attrs.color ?? null,
      volumeDb: Math.min(6, Math.max(MIN_DB, volOf(info.channel))),
      pan: panOf(info.channel),
      mute: muteOf(info.channel),
      fx: await plugins(info), clips: isReturn ? [] : audioClips, auto: [], sends: [],
      slots: isReturn || nested ? [] : slotsOf.get(info) ?? [],
      ...(nested ? { group: true } : {}),
    };
    plan.auto = lanesFor(info, t?.auto ?? []);
    if (isReturn) {
      returns++;
      if (info.channel?.attrs.id) returnKey.set(info.channel.attrs.id, key);
      if (audioClips.length) skip(`${info.name}: ${plural(audioClips.length, "clip")} on a return track`);
      if (slotsOf.get(info)?.length) skip(`${info.name}: ${plural(slotsOf.get(info)!.length, "Session View clip")} on a return track`);
    }
    if (t?.notes && audioClips.length) skip(`${info.name}: ${plural(t.notes, "MIDI note")}`);
    if (t?.clipAuto) skip(`${info.name}: ${plural(t.clipAuto, "clip automation lane")}`);
    if (t?.video) skip(`${info.name}: video`);
    if (t?.disabled) skip(`${info.name}: ${plural(t.disabled, "disabled clip")}`);
    tracks.push(plan);
    planOf.set(info, plan);
  }

  // Sends, once every return has its key.
  for (const info of infos) {
    const plan = planOf.get(info);
    if (!plan || !info.channel) continue;
    for (const s of kids(kid(info.channel, "Sends") ?? info.channel, "Send")) {
      if (xsBool(kid(s, "Enable")?.attrs.value) === false) continue;
      const to = s.attrs.destination ? returnKey.get(s.attrs.destination) : undefined;
      const vol = kid(s, "Volume");
      const v = num(vol?.attrs.value);
      if (!to || !vol || v === undefined) continue;
      const db = toDb(v, undefined, vol);
      if (db <= MIN_DB) continue;
      plan.sends.push({ to, db, pre: s.attrs.type === "pre" });
    }
  }
  // Audio To: a channel plays into the imported track or return its
  // destination names (past any we left out, such as a VCA); with no
  // destination, a track inside a group plays into the group.
  for (const info of infos) {
    const plan = planOf.get(info);
    if (!plan || plan.kind !== "audio") continue;
    let up = info.parent;
    while (up && !planOf.has(up)) up = up.parent;
    const home = up && up.role !== "master" ? planOf.get(up)! : null;
    if (home?.group) plan.parent = home.key; // a track inside a group plays into it
    let dest = info.channel?.attrs.destination;
    if (!dest) {
      if (home && !home.group) plan.out = home.key;
      continue;
    }
    for (let k = 0; dest && k < 32; k++) {
      const d = byChannel.get(dest);
      if (!d || d.role === "master") break;
      const target = planOf.get(d);
      if (target && target !== plan) { if (target !== home || !home.group) plan.out = target.key; break; }
      dest = d.channel?.attrs.destination;
    }
  }
  if (tracks.some((p) => p.auto.length) || master.auto.length) change("Automation is kept with the project but doesn't play back yet.");

  if (midi.length) skip(`MIDI tracks: ${midi.join("; ")}. Bounce them to audio in the source DAW and import again.`);
  if (missing.size) skip(`Audio stored outside the file: ${[...missing].map((m) => m.split(/[\\/]/).pop()).join(", ")}. Export again with “Include audio”, or import those files separately.`);
  if (launcher) skip(`${plural(launcher, "clip slot")} outside a scene`);
  const warpedBy = new Map<string, number[]>();
  for (const w of warpedRatios) {
    const n = infoOf(w.track)?.name ?? "Track";
    warpedBy.set(n, [...(warpedBy.get(n) ?? []), w.ratio]);
  }
  for (const [n, rs] of warpedBy) {
    const pct = rs.map((r) => Math.round(100 * r));
    const lo = Math.min(...pct), hi = Math.max(...pct);
    const one = rs.length === 1;
    change(`${n}: ${plural(rs.length, "stretched clip")} at ${lo === hi ? `${lo}%` : `${lo}-${hi}%`} speed ${one ? "comes" : "come"} in warped with ${one ? "its" : "their"} warp markers, so ${one ? "it follows" : "they follow"} tempo changes.`);
  }

  return { app: appName, bpm, sig, tempo: tempo.constant ? [] : tempo.points, sigs, tracks, master, markers, scenes: sceneNames, report };
}
