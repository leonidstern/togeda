import { LoroMap, LoroText } from "loro-crdt";
import * as peer from "./.undo-test-peer.mjs";
import { dbToPos, posToDb } from "./.undo-test-values.mjs";
import { MAX_MARKERS, readMarkers, WarpMap } from "./.undo-test-warpmap.mjs";
import { nearestRate, nominal, RATES } from "./.undo-test-timecode.mjs";
import { PPQ, TempoMap, MAX_BPM, MIN_BPM } from "./.undo-test-tempomap.mjs";
const DEFAULT_FADE_FRAMES = 192;
function fadeGain(shape, x) {
  if (shape === "eqp") return Math.sin(x * Math.PI / 2);
  return typeof shape === "number" && shape !== 0 ? Math.pow(x, Math.pow(2, -2 * shape)) : x;
}
const bendOf = (shape) => shape === "eqp" ? 0.37 : typeof shape === "number" ? shape : 0;
const shapeCode = (shape) => shape === "eqp" ? 2 : bendOf(shape);
const MACROS = 8;
const macroValue = (m, v) => m.min + (m.max - m.min) * v;
const print = (b) => JSON.stringify([
  b.slots.map((s) => [
    s.plugin,
    s.bypass,
    s.look.kind,
    s.look.knobs,
    Object.keys(s.params).sort().map((k) => [k, Math.round(s.params[k] * 1e3)])
  ]),
  b.rack && [b.rack.bypass, b.rack.macros.map((m) => [Math.round(m.v * 1e3), m.name, m.maps.map((x) => [x.slot, x.param, Math.round(x.min * 1e3), Math.round(x.max * 1e3)])])]
]);
const samePreset = (now, preset) => print(now) === print({
  ...preset,
  slots: preset.slots.map((s, i) => ({ ...s, params: Object.fromEntries(Object.keys(now.slots[i]?.params ?? {}).map((k) => [k, s.params[k] ?? NaN])) }))
});
function presetOf(t, unit) {
  const rackId = unit.startsWith("rack:") ? unit.slice(5) : null;
  const slots = t.fx.filter((s) => rackId ? s.rack === rackId : s.key === unit);
  if (!slots.length) return null;
  const rack = rackId ? t.racks.find((r) => r.id === rackId) : void 0;
  return {
    slots,
    body: {
      v: 1,
      slots: slots.map((s) => ({
        plugin: s.plugin,
        name: s.name,
        vendor: s.vendor,
        format: s.format,
        bypass: s.bypass,
        sh: s.stateHash,
        params: { ...s.params },
        info: s.info,
        look: { ...s.look }
      })),
      rack: rack ? {
        name: rack.name,
        bypass: rack.bypass,
        showMacros: rack.showMacros,
        macros: rack.macros.map((m) => ({ v: m.v, name: m.name, maps: m.maps.flatMap((x) => {
          const i = slots.findIndex((s) => s.key === x.slot);
          return i < 0 ? [] : [{ slot: i, param: x.param, min: x.min, max: x.max }];
        }) }))
      } : null
    }
  };
}
const instrumentOf = (t) => t.midi && t.fx[0]?.inst && !fxOff(t, t.fx[0]) ? t.fx[0] : null;
const fxOff = (t, s) => !!t.off || s.bypass || !!s.rack && !!t.racks.find((r) => r.id === s.rack)?.bypass;
const MAX_FX_STATE = 24e4;
const MAX_FX_INFO = 512;
function syncParams(m, params, laned, kept) {
  if (!params.length) return false;
  const now = new Map(params.filter((p) => !laned.has(p.id)).map((p) => [p.id, p.v]));
  let changed = false;
  for (const k of m.keys()) {
    if (!k.startsWith("p:")) continue;
    const v = now.get(k.slice(2));
    if (kept && Math.abs((kept[k.slice(2)] ?? -1) - (m.get(k) ?? -1)) > 1e-6) continue;
    if (v === void 0 || !Number.isFinite(v) || Math.abs((m.get(k) ?? -1) - v) < 1e-6) continue;
    m.set(k, Math.min(1, Math.max(0, v)));
    changed = true;
  }
  return changed;
}
const fxInfo = (params) => params.slice(0, MAX_FX_INFO).map(({ id, name, unit, text, steps }) => steps && steps > 1 ? { id, name, unit, text, steps } : { id, name, unit, text });
const TRACK_ROLES = ["drums", "bass", "chords", "lead", "pad"];
const holdsClips = (t) => !!t && t.kind === "audio" && !t.group && !t.vca;
const fitsTrack = (c, t) => holdsClips(t) && !!c.notes === !!t.midi;
const MAX_RETURNS = 4;
const SEND_OFF_DB = -200;
const MAIN_OUT = "master";
const returnLetter = (i) => String.fromCharCode(65 + i);
const sendKey = (track, ret) => `send:${track}:${ret}`;
function readOps(v) {
  if (!v || typeof v !== "object") return null;
  const o = v, out = {};
  if (typeof o.rp === "number" && o.rp >= 2) out.rp = Math.min(16, Math.round(o.rp));
  if (typeof o.rc === "number" && Number.isFinite(o.rc)) out.rc = Math.max(-1, Math.min(1, o.rc));
  if (o.oc === "first" || o.oc === "later") out.oc = o.oc;
  if (Array.isArray(o.rec) && o.rec.length === 2 && o.rec.every((x) => typeof x === "number") && o.rec[0] >= 1) out.rec = [Math.min(16, Math.round(o.rec[0])), o.rec[1] & 65535];
  return Object.keys(out).length ? out : null;
}
const noteValue = (n) => {
  const c = n.c !== void 0 && n.c < 1 ? n.c : null, r = n.r ? n.r : null;
  if (n.op && Object.keys(n.op).length) return [n.p, n.t, n.d, n.v, n.lk ? 1 : 0, c ?? 1, r ?? 0, n.off ? 1 : 0, n.op];
  if (n.off) return [n.p, n.t, n.d, n.v, n.lk ? 1 : 0, c ?? 1, r ?? 0, 1];
  return c !== null || r !== null ? [n.p, n.t, n.d, n.v, n.lk ? 1 : 0, c ?? 1, r ?? 0] : n.lk ? [n.p, n.t, n.d, n.v, 1] : [n.p, n.t, n.d, n.v];
};
const takeNotes = (t, i) => (t.list[i]?.notes ?? []).flatMap(([p, tk, d, v], k) => {
  const n = readNote(`take${i}-${k}`, [p, tk, d, v]);
  return n ? [n] : [];
});
const MIDI_BPM = 120;
const NOTES_PER_CLIP_MAX = 2e4;
const CC_POINTS_MAX = 4e3;
const isCcLane = (id) => id === "pb" || id === "at" || /^\d{1,3}$/.test(id) && +id >= 0 && +id <= 119;
function readCcPts(v) {
  if (!Array.isArray(v)) return null;
  const pts = [];
  for (const p of v) {
    if (!Array.isArray(p) || p.length < 2 || !Number.isFinite(p[0]) || !Number.isFinite(p[1]) || p[0] < 0) continue;
    pts.push([p[0], Math.min(1, Math.max(0, p[1]))]);
    if (pts.length >= CC_POINTS_MAX) break;
  }
  pts.sort((a, b) => a[0] - b[0]);
  return pts.length ? pts : null;
}
const NOTE_LEN_MAX = 1024 * 4 * 960;
const MIDI_WARP = { on: true, mode: "repitch", transpose: 0, formants: false };
function readNote(id, v) {
  if (!Array.isArray(v) || v.length < 4) return null;
  const [p, t, d, vel] = v;
  if (![p, t, d, vel].every(Number.isFinite) || p < 0 || p > 127 || t < 0 || d <= 0) return null;
  const [, , , , lk, ch, rg, off, ops] = v;
  const op = readOps(ops);
  return {
    id,
    p: Math.round(p),
    t,
    d: Math.min(d, NOTE_LEN_MAX),
    v: Math.max(1, Math.min(127, Math.round(vel))),
    ...lk === 1 ? { lk: true } : {},
    ...typeof ch === "number" && ch >= 0 && ch < 1 ? { c: Math.round(ch * 100) / 100 } : {},
    ...typeof rg === "number" && rg > 0 ? { r: Math.min(126, Math.round(rg)) } : {},
    ...off === 1 ? { off: true } : {},
    ...op ? { op } : {}
  };
}
function notesIn(c, a, b) {
  const notes = c.notes ?? [];
  if (!c.ml) return notes.filter((n) => n.t < b && n.t + n.d > a);
  const [ls, ll] = c.ml;
  const out = [];
  if (ll <= 0) return out;
  const inLoop = notes.filter((n) => n.t >= ls && n.t < ls + ll);
  for (let k = Math.floor((a - ls) / ll) - 1; ls + k * ll < b; k++) {
    for (const n of inLoop) {
      const t = n.t + k * ll, d = Math.min(n.d, ls + ll - n.t);
      if (t < b && t + d > a && t >= 0) out.push({ ...n, t, d, pass: Math.max(0, k) });
    }
  }
  return out;
}
function playedIn(c, a, b) {
  return notesIn(c, a, b).flatMap((n) => {
    const op = n.op, pass = n.pass ?? 0;
    if (op?.oc === "first" && pass > 0) return [];
    if (op?.oc === "later" && pass === 0) return [];
    if (op?.rec && !(op.rec[1] >> pass % op.rec[0] & 1)) return [];
    if (!op?.rp || op.rp < 2) return [n];
    const k = op.rp, e = Math.pow(2, -(op.rc ?? 0)), at = (i) => n.t + Math.round(n.d * Math.pow(i / k, e));
    return Array.from({ length: k }, (_, i) => ({ ...n, id: `${n.id}~${i}`, t: at(i), d: Math.max(1, at(i + 1) - at(i)) })).filter((h) => h.t < b && h.t + h.d > a);
  });
}
const procAt = (pv) => pv && pv.on > 0 ? pv.steps[pv.on - 1].at : 0;
const GAIN_PTS_MAX = 1e3;
const AUTO_PTS_MAX = 1e4;
const autoRef = (node, target) => `${node}/${target}`;
function autoClamp(target, v) {
  return target === "pan" ? Math.max(-1, Math.min(1, v)) : target === "vol" ? Math.max(-60, Math.min(6, v)) : Math.max(0, Math.min(1, v));
}
function autoValueAt(pts, target, tick) {
  if (!pts.length) return 0;
  let lo = 0, hi = pts.length;
  while (lo < hi) {
    const m = lo + hi >> 1;
    if (pts[m].tick <= tick) lo = m + 1;
    else hi = m;
  }
  if (lo === 0) return pts[0].v;
  if (lo === pts.length) return pts[lo - 1].v;
  const a = pts[lo - 1], b = pts[lo], u = (tick - a.tick) / (b.tick - a.tick);
  if (target !== "vol") return a.v + (b.v - a.v) * u;
  const pa = dbToPos(a.v), pb = dbToPos(b.v);
  return posToDb(pa + (pb - pa) * u);
}
function gainLineDb(c, f) {
  const p = c.gp;
  if (!p.length) return c.gainDb;
  if (f <= p[0][0]) return c.gainDb + p[0][1];
  for (let i = 1; i < p.length; i++) {
    if (f < p[i][0]) return c.gainDb + p[i - 1][1] + (p[i][1] - p[i - 1][1]) * (f - p[i - 1][0]) / (p[i][0] - p[i - 1][0]);
  }
  return c.gainDb + p[p.length - 1][1];
}
function tidyGainPts(pts) {
  const out = [];
  for (const [f, db] of [...pts].sort((a, b) => a[0] - b[0])) {
    const p = [Math.max(0, Math.round(f)), Math.round(Math.max(-96, Math.min(48, db)) * 10) / 10];
    if (out.length && out[out.length - 1][0] === p[0]) out[out.length - 1] = p;
    else out.push(p);
  }
  return out.slice(0, GAIN_PTS_MAX);
}
const WARP_MODES = [
  { id: "beats", label: "Beats" },
  { id: "repitch", label: "Re-Pitch" },
  { id: "complex", label: "Complex" }
];
const isWarped = (c) => !!c.warp?.on && !!c.wb;
const NOTES_MAX = 2e4;
const IMPORT_COMMIT_BYTES = 15e4;
function versionLabel(v, i) {
  const m = /(?:^|[^a-z0-9])v(?:er(?:sion)?)?[ _.-]?(\d{1,4})(?![0-9])/i.exec(v.name.replace(/\.[^.]+$/, ""));
  return m ? `v${Number(m[1])}` : `Cut ${i + 1}`;
}
const MAX_CUTS = 5e3;
const MAX_REPEATS = 256;
function clipColor(v) {
  return Number.isInteger(v) && v >= 0 && v < 12 ? v : null;
}
function newId() {
  const b = crypto.getRandomValues(new Uint8Array(12));
  return btoa(String.fromCharCode(...b)).replace(/\+/g, "-").replace(/\//g, "_");
}
const nodeKey = (n) => peer.or(peer.str, n.data.get("id"), n.id);
class Sorted {
  constructor(items, start, end) {
    this.items = items;
    const n = items.length, s0 = new Float64Array(n);
    for (let i = 0; i < n; i++) s0[i] = start(items[i]);
    const by = Array.from({ length: n }, (_, i) => i).sort((a, b) => s0[a] - s0[b] || a - b);
    this.by = Int32Array.from(by);
    this.s = new Float64Array(n);
    this.e = new Float64Array(n);
    this.reach = new Float64Array(n);
    let r = -Infinity;
    for (let k = 0; k < n; k++) {
      const i = by[k];
      this.s[k] = s0[i];
      this.e[k] = end(items[i]);
      this.reach[k] = r = Math.max(r, this.e[k]);
    }
  }
  /** Positions in `items`, by start (ties keep their order). */
  by;
  s;
  e;
  /** The latest end among the first i+1 by start. */
  reach;
  get length() {
    return this.items.length;
  }
  /** The latest end of them all (-Infinity: none). */
  get end() {
    return this.reach.length ? this.reach[this.reach.length - 1] : -Infinity;
  }
  /** Positions (in `items`, ascending) of those that start at or before b and end at or after a. */
  indexes(a, b) {
    const { s, e, reach, by } = this, n = s.length;
    let lo = 0, hi = n;
    while (lo < hi) {
      const m = lo + hi >> 1;
      if (s[m] <= b) lo = m + 1;
      else hi = m;
    }
    const end = lo;
    lo = 0;
    hi = end;
    while (lo < hi) {
      const m = lo + hi >> 1;
      if (reach[m] < a) lo = m + 1;
      else hi = m;
    }
    const out = [];
    for (let k = lo; k < end; k++) if (e[k] >= a) out.push(by[k]);
    return out.sort((x, y) => x - y);
  }
  /** Those that start at or before b and end at or after a, in their given order. */
  touching(a, b) {
    return this.indexes(a, b).map((i) => this.items[i]);
  }
  /** The earliest start after t (Infinity: none). */
  nextStart(t) {
    const s = this.s;
    let lo = 0, hi = s.length;
    while (lo < hi) {
      const m = lo + hi >> 1;
      if (s[m] <= t) lo = m + 1;
      else hi = m;
    }
    return lo < s.length ? s[lo] : Infinity;
  }
  /** The latest end among those that start before t (-Infinity: none). */
  endBefore(t) {
    const s = this.s;
    let lo = 0, hi = s.length;
    while (lo < hi) {
      const m = lo + hi >> 1;
      if (s[m] < t) lo = m + 1;
      else hi = m;
    }
    return lo ? this.reach[lo - 1] : -Infinity;
  }
}
class Points {
  t;
  ids;
  constructor(ticks) {
    const by = Array.from({ length: ticks.length }, (_, i) => i).sort((a, b) => ticks[a] - ticks[b] || a - b);
    this.ids = Int32Array.from(by);
    this.t = Float64Array.from(by, (i) => ticks[i]);
  }
  /** Indexes (as given) of the points within [a, b], earliest first. */
  between(a, b) {
    const t = this.t;
    let lo = 0, hi = t.length;
    while (lo < hi) {
      const m = lo + hi >> 1;
      if (t[m] < a) lo = m + 1;
      else hi = m;
    }
    const out = [];
    for (let k = lo; k < t.length && t[k] <= b; k++) out.push(this.ids[k]);
    return out;
  }
}
class Model {
  constructor(doc, user) {
    this.doc = doc;
    this.user = user;
    this.tree = doc.getTree("structure");
    this.clipMap = doc.getMap("clips");
    this.markerMap = doc.getMap("markers");
    this.meta = doc.getMap("meta");
    this.fileMap = doc.getMap("files");
    this.folderMap = doc.getMap("folders");
    doc.subscribe((b) => this.heard(b));
  }
  tree;
  clipMap;
  markerMap;
  meta;
  fileMap;
  folderMap;
  // ---------- Reading ----------
  /** The tempo at the start of the song (the tempo map's first; bpmAt for anywhere else). */
  bpm() {
    return this.held("bpm", () => peer.or(peer.bpm, this.meta.get("bpm"), 120));
  }
  rate() {
    return this.held("rate", () => peer.or(peer.rate, this.meta.get("rate"), 48e3));
  }
  /** The signature of the first bar (sigAt for anywhere else). */
  /** Grooves heard in references (pick 55, `togeda music --groove-to`): Quantize can follow one. */
  grooves() {
    const v = this.meta.get("grooves");
    return Array.isArray(v) ? v.filter((g) => typeof g?.name === "string" && Array.isArray(g.offsets) && Array.isArray(g.accents)) : [];
  }
  /** Keeps a groove under its name (a new one with the same name replaces it). */
  saveGroove(g) {
    this.meta.set("grooves", [...this.grooves().filter((x) => x.name !== g.name), { name: g.name, offsets: g.offsets, accents: g.accents }].slice(-32));
    this.doc.commit();
  }
  /** The project's key and scale (pick 26; null: none): the piano roll's rows, transposing in key, and what agents are told. */
  scale() {
    const v = this.meta.get("scale");
    return v && typeof v.root === "number" && v.root >= 0 && v.root < 12 && typeof v.mode === "string" ? { root: v.root, mode: v.mode } : null;
  }
  setScale(s) {
    if (s) this.meta.set("scale", { root: s.root, mode: s.mode });
    else if (this.meta.get("scale") !== void 0) this.meta.delete("scale");
    this.doc.commit();
  }
  sig() {
    return this.held("sig", () => peer.or(peer.sig, this.meta.get("sig"), [4, 4]));
  }
  /** Ticks in the first bar (ticksPerBarAt for anywhere else). */
  ticksPerBar() {
    const [n, d] = this.sig();
    return PPQ * 4 * n / d;
  }
  /** The tick heard on frame n of the song. */
  framesToTicks(n) {
    return this.tempoMap().tickAt(n);
  }
  /** The frame of the song tick t is heard on. */
  ticksToFrames(t) {
    return Math.round(this.tempoMap().frameAt(t));
  }
  /** Frames that `ticks` last from tick s. */
  framesFor(s, ticks) {
    const m = this.tempoMap();
    return Math.round(m.frameAt(s + ticks) - m.frameAt(s));
  }
  /** Ticks that `frames` last from tick s. */
  ticksFor(s, frames) {
    const m = this.tempoMap();
    return m.tickAt(m.frameAt(s) + frames) - s;
  }
  bpmAt(t) {
    return this.tempoMap().bpmAt(t);
  }
  /** A song position as bars.beats.sixteenths (1.1.1 is the start), through the signature changes. */
  barsText(t) {
    const p = this.tempoMap().pos(t), bt = PPQ * 4 / p.d;
    return `${p.bar + 1}.${p.beat + 1}.${Math.floor(p.ticks / (bt / 4)) + 1}`;
  }
  /** Reads barsText ("9" is bar 9, "9.2" its second beat); null when it isn't a position. */
  parseBarsText(s) {
    const parts = s.trim().split(/[.:\s]+/).map(Number);
    if (!parts.length || parts.length > 3 || parts.some((n) => !Number.isFinite(n) || n < 1)) return null;
    const [bar, b = 1, six = 1] = parts, map = this.tempoMap(), at = map.tickOfBar(bar - 1), bt = map.beatTicksAt(at);
    return at + (b - 1) * bt + (six - 1) * (bt / 4);
  }
  sigAt(t) {
    return this.tempoMap().sigAt(t);
  }
  ticksPerBarAt(t) {
    return this.tempoMap().ticksPerBarAt(t);
  }
  beatTicksAt(t) {
    return this.tempoMap().beatTicksAt(t);
  }
  /** The tempo map: the project's tempo and signature, then the `tempo` and `sigs` points (./tempomap.ts). */
  tempoMap() {
    return this.cached("tempoMap", () => {
      const pts = [], tm = this.doc.getMap("tempo");
      for (const id of tm.keys()) {
        const p = peer.valid(peer.tempoPt, tm.get(id), `tempo point ${id}`);
        if (p) pts.push({ id, tick: p[0], bpm: p[1], ramp: p[2] === 1 });
      }
      const sigs = [], sm = this.doc.getMap("sigs");
      for (const id of sm.keys()) {
        const v = peer.valid(peer.sigChange, sm.get(id), `signature change ${id}`);
        if (v) sigs.push({ id, bar: v[0], n: v[1], d: v[2] });
      }
      return [new TempoMap(this.bpm(), pts, this.rate(), this.sig(), sigs)];
    })[0];
  }
  /** A short hash of the tempo map, for a Time clip's anchor (Clip.tf) and render keys. */
  mapHash(map = this.tempoMap()) {
    const s = map.sig();
    let h = 2166136261;
    for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
    return (h >>> 0).toString(36);
  }
  /** The frame a clip starts on: its anchor when it still holds (Clip.tf), else its tick's frame. */
  clipFrame(c) {
    const a = c.tf;
    return a && a[0] === c.span.s && a[2] === this.mapHash() ? a[1] : this.ticksToFrames(c.span.s);
  }
  // Reads are kept until what they read changes: a frame asks for clips()
  // several times (scene, media, engine, bridge), and each read checks every
  // value. A commit's events (local, a collaborator's or a version preview)
  // name the roots, clips and track nodes it changed, so a fader move or a
  // rename re-reads one track, and a clip edit re-reads that clip; every
  // other clip and track keeps its object. Uncommitted writes (a drag writes
  // as it goes, commits on release) have no events yet: a change in their
  // count clears every read, as a change the events don't explain does.
  /** The roots each read reads ("dt" is every Delete Time counter); a read not listed is cleared by any change. */
  static DEPS = {
    tempoMap: ["tempo", "sigs", "meta"],
    // "knobs": plug-in parameter values only (Model.knob), which only the tracks' slots read
    tracks: ["structure", "meta", "knobs"],
    returns: ["structure", "meta", "knobs"],
    masterTrack: ["structure", "meta", "knobs"],
    routes: ["structure", "meta"],
    clips: ["clips", "dt"],
    clipIndex: ["clips", "dt"],
    files: ["files"],
    folders: ["folders"],
    lanes: ["clips", "dt", "tempo", "sigs", "meta"],
    markers: ["markers", "dt", "meta"],
    autoLanes: ["autoPts", "autoWr", "structure", "meta", "dt"]
  };
  memo = /* @__PURE__ */ new Map();
  memoAt = "";
  /** What changed since the reads were last checked (heard). */
  news = { all: false, roots: /* @__PURE__ */ new Set(), clips: /* @__PURE__ */ new Set(), nodes: /* @__PURE__ */ new Set() };
  /** opCount when the last events came, and how many batches have come. */
  heardOps = -1;
  batches = 0;
  /** Clips and track nodes as last read, by clip id and tree id (null: not an audio clip). */
  clipObjs = /* @__PURE__ */ new Map();
  nodeObjs = /* @__PURE__ */ new Map();
  heard(b) {
    const n = this.news;
    let sound = false, tracks = false, session = false, audio = false, shape = false;
    for (const e of b.events) {
      const [root, child] = e.path;
      const knob = Model.knob(e);
      if (!knob) shape = true;
      if (!session && !(typeof root === "string" && Model.NOT_SESSION.has(root))) session = true;
      if (!audio && !(typeof root === "string" && !Model.AUDIO_ROOTS.has(root) && !root.startsWith("dt:"))) audio = true;
      if (!sound && !knob && !Model.quiet(e)) sound = true;
      if (!tracks && !(typeof root === "string" && (Model.CLIP_ROOTS.has(root) || root.startsWith("dt:")))) tracks = true;
      if (typeof root !== "string") {
        n.all = true;
        continue;
      }
      if (root.startsWith("dt:")) {
        n.roots.add("dt");
        n.clips.add(root.slice(3));
        this.shiftMemo?.set(root.slice(3), this.doc.getCounter(root).value);
        continue;
      }
      n.roots.add(knob ? "knobs" : root);
      if (root === "clips") {
        if (child !== void 0) n.clips.add(String(child));
        else if (e.diff.type === "map") for (const k of Object.keys(e.diff.updated)) n.clips.add(k);
        else n.all = true;
      } else if (root === "structure" && child !== void 0) n.nodes.add(String(child));
    }
    this.heardOps = this.doc.opCount();
    this.batches++;
    if (sound) this.sounds++;
    if (shape) this.shapes++;
    if (tracks) this.trackEdits++;
    if (session) this.sessionEdits++;
    if (audio) this.audioEdits++;
  }
  /** Roots the Browser's Project Audio reads (browser.ts projectFiles), with Delete Time's counters. */
  static AUDIO_ROOTS = /* @__PURE__ */ new Set(["clips", "files", "folders"]);
  audioEdits = 0;
  /** Changes whenever clips or Project Audio's list may have, or there are uncommitted writes. */
  audioStamp() {
    if (this.doc.opCount() !== this.heardOps) return `?${this.stamp()}`;
    return `${this.audioEdits}+${this.doc.getPendingTxnLength()}`;
  }
  /** Roots Session View's reads (session.ts) don't look at: a track's mute or name keeps its clips as read (panels-bench). */
  static NOT_SESSION = /* @__PURE__ */ new Set(["structure", "comments", "notes", "files", "folders", "markers"]);
  sessionEdits = 0;
  /** Changes whenever something but the track tree, comments, notes, Project Audio or markers changed, or there are uncommitted writes. */
  sessionStamp() {
    if (this.doc.opCount() !== this.heardOps) return `?${this.stamp()}`;
    return `${this.sessionEdits}+${this.doc.getPendingTxnLength()}`;
  }
  /** Roots the track headers don't read (with Delete Time's counters). */
  static CLIP_ROOTS = /* @__PURE__ */ new Set(["clips", "markers", "files", "folders", "comments", "notes"]);
  trackEdits = 0;
  /** Changes whenever something other than clips, markers or Project Audio changed, or there are uncommitted writes. */
  trackStamp() {
    return `${this.trackEdits}+${this.doc.getPendingTxnLength()}`;
  }
  // What can't change what the engine plays: comments, Project Audio's list
  // and folders, and names, colors and locks of clips and tracks. Everything
  // else counts, so an unknown change still reaches the engine.
  static QUIET_ROOTS = /* @__PURE__ */ new Set(["comments", "files", "folders", "notes"]);
  static QUIET_KEYS = /* @__PURE__ */ new Set(["name", "color", "lock"]);
  static quiet(e) {
    const [root, child] = e.path;
    if (typeof root === "string" && Model.QUIET_ROOTS.has(root)) return true;
    if (root !== "clips" && root !== "structure" || child === void 0 || e.path.length !== 2 || e.diff.type !== "map") return false;
    return Object.keys(e.diff.updated).every((k) => Model.QUIET_KEYS.has(k));
  }
  /**
   * A plug-in parameter's value and nothing else (a knob in its card or its own window, a collaborator's, their
   * Undo): p:<id> keys of a slot map, with its "by". The plug-ins get them from the bridge's sync; the engine's
   * snapshot, media and the timeline read none of them (a kit's padMute and padSolo are other keys: they count).
   */
  static knob(e) {
    const [root, , slot] = e.path;
    if (root !== "structure" || e.path.length !== 3 || typeof slot !== "string" || !slot.startsWith("fx:") || e.diff.type !== "map") return false;
    const keys = Object.keys(e.diff.updated);
    return keys.length > 0 && keys.every((k) => k.startsWith("p:") || k === "by");
  }
  sounds = 0;
  /**
   * Changes whenever an edit may change what plays (heard: not a rename, a
   * recolor or a plug-in parameter), or there are uncommitted writes: the
   * engine skips the others.
   */
  soundStamp() {
    return `${this.sounds}+${this.doc.getPendingTxnLength()}`;
  }
  shapes = 0;
  /** Changes whenever an edit changed more than plug-in parameter values (Model.knob), or there are uncommitted writes. */
  shapeStamp() {
    if (this.doc.opCount() !== this.heardOps) return `?${this.stamp()}`;
    return `${this.shapes}+${this.doc.getPendingTxnLength()}`;
  }
  /** Changes whenever what the doc reads as may have: for other readers' caches (session.ts). */
  stamp() {
    return `${this.doc.opCount()}+${this.doc.getPendingTxnLength()}+${this.batches}`;
  }
  /**
   * Runs fn (which only reads) with the doc as it is now: the reads' cache is
   * checked once instead of on every read. A sync to the engine reads the
   * tempo map for every clip, and each check asks the doc for its op count.
   */
  reading(fn) {
    this.settle();
    if (!this.still) this.heldValues.clear();
    this.still++;
    try {
      return fn();
    } finally {
      this.still--;
    }
  }
  still = 0;
  heldValues = /* @__PURE__ */ new Map();
  /** A song setting read once while reading (it is read for every clip). */
  held(key, read) {
    if (!this.still) return read();
    if (!this.heldValues.has(key)) this.heldValues.set(key, read());
    return this.heldValues.get(key);
  }
  /** Drops the reads, clips and tracks that changed since they were last checked. */
  settle() {
    if (this.still) return;
    const at = this.stamp(), n = this.news;
    if (at === this.memoAt) return;
    this.memoAt = at;
    this.news = { all: false, roots: /* @__PURE__ */ new Set(), clips: /* @__PURE__ */ new Set(), nodes: /* @__PURE__ */ new Set() };
    if (n.all || this.doc.getPendingTxnLength() > 0 || this.doc.opCount() !== this.heardOps) {
      this.memo.clear();
      this.clipObjs.clear();
      this.nodeObjs.clear();
      return;
    }
    for (const name of [...this.memo.keys()]) {
      const deps = Model.DEPS[name];
      if (!deps || deps.some((r) => n.roots.has(r))) this.memo.delete(name);
    }
    for (const id of n.clips) this.clipObjs.delete(id);
    if (n.roots.has("meta")) this.nodeObjs.clear();
    else for (const id of n.nodes) this.nodeObjs.delete(id);
  }
  cached(name, make) {
    this.settle();
    let v = this.memo.get(name);
    if (!v) {
      v = make();
      this.memo.set(name, v);
    }
    return v.slice();
  }
  tracks() {
    return this.cached("tracks", () => this.nodes("audio"));
  }
  /** Return tracks in order, at most MAX_RETURNS (the engine's A to D). */
  returns() {
    return this.cached("returns", () => this.nodes("return").slice(0, MAX_RETURNS));
  }
  /** Audio tracks, then returns named with their letter ("A Reverb"): for lists such as export. */
  allTracks() {
    return [...this.tracks(), ...this.returns().map((r, i) => ({ ...r, name: `${returnLetter(i)} ${r.name}` }))];
  }
  /** An audio or return track by id. */
  track(id) {
    return id ? this.tracks().find((t) => t.id === id) ?? this.returns().find((t) => t.id === id) : void 0;
  }
  /** The Master as a track for its plug-in chain (only id, name and fx mean anything). */
  masterTrack() {
    return this.cached("masterTrack", () => {
      const id = this.masterId();
      const n = id ? this.node(id) : void 0;
      if (!id || !n) return [];
      return [{
        id,
        kind: "return",
        name: "Main",
        color: 0,
        volumeDb: this.master().volumeDb,
        pan: 0,
        mute: false,
        lanes: [],
        comp: {},
        comps: [],
        fx: readFx(n.data),
        racks: readRacks(n.data),
        sends: {},
        out: null,
        input: null,
        timebase: "bars"
      }];
    })[0] ?? null;
  }
  /** Every chain the bridge runs: tracks, returns and the Master. */
  fxTracks() {
    const m = this.masterTrack();
    return m ? [...this.allTracks(), m] : this.allTracks();
  }
  timebaseOf(id, tb) {
    const v = this.video(), g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    if (v && g?.id === v.id && g.track === id) return "time";
    return tb === "bars" || tb === "time" ? tb : v ? "time" : "bars";
  }
  /** The deepest level a track can sit at: walk() reads no further, so a deeper one would vanish from track lists and routing. */
  static MAX_DEPTH = 8;
  /** How many levels a node's own members reach below it (0 for a track with none). */
  heightBelow(n) {
    let h = 0;
    for (const c of n.children() ?? []) if (!c.data.get("deleted")) h = Math.max(h, 1 + this.heightBelow(c));
    return h;
  }
  /** The level a node is at: 0 at the top. */
  levelOf(n) {
    let d = 0;
    for (let p = n.parent(); p && d < 64; p = p.parent()) d++;
    return d;
  }
  /** Live track nodes in track order: each group, then its members (a deleted group hides its members). */
  walk() {
    const out = [];
    const visit = (ns, parent, depth) => {
      for (const n of ns) {
        if (n.data.get("deleted")) continue;
        out.push({ n, parent, depth });
        if (n.data.get("group") === true && depth < Model.MAX_DEPTH) visit(n.children() ?? [], nodeKey(n), depth + 1);
      }
    };
    visit(this.tree.roots(), null, 0);
    return out;
  }
  nodes(kind) {
    return this.walk().filter(({ n }) => n.data.get("kind") === kind).map(({ n, parent, depth }) => {
      const was = this.nodeObjs.get(n.id);
      if (was && was.parent === parent && was.depth === depth) return was;
      const t = this.readNode(n, kind, parent, depth);
      this.nodeObjs.set(n.id, t);
      return t;
    });
  }
  readNode(n, kind, parent, depth) {
    const d = n.data;
    const lanes = [];
    const comp = {};
    const comps = [];
    const sends = {};
    for (const k of d.keys()) {
      if (k.startsWith("lane:")) {
        const v = d.get(k);
        const l = v === null ? void 0 : peer.valid(peer.lane, v, `take lane ${k}`);
        if (l) lanes.push({ id: k.slice(5), ...l });
      } else if (k.startsWith("comp:")) {
        const v = peer.or(peer.str, d.get(k), null);
        if (v !== null) comp[k.slice(5)] = v;
      } else if (k.startsWith("cmp:")) {
        const v = d.get(k);
        const c = v === null ? void 0 : peer.valid(peer.comp, v, `take copy ${k}`);
        if (c && c.e > c.s) comps.push({ id: k.slice(4), ...c });
      } else if (k.startsWith("send:") && kind === "audio") {
        const v = peer.or(peer.send, d.get(k), null);
        if (v) sends[k.slice(5)] = [v[0], !!v[1]];
      }
    }
    lanes.sort((a, b) => a.n - b.n || (a.id < b.id ? -1 : 1));
    comps.sort((a, b) => a.at - b.at || (a.id < b.id ? -1 : 1));
    return {
      id: nodeKey(n),
      kind,
      name: peer.or(peer.str, d.get("name"), kind === "return" ? "Return" : "Track"),
      color: peer.or(peer.int, d.get("color"), 0),
      volumeDb: peer.or(peer.num, d.get("volumeDb"), 0),
      pan: peer.or(peer.pan, d.get("pan"), 0),
      mute: !!d.get("mute"),
      lanes,
      comp,
      comps,
      fx: readFx(d),
      racks: readRacks(d),
      sends,
      out: kind === "audio" ? peer.or(peer.str, d.get("out"), null) : null,
      input: kind === "audio" ? peer.or(peer.str, d.get("in"), null) : null,
      timebase: kind === "audio" ? this.timebaseOf(nodeKey(n), d.get("tb")) : "bars",
      group: kind === "audio" && d.get("group") === true,
      parent,
      depth,
      ...kind === "audio" && d.get("group") === true && d.get("closed") === true ? { closed: true } : {},
      vca: kind === "audio" && d.get("vca") === true,
      vcaOf: kind === "audio" ? peer.or(peer.str, d.get("vcaOf"), null) : null,
      mix: kind === "audio" ? peer.or(peer.str, d.get("mix"), null) : null,
      ...d.get("safe") === true ? { safe: true } : {},
      ...d.get("off") === true ? { off: true } : {},
      ...kind === "audio" && d.get("midi") === true ? { midi: true } : {},
      ...kind === "audio" && TRACK_ROLES.includes(d.get("role")) ? { role: d.get("role") } : {},
      ...peer.protection.safeParse(d.get("protect")).success ? { protect: d.get("protect") } : {}
    };
  }
  /**
   * Audio To for every audio track, in track order (the engine's order):
   * a route to a missing track, or one that would close a loop with the
   * routes before it, plays to the master instead.
   */
  routes(tracks, returns) {
    if (tracks || returns) return this.resolveRoutes(tracks ?? this.tracks(), returns ?? this.returns());
    return this.cached("routes", () => [this.resolveRoutes(this.tracks(), this.returns())])[0];
  }
  resolveRoutes(tracks, returns) {
    const ids = new Set([...tracks, ...returns].map((t) => t.id));
    const out = /* @__PURE__ */ new Map();
    const vcas = new Set(tracks.filter((t) => t.vca).map((t) => t.id));
    for (const t of tracks) {
      const main = t.out === MAIN_OUT && !t.vca;
      const wanted = t.out && t.out !== MAIN_OUT && t.out !== t.id && !t.vca ? t.out : null;
      let problem = null;
      let to = main ? null : wanted ?? (t.parent && ids.has(t.parent) ? t.parent : null);
      if (to && (!ids.has(to) || vcas.has(to))) {
        problem = "missing";
        to = null;
      }
      for (let x = to, k = 0; x && k <= tracks.length; x = out.get(x)?.to ?? null, k++)
        if (x === t.id) {
          problem = "loop";
          to = null;
          break;
        }
      out.set(t.id, { to, wanted, problem });
    }
    return out;
  }
  /** Whether `from` can play into `to` without a loop. */
  canRoute(from, to, routes = this.routes()) {
    if (from === to || this.track(to)?.vca || this.track(from)?.vca) return false;
    for (let x = to, k = 0; x && k <= routes.size; x = routes.get(x)?.to ?? null, k++)
      if (x === from) return false;
    return true;
  }
  /** Tracks that play into `id`, directly. */
  sourcesOf(id, routes = this.routes()) {
    return [...routes].filter(([, r]) => r.to === id).map(([t]) => t);
  }
  masterId() {
    return peer.or(peer.str, this.meta.get("masterId"), null);
  }
  master() {
    const id = this.masterId();
    const node = id ? this.node(id) : void 0;
    return { volumeDb: peer.or(peer.num, node?.data.get("volumeDb"), 0) };
  }
  clip(id) {
    const c = this.clipMap.get(id);
    return c instanceof LoroMap ? c : void 0;
  }
  clips() {
    return this.cached("clips", () => this.readClips());
  }
  /** A clip as clips() has it, by id: drags ask on every pointer move. */
  clipById(id) {
    return this.cached("clipIndex", () => [new Map(this.clips().map((c) => [c.id, c]))])[0].get(id);
  }
  /** A lane's key in lanes(): the track's id, or track/lane for a take lane. */
  static laneKey(track, lane) {
    return lane ? `${track}/${lane}` : track;
  }
  /**
   * Each lane's clips (Model.laneKey), sorted by start with the latest end so
   * far (Sorted, Ardour's sorted playlists): which clips are near a time
   * on one lane is a binary search, not a walk over the song. Results keep
   * creation order (the later clip plays on top). After an edit only the
   * lanes whose clips changed are sorted again.
   */
  lanes() {
    return this.cached("lanes", () => [this.readLanes()])[0];
  }
  /** One lane's clips (empty when it has none). */
  lane(track, lane) {
    return this.lanes().get(Model.laneKey(track, lane)) ?? Model.NO_LANE;
  }
  static NO_LANE = new Sorted([], () => 0, () => 0);
  laneObjs = /* @__PURE__ */ new Map();
  laneMap = null;
  readLanes() {
    const map = this.tempoMap(), by = /* @__PURE__ */ new Map();
    for (const c of this.clips()) {
      const k = Model.laneKey(c.span.t, c.lane);
      const l = by.get(k);
      if (l) l.push(c);
      else by.set(k, [c]);
    }
    const same = this.mapKey(map) === this.laneMap, out = /* @__PURE__ */ new Map();
    for (const [k, list] of by) {
      const old = same ? this.laneObjs.get(k) : void 0;
      out.set(k, old && old.items.length === list.length && old.items.every((c, i) => c === list[i]) ? old : new Sorted(list, (c) => c.span.s, (c) => this.clipEnd(c, map)));
    }
    this.laneObjs = out;
    this.laneMap = this.mapKey(map);
    return out;
  }
  /** A text per tempo map that changes when clip lengths in ticks may (tempo, signatures, rate). */
  mapKeys = /* @__PURE__ */ new WeakMap();
  mapKey(map) {
    let k = this.mapKeys.get(map);
    if (k === void 0) this.mapKeys.set(map, k = `${map.rate}|${map.sig()}`);
    return k;
  }
  ends = /* @__PURE__ */ new WeakMap();
  /** Where a clip ends, in ticks: worked out once per clip object and tempo map. */
  clipEnd(c, map = this.tempoMap()) {
    const k = this.mapKey(map), e = this.ends.get(c);
    if (e && e.k === k) return e.end;
    const end = c.span.s + this.lengthTicks(c);
    this.ends.set(c, { k, end });
    return end;
  }
  readClips() {
    const out = [];
    for (const id of this.clipMap.keys()) {
      let c = this.clipObjs.get(id);
      if (c === void 0) this.clipObjs.set(id, c = this.readClip(id));
      if (c) out.push(c);
    }
    out.sort((a, b) => a.ct - b.ct || (a.id < b.id ? -1 : 1));
    let lead = null;
    for (const c of out) if (c.alias && c.notes) {
      lead ??= /* @__PURE__ */ new Map();
      const l = lead.get(c.alias);
      if (!l || c.id < l.id) lead.set(c.alias, c);
    }
    if (lead) for (let i = 0; i < out.length; i++) {
      const c = out[i], l = c.alias && c.notes ? lead.get(c.alias) : void 0;
      if (!l || l === c || c.notes === l.notes && c.ml === l.ml && c.cc === l.cc) continue;
      const kept = this.aliasView.get(c);
      out[i] = kept && kept.of === l ? kept.view : (() => {
        const view = { ...c, notes: l.notes, ml: l.ml, cc: l.cc };
        if (!l.ml) delete view.ml;
        if (!l.cc) delete view.cc;
        this.aliasView.set(c, { of: l, view });
        return view;
      })();
    }
    return out;
  }
  aliasView = /* @__PURE__ */ new WeakMap();
  /** The clip whose notes an alias group plays (its first by id). */
  aliasLead(clipId) {
    const c = this.clipById(clipId);
    if (!c?.alias) return clipId;
    let id = clipId;
    for (const x of this.clips()) if (x.alias === c.alias && x.id < id) id = x.id;
    return id;
  }
  readClip(id) {
    const c = this.clip(id);
    if (!c || c.get("deleted") || c.get("kind") !== "audio") return null;
    let span = peer.valid(peer.span, c.get("span"), `clip ${id}`);
    if (!span) return null;
    const shift = this.shiftOf(id);
    if (shift) span = { ...span, s: span.s + shift };
    return {
      id,
      span,
      name: peer.or(peer.str, c.get("name"), ""),
      blob: peer.or(peer.str, c.get("blob"), null),
      ch: peer.or(peer.int, c.get("ch"), null),
      gainDb: peer.or(peer.num, c.get("gainDb"), 0),
      fades: peer.or(peer.fades, c.get("fades"), null),
      ct: peer.or(peer.num, c.get("ct"), 0),
      lane: peer.or(peer.str, c.get("lane"), null),
      warp: readWarp(c.get("warp")),
      wb: peer.or(peer.bpm, c.get("wb"), null),
      wm: markersOf(c),
      gp: [...peer.or(peer.gainPts, c.get("gp"), [])].sort((a, b) => a[0] - b[0]),
      xf: peer.or(peer.frames, c.get("xf"), null),
      pv: readProc(c.get("pv")),
      ...c.get("spot") === true ? { spot: true } : {},
      ...peer.or(peer.timeAnchor, c.get("tf"), null) ? { tf: peer.or(peer.timeAnchor, c.get("tf"), null) } : {},
      ...c.get("mute") === true ? { mute: true } : {},
      ...c.get("lock") === true ? { lock: true } : {},
      ...clipColor(c.get("color")) !== null ? { color: clipColor(c.get("color")) } : {},
      ...typeof c.get("lg") === "string" ? { lg: c.get("lg") } : {},
      ...c.get("xs") === "eqp" || c.get("xs") === "lin" ? { xs: c.get("xs") } : {},
      ...c.get("midi") === true ? this.readNotes(c) : {},
      ...c.get("offers") !== void 0 ? readOffers(c) : {}
    };
  }
  readNotes(c) {
    const notes = [];
    let cc = null;
    for (const k of c.keys()) {
      if (k.startsWith("cc:")) {
        const pts = isCcLane(k.slice(3)) ? readCcPts(c.get(k)) : null;
        if (pts) (cc ??= {})[k.slice(3)] = pts;
        continue;
      }
      if (!k.startsWith("n:")) continue;
      const n = readNote(k.slice(2), c.get(k));
      if (n) notes.push(n);
    }
    notes.sort((a, b) => a.t - b.t || a.p - b.p || (a.id < b.id ? -1 : 1));
    const ml = c.get("ml");
    const loop = Array.isArray(ml) && ml.length === 2 && ml.every(Number.isFinite) && ml[0] >= 0 && ml[1] > 0 ? { ml: [ml[0], ml[1]] } : {};
    return { notes, ...loop, ...c.get("nl") === true ? { nl: true } : {}, ...typeof c.get("alias") === "string" ? { alias: c.get("alias") } : {}, ...cc ? { cc } : {} };
  }
  // ---------- Time shifts (Delete Time, Insert Silence) ----------
  // Delete Time and Insert Silence move what comes after by adding to a
  // counter per clip, marker and automation point (root `dt:<id>`), so two
  // made at once both apply, and a move made at the same time keeps both
  // (stress test A1). Where a thing is: what's stored plus its counter; a
  // write stores the place less the counter.
  // Delete Time counters, read once, then kept by the events of each
  // commit (heard) and by this model's own writes as they're made, so a
  // mass edit doesn't scan every root for each clip it writes (as maxCt
  // does), and a song with thousands of counters doesn't scan them all on
  // every later edit.
  shiftMemo = null;
  shiftMap() {
    return this.shiftMemo ??= new Map(Object.keys(this.doc.getShallowValue()).filter((k) => k.startsWith("dt:")).map((k) => [k.slice(3), this.doc.getCounter(k).value]));
  }
  shifts() {
    return new Map(this.shiftMap());
  }
  shiftOf(id) {
    return this.shiftMap().get(id) ?? 0;
  }
  shiftBy(id, ticks) {
    if (!ticks) return;
    const map = this.shiftMap();
    this.doc.getCounter(`dt:${id}`).increment(ticks);
    map.set(id, (map.get(id) ?? 0) + ticks);
  }
  /**
   * Comments on a time (they live in the comments doc, collab.ts): their ids,
   * stored start and track. Delete Time, Insert Silence and tempo changes move
   * them with the same `dt:<id>` counters, kept in the song so Undo puts them back.
   */
  timeComments = () => [];
  /** How far Delete Time, Insert Silence and tempo changes moved a time comment. */
  commentShift(id) {
    return this.shiftOf(id);
  }
  /** Puts time comments at these ticks (Conform: the comments on a shot that moved go with it). Doesn't commit. */
  placeComments(moves) {
    const all = new Map(this.timeComments().map((c) => [c.id, c]));
    for (const m of moves) {
      const c = all.get(m.id);
      if (c) this.shiftBy(c.id, Math.max(0, Math.round(m.tick)) - (c.s + this.shiftOf(c.id)));
    }
  }
  /** Moves time comments on `tracks` (null: every one) the way `at` says, from where each is now. */
  shiftComments(at, tracks = null) {
    for (const c of this.timeComments()) {
      if (tracks && !(c.track && tracks.includes(c.track))) continue;
      const now = c.s + this.shiftOf(c.id);
      this.shiftBy(c.id, Math.max(0, Math.round(at(now))) - now);
    }
  }
  /** Moves the take-copy ranges (`cmp:`) on `tracks` (null: every track) the way `at` says, so a comp stays over the audio it was made of. Doesn't commit. */
  shiftComps(at, tracks = null) {
    for (const t of this.tracks()) {
      if (!t.comps.length || tracks && !tracks.includes(t.id)) continue;
      const d = this.trackNode(t.id)?.data;
      if (!d) continue;
      for (const c of t.comps) {
        const s = Math.max(0, Math.round(at(c.s))), e = Math.max(0, Math.round(at(c.e)));
        if (s === c.s && e === c.e) continue;
        if (e <= s) d.delete(`cmp:${c.id}`);
        else d.set(`cmp:${c.id}`, { s, e, lane: c.lane, at: c.at });
      }
    }
  }
  /** A clip's span as stored. */
  stored(id, span) {
    const d = this.shiftOf(id);
    return d ? { ...span, s: span.s - d } : span;
  }
  /** A clip's span, deleted or not (comments keep a deleted clip's place). */
  spanOf(id) {
    const span = peer.or(peer.span, this.clip(id)?.get("span"), void 0);
    return span && { ...span, s: span.s + this.shiftOf(id) };
  }
  /** The Notes tab (Logic's Project Notes, Leo 2026-10-29): one text for the whole project that everyone edits live. */
  notes() {
    return this.doc.getText("notes").toString();
  }
  /** Writes `next` as the smallest edit from what's there (tests and scripts set the whole text). */
  setNotes(next) {
    const t = this.doc.getText("notes");
    if (t.toString() !== next) t.update(next.slice(0, NOTES_MAX));
  }
  /**
   * One person's typing: `del` characters at `at` become `ins` (JS string positions). Only that part changes,
   * so a collaborator's text that arrived since the field last drew stays (a whole-text write would drop it).
   */
  spliceNotes(at, del, ins) {
    const t = this.doc.getText("notes"), len = t.toString().length;
    const a = Math.min(at, len), b = Math.min(at + del, len);
    const ua = t.convertPos(a, "utf16", "unicode") ?? a, ub = t.convertPos(b, "utf16", "unicode") ?? b;
    if (ub > ua) t.delete(ua, ub - ua);
    const room = NOTES_MAX - (len - (b - a));
    if (ins && room > 0) t.insert(ua, ins.slice(0, room));
  }
  /** Every file listed in Project Audio, deleted ones too (marked). */
  files() {
    return this.cached("files", () => this.fileMap.keys().flatMap((hash) => {
      const f = peer.valid(peer.file, this.fileMap.get(hash), `file ${hash}`);
      return f ? [{ hash, ...f, deleted: !!f.deleted }] : [];
    }));
  }
  folders() {
    return this.cached("folders", () => this.folderMap.keys().flatMap((id) => {
      const f = peer.valid(peer.folder, this.folderMap.get(id), `folder ${id}`);
      return f ? [{ id, ...f }] : [];
    }).sort((a, b) => a.pos - b.pos || a.name.localeCompare(b.name)));
  }
  markers() {
    return this.cached("markers", () => this.readMarkers());
  }
  // ---------- Automation (automation.md AUT-10, AUT-11) ----------
  /** Every lane with a key or points, by laneRef ("<node>/<target>"). */
  autoLanes() {
    return new Map(this.cached("autoLanes", () => [...this.readAuto()]));
  }
  autoLane(node, target) {
    return this.autoLanes().get(autoRef(node, target));
  }
  /** The same object for as long as autoLanes() reads the same: a key for what's made from the lanes (automation.ts fxAutomation). */
  autoLanesKey() {
    this.cached("autoLanes", () => [...this.readAuto()]);
    return this.memo.get("autoLanes");
  }
  /** The lane plays: Read, with points. */
  autoPlays(node, target) {
    const l = this.autoLane(node, target);
    return l?.read && l.pts.length ? l : void 0;
  }
  readAuto() {
    const out = /* @__PURE__ */ new Map();
    const lane = (node, target) => {
      const ref = autoRef(node, target);
      let l = out.get(ref);
      if (!l) out.set(ref, l = { node, target, read: true, pts: [] });
      return l;
    };
    const nodes = [...this.tracks(), ...this.returns()].map((t) => t.id);
    const main = this.masterId();
    if (main) nodes.push(main);
    const live = new Set(nodes);
    for (const id of nodes) {
      const n = this.node(id);
      if (!n) continue;
      for (const k of n.data.keys()) {
        if (!k.startsWith("auto:")) continue;
        const m = peer.or(peer.autoMeta, n.data.get(k), {});
        lane(id, k.slice(5)).read = m.read !== false;
      }
    }
    const wr = this.doc.getMap("autoWr");
    const ranges = /* @__PURE__ */ new Map();
    for (const id of wr.keys()) {
      const r = peer.valid(peer.autoWr, wr.get(id), `automation range ${id}`);
      if (r) ranges.set(r[0], [...ranges.get(r[0]) ?? [], { id, s: r[1], e: r[2], keep: new Set(r[3]) }]);
    }
    this.autoStale = new Map([...ranges].map(([ref, rs]) => [ref, { wr: rs.map((r) => r.id), pts: [] }]));
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts();
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      if (!p) continue;
      const cut = p[0].lastIndexOf("/");
      const node = p[0].slice(0, cut), target = p[0].slice(cut + 1);
      if (!live.has(node)) continue;
      const rs = ranges.get(p[0]);
      const at = p[1] + (shifts.get(id) ?? 0);
      if (rs?.some((r) => at >= r.s && at <= r.e && !r.keep.has(id) && !rs.some((o) => o.id > r.id && o.keep.has(id)))) {
        this.autoStale.get(p[0]).pts.push(id);
        continue;
      }
      lane(node, target).pts.push({ id, tick: Math.max(0, p[1] + (shifts.get(id) ?? 0)), v: autoClamp(target, p[2]), sub: p[3] ?? 0 });
    }
    for (const l of out.values()) l.pts.sort((a, b) => a.tick - b.tick || a.sub - b.sub || (a.id < b.id ? -1 : 1));
    return [...out];
  }
  /**
   * One automation edit, one commit (AUT-20): removes points by id, then
   * writes points (an id to move one, or none for a new one). The lane gets
   * its key on the first point. False when it would pass AUTO_PTS_MAX.
   */
  editAuto(node, target, edit) {
    if (this.shut(node)) return false;
    const n = this.node(node);
    if (!n) return false;
    const before = this.autoLane(node, target)?.pts.length ?? 0;
    if (before - (edit.remove?.length ?? 0) + (edit.put?.filter((p) => !p.id).length ?? 0) > AUTO_PTS_MAX) return false;
    const pts = this.doc.getMap("autoPts"), ref = autoRef(node, target);
    this.settleAuto(ref);
    for (const id of edit.remove ?? []) pts.delete(id);
    const ids = [];
    for (const p of edit.put ?? []) {
      const id = p.id ?? newId();
      ids.push(id);
      pts.set(id, [ref, Math.max(0, Math.round(p.tick)) - this.shiftOf(id), autoClamp(target, p.v), Math.max(0, Math.min(3, p.sub ?? 0))]);
    }
    if (edit.range) this.doc.getMap("autoWr").set(newId(), [ref, edit.range[0], edit.range[1], ids]);
    if (n.data.get(`auto:${target}`) === void 0) n.data.set(`auto:${target}`, { read: true });
    this.doc.commit();
    return true;
  }
  /** Per laneRef, written ranges and the points they hide (readAuto). */
  autoStale = /* @__PURE__ */ new Map();
  /** Points hidden by a written range, by id: left out of exports too. */
  autoHidden() {
    this.autoLanes();
    return new Set([...this.autoStale.values()].flatMap((x) => x.pts));
  }
  /**
   * Deletes written ranges and the points they hide, on one lane or all: the
   * person editing has seen the lane as it shows, so the ranges have done
   * their job. Doesn't commit.
   */
  settleAuto(ref) {
    this.autoLanes();
    const pts = this.doc.getMap("autoPts"), wr = this.doc.getMap("autoWr");
    for (const [r, x] of this.autoStale) {
      if (ref !== void 0 && r !== ref) continue;
      for (const id of x.pts) pts.delete(id);
      for (const id of x.wr) wr.delete(id);
    }
  }
  /** Read or Off (AUT-15): shared, as mute is. */
  setAutoRead(node, target, read) {
    if (this.shut(node)) return;
    const n = this.node(node);
    if (!n) return;
    n.data.set(`auto:${target}`, { ...peer.or(peer.autoMeta, n.data.get(`auto:${target}`), {}), read });
    this.doc.commit();
  }
  readMarkers() {
    const shifts = this.shifts();
    return this.markerMap.keys().flatMap((id) => {
      const v = this.markerMap.get(id);
      const m = peer.valid(peer.marker, v instanceof LoroMap ? v.toJSON() : v, `marker ${id}`);
      return m ? [{ id, tick: Math.max(0, m.tick + (shifts.get(id) ?? 0)), name: m.name, time: m.lock ?? !!this.video(), ...m.color !== void 0 ? { color: m.color } : {} }] : [];
    }).sort((a, b) => a.tick - b.tick || (a.id < b.id ? -1 : 1));
  }
  /** Song sections between markers; the whole song when there are none. */
  sections() {
    const ms = this.markers();
    if (!ms.length) return [{ key: "all", start: 0, end: Infinity, name: "Whole Project" }];
    const out = [];
    if (ms[0].tick > 0) out.push({ key: "start", start: 0, end: ms[0].tick, name: "Start" });
    ms.forEach((m, i) => out.push({ key: m.id, start: m.tick, end: ms[i + 1]?.tick ?? Infinity, name: m.name }));
    return out;
  }
  /** The lane that plays in a section before any range was copied over it: the chosen one, else the first. */
  compLane(t, sectionKey) {
    const id = t.comp[sectionKey];
    if (id && t.lanes.some((l) => l.id === id)) return id;
    return t.lanes[0]?.id ?? null;
  }
  /**
   * Which lane plays where on a track with takes, in time order: the first
   * lane, then sections chosen before range copies, then each copied range,
   * later over earlier (Pro Tools' main playlist).
   */
  compPlan(t) {
    if (!t.lanes.length) return [];
    const ids = new Set(t.lanes.map((l) => l.id));
    let plan = [{ s: 0, e: Infinity, lane: t.lanes[0].id }];
    const over = (s, e, lane) => {
      if (!(e > s) || lane !== "" && !ids.has(lane)) return;
      const next = [];
      for (const p of plan) {
        if (p.e <= s || p.s >= e) {
          next.push(p);
          continue;
        }
        if (p.s < s) next.push({ ...p, e: s });
        if (p.e > e) next.push({ ...p, s: e });
      }
      next.push({ s: Math.max(0, s), e, lane });
      plan = next.sort((a, b) => a.s - b.s);
    };
    for (const sec of this.sections()) if (t.comp[sec.key]) over(sec.start, sec.end, t.comp[sec.key]);
    for (const c of t.comps) over(c.s, c.e, c.lane);
    return plan.reduce((out, p) => {
      const last = out.at(-1);
      if (last && last.lane === p.lane && last.e === p.s) last.e = p.e;
      else out.push({ ...p });
      return out;
    }, []);
  }
  /**
   * What a track with take lanes plays: the parts of each lane's clips where
   * that lane plays (compPlan), cut at sections so each piece knows its
   * section. `audition` plays one lane throughout.
   */
  compPieces(t, clips, audition = null) {
    if (!t.lanes.length) return [];
    const out = [];
    const plan = audition ? [{ s: 0, e: Infinity, lane: audition }] : this.compPlan(t);
    const sections = this.sections();
    for (const p of plan) {
      for (const c of clips) {
        if (c.span.t !== t.id || c.lane !== p.lane) continue;
        const s0 = Math.max(c.span.s, p.s), e0 = Math.min(c.span.s + this.lengthTicks(c), p.e);
        if (!(e0 > s0)) continue;
        for (const sec of sections) {
          const s = Math.max(s0, sec.start), e = Math.min(e0, sec.end);
          if (e > s) out.push({ clip: c, s, e, section: sec });
        }
      }
    }
    return out.sort((a, b) => a.s - b.s);
  }
  /** The tempo a clip's audio runs at on the timeline: its Seg. BPM when warped, else the song's where it starts. */
  clipBpm(c) {
    return isWarped(c) ? c.wb : this.bpmAt(c.span?.s ?? 0);
  }
  /** Source frames per tick for a clip outside its warp markers, where it starts (its span is in source frames). */
  srcPerTick(c) {
    return 60 / this.clipBpm(c) / PPQ * this.rate();
  }
  maps = /* @__PURE__ */ new WeakMap();
  /** A warped clip's map from source frames to its beats (./warpmap.ts); null unwarped. */
  warpMap(c) {
    if (!isWarped(c)) return null;
    let m = this.maps.get(c);
    if (!m || Math.abs(m.fpb - this.srcPerTick(c) * PPQ) > 1e-6) this.maps.set(c, m = new WarpMap(c.wm ?? [], c.wb, this.rate()));
    return m;
  }
  /** Ticks that `frames` of a clip's source last, from source frame `from` (default the clip's start). */
  srcToTicks(c, frames, from = c.span?.o ?? 0) {
    const w = this.warpMap(c);
    if (w) return (w.beat(from + frames) - w.beat(from)) * PPQ;
    const map = this.tempoMap();
    if (map.steady || !c.span) return frames / this.srcPerTick(c);
    const f = map.frameAt(c.span.s) + from - c.span.o;
    return map.tickAt(f + frames) - map.tickAt(f);
  }
  /** Source frames that `ticks` of a clip cover, from source frame `from` (default the clip's start). */
  ticksToSrc(c, ticks, from = c.span?.o ?? 0) {
    const w = this.warpMap(c);
    if (w) return Math.round(w.frame(w.beat(from) + ticks / PPQ) - from);
    const map = this.tempoMap();
    if (map.steady || !c.span) return Math.round(ticks * this.srcPerTick(c));
    const f = map.frameAt(c.span.s) + from - c.span.o;
    return Math.round(map.frameAt(map.tickAt(f) + ticks) - f);
  }
  /** Source frames a warped clip plays per song frame outside its markers, where it starts: tempo / Seg. BPM (1 unwarped). */
  warpSpeed(c) {
    return isWarped(c) ? this.bpmAt(c.span?.s ?? 0) / c.wb : 1;
  }
  lengthTicks(c) {
    return this.srcToTicks(c, c.span.n);
  }
  /**
   * The song's tempo where a warped clip plays its source of `srcFrames`
   * (./warp.ts WarpTempo): one number while the tempo holds over all of it,
   * else the map and the ticks its first and last source frames fall on.
   */
  warpTempo(c, srcFrames) {
    const map = this.tempoMap(), w = this.warpMap(c);
    if (!w || map.steady) return map.bpm0;
    const b0 = w.beat(0), t0 = c.span.s - (w.beat(c.span.o) - b0) * PPQ, t1 = t0 + (w.beat(srcFrames) - b0) * PPQ;
    return map.steadyOver(t0, t1) ? map.bpmAt(Math.max(0, t0)) : { map, t0, t1 };
  }
  songEndTick() {
    let end = 0;
    for (const l of this.lanes().values()) end = Math.max(end, l.end);
    return end;
  }
  // ---------- Editing ----------
  /**
   * A track's tree node by its id. Redo re-creates an undone node under a new
   * tree id (Loro), so tracks keep the id they were made with in their data
   * ("id"), and clips, sends and automation refer to that one.
   */
  node(id) {
    const n = this.tree.has(id) ? this.tree.getNodeByID(id) : void 0;
    if (n && !this.tree.isNodeDeleted(n.id)) return n;
    return this.tree.nodes().find((r) => !this.tree.isNodeDeleted(r.id) && r.data.get("id") === id);
  }
  /** A new top-level node that keeps its first id (see node()). */
  newNode() {
    const n = this.tree.createNode();
    n.data.set("id", n.id);
    return n;
  }
  trackNode(id) {
    return this.node(id);
  }
  // ---------- Protect Track ----------
  /** Who protected a track ("tempo" for the tempo track), or null. */
  protectedBy(id) {
    if (!id) return null;
    if (id === "tempo") {
      const v = this.meta.get("tempoProtect");
      return peer.protection.safeParse(v).success ? v : null;
    }
    return this.track(id)?.protect ?? null;
  }
  /** Protect or unprotect tracks (anyone who can edit may unprotect, Leo 19a). One commit. */
  setProtected(ids, on, name) {
    const p = { by: this.user, name: name.slice(0, 64), at: Date.now() };
    for (const id of ids) {
      if (id === "tempo") {
        if (on) this.meta.set("tempoProtect", p);
        else this.meta.delete("tempoProtect");
        continue;
      }
      const n = this.trackNode(id);
      if (!n) continue;
      if (on) n.data.set("protect", p);
      else n.data.delete("protect");
    }
    this.doc.commit();
  }
  /**
   * The last edit a protected track turned away, for the page's toast: an
   * edit there does nothing (nothing is written), so the guards below run
   * before any write. The page reads and clears it.
   */
  refused = null;
  /** True (and noted) when `id` is protected: the edit must not happen. */
  shut(id) {
    const p = this.protectedBy(id);
    if (p) this.refused = { track: id === "tempo" ? "The tempo track" : this.track(id)?.name ?? "That track", by: p.name, id: id ?? "" };
    return !!p;
  }
  clipTrack(id) {
    const span = this.clip(id)?.get("span");
    return typeof span?.t === "string" ? span.t : null;
  }
  /** The clips not on a protected track (the others are noted). */
  free(ids) {
    return ids.filter((id) => !this.shut(this.clipTrack(id)));
  }
  /** The tracks that aren't protected. */
  open(ids) {
    return ids.filter((id) => !this.shut(id));
  }
  /** A song-wide time edit (Delete Time, Insert Time…) would move protected tracks too: refused while any is. */
  anyShut() {
    return this.tracks().some((t) => this.shut(t.id));
  }
  // The highest creation stamp, read again only when the doc has no unsaved
  // writes and has changed; this model's own unsaved clips follow lastCt, so
  // a mass edit doesn't walk every clip ever made for each clip it adds
  // (2026-10-29 undo audit).
  ctMax = { at: "", max: 0 };
  lastCt = 0;
  maxCt() {
    const at = this.doc.getPendingTxnLength() === 0 || !this.ctMax.at ? this.stamp() : this.ctMax.at;
    if (at !== this.ctMax.at) {
      let m = 0;
      for (const id of this.clipMap.keys()) m = Math.max(m, peer.or(peer.num, this.clip(id)?.get("ct"), 0));
      this.ctMax = { at, max: m };
    }
    return this.ctMax.max;
  }
  nextCt() {
    return this.lastCt = Math.max(Date.now(), this.maxCt() + 1, this.lastCt + 1);
  }
  // CD-28
  /** A new audio track, at the end or right after track `after` (Pro Tools: under the selected track). */
  addTrack(name, color, after) {
    const node = this.newNode();
    const prev = after ? this.trackNode(after) : void 0;
    if (prev) node.moveAfter(prev);
    const d = node.data;
    d.set("kind", "audio");
    d.set("name", name);
    d.set("color", color ?? this.tracks().length % 12);
    d.set("volumeDb", 0);
    d.set("pan", 0);
    d.set("mute", false);
    this.doc.commit();
    return node.id;
  }
  /** A return track (ENG-24), after the last one; null when there are MAX_RETURNS. */
  addReturn(name = "Return") {
    const rets = this.returns();
    if (rets.length >= MAX_RETURNS) return null;
    const node = this.newNode();
    if (rets.length) node.moveAfter(this.trackNode(rets[rets.length - 1].id));
    const d = node.data;
    d.set("kind", "return");
    d.set("name", name);
    d.set("color", 8 + rets.length);
    d.set("volumeDb", 0);
    d.set("pan", 0);
    d.set("mute", false);
    this.doc.commit();
    return node.id;
  }
  /** A track's send to a return: level in dB (SEND_OFF_DB or below is off) and pre-fader. */
  setSend(trackId, returnId, db, pre) {
    if (this.shut(trackId)) return;
    const node = this.trackNode(trackId);
    if (!node) return;
    node.data.set(`send:${returnId}`, [db <= -60 ? SEND_OFF_DB : Math.round(db * 10) / 10, pre]);
    this.doc.commit();
  }
  /** Audio To: the track or return `id` plays into; null for Main (kept as such inside a group, whose members play into it unless Main is picked). */
  setAudioTo(id, to) {
    if (this.shut(id)) return;
    const node = this.trackNode(id);
    if (!node || node.data.get("kind") !== "audio" || to === id) return;
    node.data.set("out", to === null && node.parent() ? MAIN_OUT : to);
    this.doc.commit();
  }
  /** Audio From: the track a take on `id` records from; null for the microphone. */
  setAudioFrom(id, from) {
    if (this.shut(id)) return;
    const node = this.trackNode(id);
    if (!node || node.data.get("kind") !== "audio" || from === id) return;
    node.data.set("in", from);
    this.doc.commit();
  }
  setTrack(id, fields) {
    if (("volumeDb" in fields || "pan" in fields || "mute" in fields) && this.shut(id)) {
      const { name, color } = fields;
      fields = { ...name !== void 0 ? { name } : {}, ...color !== void 0 ? { color } : {} };
      if (!Object.keys(fields).length) return;
    }
    const node = this.trackNode(id);
    if (!node) return;
    for (const [k, v] of Object.entries(fields)) node.data.set(k, v);
    this.doc.commit();
  }
  /** Solo Safe on or off for several tracks, one undo step. */
  /** Make Inactive or Make Active (Track.off). */
  setInactive(ids, off) {
    ids = this.open(ids);
    for (const id of ids) {
      const d = this.trackNode(id)?.data;
      if (d) {
        if (off) d.set("off", true);
        else d.delete("off");
      }
    }
    this.doc.commit();
  }
  setSoloSafe(ids, on) {
    for (const id of ids) {
      const d = this.trackNode(id)?.data;
      if (d) {
        if (on) d.set("safe", true);
        else d.delete("safe");
      }
    }
    this.doc.commit();
  }
  setMasterVolume(db) {
    const id = this.masterId();
    const node = id ? this.trackNode(id) : void 0;
    if (!node) return;
    node.data.set("volumeDb", db);
    this.doc.commit();
  }
  // ---------- Plug-in slots (see FxSlot) ----------
  fxNode(trackId) {
    const node = this.trackNode(trackId);
    if (!node) return void 0;
    const legacy = node.data.get("fx");
    if (Array.isArray(legacy)) {
      legacy.forEach((s, i) => {
        if (node.data.get(`fx:${s.key}`)) return;
        const m = node.data.setContainer(`fx:${s.key}`, new LoroMap());
        for (const [k, v] of Object.entries({ ...s, pos: i })) if (k !== "key") m.set(k, v);
      });
      node.data.delete("fx");
    }
    return node.data;
  }
  fxSlot(trackId, key) {
    const m = this.fxNode(trackId)?.get(`fx:${key}`);
    return m instanceof LoroMap && !m.get("deleted") ? m : void 0;
  }
  addFx(trackId, slot, commit = true) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const pos = slot.inst ? Math.min(1, ...readFx(data).map((s) => s.pos)) - 1 : Math.max(-1, ...readFx(data).map((s) => s.pos)) + 1;
    const m = data.setContainer(`fx:${slot.key}`, new LoroMap());
    for (const [k, v] of Object.entries({
      plugin: slot.plugin,
      name: slot.name,
      vendor: slot.vendor,
      format: slot.format,
      bypass: false,
      pos,
      by: this.user,
      ...slot.inst ? { inst: true } : {}
    })) m.set(k, v);
    if (commit) this.doc.commit();
  }
  /** A drum kit's state (sampler.ts kitState, base64 XML), written as Togeda's: setFxState leaves it from then on. */
  /**
   * A kit made from tracks (kitTracks.ts, Combine into Kit): where each pad came from, so Update Kit can print the
   * sources again into the same pads. Track key `kitFrom`: [key, track, tick, frames, gain dB, name, file hash] a pad.
   */
  kitSources(trackId) {
    const v = this.trackNode(trackId)?.data.get("kitFrom");
    if (!Array.isArray(v)) return [];
    return v.flatMap((x) => Array.isArray(x) && x.length >= 7 && Number.isInteger(x[0]) && typeof x[1] === "string" && typeof x[5] === "string" && typeof x[6] === "string" && /^[0-9a-f]{64}$/.test(x[6]) && [x[2], x[3], x[4]].every((n) => typeof n === "number" && Number.isFinite(n)) ? [{ key: x[0], track: x[1], tick: x[2], frames: x[3], gainDb: x[4], name: x[5].slice(0, 64), hash: x[6] }] : []);
  }
  setKitSources(trackId, list, commit = true) {
    const d = this.trackNode(trackId)?.data;
    if (!d || this.shut(trackId)) return;
    d.set("kitFrom", list.map((k) => [k.key, k.track, Math.round(k.tick), Math.round(k.frames), Math.round(k.gainDb * 10) / 10, k.name.slice(0, 64), k.hash]));
    if (commit) this.doc.commit();
  }
  setKit(trackId, key, state, commit = true) {
    if (this.shut(trackId)) return false;
    const m = this.fxSlot(trackId, key);
    if (!m || state.length > MAX_FX_STATE) return false;
    m.set("state", state);
    if (m.get("sh") != null) m.set("sh", null);
    m.set("kit", true);
    m.set("by", this.user);
    if (commit) this.doc.commit();
    return true;
  }
  /** Mutes or solos a kit's pad (`key`, a note), or takes that off. */
  setPadSwitch(trackId, slotKey, key, which, on) {
    if (this.shut(trackId)) return false;
    const m = this.fxSlot(trackId, slotKey);
    if (!m || m.get("kit") !== true) return false;
    const field = which === "mute" ? "padMute" : "padSolo";
    const now = new Set(peer.or(peer.keys, m.get(field), []));
    if (on === now.has(key)) return false;
    if (on) now.add(key);
    else now.delete(key);
    m.set(field, [...now].sort((a, b) => a - b));
    this.doc.commit();
    return true;
  }
  /** The notes a track's kit doesn't play now: its muted pads, and with any solo on, every pad not soloed. */
  quietPads(trackId) {
    const slot = this.track(trackId)?.fx.find((s) => s.kit && !s.bypass);
    const pads = slot?.pads;
    if (!pads || !pads.mute.length && !pads.solo.length) return null;
    const mute = new Set(pads.mute), solo = new Set(pads.solo);
    return (p) => mute.has(p) || solo.size > 0 && !solo.has(p);
  }
  removeFx(trackId, key) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    m.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /** Folds a device to a strip in Track View, or opens it. */
  setFxFolded(trackId, key, folded) {
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    if (folded) m.set("folded", true);
    else m.delete("folded");
    this.doc.commit();
  }
  setFxBypass(trackId, key, bypass) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    m.set("bypass", bypass);
    this.doc.commit();
  }
  /** Configure: a device's picture kind and knobs; null puts either back to automatic. */
  setFxLook(trackId, key, look) {
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    if (look.kind !== void 0) {
      if (look.kind === null) m.delete("kind");
      else m.set("kind", look.kind);
    }
    if (look.knobs !== void 0) {
      if (look.knobs === null) m.delete("knobs");
      else m.set("knobs", look.knobs.slice(0, 16));
    }
    this.doc.commit();
  }
  /** Moves a slot one place up (-1) or down (+1). */
  moveFx(trackId, key, dir) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    const m = this.fxSlot(trackId, key);
    if (!data || !m) return;
    const fx = readFx(data);
    const i = fx.findIndex((s) => s.key === key), j = i + dir;
    if (i < 0 || j < 0 || j >= fx.length) return;
    const far = fx[j + dir]?.pos ?? fx[j].pos + dir;
    m.set("pos", (fx[j].pos + far) / 2);
    this.doc.commit();
  }
  /** Puts a slot at `index` in its chain (0 is first), as a drag drops it. */
  placeFx(trackId, key, index, commit = true) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    const m = this.fxSlot(trackId, key);
    if (!data || !m) return;
    const rest = readFx(data).filter((s) => s.key !== key);
    const i = Math.max(0, Math.min(rest.length, index));
    const before = rest[i - 1]?.pos, after = rest[i]?.pos;
    const pos = before === void 0 ? (after ?? 0) - 1 : after === void 0 ? before + 1 : (before + after) / 2;
    if (m.get("pos") === pos) return;
    m.set("pos", pos);
    if (commit) this.doc.commit();
  }
  /** Puts the chain in this order: slots get positions 0, 1, 2 … (only changed ones are written). */
  orderFx(data, keys) {
    keys.forEach((key, i) => {
      const m = data.get(`fx:${key}`);
      if (m instanceof LoroMap && m.get("pos") !== i) m.set("pos", i);
    });
  }
  /** Groups slots into a new rack at the first one's place, in chain order; returns the rack's id. */
  groupFx(trackId, keys) {
    if (this.shut(trackId)) return null;
    const data = this.fxNode(trackId);
    if (!data) return null;
    const fx = readFx(data), pick = new Set(keys);
    const members = fx.filter((s) => pick.has(s.key));
    if (!members.length) return null;
    const id = newId();
    const rack = data.setContainer(`rack:${id}`, new LoroMap());
    rack.set("name", "Rack");
    rack.set("by", this.user);
    for (const s of members) data.get(`fx:${s.key}`).set("rack", id);
    const rest = fx.filter((s) => !pick.has(s.key));
    rest.splice(fx.indexOf(members[0]), 0, ...members);
    this.orderFx(data, rest.map((s) => s.key));
    this.doc.commit();
    return id;
  }
  /** Takes a rack's slots out of it, where they are, and drops the rack. */
  ungroupFx(trackId, rackId) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    for (const s of readFx(data)) if (s.rack === rackId) data.get(`fx:${s.key}`).delete("rack");
    const rack = data.get(`rack:${rackId}`);
    if (rack instanceof LoroMap) rack.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  setRack(trackId, rackId, patch) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack) return;
    const keys = { showMacros: "macros", showDevices: "devices", macroCount: "mc" };
    for (const [k, v] of Object.entries(patch)) rack.set(keys[k] ?? k, v);
    this.doc.commit();
  }
  rackMap(trackId, rackId) {
    const rack = this.fxNode(trackId)?.get(`rack:${rackId}`);
    return rack instanceof LoroMap && !rack.get("deleted") ? rack : void 0;
  }
  /** A macro's value, 0..1. The caller moves the mapped parameters (macroValue). `commit` false while a drag goes on. */
  setMacro(trackId, rackId, n, v, commit = true) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack || n < 0 || n >= MACROS) return;
    rack.set(`mv:${n}`, Math.max(0, Math.min(1, v)));
    if (commit) this.doc.commit();
  }
  /** A macro's name; null or empty: named after what it turns. */
  setMacroName(trackId, rackId, n, name) {
    const rack = this.rackMap(trackId, rackId);
    if (!rack) return;
    if (name?.trim()) rack.set(`mn:${n}`, name.trim().slice(0, 64));
    else rack.delete(`mn:${n}`);
    this.doc.commit();
  }
  /**
   * Maps a parameter to macro `n`, over its whole range; mapped to `n`
   * already, it's unmapped instead. A parameter turns with one macro only: a
   * mapping to another one moves here. A macro's first mapping takes the
   * parameter's value `now` as its own, so nothing jumps. `toggle` false:
   * only maps (a Plug-in Window drag sends many moves).
   */
  mapMacro(trackId, rackId, n, slot, param, now, toggle = true) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack || n < 0 || n >= MACROS) return;
    const key = `map:${n}:${slot}:${param}`, had = rack.get(key) !== void 0;
    if (had && !toggle) return;
    for (let i = 0; i < MACROS; i++) if (rack.get(`map:${i}:${slot}:${param}`) !== void 0) rack.delete(`map:${i}:${slot}:${param}`);
    if (!had) {
      const empty = !rack.keys().some((k) => k.startsWith(`map:${n}:`));
      rack.set(key, [0, 1]);
      if (empty) rack.set(`mv:${n}`, Math.max(0, Math.min(1, now)));
    }
    this.doc.commit();
  }
  setMacroRange(trackId, rackId, n, slot, param, min, max) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId), key = `map:${n}:${slot}:${param}`;
    if (!rack || rack.get(key) === void 0) return;
    const c = (x) => Math.max(0, Math.min(1, x));
    rack.set(key, [c(min), c(max)]);
    this.doc.commit();
  }
  unmapMacro(trackId, rackId, n, slot, param) {
    if (this.shut(trackId)) return;
    const rack = this.rackMap(trackId, rackId);
    if (!rack) return;
    rack.delete(`map:${n}:${slot}:${param}`);
    this.doc.commit();
  }
  /**
   * Swaps a plug-in for another, as Live's hot-swap: the new one takes the
   * old one's place, rack and on/off, under a new key (the bridge loads it
   * fresh); its settings and macro mappings start empty.
   */
  swapFx(trackId, key, slot) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    const old = this.fxSlot(trackId, key);
    if (!data || !old) return;
    const m = data.setContainer(`fx:${slot.key}`, new LoroMap());
    for (const [k, v] of Object.entries({
      plugin: slot.plugin,
      name: slot.name,
      vendor: slot.vendor,
      format: slot.format,
      bypass: !!old.get("bypass"),
      pos: old.get("pos") ?? 0,
      by: this.user
    })) m.set(k, v);
    if (typeof old.get("rack") === "string") m.set("rack", old.get("rack"));
    old.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /**
   * Copies a slot, settings and all, to `index` in another chain (or its
   * own), as Option-dragging an insert does in Pro Tools; `move` takes it off
   * the first chain in the same undo step. The copy plays on its own (not in
   * a rack) under a new key, so the bridge loads it fresh.
   */
  copyFx(fromTrack, key, toTrack, index, move, newKey) {
    if (this.shut(toTrack) || move && this.shut(fromTrack)) return;
    const from = this.fxSlot(fromTrack, key), data = this.fxNode(toTrack);
    if (!from || !data) return;
    const m = data.setContainer(`fx:${newKey}`, new LoroMap());
    for (const k of from.keys()) {
      const v = from.get(k);
      if (k === "pos" || k === "rack" || k === "deleted" || v instanceof LoroMap) continue;
      m.set(k, v);
    }
    m.set("by", this.user);
    m.set("pos", Math.max(-1, ...readFx(data).map((s) => s.pos)) + 1);
    this.placeFx(toTrack, newKey, index, false);
    if (move) from.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /** Removes slots and racks (`rack:<id>`, with their plug-ins) as one undo step: Delete in Track View. */
  removeUnits(trackId, units) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const gone = { by: this.user, at: Date.now() };
    for (const s of readFx(data))
      if (units.includes(s.key) || s.rack && units.includes(`rack:${s.rack}`)) data.get(`fx:${s.key}`).set("deleted", gone);
    for (const u of units) {
      const rack = u.startsWith("rack:") ? data.get(u) : null;
      if (rack instanceof LoroMap) rack.set("deleted", gone);
    }
    this.doc.commit();
  }
  /** Removes a rack and its plug-ins. */
  removeRack(trackId, rackId) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const gone = { by: this.user, at: Date.now() };
    for (const s of readFx(data)) if (s.rack === rackId) data.get(`fx:${s.key}`).set("deleted", gone);
    const rack = data.get(`rack:${rackId}`);
    if (rack instanceof LoroMap) rack.set("deleted", gone);
    this.doc.commit();
  }
  /**
   * Moves a slot, or a whole rack (`rack:<id>`), so it starts at `index` in
   * the chain as it is without it. A slot dropped between two slots of one
   * rack joins that rack; dropped anywhere else, it leaves its rack. A rack
   * dropped inside another rack goes after it.
   */
  placeUnit(trackId, unit, index) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const fx = readFx(data);
    const rackId = unit.startsWith("rack:") ? unit.slice(5) : null;
    const moving = fx.filter((s) => rackId ? s.rack === rackId : s.key === unit);
    if (!moving.length) return;
    const rest = fx.filter((s) => !moving.includes(s));
    let at = Math.max(0, Math.min(rest.length, index));
    const inside = rest[at - 1]?.rack && rest[at - 1].rack === rest[at]?.rack ? rest[at].rack : null;
    if (rackId && inside) while (at < rest.length && rest[at].rack === inside) at++;
    rest.splice(at, 0, ...moving);
    if (!rackId) {
      const m = data.get(`fx:${unit}`);
      if (inside) m.set("rack", inside);
      else if (m.get("rack") !== void 0) m.delete("rack");
    }
    this.orderFx(data, rest.map((s) => s.key));
    this.doc.commit();
  }
  /** Moves a rack one place left (-1) or right (+1), past the slot or rack next to it. */
  moveRack(trackId, rackId, dir) {
    if (this.shut(trackId)) return;
    const data = this.fxNode(trackId);
    if (!data) return;
    const fx = readFx(data);
    const first = fx.findIndex((s) => s.rack === rackId);
    if (first < 0) return;
    const rest = fx.filter((s) => s.rack !== rackId);
    let at = first;
    if (dir < 0) {
      if (at === 0) return;
      const r = rest[--at].rack;
      if (r) while (at > 0 && rest[at - 1].rack === r) at--;
    } else {
      if (at >= rest.length) return;
      const r = rest[at++].rack;
      if (r) while (at < rest.length && rest[at].rack === r) at++;
    }
    this.placeUnit(trackId, `rack:${rackId}`, at);
  }
  // ---------- Presets (presets.ts) ----------
  /**
   * Puts a preset into a chain as one undo step, so it starts at `index` in
   * the chain as it is without `replace` (a slot key or `rack:<id>`, taken
   * out). Its plug-ins get new keys, so the bridge loads them fresh with the
   * preset's settings; their hashes must already be the project's
   * (presets.ts). A rack preset brings its own rack (after a rack it lands
   * in, as placeUnit); a plug-in preset replacing a slot in a rack keeps
   * that place and the macro mappings, and one dropped inside a rack joins
   * it. Returns the new unit: a slot key or `rack:<id>`.
   */
  placePreset(trackId, body, index, replace, ref, inline = []) {
    if (this.shut(trackId)) return null;
    const data = this.fxNode(trackId);
    if (!data || !body.slots.length) return null;
    const gone = { by: this.user, at: Date.now() };
    let fx = readFx(data);
    const stored = ref && { ...ref, base: ref.base && { ...ref.base, slots: ref.base.slots.map((x) => ({ ...x, info: null })) } };
    const same = replace && !replace.startsWith("rack:") && !body.rack && body.slots.length === 1 ? fx.find((s) => s.key === replace) : null;
    const m0 = same && data.get(`fx:${same.key}`);
    if (same && m0 instanceof LoroMap && same.plugin === body.slots[0].plugin && (body.slots[0].sh || inline[0])) {
      const p = body.slots[0];
      m0.set("bypass", p.bypass);
      if (p.sh) {
        m0.set("sh", p.sh);
        m0.delete("state");
      } else if (inline[0]) {
        m0.set("state", inline[0]);
        m0.delete("sh");
      }
      if (p.info) m0.set("info", p.info.slice(0, MAX_FX_INFO));
      for (const k of m0.keys()) if (k.startsWith("p:") && !(k.slice(2) in p.params)) m0.delete(k);
      for (const [id, v] of Object.entries(p.params)) m0.set(`p:${id}`, v);
      if (p.look.kind !== null) m0.set("kind", p.look.kind);
      if (p.look.knobs) m0.set("knobs", p.look.knobs.slice(0, 16));
      if (stored) m0.set("preset", stored);
      else m0.delete("preset");
      this.doc.commit();
      return same.key;
    }
    const keys = body.slots.map(() => newId());
    let joins = null;
    if (replace) {
      const rackId2 = replace.startsWith("rack:") ? replace.slice(5) : null;
      const old = fx.filter((s) => rackId2 ? s.rack === rackId2 : s.key === replace);
      if (!rackId2 && old[0]?.rack && !body.rack) {
        joins = old[0].rack;
        const r2 = data.get(`rack:${joins}`);
        if (r2 instanceof LoroMap) for (const k of r2.keys()) {
          const [, n2, slot, ...param] = k.split(":");
          if (k.startsWith("map:") && slot === replace) r2.set(`map:${n2}:${keys[0]}:${param.join(":")}`, r2.get(k));
        }
      }
      for (const s of old) data.get(`fx:${s.key}`).set("deleted", gone);
      const r = rackId2 ? data.get(replace) : null;
      if (r instanceof LoroMap) r.set("deleted", gone);
      fx = fx.filter((s) => !old.includes(s));
    }
    let at = Math.max(0, Math.min(fx.length, index));
    const inside = fx[at - 1]?.rack && fx[at - 1].rack === fx[at]?.rack ? fx[at].rack : null;
    if (body.rack && inside) while (at < fx.length && fx[at].rack === inside) at++;
    else if (!body.rack && !joins) joins = inside;
    const before = fx[at - 1]?.pos, after = fx[at]?.pos, n = keys.length;
    const pos = (i) => before !== void 0 && after !== void 0 ? before + (after - before) * (i + 1) / (n + 1) : before !== void 0 ? before + 1 + i : after !== void 0 ? after - n + i : i;
    const rackId = body.rack ? newId() : joins;
    body.slots.forEach((p, i) => {
      const m = data.setContainer(`fx:${keys[i]}`, new LoroMap());
      for (const [k, v] of Object.entries({ plugin: p.plugin, name: p.name, vendor: p.vendor, format: p.format, bypass: p.bypass, pos: pos(i), by: this.user }))
        m.set(k, v);
      if (p.sh) m.set("sh", p.sh);
      else if (inline[i]) m.set("state", inline[i]);
      if (p.info) m.set("info", p.info.slice(0, MAX_FX_INFO));
      for (const [id, v] of Object.entries(p.params)) m.set(`p:${id}`, v);
      if (p.look.kind !== null) m.set("kind", p.look.kind);
      if (p.look.knobs) m.set("knobs", p.look.knobs.slice(0, 16));
      if (rackId) m.set("rack", rackId);
      if (!body.rack && stored) m.set("preset", stored);
    });
    if (body.rack) {
      const r = data.setContainer(`rack:${rackId}`, new LoroMap());
      r.set("name", body.rack.name.slice(0, 64) || "Rack");
      r.set("by", this.user);
      if (body.rack.bypass) r.set("bypass", true);
      if (!body.rack.showMacros) r.set("macros", false);
      body.rack.macros.slice(0, MACROS).forEach((m, n2) => {
        if (m.v) r.set(`mv:${n2}`, m.v);
        if (m.name) r.set(`mn:${n2}`, m.name.slice(0, 64));
        for (const x of m.maps) if (keys[x.slot]) r.set(`map:${n2}:${keys[x.slot]}:${x.param}`, [x.min, x.max]);
      });
      if (stored) r.set("preset", stored);
    }
    this.doc.commit();
    return body.rack ? `rack:${rackId}` : keys[0];
  }
  /** Which preset a rack (`rack:<id>`) or slot is now (after Save or Save As), or none. */
  setPresetRef(trackId, unit, ref) {
    const m = unit.startsWith("rack:") ? this.rackMap(trackId, unit.slice(5)) : this.fxSlot(trackId, unit);
    if (!m) return;
    if (ref) m.set("preset", { ...ref, base: ref.base && { ...ref.base, slots: ref.base.slots.map((x) => ({ ...x, info: null })) } });
    else m.delete("preset");
    this.doc.commit();
  }
  /**
   * Preset surfing's Keep (Leo 2026-11-30): which sound the slot has now (`ref`: one of the person's presets, or a
   * plug-in's own or library sound with `factory`) and Before surfing (`was`; undefined leaves it). No commit: the
   * settings written next commit with it, as one step.
   */
  setSurfed(trackId, key, ref, was) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    if (ref) m.set("preset", { ...ref, base: ref.base && { ...ref.base, slots: ref.base.slots.map((x) => ({ ...x, info: null })) } });
    else m.delete("preset");
    if (was === null) m.delete("was");
    else if (was) m.set("was", was);
  }
  /** The sounds offered for a slot or a kit's pads (./offers.ts); null takes them all off. */
  setSlotOffers(trackId, key, list, commit = true) {
    if (this.shut(trackId)) return false;
    const m = this.fxSlot(trackId, key);
    if (!m) return false;
    if (list?.length) m.set("offers", list);
    else {
      m.delete("offers");
      m.delete("padOn");
    }
    if (commit) this.doc.commit();
    return true;
  }
  /** Which offered sound a kit's pad plays (its `on`), written with the kit's new state (no commit). */
  setPadOn(trackId, key, pad, id) {
    const m = this.fxSlot(trackId, key);
    if (!m) return;
    const on = { ...peer.or(peer.padOn, m.get("padOn"), {}) };
    if (id) on[String(pad)] = id;
    else delete on[String(pad)];
    m.set("padOn", on);
  }
  /** The audio offered for a clip, the original first (./offers.ts); null takes them off. */
  setClipOffers(clipId, list, commit = true) {
    if (!this.free([clipId]).length) return false;
    const m = this.clip(clipId);
    if (!m) return false;
    if (list?.length) m.set("offers", list);
    else {
      m.delete("offers");
      m.delete("offerOn");
    }
    if (commit) this.doc.commit();
    return true;
  }
  /**
   * A clip plays one of its offered sounds (./offers.ts useOffer works out the fields): its file, where in it, tempo,
   * channel, markers and gain; its place, length on the timeline, fades and name stay. No commit.
   */
  setOfferAudio(clipId, f) {
    if (!this.free([clipId]).length) return;
    const m = this.clip(clipId), c = this.clipById(clipId);
    if (!m || !c || this.shut(c.span.t)) return;
    this.keepTakes([clipId]);
    m.set("blob", f.blob);
    if (f.ch === null) m.delete("ch");
    else m.set("ch", f.ch);
    if (f.wb !== null) m.set("wb", f.wb);
    const keep = new Map(f.wm.map((w) => [`wm:${w.f}`, w.b]));
    for (const k of m.keys()) if (k.startsWith("wm:") && !keep.has(k)) m.delete(k);
    for (const [k, b] of keep) m.set(k, b);
    m.set("gainDb", f.gainDb);
    m.set("span", this.stored(clipId, { ...c.span, o: Math.max(0, Math.round(f.o)), n: Math.max(1, Math.round(f.n)) }));
    m.set("offerOn", f.id);
  }
  /** One parameter, as it changes. `commit` false while a drag goes on. */
  setFxParam(trackId, key, paramId, v, commit = true) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m || !paramId) return;
    const k = `p:${paramId}`;
    if (Math.abs((m.get(k) ?? -1) - v) < 1e-6) return;
    m.set(k, v);
    if (m.get("by") !== this.user) m.set("by", this.user);
    if (commit) this.doc.commit();
  }
  /**
   * The plug-in's settings blob and its parameters' names and shown values.
   * A blob over MAX_FX_STATE isn't saved (the last one that fit stays);
   * parameter values still are. Returns false then, so the page can say so.
   */
  /** Parameters of a slot that a lane in Read plays (targets fx:<slot>:<param>, automation.ts parseFxTarget). */
  lanedParams(trackId, key) {
    const out = /* @__PURE__ */ new Set(), pre = `fx:${key}:`;
    for (const l of this.autoLanes().values())
      if (l.node === trackId && l.read && l.pts.length && l.target.startsWith(pre))
        out.add(l.target.slice(pre.length).replace(/%2F/g, "/").replace(/%25/g, "%"));
    return out;
  }
  setFxState(trackId, key, plugin, state, params, message, kept, lanedThen) {
    if (this.shut(trackId)) return true;
    const m = this.fxSlot(trackId, key);
    if (!m || m.get("plugin") !== plugin) return true;
    const kit = m.get("kit") === true;
    const fits = kit || state.length <= MAX_FX_STATE;
    const blob = kit ? m.get("state") ?? null : fits ? state : m.get("state") ?? null;
    const info = fxInfo(params);
    const synced = syncParams(m, params, /* @__PURE__ */ new Set([...this.lanedParams(trackId, key), ...lanedThen ?? []]), kept);
    if (!synced && m.get("state") === blob && JSON.stringify(m.get("info") ?? null) === JSON.stringify(info)) return fits;
    const was = m.get("state");
    m.set("state", blob);
    if (fits && m.get("sh") != null) m.set("sh", null);
    m.set("info", info);
    m.set("by", this.user);
    if (message && was !== blob) this.doc.setNextCommitMessage?.(message);
    this.doc.commit();
    return fits;
  }
  /**
   * The same, for settings already stored in the bucket under `hash`: only
   * the hash goes into the project, and an older inline blob is dropped.
   */
  setFxStateHash(trackId, key, plugin, hash, params, message, kept, lanedThen) {
    if (this.shut(trackId)) return;
    const m = this.fxSlot(trackId, key);
    if (!m || m.get("plugin") !== plugin) return;
    const info = fxInfo(params);
    const synced = syncParams(m, params, /* @__PURE__ */ new Set([...this.lanedParams(trackId, key), ...lanedThen ?? []]), kept);
    if (m.get("kit") === true) {
      if (synced || JSON.stringify(m.get("info") ?? null) !== JSON.stringify(info)) {
        m.set("info", info);
        this.doc.commit();
      }
      return;
    }
    if (!synced && m.get("sh") === hash && JSON.stringify(m.get("info") ?? null) === JSON.stringify(info)) return;
    const changed = m.get("sh") !== hash;
    if (changed) m.set("sh", hash);
    if (m.get("state") != null) m.set("state", null);
    m.set("info", info);
    m.set("by", this.user);
    if (message && changed) this.doc.setNextCommitMessage?.(message);
    this.doc.commit();
  }
  /** Moves a track before another one, or after the last one when `before` is null. */
  /**
   * Moves a track before another one (into that one's group), or to the end
   * at the top when `before` is null. A group can't go into itself.
   */
  moveTrack(id, before) {
    const node = this.trackNode(id);
    const lastId = this.tracks().filter((t) => !t.parent).at(-1)?.id;
    const target = before ? this.trackNode(before) : lastId && lastId !== id ? this.trackNode(lastId) : void 0;
    if (!node || !target || before === id || this.inside(before ?? "", id)) return;
    if (node.data.get("vca") === true && target.parent()) return;
    if (before) node.moveBefore(target);
    else node.moveAfter(target);
    this.doc.commit();
  }
  /** Moves a track into a group, as its last member (`group` null: out to the top, after its group). */
  moveIntoGroup(id, group) {
    const node = this.trackNode(id);
    if (!node || id === group || group && this.inside(group, id) || group && node.data.get("vca") === true) return;
    if (group) {
      const g = this.trackNode(group);
      if (!g || this.levelOf(g) + 1 + this.heightBelow(node) > Model.MAX_DEPTH) return;
      node.move(g, g.children()?.length ?? 0);
    } else {
      const p = node.parent();
      if (!p) return;
      node.moveAfter(p);
    }
    this.doc.commit();
  }
  /** Whether track `id` is `group` or inside it, at any depth. */
  inside(id, group) {
    for (let x = id, k = 0; x && k < 16; x = this.track(x)?.parent, k++) if (x === group) return true;
    return false;
  }
  /** The group's members, at any depth, in track order. */
  members(group) {
    return this.tracks().filter((t) => t.id !== group && this.inside(t.id, group)).map((t) => t.id);
  }
  /**
   * Cmd+G on tracks: a group track where the first of them was, with them in
   * it in track order, in the first one's color. Returns its id. One undo step.
   */
  groupTracks(ids, name = "Group", o = {}) {
    const order = this.tracks().filter((t) => t.kind === "audio" && !t.vca && ids.includes(t.id));
    const picked = order.filter((t) => !order.some((o2) => o2.id !== t.id && this.inside(t.id, o2.id)));
    if (!picked.length) return null;
    const first = this.trackNode(picked[0].id);
    const parent = first.parent();
    const at = this.levelOf(first);
    if (picked.some((t) => at + 1 + this.heightBelow(this.trackNode(t.id)) > Model.MAX_DEPTH)) return null;
    const g = parent ? parent.createNode(first.index() ?? 0) : this.tree.createNode(void 0, first.index() ?? 0);
    g.data.set("id", g.id);
    for (const [k, v] of Object.entries({ kind: "audio", group: true, name, color: picked[0].color, volumeDb: 0, pan: 0, mute: false, ...o.closed ? { closed: true } : {} }))
      g.data.set(k, v);
    picked.forEach((t, i) => {
      const n = this.trackNode(t.id);
      n.move(g, i);
      if (n.data.get("out") === g.id) n.data.set("out", null);
    });
    this.doc.commit();
    return g.id;
  }
  /**
   * A VCA following the picked tracks (groups count, other VCAs don't),
   * after the last one at the top level. Returns its id. One undo step.
   */
  addVca(ids, name = "VCA") {
    const picked = this.tracks().filter((t) => ids.includes(t.id) && !t.vca && t.kind === "audio");
    if (!picked.length) return null;
    let top = this.trackNode(picked.at(-1).id);
    for (let p = top.parent(), k = 0; p && k < 16; p = top.parent(), k++) top = p;
    const v = this.tree.createNode(void 0, (top.index() ?? 0) + 1);
    v.data.set("id", v.id);
    for (const [k, x] of Object.entries({ kind: "audio", vca: true, name, color: picked[0].color, volumeDb: 0, pan: 0, mute: false }))
      v.data.set(k, x);
    for (const t of picked) this.trackNode(t.id).data.set("vcaOf", v.id);
    this.doc.commit();
    return v.id;
  }
  /** Track `id` follows VCA `vca` (null: none). */
  setVca(id, vca) {
    const n = this.trackNode(id);
    if (!n || vca && !this.track(vca)?.vca || n.data.get("vca") === true) return;
    n.data.set("vcaOf", vca);
    this.doc.commit();
  }
  /** The tracks that follow VCA `id`. */
  vcaMembers(id) {
    return this.tracks().filter((t) => t.vcaOf === id).map((t) => t.id);
  }
  // ----- Mix groups (Pro Tools): shared, in the doc's "mixGroups" map -----
  mixGroups() {
    const m = this.doc.getMap("mixGroups"), out = [];
    for (const [id, v] of m.entries()) {
      const g = v;
      if (!g || typeof g !== "object" || g.deleted) continue;
      out.push({ id, name: peer.or(peer.str, g.name, "Mix"), color: peer.or(peer.int, g.color, 0), on: g.on !== false });
    }
    return out.sort((a, b) => a.id < b.id ? -1 : 1);
  }
  mixGroup(id) {
    return id ? this.mixGroups().find((g) => g.id === id) : void 0;
  }
  /** A new mix group with these tracks in it (out of any other). Returns its id. One undo step. */
  addMixGroup(ids, name) {
    const picked = this.tracks().filter((t) => ids.includes(t.id));
    if (!picked.length) return null;
    const id = newId();
    this.doc.getMap("mixGroups").set(id, { name, color: picked[0].color, on: true });
    for (const t of picked) this.trackNode(t.id).data.set("mix", id);
    this.doc.commit();
    return id;
  }
  setMixGroup(id, fields) {
    const m = this.doc.getMap("mixGroups"), g = this.mixGroup(id);
    if (!g) return;
    m.set(id, { name: g.name, color: g.color, on: g.on, ...fields });
    this.doc.commit();
  }
  /** Track `id` into mix group `group` (null: out of its group). */
  setMix(id, group) {
    const n = this.trackNode(id);
    if (!n || group && !this.mixGroup(group)) return;
    n.data.set("mix", group);
    this.doc.commit();
  }
  /** Deletes a mix group; its tracks stay, in no group. One undo step. */
  deleteMixGroup(id) {
    const g = this.mixGroup(id);
    if (!g) return;
    this.doc.getMap("mixGroups").set(id, { name: g.name, color: g.color, on: g.on, deleted: true });
    for (const t of this.tracks()) if (t.mix === id) this.trackNode(t.id).data.set("mix", null);
    this.doc.commit();
  }
  /** The tracks in mix group `id`, in track order. */
  mixMembers(id) {
    return this.tracks().filter((t) => t.mix === id).map((t) => t.id);
  }
  /** Ungroup: the members go where the group was, in order, and the group track is deleted. One undo step. */
  ungroup(id) {
    const g = this.trackNode(id);
    if (!g || g.data.get("group") !== true) return;
    let after = g;
    for (const n of [...g.children() ?? []]) {
      n.moveAfter(after);
      if (n.data.get("out") === id) n.data.set("out", null);
      after = n;
    }
    g.data.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  /**
   * Pro Tools' Duplicate Track: a copy right below, named "<name>.dup1", with
   * its clips (take lanes and Session clips too), plug-ins with their settings,
   * racks and macros, sends, Audio From and To, automation, volume, pan, mute
   * and color. One undo step. Null for a track that isn't an audio track.
   */
  duplicateTrack(id) {
    const src = this.trackNode(id), t = this.tracks().find((x) => x.id === id);
    if (!src || !t || t.group || t.vca) return null;
    const node = this.newNode();
    node.moveAfter(src);
    const nid = nodeKey(node), d = node.data, from = src.data;
    const ids = /* @__PURE__ */ new Map();
    const fresh = (old) => ids.get(old) ?? (ids.set(old, newId()), ids.get(old));
    const base = t.name.replace(/\.dup\d+$/, ""), names = new Set(this.tracks().map((x) => x.name));
    let n = 1;
    while (names.has(`${base}.dup${n}`)) n++;
    d.set("name", `${base}.dup${n}`);
    const copyMap = (to, m, key, value = (_k, v) => v) => {
      for (const k of m.keys()) {
        const v = m.get(k), nk = key(k);
        if (nk !== null && !(v instanceof LoroMap)) to.set(nk, value(k, v));
      }
    };
    for (const k of from.keys()) {
      const v = from.get(k);
      if (k === "id" || k === "name" || k === "deleted") continue;
      if (k.startsWith("fx:")) {
        if (!(v instanceof LoroMap) || v.get("deleted")) continue;
        copyMap(
          d.setContainer(`fx:${fresh(k.slice(3))}`, new LoroMap()),
          v,
          (x) => x,
          (x, val) => x === "rack" && typeof val === "string" ? fresh(val) : val
        );
      } else if (k.startsWith("rack:")) {
        if (!(v instanceof LoroMap)) continue;
        copyMap(d.setContainer(`rack:${fresh(k.slice(5))}`, new LoroMap()), v, (x) => {
          if (!x.startsWith("map:")) return x;
          const a = x.indexOf(":", 4), b = x.indexOf(":", a + 1);
          return a > 4 && b > a ? `${x.slice(0, a + 1)}${fresh(x.slice(a + 1, b))}${x.slice(b)}` : null;
        });
      } else if (k.startsWith("lane:")) d.set(`lane:${fresh(k.slice(5))}`, v);
      else if (k.startsWith("comp:")) d.set(k, typeof v === "string" && v ? fresh(v) : v);
      else if (k.startsWith("cmp:")) {
        const c = v;
        if (c && typeof c.lane === "string") d.set(`cmp:${newId()}`, { ...c, lane: c.lane ? fresh(c.lane) : "" });
      } else if (!(v instanceof LoroMap)) d.set(k, v);
    }
    let ct = this.nextCt();
    const ctOf = (cid) => peer.or(peer.num, this.clip(cid)?.get("ct"), 0);
    for (const cid of [...this.clipMap.keys()].sort((a, b) => ctOf(a) - ctOf(b))) {
      const c = this.clip(cid);
      const span = this.spanOf(cid);
      if (!c || c.get("deleted") || span?.t !== id) continue;
      const m = this.clipMap.setContainer(newId(), new LoroMap());
      copyMap(m, c, (x) => x, (x, val) => x === "span" ? { ...span, t: nid } : x === "lane" && typeof val === "string" ? fresh(val) : x === "ct" ? ct++ : val);
    }
    const pts = this.doc.getMap("autoPts");
    for (const l of this.autoLanes().values()) {
      if (l.node !== id) continue;
      for (const p of l.pts) pts.set(newId(), [autoRef(nid, l.target), p.tick, p.v, p.sub]);
    }
    this.doc.commit();
    return nid;
  }
  /**
   * What copyTracksFrom needs here before it writes: the audio files its
   * clips play (also each processed clip's original and steps) and the
   * plug-in settings it points at by hash, on the tracks and the returns
   * they send to. Read on the source model.
   */
  trackCopyNeeds(ids) {
    const blobs = /* @__PURE__ */ new Set(), states = /* @__PURE__ */ new Set(), want = new Set(ids);
    for (const t of this.tracks()) {
      if (!want.has(t.id)) continue;
      for (const r of Object.keys(t.sends)) want.add(r);
      if (t.out) want.add(t.out);
    }
    for (const t of [...this.tracks(), ...this.returns()]) {
      if (!want.has(t.id)) continue;
      for (const s of t.fx) {
        if (s.stateHash) states.add(s.stateHash);
        if (s.was?.sh) states.add(s.was.sh);
        for (const x of s.offers ?? []) {
          if (x.sh) states.add(x.sh);
          if (x.b) blobs.add(x.b);
        }
        if (s.kit && s.state) for (const m of new TextDecoder().decode(Uint8Array.from(atob(s.state), (c) => c.charCodeAt(0))).matchAll(/togeda-audio:([0-9a-f]{64})/g)) blobs.add(m[1]);
      }
    }
    for (const id of this.clipMap.keys()) {
      const c = this.clip(id), span = c?.get("span");
      if (!c || c.get("deleted") || typeof span?.t !== "string" || !want.has(span.t)) continue;
      const b = c.get("blob"), pv = readProc(c.get("pv"));
      if (typeof b === "string") blobs.add(b);
      for (const x of peer.or(peer.soundOffers, c.get("offers"), [])) if (x.b) blobs.add(x.b);
      if (pv) {
        blobs.add(pv.ob);
        for (const s of pv.steps) {
          blobs.add(s.b);
          if (s.sh) states.add(s.sh);
        }
      }
    }
    return { blobs: [...blobs], states: [...states] };
  }
  /**
   * Copies tracks from another song into this one (Bring Back Tracks from a
   * version, Import Tracks from another project, Save as New Project): each
   * as a new track with its clips (take lanes and Session clips too, or only
   * the pieces inside `range`), plug-ins with their settings, racks, sends,
   * automation, volume, pan, mute and color, as duplicateTrack copies them.
   *
   * Where it plays: Audio To a copied track follows the copy; a return keeps
   * its id when this song has it (a version of this project), else goes to
   * the return with the same name here, else a new return copied from the
   * source while there is room for one (MAX_RETURNS); a group comes too with
   * `groups`. Anything else plays to Main. Bars tracks keep their bar and
   * Time tracks their time when the two tempo maps differ.
   *
   * Commits in pieces below the relay's message cap; the caller makes it one
   * undo step, after the audio and plug-in settings are readable here
   * (trackCopyNeeds). Returns the new tracks, how many sends had no room,
   * and which new track and clip each source one became (for comments).
   */
  copyTracksFrom(src, o) {
    let pending = 0;
    const grow = (n) => {
      pending += n;
      if (pending > IMPORT_COMMIT_BYTES) {
        this.doc.commit();
        pending = 0;
      }
    };
    const sm = src.tempoMap(), dm = this.tempoMap(), sameMap = src.mapHash(sm) === this.mapHash(dm);
    const range = o.range ?? null, shift = o.shift ?? 0;
    const srcTracks = src.tracks(), byId = new Map(srcTracks.map((t) => [t.id, t]));
    const at = (tick, tb) => Math.max(0, Math.round((sameMap || tb === "bars" ? tick : dm.tickAt(sm.frameAt(tick))) + shift));
    const fresh = /* @__PURE__ */ new Map();
    const freshId = (old) => fresh.get(old) ?? (fresh.set(old, newId()), fresh.get(old));
    const names = new Set(this.tracks().map((t) => t.name));
    const nameOf = (name) => {
      let n = names.has(name) && o.suffix ? `${name}${o.suffix}`.slice(0, 64) : name;
      for (let i = 2; names.has(n); i++) n = `${name.slice(0, 58)} ${i}`;
      names.add(n);
      return n;
    };
    const copyData = (to, from, tb = "bars") => {
      const plain = (m, into, key, value = (_k, v) => v) => {
        for (const k of m.keys()) {
          const v = m.get(k), nk = key(k);
          if (nk !== null && !(v instanceof LoroMap)) into.set(nk, value(k, v));
        }
      };
      for (const k of from.keys()) {
        const v = from.get(k);
        if (k === "id" || k === "name" || k === "deleted" || k === "protect" || k === "out" || k === "in" || k === "mix" || k === "vcaOf" || k.startsWith("send:")) continue;
        if (k.startsWith("fx:")) {
          if (!(v instanceof LoroMap) || v.get("deleted")) continue;
          plain(
            v,
            to.setContainer(`fx:${freshId(k.slice(3))}`, new LoroMap()),
            (x) => x,
            (x, val) => x === "rack" && typeof val === "string" ? freshId(val) : val
          );
          grow(400);
        } else if (k.startsWith("rack:")) {
          if (!(v instanceof LoroMap)) continue;
          plain(v, to.setContainer(`rack:${freshId(k.slice(5))}`, new LoroMap()), (x) => {
            if (!x.startsWith("map:")) return x;
            const a = x.indexOf(":", 4), b = x.indexOf(":", a + 1);
            return a > 4 && b > a ? `${x.slice(0, a + 1)}${freshId(x.slice(a + 1, b))}${x.slice(b)}` : null;
          });
          grow(200);
        } else if (k.startsWith("lane:")) to.set(`lane:${freshId(k.slice(5))}`, v);
        else if (k.startsWith("comp:")) to.set(k, typeof v === "string" && v ? freshId(v) : v);
        else if (k.startsWith("cmp:")) {
          const c = v;
          if (c && typeof c.lane === "string" && typeof c.s === "number" && typeof c.e === "number" && !range)
            to.set(`cmp:${newId()}`, { ...c, s: at(c.s, tb), e: at(c.e, tb), lane: c.lane ? freshId(c.lane) : "" });
        } else if (!(v instanceof LoroMap)) to.set(k, v);
      }
    };
    const pointsMap = this.doc.getMap("autoPts"), srcLanes = src.autoLanes();
    const copyPoints = (from, to, tb) => {
      for (const l of srcLanes.values()) {
        if (l.node !== from || !l.pts.length) continue;
        let pts = l.pts.map((p) => ({ tick: p.tick, v: p.v, sub: p.sub }));
        if (range) {
          const inside = pts.filter((p) => p.tick > range[0] && p.tick < range[1]);
          pts = [
            { tick: range[0], v: autoValueAt(l.pts, l.target, range[0]), sub: 0 },
            ...inside,
            { tick: range[1], v: autoValueAt(l.pts, l.target, range[1]), sub: 0 }
          ];
        }
        for (const p of pts) {
          pointsMap.set(newId(), [autoRef(to, l.target), at(p.tick, tb), p.v, p.sub]);
          grow(60);
        }
      }
    };
    const srcReturns = src.returns(), hereReturns = this.returns();
    const returnFor = /* @__PURE__ */ new Map();
    let room = MAX_RETURNS - hereReturns.length;
    const placeReturn = (rid) => {
      if (returnFor.has(rid)) return returnFor.get(rid);
      const r = srcReturns.find((x) => x.id === rid);
      let to = null;
      if (r) {
        to = hereReturns.find((x) => x.id === rid)?.id ?? hereReturns.find((x) => x.name === r.name)?.id ?? null;
        const from = src.node(rid);
        if (!to && room > 0 && from) {
          room--;
          const node = this.newNode(), d = node.data;
          copyData(d, from.data);
          d.set("name", r.name);
          to = nodeKey(node);
          copyPoints(rid, to, "bars");
          grow(200);
        }
      }
      returnFor.set(rid, to);
      return to;
    };
    const wanted = o.ids.filter((id) => holdsClips(byId.get(id)));
    const groupIds = [];
    if (o.groups) {
      for (const id of wanted) {
        const chain = [];
        for (let p = byId.get(id)?.parent ?? null; p; p = byId.get(p)?.parent ?? null) chain.unshift(p);
        for (const g of chain) if (!groupIds.includes(g)) groupIds.push(g);
      }
    }
    const copied = /* @__PURE__ */ new Map();
    const made = [];
    let prev = o.after ? this.trackNode(o.after) : void 0;
    for (const sid of [...groupIds, ...wanted]) {
      const t = byId.get(sid), from = src.node(sid);
      if (!t || !from) continue;
      const node = this.newNode(), d = node.data;
      copyData(d, from.data, t.timebase);
      d.set("name", nameOf(t.name));
      const parent = t.parent ? copied.get(t.parent) : void 0;
      const pnode = parent ? this.trackNode(parent) : void 0;
      if (pnode) node.move(pnode, pnode.children()?.length ?? 0);
      else {
        if (prev) node.moveAfter(prev);
        prev = node;
      }
      copied.set(sid, nodeKey(node));
      made.push({ from: t, node });
      grow(300);
    }
    let lostSends = 0;
    for (const { from: t, node } of made) {
      const d = node.data;
      for (const [rid, send] of Object.entries(t.sends)) {
        const to = placeReturn(rid);
        if (to) d.set(`send:${to}`, send);
        else lostSends++;
      }
      const route = (id) => {
        if (!id) return null;
        if (id === MAIN_OUT) return MAIN_OUT;
        if (copied.has(id)) return copied.get(id);
        if (srcReturns.some((r) => r.id === id)) return placeReturn(id);
        return null;
      };
      const out = route(t.out), input = t.input && copied.has(t.input) ? copied.get(t.input) : t.input === "mic" || t.input?.startsWith("hw:") ? t.input : null;
      if (out) d.set("out", out);
      if (input) d.set("in", input);
      if (t.mix && this.mixGroup(t.mix)) d.set("mix", t.mix);
      if (t.vcaOf && this.tracks().some((x) => x.id === t.vcaOf && x.vca)) d.set("vcaOf", t.vcaOf);
    }
    let ct = this.nextCt();
    const ctOf = (cid) => peer.or(peer.num, src.clip(cid)?.get("ct"), 0);
    const cut = range ? new Map(src.rangePieces(wanted, range[0], range[1]).map((c) => [c.id, c])) : null;
    const clipsMade = /* @__PURE__ */ new Map();
    for (const cid of [...src.clipMap.keys()].sort((a, b) => ctOf(a) - ctOf(b))) {
      const c = src.clip(cid);
      const span = src.spanOf(cid);
      const nt = span && copied.get(span.t);
      if (!c || c.get("deleted") || !span || !nt) continue;
      const piece = cut ? cut.get(cid) : null;
      if (cut && !piece) continue;
      const tb = byId.get(span.t)?.timebase ?? "bars", nid = newId();
      clipsMade.set(cid, nid);
      const m = this.clipMap.setContainer(nid, new LoroMap());
      for (const k of c.keys()) {
        const v = c.get(k);
        if (v instanceof LoroMap || k === "tf" || k === "lg") continue;
        m.set(k, k === "span" ? { ...piece?.span ?? span, t: nt, s: at((piece?.span ?? span).s, tb) } : k === "lane" && typeof v === "string" ? freshId(v) : k === "ct" ? ct++ : v);
      }
      if (piece) {
        m.set("fades", piece.fades);
        m.set("xf", piece.xf);
      }
      grow(400);
    }
    for (const { from: t, node } of made) copyPoints(t.id, nodeKey(node), t.timebase);
    const blobs = /* @__PURE__ */ new Set();
    for (const c of src.clips()) if (c.blob && copied.has(c.span.t)) blobs.add(c.blob);
    for (const f of src.files()) if (!f.deleted && blobs.has(f.hash)) {
      this.addFile(f.hash, f.name, f.frames, null, false);
      grow(120);
    }
    this.doc.commit();
    return { tracks: made.filter((x) => holdsClips(x.from)).map((x) => nodeKey(x.node)), lostSends, trackMap: copied, clipMap: clipsMade };
  }
  /**
   * A project made with Save as New Project takes the song's time from the
   * one it came from before its tracks come in: tempo, signature and their
   * changes, sample rate, start timecode, and the markers (those in `range`
   * with one). Its empty starter tracks make way. Doesn't commit.
   */
  startFrom(src, range) {
    for (const k of ["bpm", "sig", "rate", "startTc"]) {
      const v = src.meta.get(k);
      if (v !== void 0) this.meta.set(k, v);
    }
    for (const name of ["tempo", "sigs"]) {
      const to = this.doc.getMap(name), from = src.doc.getMap(name);
      for (const k of [...to.keys()]) to.delete(k);
      for (const k of from.keys()) {
        const v = from.get(k);
        if (!(v instanceof LoroMap)) to.set(k, v);
      }
    }
    for (const m of src.markers()) if (!range || m.tick >= range[0] && m.tick < range[1]) this.putMarker(newId(), m.tick, m.name);
    const used = new Set(this.clips().map((c) => c.span.t));
    for (const t of this.tracks()) if (!used.has(t.id) && !t.group && !t.vca) this.trackNode(t.id)?.data.set("deleted", { by: this.user, at: Date.now() });
  }
  deleteTrack(id) {
    if (this.shut(id)) return;
    const node = this.trackNode(id);
    if (!node) return;
    node.data.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
  }
  addLane(trackId, lane, commit = true) {
    if (this.shut(trackId)) return "";
    const node = this.trackNode(trackId);
    const id = newId();
    if (!node) return id;
    const n = Math.max(0, ...this.tracks().find((t) => t.id === trackId).lanes.map((l) => l.n + 1));
    node.data.set(`lane:${id}`, { ...lane, n });
    if (commit) this.doc.commit();
    return id;
  }
  /**
   * Pro Tools' Copy Selection to Target Playlist: lane `laneId` plays from
   * `s` to `e` on the main track, over what played there. Copies it now
   * covers whole are dropped, so the track's data doesn't grow with each try.
   */
  copyToMain(trackId, s, e, laneId, commit = true) {
    if (this.shut(trackId)) return;
    const node = this.trackNode(trackId), t = this.track(trackId);
    if (!node || !t || !(e > s)) return;
    for (const c of t.comps) if (c.s >= s && c.e <= e) node.data.delete(`cmp:${c.id}`);
    node.data.set(`cmp:${newId()}`, { s: Math.max(0, Math.round(s)), e: Math.round(e), lane: laneId, at: Date.now() });
    if (laneId) {
      const work = this.workingClips();
      this.indexWork(work, /* @__PURE__ */ new Set());
      this.clearSpan(trackId, null, s, e, /* @__PURE__ */ new Set(), work);
    }
    if (commit) this.doc.commit();
  }
  /**
   * Before a take changes (moved, trimmed, faded, deleted, or another take put
   * there): where the comp plays `lane` between s and e, that audio becomes
   * the track's own clips, and no take plays there any more, so the comp
   * sounds the same (Pro Tools' main playlist holds copies). No commit.
   */
  keepComp(track, lane, s, e) {
    const t = this.track(track), node = this.trackNode(track);
    if (!t || !node || !(e > s)) return [];
    const used = this.compPlan(t).filter((p) => p.lane === lane && p.e > s && p.s < e).map((p) => ({ s: Math.max(p.s, s), e: Math.min(p.e, e) }));
    for (const u of this.copyUsed(track, lane, used)) node.data.set(`cmp:${newId()}`, { s: Math.round(u.s), e: Math.round(u.e), lane: "", at: Date.now() });
    return used;
  }
  /** The track's own copies of a lane's audio in these ranges (fades off: the comp had none there). */
  copyUsed(track, lane, used) {
    const kept = [];
    for (const u of used) {
      for (const c of this.lane(track, lane).touching(u.s, u.e)) {
        const c0 = c.span.s, a = Math.max(c0, u.s), b = Math.min(c0 + this.lengthTicks(c), u.e);
        if (!(b > a)) continue;
        const from = this.ticksToSrc(c, a - c0), to = this.ticksToSrc(c, b - c0);
        const id = this.addClip({ track, tick: a, blob: c.blob, frames: to - from, name: c.name, offset: c.span.o + from, lane: null, ch: c.ch }, false);
        this.copySound(id, { ...c, fades: null });
        kept.push({ s: a, e: b });
      }
    }
    return kept;
  }
  /** Before these clips change: the takes among them keep the comp as it sounds (keepComp). No commit. */
  keepTakes(ids) {
    for (const id of ids) {
      const c = this.clipById(id);
      if (c?.lane) this.keepComp(c.span.t, c.lane, c.span.s, this.clipEnd(c));
    }
  }
  /** No take plays between s and e: what the track has there of its own plays alone (a take dropped onto it). No commit. */
  silenceTakes(track, s, e) {
    const node = this.trackNode(track), t = this.track(track);
    if (node && t?.lanes.length && e > s) node.data.set(`cmp:${newId()}`, { s: Math.round(s), e: Math.round(e), lane: "", at: Date.now() });
  }
  addClip(c, commit = true) {
    const id = newId();
    if (this.shut(c.track)) return id;
    const m = this.clipMap.setContainer(id, new LoroMap());
    m.set("kind", "audio");
    m.set("span", { t: c.track, s: Math.round(c.tick), o: c.offset ?? 0, n: c.frames });
    m.set("name", c.name);
    m.set("blob", c.blob);
    if (c.ch != null) m.set("ch", c.ch);
    if (c.lane) m.set("lane", c.lane);
    m.set("gainDb", 0);
    m.set("ct", this.nextCt());
    m.set("deleted", null);
    if (commit) this.doc.commit();
    return id;
  }
  // ---------- MIDI (piano roll stage 1, Leo 2026-11-28) ----------
  /** A new MIDI track: an audio track marked `midi`, at the end or after `after`. */
  addMidiTrack(name, color, after) {
    const id = this.addTrack(name, color, after);
    this.trackNode(id)?.data.set("midi", true);
    this.doc.commit();
    return id;
  }
  /** A track's role (pick 60), or none. */
  setTrackRole(id, role) {
    const d = this.trackNode(id)?.data;
    if (!d) return;
    if (role) d.set("role", role);
    else if (d.get("role") !== void 0) d.delete("role");
    this.doc.commit();
  }
  /** Source frames per tick of a MIDI clip (its steady MIDI_BPM source). */
  midiFramesPerTick() {
    return 60 / MIDI_BPM / PPQ * this.rate();
  }
  /** An empty MIDI clip on a MIDI track from tick to tick + ticks (or one with notes, for agents and paste). */
  addMidiClip(c, commit = true) {
    const t = this.track(c.track);
    if (!t?.midi || !holdsClips(t) || this.shut(c.track) || !(c.ticks > 0)) return null;
    const id = this.addClip({ track: c.track, tick: c.tick, blob: null, frames: Math.round(c.ticks * this.midiFramesPerTick()), name: c.name ?? "MIDI", lane: c.lane }, false);
    const m = this.clip(id);
    if (!m) return null;
    m.set("midi", true);
    m.set("warp", warpValue(MIDI_WARP));
    m.set("wb", MIDI_BPM);
    for (const n of (c.notes ?? []).slice(0, NOTES_PER_CLIP_MAX)) {
      const note = readNote(newId(), [n.p, n.t, n.d, n.v]);
      if (note) m.set(`n:${note.id}`, [note.p, note.t, note.d, note.v]);
    }
    if (commit) this.doc.commit();
    return id;
  }
  /**
   * Note edits on one MIDI clip, written together (one commit; the caller's
   * undo.step makes them one step): `put` adds a note (no id) or changes one,
   * `remove` takes notes out. Ticks are the clip's source ticks. Returns the
   * ids put, in order, or null when the clip can't change.
   */
  editNotes(clipId, edit, commit = true, by = "person", mirror = true) {
    if (mirror && this.clipById(clipId)?.alias) {
      if (by === "agent" && this.clipById(clipId)?.nl) {
        this.lockedOut = this.clipById(clipId).notes.length || 1;
        return null;
      }
      clipId = this.aliasLead(clipId);
    }
    const c = this.clipById(clipId), m = this.clip(clipId);
    this.lockedOut = 0;
    if (!c?.notes || !m || !this.free([clipId]).length || !this.track(c.span.t)?.midi) return null;
    if (by === "agent" && c.nl) {
      this.lockedOut = c.notes.length || 1;
      return null;
    }
    const peers = mirror && c.alias ? this.aliasesOf(clipId).filter((x) => !this.shut(this.clipById(x).span.t)) : [];
    const had = new Map(c.notes.map((n) => [n.id, n]));
    const held = (id) => by === "agent" && !!id && !!had.get(id)?.lk && ++this.lockedOut > 0;
    for (const id of edit.remove ?? []) if (m.get(`n:${id}`) !== void 0 && !held(id)) m.delete(`n:${id}`);
    const ids = [];
    let count = c.notes.length;
    for (const n of edit.put ?? []) {
      if (held(n.id)) continue;
      const id = n.id ?? newId();
      const note = readNote(id, [n.p, Math.max(0, n.t), n.d, n.v]);
      if (!note) continue;
      if (m.get(`n:${id}`) === void 0 && ++count > NOTES_PER_CLIP_MAX) break;
      const was = had.get(id);
      m.set(`n:${id}`, noteValue({ ...note, lk: n.lk ?? was?.lk, c: "c" in n ? n.c : was?.c, r: "r" in n ? n.r : was?.r, off: "off" in n ? n.off : was?.off, op: "op" in n ? n.op : was?.op }));
      ids.push(id);
    }
    if (peers.length) {
      const written = ids.map((id) => [`n:${id}`, m.get(`n:${id}`)]);
      const removed = (edit.remove ?? []).filter((id) => m.get(`n:${id}`) === void 0).map((id) => `n:${id}`);
      for (const peer2 of peers) {
        const pm = this.clip(peer2);
        if (!pm) continue;
        for (const k of removed) if (pm.get(k) !== void 0) pm.delete(k);
        for (const [k, v] of written) pm.set(k, v);
      }
    }
    if (commit) this.doc.commit();
    return ids;
  }
  /** The other clips linked to this one as aliases (pick 69). */
  aliasesOf(clipId) {
    const c = this.clipById(clipId);
    return c?.alias ? this.clips().filter((x) => x.id !== clipId && x.alias === c.alias).map((x) => x.id) : [];
  }
  /** Links MIDI clips as aliases (no commit): every one plays the first one's notes and loop from now on. */
  linkAliases(ids) {
    const picked = ids.map((id) => this.clipById(id)).filter((c) => !!c?.notes && !this.shut(c.span.t));
    if (picked.length < 2) return;
    const groups = new Set(picked.map((c) => c.alias).filter(Boolean));
    const list = [...picked, ...this.clips().filter((c) => c.alias && groups.has(c.alias) && !picked.includes(c) && !this.shut(c.span.t))];
    const group = picked.find((c) => c.alias)?.alias ?? newId(), first = picked[0];
    const lead = first.alias === group ? first : null;
    for (const c of list) {
      const m = this.clip(c.id);
      if (c.alias !== group) m.set("alias", group);
      if (c === first || lead && c.alias === group) continue;
      for (const n of c.notes) m.delete(`n:${n.id}`);
      for (const n of first.notes) m.set(`n:${n.id}`, noteValue(n));
      if (first.ml) m.set("ml", first.ml);
      else if (m.get("ml") !== void 0) m.delete("ml");
    }
  }
  /** Unlinks clips from their aliases (no commit): each keeps its notes. */
  unlinkAliases(ids) {
    for (const id of ids) {
      const m = this.clip(id), shown = this.clipById(id);
      if (!m || m.get("alias") === void 0 || !shown?.notes) continue;
      const want = new Set(shown.notes.map((n) => n.id));
      for (const k of [...m.keys()]) if (k.startsWith("n:") && !want.has(k.slice(2))) m.delete(k);
      for (const n of shown.notes) m.set(`n:${n.id}`, noteValue(n));
      if (shown.ml) m.set("ml", shown.ml);
      else if (m.get("ml") !== void 0) m.delete("ml");
      m.delete("alias");
    }
  }
  /** Notes an agent's last editNotes left alone because they're locked. */
  lockedOut = 0;
  /** Locks notes for agents, or unlocks them (no commit). */
  lockNotes(clipId, ids, on) {
    const c = this.clipById(clipId);
    if (!c?.notes) return;
    const want = new Set(ids);
    this.editNotes(clipId, { put: c.notes.filter((n) => want.has(n.id) && !!n.lk !== on).map((n) => ({ ...n, lk: on })) }, false);
  }
  /** Lock for Agents on a whole MIDI clip (no commit). */
  lockClipNotes(clipId, on) {
    const m = this.clip(clipId);
    if (!m || m.get("midi") !== true || !this.free([clipId]).length) return;
    if (on) m.set("nl", true);
    else if (m.get("nl") !== void 0) m.delete("nl");
  }
  /** Keeps take `i` of `t`: the clip's notes that start in [s, e) give way to the take's (no commit). */
  keepTake(t, i) {
    const c = this.clipById(t.clip);
    if (!c?.notes || !t.list[i]) return null;
    const was = c.notes.filter((n) => n.t >= t.s && n.t < t.e && !n.lk);
    const out = this.editNotes(c.id, { remove: was.map((n) => n.id), put: takeNotes(t, i).map(({ id: _, ...n }) => n) }, false);
    return out;
  }
  /** A MIDI clip's loop (source ticks), or null for none. */
  setMidiLoop(clipId, loop, commit = true) {
    const m = this.clip(clipId);
    if (!m || m.get("midi") !== true || !this.free([clipId]).length) return;
    for (const id of [clipId, ...this.aliasesOf(clipId)]) {
      const x = this.clip(id);
      if (!x) continue;
      if (loop && loop[1] > 0) x.set("ml", [Math.max(0, loop[0]), loop[1]]);
      else if (x.get("ml") !== void 0) x.delete("ml");
    }
    if (commit) this.doc.commit();
  }
  /**
   * A controller lane's points on a MIDI clip (pick 2, ccLanes.ts), or null to remove the lane; every alias of
   * the clip too, as the notes. Points in source ticks, values 0..1. No commit when commit is false.
   */
  setClipCC(clipId, lane, pts, commit = true) {
    if (!isCcLane(lane)) return;
    const lead = this.clipById(clipId)?.alias ? this.aliasLead(clipId) : clipId;
    const c = this.clipById(lead), m = this.clip(lead);
    if (!c?.notes || !m || !this.free([lead]).length || !this.track(c.span.t)?.midi) return;
    const clean = pts ? readCcPts(pts.slice(0, CC_POINTS_MAX)) : null;
    for (const id of [lead, ...this.aliasesOf(lead)]) {
      const x = this.clip(id);
      if (!x) continue;
      if (clean) x.set(`cc:${lane}`, clean);
      else if (x.get(`cc:${lane}`) !== void 0) x.delete(`cc:${lane}`);
    }
    if (commit) this.doc.commit();
  }
  /** Where a MIDI clip's source tick sits on the timeline (ticks), and back. */
  midiTickOnTimeline(c, srcTick) {
    return c.span.s + srcTick - c.span.o / this.midiFramesPerTick();
  }
  midiSourceTick(c, tick) {
    return tick - c.span.s + c.span.o / this.midiFramesPerTick();
  }
  /** A copy or a cut piece keeps how the clip sounds: gain, fades, warp and its markers. */
  copySound(id, src) {
    const m = this.clip(id);
    if (!m) return;
    m.set("gainDb", src.gainDb);
    if (src.gp.length) m.set("gp", src.gp);
    if (src.pv) m.set("pv", src.pv);
    if (src.fades) m.set("fades", src.fades);
    if (src.fades && src.xf !== null) m.set("xf", src.xf);
    if (src.fades && src.xf !== null && src.xs) m.set("xs", src.xs);
    if (src.warp) m.set("warp", warpValue(src.warp));
    if (src.wb) m.set("wb", src.wb);
    for (const w of src.wm) m.set(`wm:${w.f}`, w.b);
    if (src.spot) m.set("spot", true);
    if (src.mute) m.set("mute", true);
    if (src.color !== void 0) m.set("color", src.color);
    if (src.notes) {
      m.set("midi", true);
      for (const n of src.notes) m.set(`n:${n.id}`, noteValue(n));
      if (src.ml) m.set("ml", src.ml);
      if (src.nl) m.set("nl", true);
      if (src.alias) m.set("alias", src.alias);
      for (const [lane, pts] of Object.entries(src.cc ?? {})) m.set(`cc:${lane}`, pts);
    }
  }
  /**
   * Warp on or off, its settings and the Seg. BPM, as one undo step. A new
   * Seg. BPM scales every marker's beat with it, so the whole clip gets
   * faster or slower (Live's ÷2 and ×2).
   */
  setWarp(id, warp, wb) {
    if (!this.free([id]).length) return;
    this.keepTakes([id]);
    const m = this.clip(id);
    if (!m) return;
    m.set("warp", warpValue(warp));
    if (wb !== null) {
      const old = peer.or(peer.bpm, m.get("wb"), null), next = Math.min(999, Math.max(20, wb));
      if (old) for (const w of markersOf(m)) m.set(`wm:${w.f}`, w.b * next / old);
      m.set("wb", next);
    }
    this.doc.commit();
  }
  /**
   * A warped clip with new markers (add, move, delete, straighten): the
   * clip's start and end keep their beats, so the audio slides under them
   * as in Live; `srcFrames` (the file's length) keeps the end inside the
   * file. For a drag's preview and for setWarpMarkers.
   */
  warpEdit(c, next, srcFrames) {
    const old = this.warpMap(c);
    if (!old) return c;
    const wm = [...next].sort((a, b) => a.f - b.f).slice(0, MAX_MARKERS);
    const map = new WarpMap(wm, c.wb, this.rate());
    const b0 = old.beat(c.span.o), b1 = old.beat(c.span.o + c.span.n);
    let s = c.span.s, o = Math.round(map.frame(b0));
    if (o < 0) {
      s += Math.round((map.beat(0) - b0) * PPQ);
      o = 0;
    }
    let end = Math.round(map.frame(b1));
    if (srcFrames !== void 0) end = Math.min(end, srcFrames);
    return { ...c, wm, span: { ...c.span, s, o, n: Math.max(1, end - o) } };
  }
  /**
   * Replaces a warped clip's markers (see warpEdit), as one undo step. Only
   * the keys that change are written, so two people editing different
   * markers both keep theirs.
   */
  setWarpMarkers(id, next, srcFrames) {
    if (!this.free([id]).length) return;
    this.keepTakes([id]);
    const c = this.clipById(id), m = this.clip(id);
    if (!c || !m || !isWarped(c)) return;
    const e = this.warpEdit(c, next, srcFrames);
    const keep = new Map(e.wm.map((w) => [`wm:${w.f}`, w.b]));
    for (const k of m.keys()) if (k.startsWith("wm:") && !keep.has(k)) m.delete(k);
    for (const [k, b] of keep) if (m.get(k) !== b) m.set(k, b);
    m.set("span", this.stored(id, e.span));
    this.doc.commit();
  }
  /**
   * Moves (or, with copy, duplicates) clips to new spans, and trims or splits
   * my clips underneath, as Live does (PUX-71). One commit.
   */
  /** `lane` on a move: a take dragged to another lane, or onto the track itself (null). */
  placeClips(moves, copy = false) {
    moves = moves.filter((m) => (copy || this.free([m.id]).length) && !this.shut(m.span.t) && this.fitsAt(m.id, m.span.t, copy));
    return this.reading(() => this.placeNow(moves, copy));
  }
  placeNow(moves, copy) {
    if (!copy) this.keepTakes(moves.map((m) => m.id));
    const work = this.workingClips();
    const moving = new Set(moves.map((x) => x.id));
    const placed = [];
    for (const mv of moves) {
      const src = work.get(mv.id);
      if (!src) continue;
      let id = mv.id;
      const lane = mv.lane !== void 0 ? mv.lane : src.lane;
      if (copy) {
        id = this.addClip({
          track: mv.span.t,
          tick: mv.span.s,
          blob: src.blob,
          frames: mv.span.n,
          name: src.name,
          offset: mv.span.o,
          lane,
          ch: src.ch
        }, false);
        this.copySound(id, src);
        work.set(id, { ...src, id, lane, span: { ...mv.span }, lg: void 0 });
      } else {
        const m = this.clip(id);
        m.set("span", this.stored(id, mv.span));
        if (lane !== src.lane) {
          if (lane) m.set("lane", lane);
          else m.delete("lane");
        }
        m.set("ct", this.nextCt());
        const leaves = !!src.lg && !moving.has(src.lg);
        if (leaves) m.delete("lg");
        work.set(id, { ...src, lane, span: { ...mv.span }, ...leaves ? { lg: void 0 } : {} });
      }
      placed.push(id);
    }
    const keep = new Set(placed);
    this.indexWork(work, keep);
    for (const id of placed) this.clearUnder(id, keep, work);
    this.doc.commit();
    return placed;
  }
  /** The clips by id, for an edit that writes many of them (see placeClips). */
  workingClips() {
    return new Map(this.clips().map((c) => [c.id, c]));
  }
  /**
   * The working clips by lane, sorted by start, for an edit that clears under
   * many clips at once (placeClips, pasteClips): each clear asks only its
   * lane's clips near it, not every clip (Select All and nudge was quadratic).
   * Built before the clears write, leaving out `keep` (the placed clips);
   * a clear only shortens or removes the clips it finds, and the pieces it
   * splits off are listed in `extra`. `rank` keeps the clears in creation
   * order, as the walk over all of them went.
   */
  workLanes = /* @__PURE__ */ new WeakMap();
  indexWork(work, keep) {
    const by = /* @__PURE__ */ new Map(), rank = /* @__PURE__ */ new Map();
    for (const c of work.values()) {
      rank.set(c.id, rank.size);
      if (keep.has(c.id)) continue;
      const k = Model.laneKey(c.span.t, c.lane), l = by.get(k);
      if (l) l.push(c);
      else by.set(k, [c]);
    }
    const map = this.tempoMap(), lanes = /* @__PURE__ */ new Map();
    for (const [k, l] of by) lanes.set(k, new Sorted(l, (c) => c.span.s, (c) => this.clipEnd(c, map)));
    this.workLanes.set(work, { lanes, extra: /* @__PURE__ */ new Map(), rank });
  }
  /** Trims, splits or removes clips in the same lane under clip `id`. */
  clearUnder(id, keep, work = this.workingClips()) {
    const top = work.get(id);
    if (top) this.clearSpan(top.span.t, top.lane, top.span.s, top.span.s + this.lengthTicks(top), keep, work);
  }
  /**
   * Trims, splits or removes the clips in one lane of a track between ticks
   * s0 and s1, and writes the same into `work` when the caller keeps one.
   */
  clearSpan(track, lane, s0, s1, keep = /* @__PURE__ */ new Set(), work = this.workingClips()) {
    const idx = this.workLanes.get(work), key = Model.laneKey(track, lane);
    let list;
    if (idx) {
      const at = /* @__PURE__ */ new Set();
      for (const c of [...idx.lanes.get(key)?.touching(s0, s1) ?? [], ...idx.extra.get(key) ?? []]) {
        const now = work.get(c.id);
        if (now) at.add(now);
      }
      list = [...at].sort((a, b) => idx.rank.get(a.id) - idx.rank.get(b.id));
    } else list = [...work.values()];
    for (const c of list) {
      if (keep.has(c.id) || c.span.t !== track || c.lane !== lane) continue;
      const c0 = c.span.s, c1 = c.span.s + this.lengthTicks(c);
      if (c1 <= s0 || c0 >= s1) continue;
      const m = this.clip(c.id);
      const span = (to) => {
        m.set("span", this.stored(c.id, to));
        work.set(c.id, { ...c, span: to });
      };
      if (c0 >= s0 && c1 <= s1) {
        m.set("deleted", { by: this.user, at: Date.now() });
        work.delete(c.id);
      } else if (c0 < s0 && c1 > s1) {
        const headFrames = this.ticksToSrc(c, s0 - c0);
        const tailOffset = this.ticksToSrc(c, s1 - c0);
        span({ ...c.span, n: headFrames });
        const tail = this.addClip({
          track: c.span.t,
          tick: s1,
          blob: c.blob,
          frames: c.span.n - tailOffset,
          name: c.name,
          offset: c.span.o + tailOffset,
          lane: c.lane,
          ch: c.ch
        }, false);
        this.copySound(tail, { ...c, fades: null });
        const piece = { ...c, id: tail, span: { t: c.span.t, s: s1, o: c.span.o + tailOffset, n: c.span.n - tailOffset }, fades: null, lg: void 0 };
        work.set(tail, piece);
        if (idx) {
          idx.rank.set(tail, idx.rank.size);
          idx.extra.set(key, [...idx.extra.get(key) ?? [], piece]);
        }
      } else if (c0 < s0) {
        span({ ...c.span, n: this.ticksToSrc(c, s0 - c0) });
      } else {
        const cut = this.ticksToSrc(c, s1 - c0);
        span({ ...c.span, s: s1, o: c.span.o + cut, n: c.span.n - cut });
      }
    }
  }
  setSpan(id, span, commit = true) {
    if (!this.free([id]).length || this.shut(span.t)) return;
    const c = this.clipById(id);
    if (c && span.t !== c.span.t && !fitsTrack(c, this.track(span.t))) return;
    this.keepTakes([id]);
    this.clip(id)?.set("span", this.stored(id, span));
    if (commit) this.doc.commit();
  }
  setClip(id, fields) {
    if (!this.free([id]).length) return;
    if (Object.keys(fields).some((k) => k !== "name")) this.keepTakes([id]);
    const m = this.clip(id);
    if (!m) return;
    for (const [k, v] of Object.entries(fields)) m.set(k, v);
    this.doc.commit();
  }
  /** Clip Mute and clip color on several clips, one undo step. A color of null: the track's again. */
  setClipLook(ids, look) {
    ids = this.free(ids);
    for (const id of ids) {
      const m = this.clip(id);
      if (!m) continue;
      if (look.mute !== void 0) {
        if (look.mute) m.set("mute", true);
        else m.delete("mute");
      }
      if (look.lock !== void 0) {
        if (look.lock) m.set("lock", true);
        else m.delete("lock");
      }
      if (look.color !== void 0) {
        if (look.color === null) m.delete("color");
        else m.set("color", look.color);
      }
    }
    this.doc.commit();
  }
  /**
   * Reverse: the clip plays `blob`, its audio backwards, from frame `o` for
   * as long as before. Fades swap ends, the gain line and warp markers come
   * mirrored (`gp`, `wm`, in the new file's frames), a crossfade into it is
   * dropped. One undo step.
   */
  reverseClip(id, blob, o, gp, wm) {
    if (!this.free([id]).length) return;
    const m = this.clip(id), c = this.clipById(id);
    if (!m || !c) return;
    m.set("blob", blob);
    m.delete("ch");
    m.delete("pv");
    m.set("span", this.stored(id, { ...c.span, o }));
    if (c.fades) m.set("fades", [c.fades[1], c.fades[0], c.fades[3], c.fades[2]]);
    m.delete("xf");
    if (gp.length) m.set("gp", gp);
    else m.delete("gp");
    for (const w of c.wm) m.delete(`wm:${w.f}`);
    for (const w of wm) m.set(`wm:${w.f}`, w.b);
    this.doc.commit();
  }
  /**
   * Logic's loop pointer: clip `id` repeats end to end up to tick `end`, the
   * last repeat cut short. The repeats it had before are replaced; an end at
   * or before the clip's own leaves it alone. Returns the repeats' ids.
   */
  loopClip(id, end) {
    if (!this.free([id]).length) return [];
    const src = this.clipById(id);
    if (!src) return [];
    for (const c of this.clips()) if (c.lg === id) this.clip(c.id).set("deleted", { by: this.user, at: Date.now() });
    const out = [];
    for (const { s, n } of this.repeatSpans(src, end)) {
      const r = this.addClip({ track: src.span.t, tick: s, blob: src.blob, frames: n, name: src.name, offset: src.span.o, lane: src.lane, ch: src.ch }, false);
      this.copySound(r, { ...src, xf: null, fades: n < src.span.n && src.fades ? [Math.min(src.fades[0], n), 0, src.fades[2], src.fades[3]] : src.fades });
      this.clip(r).set("lg", id);
      out.push(r);
    }
    const keep = /* @__PURE__ */ new Set([id, ...out]);
    for (const r of out) this.clearUnder(r, keep);
    this.doc.commit();
    return out;
  }
  /** Where loopClip puts the repeats of `src` up to tick `end`: start ticks and source frames, the last cut short. */
  repeatSpans(src, end) {
    const out = [];
    const len = this.lengthTicks(src);
    for (let s = src.span.s + len; s < end - 1 && len > 0 && out.length < MAX_REPEATS; s += len) {
      const n = s + len <= end ? src.span.n : this.ticksToSrc(src, end - s);
      if (n <= 0) break;
      out.push({ s, n });
    }
    return out;
  }
  /**
   * Process Clip: the clips play another file of the same audio, `shift`
   * frames later in it than in the one before (negative: earlier), so their
   * offsets, gain lines and warp markers move with it; `ch` is the file's
   * channel they play (null: all). One undo step.
   */
  setClipAudio(ids, blob, shift, pv, ch) {
    ids = this.free(ids);
    const work = this.workingClips();
    for (const id of ids) {
      const m = this.clip(id), c = work.get(id);
      if (!m || !c) continue;
      m.set("blob", blob);
      if (ch === null) m.delete("ch");
      else m.set("ch", ch);
      if (shift) {
        m.set("span", this.stored(id, { ...c.span, o: Math.max(0, c.span.o + shift) }));
        if (c.gp.length) m.set("gp", c.gp.map(([f, db]) => [Math.max(0, f + shift), db]));
        for (const w of c.wm) m.delete(`wm:${w.f}`);
        for (const w of c.wm) m.set(`wm:${w.f + shift}`, w.b);
      }
      if (pv) m.set("pv", pv);
      else m.delete("pv");
    }
    this.doc.commit();
  }
  /** Cmd+E: splits the clips at `tick` (PUX-66). Returns the new right-hand clips. */
  split(ids, tick) {
    ids = this.free(ids);
    const out = [], pick = new Set(ids);
    for (const c of this.clips()) {
      if (!pick.has(c.id)) continue;
      const at = Math.round(tick);
      if (at <= c.span.s || at >= c.span.s + this.lengthTicks(c)) continue;
      const head = this.ticksToSrc(c, at - c.span.s);
      if (head <= 0 || head >= c.span.n) continue;
      this.clip(c.id).set("span", this.stored(c.id, { ...c.span, n: head }));
      const right = this.addClip({
        track: c.span.t,
        tick: at,
        blob: c.blob,
        frames: c.span.n - head,
        name: c.name,
        offset: c.span.o + head,
        lane: c.lane,
        ch: c.ch
      }, false);
      this.copySound(right, { ...c, fades: null });
      out.push(right);
    }
    if (out.length) this.doc.commit();
    return out;
  }
  /** Cmd+D: places copies right after the selection (PUX-68). */
  duplicate(ids) {
    ids = this.free(ids);
    const pick = new Set(ids), sel = this.clips().filter((c) => pick.has(c.id));
    if (!sel.length) return [];
    const start = Math.min(...sel.map((c) => c.span.s));
    const end = Math.max(...sel.map((c) => c.span.s + this.lengthTicks(c)));
    const shift = Math.ceil((end - start) / PPQ - 1e-6) * PPQ;
    return this.placeClips(sel.map((c) => ({ id: c.id, span: { ...c.span, s: c.span.s + shift } })), true);
  }
  /** Cmd+V: new clips from copied ones at the given spans; clears what lies under them (PUX-71). */
  /** Paste's overwrite for clips just added (Paste Audio, Leo 2026-11-02): the audio under them in their lanes goes, as with pasteClips. */
  clearUnderClips(ids, commit = true) {
    this.reading(() => {
      const work = this.workingClips(), keep = new Set(ids);
      this.indexWork(work, keep);
      for (const id of ids) this.clearUnder(id, keep, work);
    });
    if (commit) this.doc.commit();
  }
  pasteClips(items) {
    items = items.filter((x) => !this.shut(x.span.t) && fitsTrack(x.clip, this.track(x.span.t)));
    return this.reading(() => this.pasteNow(items));
  }
  /** A clip can go onto this track: its own, or another of its kind (MIDI clips on MIDI tracks, audio on audio). */
  fitsAt(clipId, track, copy = false) {
    const c = this.clipById(clipId);
    return !c || !copy && c.span.t === track || fitsTrack(c, this.track(track));
  }
  /** A copy of a clip at `span`, with its sound (notes, warp, gain, fades), over whatever is there (no trims): the CLI's copy. */
  copyClip(clipId, span) {
    const c = this.clipById(clipId);
    if (!c || this.shut(span.t) || !this.fitsAt(clipId, span.t, true)) return null;
    const id = this.addClip({ track: span.t, tick: span.s, blob: c.blob, frames: span.n, name: c.name, offset: span.o, ch: c.ch }, false);
    this.copySound(id, c);
    this.doc.commit();
    return id;
  }
  pasteNow(items) {
    const work = this.workingClips();
    const placed = items.map(({ clip: c, span, lane }) => {
      const id = this.addClip({ track: span.t, tick: span.s, blob: c.blob, frames: span.n, name: c.name, offset: span.o, lane, ch: c.ch }, false);
      this.copySound(id, c);
      work.set(id, { ...c, id, span: { ...span }, lane, lg: void 0 });
      return id;
    });
    const keep = new Set(placed);
    this.indexWork(work, keep);
    for (const id of placed) this.clearUnder(id, keep, work);
    this.doc.commit();
    return placed;
  }
  /**
   * The audio of my clips (not take lanes) on `tracks` between ticks s and e,
   * as clips cut to fit (Pro Tools' range selection): for Copy and Duplicate.
   * A cut side has no fade; gain line, warp and gain stay.
   */
  rangePieces(tracks, s, e) {
    const out = [];
    for (const c of this.clips()) {
      if (c.lane || !tracks.includes(c.span.t)) continue;
      const c0 = c.span.s, c1 = c0 + this.lengthTicks(c), a = Math.max(s, c0), b = Math.min(e, c1);
      if (b <= a) continue;
      const off = a > c0 ? this.ticksToSrc(c, a - c0) : 0, end = b < c1 ? this.ticksToSrc(c, b - c0) : c.span.n;
      const n = end - off;
      if (n <= 0) continue;
      const fades = c.fades && (a === c0 || b === c1) ? [a === c0 ? Math.min(c.fades[0], n) : 0, b === c1 ? Math.min(c.fades[1], n) : 0, c.fades[2], c.fades[3]] : null;
      out.push({ ...c, span: { ...c.span, s: a, o: c.span.o + off, n }, fades, xf: a === c0 ? c.xf : null });
    }
    return out;
  }
  /**
   * Quantize Audio by slices (./quantize.ts, Pro Tools' Beat Detective):
   * cuts every clip on `tracks` in ticks [s, e) at each move's `from` and at
   * s and e, the same cuts on every track so a kit stays in phase, and moves
   * each piece by its cut's move (pieces before the first cut stay). A piece
   * that now runs into the next one is trimmed; with `fill`, a gap is filled
   * by starting the next piece earlier in its audio (its hit isn't doubled),
   * and every cut gets a crossfade of `xf` frames that ends at the cut: the
   * piece before never plays on past its end, where the next hit starts (a
   * flam when the next piece moved later). Doesn't commit; returns the new
   * pieces.
   */
  sliceAudio(tracks, s, e, moves, o) {
    tracks = this.open(tracks);
    const bounds = [{ at: s, d: 0 }, ...moves.filter((m) => m.from > s && m.from < e).map((m) => ({ at: m.from, d: m.to - m.from })), { at: e, d: 0 }];
    const dOf = (x) => {
      let d = 0;
      for (const b of bounds) {
        if (b.at > x) break;
        d = b.d;
      }
      return d;
    };
    const made = [];
    const as = (p) => ({ ...p.src, span: { ...p.src.span, s: p.s, o: p.o, n: p.n } });
    const all = this.clips();
    for (const t of tracks) {
      const pieces = [];
      for (const c of all) {
        if (c.lane || c.span.t !== t) continue;
        const c0 = c.span.s, c1 = c0 + this.lengthTicks(c);
        if (c1 <= s || c0 >= e) continue;
        const edges = [c0, ...bounds.map((b) => b.at).filter((x) => x > c0 && x < c1), c1];
        if (edges.length === 2 && dOf(c0) === 0) continue;
        let prev = null;
        for (let k = 0; k + 1 < edges.length; k++) {
          const a = edges[k], b = edges[k + 1], last = k + 2 === edges.length;
          const off = k ? this.ticksToSrc(c, a - c0) : 0, end = last ? c.span.n : this.ticksToSrc(c, b - c0), n = end - off;
          if (n <= 0) continue;
          const at = a + dOf(a);
          const fades = c.fades ? [k === 0 ? c.fades[0] : 0, last ? c.fades[1] : 0, c.fades[2], c.fades[3]] : null;
          let id = c.id;
          if (k === 0) {
            this.clip(c.id).set("span", this.stored(c.id, { ...c.span, s: at, n }));
            if (fades) this.clip(c.id).set("fades", fades);
          } else {
            id = this.addClip({ track: t, tick: at, blob: c.blob, frames: n, name: c.name, offset: c.span.o + off, ch: c.ch }, false);
            this.copySound(id, { ...c, fades, xf: null });
            made.push(id);
          }
          const p = { id, src: c, s: at, o: c.span.o + off, n, prev };
          pieces.push(p);
          prev = p;
        }
      }
      for (const b of pieces) {
        const a = b.prev;
        if (!a) continue;
        const aEnd = a.s + this.srcToTicks(as(a), a.n);
        if (b.s < aEnd - 0.5) {
          a.n = Math.max(1, this.ticksToSrc(as(a), b.s - a.s));
          this.clip(a.id).set("span", this.stored(a.id, as(a).span));
        } else if (o.fill && b.s > aEnd + 0.5) {
          const want = this.ticksToSrc(as(b), b.s - aEnd, Math.max(0, b.o - this.ticksToSrc(as(b), b.s - aEnd))), need = Math.min(b.o, Math.max(0, want));
          if (need > 0) {
            const back = this.srcToTicks(as(b), need, b.o - need);
            b.s = Math.round(b.s - back);
            b.o -= need;
            b.n += need;
            this.clip(b.id).set("span", this.stored(b.id, as(b).span));
          }
        }
        if (o.fill && o.xf > 0) {
          const m = this.clip(b.id), f = m.get("fades") ?? [0, 0, "eqp", "eqp"];
          const xf = Math.min(o.xf, b.o, Math.floor(a.n / 2));
          if (xf > 0) {
            m.set("fades", [0, f[1], "eqp", f[3]]);
            m.set("xf", xf);
          }
        }
      }
    }
    return made;
  }
  /** Removes the audio on `tracks` between ticks s and e, splitting clips at the edges (Delete on a range). */
  clearRange(tracks, s, e, commit = true) {
    tracks = this.open(tracks);
    const work = this.workingClips();
    this.indexWork(work, /* @__PURE__ */ new Set());
    for (const t of tracks) this.clearSpan(t, null, s, e, /* @__PURE__ */ new Set(), work);
    if (commit) this.doc.commit();
  }
  /**
   * Delete on a take lane's selection: the audio of that one take between
   * ticks s and e goes, clips cut at its edges. Where the comp plays that take,
   * the main track keeps a copy as its own clip (Pro Tools: deleting an
   * alternate playlist leaves the main one as it was), so the comp sounds the
   * same. Returns the stretches kept that way.
   */
  clearTake(track, lane, s, e, commit = true) {
    if (this.shut(track)) return [];
    const t = this.track(track);
    const used = t ? this.compPlan(t).filter((p) => p.lane === lane && p.e > s && p.s < e).map((p) => ({ s: Math.max(p.s, s), e: Math.min(p.e, e) })) : [];
    const kept = this.copyUsed(track, lane, used);
    const work = this.workingClips();
    this.indexWork(work, /* @__PURE__ */ new Set());
    this.clearSpan(track, lane, s, e, /* @__PURE__ */ new Set(), work);
    if (commit) this.doc.commit();
    return kept;
  }
  /**
   * Live's Delete Time: takes ticks [s, e) out of the whole song. Audio in it
   * goes from every track and take lane, and clips, automation points and
   * sections after it move up. One undo step.
   */
  deleteTime(s, e) {
    if (this.anyShut()) return;
    const len = Math.round(e - s);
    if (len <= 0) return;
    const lanes = /* @__PURE__ */ new Map();
    const work = this.workingClips();
    this.indexWork(work, /* @__PURE__ */ new Set());
    for (const c of work.values()) lanes.set(`${c.span.t}/${c.lane}`, [c.span.t, c.lane]);
    for (const [t, lane] of lanes.values()) this.clearSpan(t, lane, s, e, /* @__PURE__ */ new Set(), work);
    for (const c of work.values()) if (c.span.s >= e) this.shiftBy(c.id, -len);
    this.settleAuto();
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts();
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      const tick = p ? p[1] + (shifts.get(id) ?? 0) : -1;
      if (tick < s) continue;
      if (tick < e) pts.delete(id);
      else this.shiftBy(id, -len);
    }
    let atCut = this.markers().some((m) => m.tick === s);
    for (const m of this.markers()) {
      if (m.tick >= e) this.shiftBy(m.id, -len);
      else if (m.tick > s) {
        if (atCut) this.markerMap.delete(m.id);
        else {
          this.moveMarker(m, s);
          atCut = true;
        }
      }
    }
    this.shiftComments((t) => t >= e ? t - len : t > s ? s : t);
    this.shiftComps((t) => t >= e ? t - len : t > s ? s : t);
    this.doc.commit();
  }
  /**
   * Live's Insert Silence: `len` ticks of nothing at tick s in the whole
   * song. Clips across s are split; clips, automation points and sections
   * from s on move later. One undo step.
   */
  insertTime(s, len) {
    if (this.anyShut()) return;
    len = Math.round(len);
    if (len <= 0) return;
    for (const c of this.clips()) {
      const c0 = c.span.s, c1 = c0 + this.lengthTicks(c);
      if (c0 >= s) {
        this.shiftBy(c.id, len);
        continue;
      }
      if (c1 <= s) continue;
      const head = this.ticksToSrc(c, s - c0);
      this.clip(c.id).set("span", this.stored(c.id, { ...c.span, n: head }));
      const right = this.addClip({
        track: c.span.t,
        tick: s + len,
        blob: c.blob,
        frames: c.span.n - head,
        name: c.name,
        offset: c.span.o + head,
        lane: c.lane,
        ch: c.ch
      }, false);
      this.copySound(right, { ...c, fades: null });
    }
    this.settleAuto();
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts();
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      if (p && p[1] + (shifts.get(id) ?? 0) >= s) this.shiftBy(id, len);
    }
    for (const m of this.markers()) if (m.tick >= s) this.shiftBy(m.id, len);
    this.shiftComments((t) => t >= s ? t + len : t);
    this.shiftComps((t) => t >= s ? t + len : t);
    this.doc.commit();
  }
  /**
   * Pro Tools' Shuffle delete on a range: the audio between s and e goes from
   * `tracks` (their take lanes too), and their clips after it move up. Other
   * tracks, automation and sections stay. One undo step.
   */
  deleteTimeOn(tracks, s, e) {
    tracks = this.open(tracks);
    const len = Math.round(e - s);
    if (len <= 0) return;
    const lanes = /* @__PURE__ */ new Map();
    const on = new Set(tracks), work = this.workingClips();
    this.indexWork(work, /* @__PURE__ */ new Set());
    for (const c of work.values()) if (on.has(c.span.t)) lanes.set(`${c.span.t}/${c.lane}`, [c.span.t, c.lane]);
    for (const [t, lane] of lanes.values()) this.clearSpan(t, lane, s, e, /* @__PURE__ */ new Set(), work);
    for (const c of work.values()) if (on.has(c.span.t) && c.span.s >= e) this.shiftBy(c.id, -len);
    this.shiftComments((t) => t >= e ? t - len : t > s ? s : t, tracks);
    this.shiftComps((t) => t >= e ? t - len : t > s ? s : t, tracks);
    this.doc.commit();
  }
  /** Insert Silence on `tracks` only: their clips from s on move `len` later, a clip across s is split. One undo step. */
  insertTimeOn(tracks, s, len) {
    tracks = this.open(tracks);
    len = Math.round(len);
    if (len <= 0) return;
    for (const c of this.clips()) {
      if (!tracks.includes(c.span.t)) continue;
      const c0 = c.span.s, c1 = c0 + this.lengthTicks(c);
      if (c0 >= s) {
        this.shiftBy(c.id, len);
        continue;
      }
      if (c1 <= s) continue;
      const head = this.ticksToSrc(c, s - c0);
      this.clip(c.id).set("span", this.stored(c.id, { ...c.span, n: head }));
      const right = this.addClip({
        track: c.span.t,
        tick: s + len,
        blob: c.blob,
        frames: c.span.n - head,
        name: c.name,
        offset: c.span.o + head,
        lane: c.lane,
        ch: c.ch
      }, false);
      this.copySound(right, { ...c, fades: null });
    }
    this.shiftComments((t) => t >= s ? t + len : t, tracks);
    this.shiftComps((t) => t >= s ? t + len : t, tracks);
    this.doc.commit();
  }
  /** The automation points in [s, e), every lane, as they are now (read before an edit that would move them). */
  readAutoRange(s, e) {
    this.settleAuto();
    const pts = this.doc.getMap("autoPts"), shifts = this.shifts(), hidden = this.autoHidden();
    const out = [];
    for (const id of [...pts.keys()]) {
      if (hidden.has(id)) continue;
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      const tick = p ? p[1] + (shifts.get(id) ?? 0) : -1;
      if (!p || tick < s || tick >= e) continue;
      out.push({ ref: p[0], tick, v: p[2], sub: p[3] ?? 0 });
    }
    return out;
  }
  /** Puts points read by readAutoRange from `s` so they start at `to`. Doesn't commit. */
  putAutoRange(list, s, to) {
    const pts = this.doc.getMap("autoPts");
    for (const p of list) {
      const nid = newId();
      pts.set(nid, [p.ref, Math.round(p.tick - s + to) - this.shiftOf(nid), p.v, p.sub]);
    }
  }
  /**
   * Ardour's Copy/Paste Section (Leo 2026-10-29): the song between s and e,
   * every track's clips and automation, put in at `to`; what was from `to` on
   * moves later. The section's marker comes along under the same name. Returns
   * the new marker's id. Commits as it goes: wrap it in one undo group.
   */
  copySongRange(s, e, to, marker) {
    if (this.anyShut()) return null;
    const len = Math.round(e - s);
    if (len <= 0) return null;
    const pieces = this.rangePieces(this.tracks().map((t) => t.id), s, s + len);
    const auto = this.readAutoRange(s, s + len);
    this.insertTime(to, len);
    if (pieces.length) this.pasteClips(pieces.map((c) => ({ clip: c, span: { ...c.span, s: c.span.s - s + to }, lane: null })));
    this.putAutoRange(auto, s, to);
    let id = null;
    if (marker) {
      id = this.addMarker(to, marker.name);
      const v = this.markerMap.get(id);
      if (v instanceof LoroMap) {
        if (marker.color !== void 0) v.set("color", marker.color);
        if (marker.time) v.set("lock", true);
      }
    }
    this.doc.commit();
    return id;
  }
  /** Deletes a section's marker and its time from the whole song (Ardour's Delete Section). One undo step. */
  deleteSongRange(markerId, s, e) {
    if (this.anyShut() || Math.round(e - s) <= 0) return;
    if (markerId) this.markerMap.delete(markerId);
    this.deleteTime(s, e);
  }
  moveMarker(m, tick) {
    const v = this.markerMap.get(m.id);
    if (v instanceof LoroMap) v.set("tick", Math.round(tick) - this.shiftOf(m.id));
    else this.putMarker(m.id, Math.round(tick), m.name);
  }
  /**
   * Where clips meet with a crossfade (Clip.xf), in ticks from its start to
   * its end, as the engine plays it (engine.ts): each part reaches only as
   * far as the audio does. `after(c)`: source frames of audio after c's end.
   * `lin`: a cut in one recording, crossfaded with equal gain (the same sound
   * on both sides would add up louder with equal power).
   */
  crossfades(clips, after) {
    const ends = /* @__PURE__ */ new Map(), map = this.tempoMap();
    for (const c of clips) if (!c.lane) ends.set(`${c.span.t}:${Math.round(this.clipEnd(c, map))}`, c);
    const out = [];
    for (const b of clips) {
      if (b.lane || b.xf === null || !b.fades) continue;
      const at = Math.round(b.span.s), key = (d) => ends.get(`${b.span.t}:${at + d}`);
      const a = key(0) ?? key(-1) ?? key(1);
      if (!a || a === b) continue;
      const xf = Math.min(b.xf, b.span.o), af = after(a);
      const pre = Math.min(this.srcToTicks(b, xf, b.span.o - xf), this.lengthTicks(a));
      const post = Math.min(
        this.srcToTicks(b, b.fades[0]),
        this.lengthTicks(b),
        Number.isFinite(af) ? this.srcToTicks(a, Math.max(0, af), a.span.o + a.span.n) : Infinity
      );
      const lin = b.xs ? b.xs === "lin" : a.blob === b.blob && a.ch === b.ch && Math.abs(a.span.o + a.span.n - b.span.o) <= 2 && !isWarped(a) && !isWarped(b);
      if (pre + post > 0) out.push({ a, b, s: b.span.s - pre, e: b.span.s + post, lin });
    }
    return out;
  }
  /** Fades and crossfades (Clip.xf) on several clips, one undo step. */
  setFades(edits) {
    edits = edits.filter((x) => this.free([x.id]).length);
    this.keepTakes(edits.map((x) => x.id));
    for (const e of edits) {
      const m = this.clip(e.id);
      if (!m) continue;
      m.set("fades", e.fades);
      if (e.xf === null) m.delete("xf");
      else m.set("xf", Math.max(0, Math.round(e.xf)));
      if (e.xf === null || e.xs === null) m.delete("xs");
      else if (e.xs) m.set("xs", e.xs);
    }
    if (edits.length) this.doc.commit();
  }
  /**
   * Pro Tools' Heal Separation: joins clips that are pieces of the same
   * recording lying end to end (same file, the second starting where the
   * first stops, same gain and warp). Returns the clips left.
   */
  heal(ids) {
    ids = this.free(ids);
    const pick = new Set(ids), sel = this.clips().filter((c) => pick.has(c.id)).sort((a, b) => (a.span.t + (a.lane ?? "")).localeCompare(b.span.t + (b.lane ?? "")) || a.span.s - b.span.s);
    const out = [];
    let joined = 0;
    for (let i = 0; i < sel.length; i++) {
      const a = sel[i];
      out.push(a.id);
      while (i + 1 < sel.length) {
        const b = sel[i + 1];
        const end = a.span.s + this.lengthTicks(a);
        const fits = b.span.t === a.span.t && b.lane === a.lane && b.blob === a.blob && b.ch === a.ch && b.gainDb === a.gainDb && JSON.stringify(b.warp) === JSON.stringify(a.warp) && b.wb === a.wb && Math.abs(b.span.s - end) <= 1 && Math.abs(b.span.o - (a.span.o + a.span.n)) <= 1;
        if (!fits) break;
        const m = this.clip(a.id);
        const cut = a.span.o + a.span.n;
        if (a.gp.length || b.gp.length) {
          a.gp = tidyGainPts([...a.gp.filter(([f]) => f < cut), ...b.gp.filter(([f]) => f >= cut)]);
          m.set("gp", a.gp);
        }
        a.span = { ...a.span, n: b.span.o + b.span.n - a.span.o };
        m.set("span", this.stored(a.id, a.span));
        if (a.fades || b.fades) {
          a.fades = [a.fades?.[0] ?? 0, b.fades?.[1] ?? 0, a.fades?.[2] ?? "lin", b.fades?.[3] ?? "lin"];
          m.set("fades", a.fades);
        }
        for (const w of b.wm) m.set(`wm:${w.f}`, w.b);
        this.clip(b.id)?.set("deleted", { by: this.user, at: Date.now() });
        joined++;
        i++;
      }
    }
    if (joined) this.doc.commit();
    return joined ? out : [];
  }
  /**
   * Strip Silence and Separate (Pro Tools): each clip becomes the pieces given,
   * in source frames of its file, in order and inside the clip; what lies
   * between them goes. No pieces: the clip goes. The clip's own fades stay on
   * its first and last frame; new edges get the 4 ms declick. One undo step.
   * Returns the clips there are now.
   */
  cutInto(pieces) {
    for (const id of [...pieces.keys()]) if (!this.free([id]).length) pieces.delete(id);
    const out = [];
    let changed = false;
    for (const c of this.clips()) {
      const ps = pieces.get(c.id);
      if (!ps) continue;
      const o = c.span.o, end = o + c.span.n;
      const keep = ps.map(([a, e]) => [Math.max(o, Math.round(a)), Math.min(end, Math.round(e))]).filter(([a, e]) => e > a);
      if (keep.length === 1 && keep[0][0] === o && keep[0][1] === end) {
        out.push(c.id);
        continue;
      }
      changed = true;
      if (!keep.length) {
        this.clip(c.id)?.set("deleted", { by: this.user, at: Date.now() });
        continue;
      }
      const fadesFor = (a, e) => {
        if (!c.fades || a !== o && e !== end) return null;
        return [a === o ? c.fades[0] : DEFAULT_FADE_FRAMES, e === end ? c.fades[1] : DEFAULT_FADE_FRAMES, a === o ? c.fades[2] : "lin", e === end ? c.fades[3] : "lin"];
      };
      keep.forEach(([a, e], i) => {
        const tick = c.span.s + this.srcToTicks(c, a - o);
        const span = { ...c.span, s: Math.round(tick), o: a, n: e - a };
        const f = fadesFor(a, e);
        if (i === 0) {
          const m = this.clip(c.id);
          m.set("span", this.stored(c.id, span));
          if (f) m.set("fades", f);
          else m.delete("fades");
          if (a !== o) {
            m.delete("xf");
            m.delete("xs");
          }
          out.push(c.id);
          return;
        }
        const id = this.addClip({ track: c.span.t, tick, blob: c.blob, frames: e - a, name: c.name, offset: a, lane: c.lane, ch: c.ch }, false);
        this.copySound(id, { ...c, fades: null });
        if (f) this.clip(id).set("fades", f);
        out.push(id);
      });
    }
    if (changed) this.doc.commit();
    return out;
  }
  /** Returns the clips that went: those on a protected track stay (Model.refused says so). */
  softDelete(ids) {
    ids = this.free(ids);
    this.keepTakes(ids);
    for (const id of ids) this.clip(id)?.set("deleted", { by: this.user, at: Date.now() });
    this.doc.commit();
    return ids;
  }
  /**
   * Takes back clips that couldn't stay, and the tracks made for them (a My
   * Library file the server refused after its clip went in). Soft, and Undo
   * skips it (QUIET.found in ./undo.ts): the step that added them stays.
   */
  takeBack(clipIds, trackIds) {
    if (!clipIds.length && !trackIds.length) return;
    this.doc.commit();
    const by = { by: this.user, at: Date.now() };
    for (const id of clipIds) this.clip(id)?.set("deleted", by);
    for (const id of trackIds) this.trackNode(id)?.data.set("deleted", by);
    this.doc.commit({ origin: "found" });
  }
  // ---------- Project Audio files and folders ----------
  /** Lists an imported file for everyone; `commit` false lets the clip that uses it join the same undo step. */
  addFile(hash, name, frames, folder = null, commit = true) {
    const old = this.files().find((f) => f.hash === hash);
    if (old && !old.deleted && (folder === null || old.folder === folder)) return;
    this.fileMap.set(hash, { name: old && !old.deleted ? old.name : name, frames: Math.max(0, Math.round(frames)), folder: folder ?? (old && !old.deleted ? old.folder : null), by: this.user, at: Date.now() });
    if (commit) this.doc.commit();
  }
  moveFiles(hashes, folder) {
    const all = this.files();
    for (const h of hashes) {
      const f = all.find((x) => x.hash === h);
      if (f && f.folder !== folder) this.fileMap.set(h, { ...this.rawFile(f), folder });
    }
    this.doc.commit();
  }
  /** Takes files out of the list for everyone (undo brings them back). */
  deleteFiles(hashes) {
    const all = this.files();
    for (const h of hashes) {
      const f = all.find((x) => x.hash === h);
      if (f) this.fileMap.set(h, { ...this.rawFile(f), deleted: true });
    }
    this.doc.commit();
  }
  rawFile(f) {
    return { name: f.name, frames: f.frames, folder: f.folder, by: f.by, at: f.at, ...f.stamp !== void 0 ? { stamp: f.stamp } : {} };
  }
  /** A file's BWF time stamp (seconds since midnight at its first sample), for Spot to Original Time Stamp. */
  setFileStamp(hash, stamp, commit = true) {
    const f = this.files().find((x) => x.hash === hash);
    if (!f || f.stamp === stamp) return;
    this.fileMap.set(hash, { ...this.rawFile(f), ...f.deleted ? { deleted: true } : {}, stamp: Math.max(0, stamp) });
    if (commit) this.doc.commit();
  }
  addFolder(name) {
    const id = newId();
    this.folderMap.set(id, { name, pos: Math.max(0, ...this.folders().map((f) => f.pos + 1)) });
    this.doc.commit();
    return id;
  }
  renameFolder(id, name) {
    const f = this.folders().find((x) => x.id === id);
    if (f) {
      this.folderMap.set(id, { name, pos: f.pos });
      this.doc.commit();
    }
  }
  /** Removes a folder; its files go back to the top level. */
  deleteFolder(id) {
    for (const f of this.files()) if (f.folder === id) this.fileMap.set(f.hash, { ...this.rawFile(f), ...f.deleted ? { deleted: true } : {}, folder: null });
    this.folderMap.delete(id);
    this.doc.commit();
  }
  addMarker(tick, name) {
    const id = newId();
    tick = Math.round(tick);
    const split = this.sections().find((x) => tick >= x.start && tick < x.end);
    const keys = split?.key === "all" ? [id, "start"] : [id];
    this.putMarker(id, tick, name);
    if (split)
      for (const t of this.tracks()) {
        const lane = t.lanes.length ? t.comp[split.key] : void 0;
        if (lane) for (const k of keys) this.trackNode(t.id)?.data.set(`comp:${k}`, lane);
      }
    this.doc.commit();
    return id;
  }
  /** Locks sections to their time, or back to their bars (Marker.time). */
  setMarkerLock(ids, lock) {
    for (const id of ids) {
      const v = this.markerMap.get(id);
      if (v instanceof LoroMap) v.set("lock", lock);
      else {
        const m = this.markers().find((x) => x.id === id);
        if (m) this.putMarker(id, m.tick, m.name).set("lock", lock);
      }
    }
    this.doc.commit();
  }
  /** A section's place, name or color (a track color's index; null: the standard one). */
  setMarker(id, fields) {
    const m = this.markers().find((x) => x.id === id);
    if (!m) return;
    const got = this.markerMap.get(id);
    const v = got instanceof LoroMap ? got : this.putMarker(id, Math.round(fields.tick ?? m.tick), fields.name ?? m.name);
    if (fields.tick !== void 0) v.set("tick", Math.round(fields.tick) - this.shiftOf(id));
    if (fields.name !== void 0) v.set("name", fields.name);
    if (fields.color === null) v.delete("color");
    else if (fields.color !== void 0) v.set("color", fields.color);
    this.doc.commit();
  }
  /**
   * A marker is a map of its own (stress Y7: as one value, a rename, a move
   * and a delete at once ended only moved). Projects from before hold plain
   * values, read the same way and turned into maps on their next edit.
   */
  putMarker(id, tick, name) {
    const m = this.markerMap.setContainer(id, new LoroMap());
    m.set("tick", tick - this.shiftOf(id));
    m.set("name", name);
    return m;
  }
  deleteMarker(id) {
    this.markerMap.delete(id);
    this.doc.commit();
  }
  /**
   * Writes an imported project: tracks (return tracks as kind "return",
   * sends as `send:<returnId>` → [db, pre], CD-9), clips, plug-in chains,
   * automation lanes, markers, and tempo and signature when given. Commits
   * in pieces below the relay's message cap; the caller makes them one undo
   * step. Returns the new track ids in `spec.tracks` order.
   */
  importProject(spec) {
    let pending = 0;
    const grow = (n) => {
      pending += n;
      if (pending > IMPORT_COMMIT_BYTES) {
        this.doc.commit();
        pending = 0;
      }
    };
    const points = this.doc.getMap("autoPts");
    const lane = (nodeId, data, l) => {
      data.set(`auto:${l.target}`, { read: true, ...l.meta });
      grow(64);
      for (const [tick, value, sub] of l.points) {
        points.set(newId(), [`${nodeId}/${l.target}`, Math.max(0, Math.round(tick)), value, sub]);
        grow(48 + nodeId.length + l.target.length);
      }
    };
    const writeFx = (d, fx, from) => {
      fx.forEach((f, i) => {
        const sh = f.stateHash ?? null;
        const state = !sh && f.state && f.state.length <= MAX_FX_STATE ? f.state : null;
        const m = d.setContainer(`fx:${f.key}`, new LoroMap());
        for (const [k, v] of Object.entries({
          plugin: f.plugin,
          name: f.name,
          vendor: f.vendor,
          format: f.format,
          bypass: f.bypass,
          pos: from + i,
          by: f.by,
          state
        })) m.set(k, v);
        if (sh) m.set("sh", sh);
        for (const [id, v] of Object.entries(f.params ?? {})) m.set(`p:${id}`, v);
        grow(200 + (state?.length ?? 0) + Object.keys(f.params ?? {}).length * 24);
      });
    };
    if (spec.clearEmpty) {
      const used = new Set(this.clips().map((c) => c.span.t));
      for (const id of this.clipMap.keys()) {
        const c = this.clip(id), span = c?.get("span");
        if (c && !c.get("deleted") && c.get("kind") === "session" && typeof span?.t === "string") used.add(span.t);
      }
      for (const t of this.tracks()) if (!used.has(t.id)) this.trackNode(t.id)?.data.set("deleted", { by: this.user, at: Date.now() });
    }
    if (spec.bpm) this.meta.set("bpm", Math.min(999, Math.max(20, spec.bpm)));
    if (spec.sig) this.meta.set("sig", spec.sig);
    if (spec.tempo?.length || spec.sigs?.length) {
      const tm = this.doc.getMap("tempo"), sm = this.doc.getMap("sigs");
      for (const id of [...tm.keys()]) tm.delete(id);
      for (const id of [...sm.keys()]) sm.delete(id);
      for (const p of spec.tempo ?? []) tm.set(newId(), [p.tick, p.bpm, p.ramp ? 1 : 0]);
      for (const x of spec.sigs ?? []) sm.set(newId(), [x.bar, x.n, x.d]);
    }
    const ids = spec.tracks.map((t) => {
      const node = this.newNode();
      const d = node.data;
      for (const [k, v] of Object.entries({ kind: t.kind, name: t.name.slice(0, 64), color: t.color, volumeDb: t.volumeDb, pan: t.pan, mute: t.mute })) d.set(k, v);
      if (t.group && t.kind === "audio") d.set("group", true);
      writeFx(d, t.fx, 0);
      grow(200);
      return { id: node.id, d, node };
    });
    spec.tracks.forEach((t, i) => {
      const p = t.parent ?? null;
      if (p === null || p >= i || !spec.tracks[p]?.group) return;
      const g = ids[p].node;
      ids[i].node.move(g, g.children()?.length ?? 0);
    });
    spec.tracks.forEach((t, i) => {
      const { id, d } = ids[i];
      for (const s of t.sends) if (ids[s.to]) d.set(`send:${ids[s.to].id}`, [s.db, s.pre]);
      if (t.kind === "audio" && t.out !== null && ids[t.out] && t.out !== i) d.set("out", ids[t.out].id);
      for (const c of t.clips) {
        const cid = this.addClip({ track: id, tick: c.tick, blob: c.blob, frames: c.frames, name: c.name, offset: c.offset, ch: c.ch }, false);
        const cm = this.clip(cid);
        if (c.fades) cm.set("fades", c.fades);
        if (c.fades && c.xf != null) cm.set("xf", Math.max(0, Math.round(c.xf)));
        if (c.gainDb) cm.set("gainDb", c.gainDb);
        if (c.gp?.length) cm.set("gp", c.gp.slice(0, GAIN_PTS_MAX));
        if (c.mute) cm.set("mute", true);
        if (c.spot) cm.set("spot", true);
        if (c.warp) {
          cm.set("warp", warpValue({ on: true, mode: c.warp.mode, transpose: 0, formants: false }));
          cm.set("wb", c.warp.wb);
          for (const w of c.warp.wm) cm.set(`wm:${w.f}`, w.b);
        }
        grow(300);
      }
      for (const l of t.auto) lane(id, d, l);
    });
    const masterId = this.masterId();
    const master = masterId ? this.trackNode(masterId) : void 0;
    if (spec.master && master) {
      master.data.set("volumeDb", spec.master.volumeDb);
      writeFx(this.fxNode(master.id) ?? master.data, spec.master.fx, Math.max(-1, ...readFx(master.data).map((s) => s.pos)) + 1);
      for (const l of spec.master.auto) lane(master.id, master.data, l);
    }
    for (const m of spec.markers) {
      this.putMarker(newId(), Math.max(0, Math.round(m.tick)), m.name);
      grow(80);
    }
    this.doc.commit();
    return ids.map((x) => x.id);
  }
  // ---------- Picture track ----------
  video() {
    return peer.or(peer.video, this.meta.get("video"), null);
  }
  /**
   * The timecode at the song's start (Project Settings), for time stamps
   * (bwf.ts) and Spot to Original Time Stamp: with a picture, the picture's
   * (Spot Video moves it), else the one set here, 00:00:00:00 by default.
   * `frames` count at the rate's nominal frames per second and can have a
   * fraction (a picture placed between frames).
   */
  startTc() {
    const v = this.video();
    if (v) {
      const rate = this.videoRate();
      return { frames: v.tc - this.videoAt() * rate.fps, rate, fromPicture: true };
    }
    const s = peer.or(peer.startTc, this.meta.get("startTc"), null);
    return s ? { frames: s[0], rate: nearestRate(s[1], s[2]), fromPicture: false } : { frames: 0, rate: nearestRate(25), fromPicture: false };
  }
  /** Seconds since midnight at the song's start (a BWF time stamp's clock). Timecode at 29.97 and 23.976 runs slow, as Pro Tools counts it. */
  startSeconds() {
    const s = this.startTc(), day = nominal(s.rate.fps) * 86400;
    return (s.frames % day + day) % day / s.rate.fps;
  }
  setStartTc(frames, rate) {
    this.meta.set("startTc", [Math.max(0, Math.round(frames)), rate.fps, rate.df]);
    this.doc.commit();
  }
  videoRate() {
    const r = peer.or(peer.videoRate, this.meta.get("videoRate"), null);
    return r ? nearestRate(r[0], r[1]) : RATES[0].rate;
  }
  /** Where the picture's first frame plays, in seconds of the song. */
  videoAt() {
    return Math.max(0, peer.or(peer.num, this.meta.get("videoAt"), 0));
  }
  /** Cuts in the picture, in seconds of the video, once found for this video. */
  videoCuts() {
    const v = this.video(), c = peer.or(peer.videoCuts, this.meta.get("videoCuts"), null);
    return v && c && c.id === v.id ? c.at : [];
  }
  /** Adds or replaces the project's video (null removes the picture track). One undo step. */
  setVideo(v, rate) {
    if (!v) {
      for (const k of ["video", "videoRate", "videoAt", "videoCuts", "videoCopy", "videoVersions", "videoLock", "videoGuide", "videoPops"]) this.meta.delete(k);
    } else {
      this.meta.set("video", v);
      if (rate) this.meta.set("videoRate", [rate.fps, rate.df]);
      for (const k of ["videoCuts", "videoCopy"]) this.meta.delete(k);
    }
    this.doc.commit();
  }
  /** The same cut with new numbers (a code picture's length or size after an edit): its marks and copy stay. */
  updateVideo(v) {
    if (this.video()?.id !== v.id) return;
    this.meta.set("video", v);
    this.doc.commit();
  }
  /** A code picture's text (./codePicture.ts), one per cut, kept in the project. */
  videoCodeText(id) {
    const t = this.doc.getMap("pictureCode").get(id);
    return t instanceof LoroText ? t : null;
  }
  videoCode(id) {
    return this.videoCodeText(id)?.toString() ?? null;
  }
  /** Writes a code picture's text as the smallest edit from what's there, so the history keeps only what changed. */
  setVideoCode(id, text, quiet = false) {
    const t = this.doc.getMap("pictureCode").getOrCreateContainer(id, new LoroText());
    if (t.toString() === text) return;
    t.update(text, { timeoutMs: 2e3 });
    if (quiet) this.doc.setNextCommitOrigin("found");
    this.doc.commit();
  }
  /** The shared copy of the project's video, if someone shared one. */
  videoCopy() {
    const v = this.video(), c = peer.or(peer.videoCopy, this.meta.get("videoCopy"), null);
    return v && c && c.id === v.id ? c : null;
  }
  /** Share Copy (with the copy) or Stop Sharing (null). */
  setVideoCopy(c) {
    if (c && this.video()?.id !== c.id) return;
    if (c) this.meta.set("videoCopy", c);
    else this.meta.delete("videoCopy");
    this.doc.commit();
  }
  /** Every cut of the picture, oldest first, the playing one as it is now. */
  videoVersions() {
    const v = this.video();
    if (!v) return [];
    const all = peer.or(peer.videoVersions, this.meta.get("videoVersions"), []);
    const now = { v, cuts: this.videoCuts().length ? this.videoCuts() : null, copy: this.videoCopy() };
    return all.some((x) => x.v.id === v.id) ? all.map((x) => x.v.id === v.id ? now : x) : [...all, now];
  }
  /** Replace with New Cut: `v` plays from now on and the cut before it stays in the list. One undo step. */
  addVideoVersion(v, rate) {
    const all = this.videoVersions().slice(-49);
    this.meta.set("videoVersions", [...all, { v, cuts: null, copy: null }]);
    this.meta.set("video", v);
    if (rate) this.meta.set("videoRate", [rate.fps, rate.df]);
    for (const k of ["videoCuts", "videoCopy"]) this.meta.delete(k);
    this.doc.commit();
  }
  /** Plays another cut from the list, with its own cut marks and shared copy. One undo step. */
  useVideoVersion(id) {
    const all = this.videoVersions(), to = all.find((x) => x.v.id === id);
    if (!to || to.v.id === this.video()?.id) return;
    this.meta.set("videoVersions", all);
    this.meta.set("video", to.v);
    if (to.cuts) this.meta.set("videoCuts", { id: to.v.id, at: to.cuts });
    else this.meta.delete("videoCuts");
    if (to.copy) this.meta.set("videoCopy", to.copy);
    else this.meta.delete("videoCopy");
    this.doc.commit();
  }
  /** Lock: the picture can't be moved or re-timed until it is unlocked (Spot Video, frame rate). Shared. */
  videoLocked() {
    return peer.or(peer.bool, this.meta.get("videoLock"), false);
  }
  setVideoLocked(on) {
    if (on) this.meta.set("videoLock", true);
    else this.meta.delete("videoLock");
    this.doc.commit();
  }
  /** The track with the playing video's own sound, while it is still in the song. */
  videoGuide() {
    const v = this.video(), g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    return v && g && g.id === v.id && this.tracks().some((t) => t.id === g.track) ? g.track : null;
  }
  setVideoGuide(track) {
    const v = this.video();
    if (!v) return;
    const was = this.pictureGuide();
    if (was && was !== track) {
      for (const c of this.clips()) if (c.span.t === was) this.clip(c.id)?.set("spot", true);
    }
    this.meta.set("videoGuide", { id: v.id, track });
    this.doc.commit();
  }
  /** The track with a video's own sound, of this cut or an earlier one, while it is still in the song. */
  pictureGuide() {
    const g = peer.or(peer.videoGuide, this.meta.get("videoGuide"), null);
    return this.video() && g && this.tracks().some((t) => t.id === g.track) ? g.track : null;
  }
  setVideoRate(r) {
    this.meta.set("videoRate", [r.fps, r.df]);
    this.doc.commit();
  }
  /** Set Picture Timecode: the picture's first frame is timecode `tc` (a frame count). Nothing moves. */
  setVideoTc(tc) {
    const v = this.video();
    if (!v) return;
    this.meta.set("video", { ...v, tc: Math.max(0, Math.round(tc)) });
    this.doc.commit();
  }
  /** The track holding the head and tail pops, while it is in the song. */
  videoPops() {
    const p = peer.or(peer.videoPops, this.meta.get("videoPops"), null);
    return this.video() && p && this.tracks().some((t) => t.id === p.track) ? p.track : null;
  }
  setVideoPops(track) {
    this.meta.set("videoPops", { track });
    this.doc.commit();
  }
  setVideoAt(seconds) {
    this.meta.set("videoAt", Math.max(0, seconds));
    this.doc.commit();
  }
  setVideoCuts(id, at) {
    if (this.video()?.id !== id) return;
    this.doc.commit();
    this.meta.set("videoCuts", { id, at: at.slice(0, MAX_CUTS).map((x) => Math.round(x * 1e6) / 1e6) });
    this.doc.commit({ origin: "found" });
  }
  /** The time signature (n beats of 1/d). Clips keep their times; bars and the grid follow (as in Live). */
  setSig(n, d) {
    if (this.shut("tempo")) return;
    this.meta.set("sig", [Math.min(32, Math.max(1, Math.round(n))), d]);
    this.doc.commit();
  }
  /** Sets tracks to Bars or Time (Track.timebase). */
  setTimebase(ids, tb) {
    ids = this.open(ids);
    for (const id of ids) {
      const n = this.trackNode(id);
      if (n && n.data.get("kind") === "audio") n.data.set("tb", tb);
    }
    this.doc.commit();
  }
  /**
   * The tempo at tick `at` (the song's start by default): the tempo point in
   * force there, or the project's tempo before the first point. Clips, take
   * copies and automation on Bars tracks and sections stay on their bars; on
   * Time tracks (Track.timebase), clips spotted to the picture and locked
   * sections keep their time, as the picture does (it is placed in seconds),
   * so a tempo change can't slide the sound off the picture. One commit, so
   * one undo puts them all back.
   */
  setTempo(bpm, at = 0) {
    if (this.shut("tempo")) return;
    const next = Math.min(MAX_BPM, Math.max(MIN_BPM, bpm));
    const p = this.tempoMap().points.filter((x) => x.tick <= at).at(-1);
    if (p) return this.editTempo([{ id: p.id, bpm: next }]);
    if (next === this.bpm()) return;
    this.retempo(() => this.meta.set("bpm", next));
  }
  /**
   * Adds, moves or changes tempo points (an id to change one, none for a new
   * one) and removes others, keeping what keeps its time there. One commit.
   * Returns the new points' ids.
   */
  editTempo(put, remove = []) {
    if (this.shut("tempo")) return [];
    const tm = this.doc.getMap("tempo"), map = this.tempoMap(), made = [];
    for (const e of put) if (!e.id && !Number.isFinite(e.tick)) throw new Error("A new tempo point needs a tick.");
    return this.retempo(() => {
      for (const id of remove) tm.delete(id);
      for (const e of put) {
        const was = e.id ? map.points.find((p) => p.id === e.id) : void 0;
        if (e.id && !was) continue;
        const tick = Math.max(1, Math.round(e.tick ?? was.tick)), bpm = Math.min(MAX_BPM, Math.max(MIN_BPM, e.bpm ?? was?.bpm ?? map.bpmAt(tick)));
        const id = e.id ?? newId();
        tm.set(id, [tick, Math.round(bpm * 100) / 100, e.ramp ?? was?.ramp ? 1 : 0]);
        if (!e.id) made.push(id);
      }
    }, made);
  }
  /** Time signature changes: put [bar, n, d] (an id to change one), remove ids. Clips keep their ticks; bars follow. */
  editSigs(put, remove = []) {
    if (this.shut("tempo")) return;
    const sm = this.doc.getMap("sigs");
    for (const id of remove) sm.delete(id);
    for (const e of put) {
      const same = this.tempoMap().sigs.find((x) => x.bar === e.bar && x.id !== e.id);
      if (same) sm.delete(same.id);
      sm.set(e.id ?? newId(), [Math.max(1, Math.round(e.bar)), Math.min(32, Math.max(1, Math.round(e.n))), e.d]);
    }
    this.doc.commit();
  }
  /** Runs a tempo edit, then moves what keeps its time to the same time under the new map. Commits. */
  retempo(edit, out) {
    const old = this.tempoMap();
    edit();
    const next = this.tempoMap();
    if (next.sig() !== old.sig()) this.keepTimes(old, next);
    this.doc.commit();
    return out;
  }
  /**
   * After a tempo change from map `old` to `next`: moves what keeps its time
   * (Time tracks' clips, take copies and automation, spotted and guide clips,
   * locked sections) to the tick that is the same time under `next`. Clips
   * also get their exact frame (Clip.tf). Doesn't commit.
   */
  keepTimes(old, next) {
    const to = (t) => Math.max(0, Math.round(next.tickAt(old.frameAt(t))));
    const hash = this.mapHash(next), oldHash = this.mapHash(old);
    const guide = this.pictureGuide();
    const timed = new Set(this.tracks().filter((t) => t.timebase === "time" || t.id === guide).map((t) => t.id));
    for (const c of this.clips()) {
      if (!c.spot && !timed.has(c.span.t)) continue;
      const f = c.tf && c.tf[0] === c.span.s && c.tf[2] === oldHash ? c.tf[1] : Math.round(old.frameAt(c.span.s));
      const s = Math.max(0, Math.round(next.tickAt(f)));
      const m = this.clip(c.id);
      m?.set("span", this.stored(c.id, { ...c.span, s }));
      m?.set("tf", [s, Math.max(0, f), hash]);
    }
    for (const t of this.tracks()) {
      if (!timed.has(t.id)) continue;
      const d = this.trackNode(t.id).data;
      for (const c of t.comps) d.set(`cmp:${c.id}`, { s: to(c.s), e: to(c.e), lane: c.lane, at: c.at });
    }
    if (timed.size) this.settleAuto();
    const pts = this.doc.getMap("autoPts");
    for (const id of pts.keys()) {
      const p = peer.valid(peer.autoPt, pts.get(id), `automation point ${id}`);
      const d = this.shiftOf(id);
      if (p && timed.has(p[0].slice(0, p[0].lastIndexOf("/")))) pts.set(id, [p[0], to(p[1] + d) - d, p[2], p[3] ?? 0]);
    }
    for (const m of this.markers()) if (m.time) this.moveMarker(m, to(m.tick));
    if (this.video()) this.shiftComments(to);
    else this.shiftComments(to, [...timed]);
  }
  /** Marks clips spotted to the picture (see Clip.spot). */
  setSpotted(ids) {
    for (const id of ids) this.clip(id)?.set("spot", true);
    this.doc.commit();
  }
}
const warpValue = (w) => [w.on, w.mode, w.transpose, w.formants];
function readWarp(v) {
  const w = peer.or(peer.warp, v, null);
  return w ? { on: w[0], mode: WARP_MODES.some((x) => x.id === w[1]) ? w[1] : "complex", transpose: w[2], formants: w[3] } : null;
}
function readProc(v) {
  const pv = peer.or(peer.proc, v, null);
  return pv && pv.on <= pv.steps.length ? pv : null;
}
function readOffers(c) {
  const offers = peer.or(peer.soundOffers, c.get("offers"), []);
  if (!offers.length) return {};
  const on = c.get("offerOn");
  return { offers, offerOn: typeof on === "string" && offers.some((x) => x.id === on) ? on : offers[0].id };
}
const markersOf = (m) => readMarkers(m.keys().map((k) => [k, m.get(k)]));
function readFx(d) {
  const out = [];
  for (const k of d.keys()) {
    if (!k.startsWith("fx:")) continue;
    const m = d.get(k);
    if (!(m instanceof LoroMap) || m.get("deleted")) continue;
    const params = {};
    for (const pk of m.keys()) {
      if (!pk.startsWith("p:")) continue;
      const v = peer.or(peer.unit, m.get(pk), null);
      if (v !== null) params[pk.slice(2)] = v;
    }
    out.push({
      key: k.slice(3),
      plugin: peer.or(peer.str, m.get("plugin"), ""),
      name: peer.or(peer.str, m.get("name"), ""),
      vendor: peer.or(peer.str, m.get("vendor"), ""),
      format: peer.or(peer.str, m.get("format"), ""),
      bypass: !!m.get("bypass"),
      state: peer.or(peer.str, m.get("state"), null),
      stateHash: peer.or(peer.sha256, m.get("sh"), null),
      by: peer.or(peer.str, m.get("by"), ""),
      pos: peer.or(peer.num, m.get("pos"), 0),
      params,
      info: peer.or(peer.paramInfo, m.get("info"), null),
      rack: peer.or(peer.str, m.get("rack"), null),
      look: { kind: peer.or(peer.str, m.get("kind"), null), knobs: peer.or(peer.knobs, m.get("knobs"), null) },
      preset: peer.or(peer.presetRef, m.get("preset"), null),
      folded: !!m.get("folded"),
      ...m.get("inst") === true ? { inst: true } : {},
      ...m.get("kit") === true ? { kit: true, pads: { mute: peer.or(peer.keys, m.get("padMute"), []), solo: peer.or(peer.keys, m.get("padSolo"), []) } } : {},
      was: peer.or(peer.surfWas, m.get("was"), null),
      ...m.get("offers") !== void 0 ? { offers: peer.or(peer.soundOffers, m.get("offers"), []), padOn: peer.or(peer.padOn, m.get("padOn"), {}) } : {}
    });
  }
  const legacy = out.length ? null : peer.or(peer.legacyFx, d.get("fx"), null);
  if (legacy) return legacy.map((s, i) => ({ ...s, stateHash: null, pos: i, params: {}, info: null, rack: null, look: { kind: null, knobs: null }, preset: null, folded: false, was: null }));
  for (const s of out) {
    const r = s.rack ? d.get(`rack:${s.rack}`) : null;
    if (s.rack && (!(r instanceof LoroMap) || r.get("deleted"))) s.rack = null;
  }
  out.sort((a, b) => a.pos - b.pos || (a.key < b.key ? -1 : 1));
  const chain = [];
  for (const s of out) {
    if (chain.includes(s)) continue;
    chain.push(...s.rack ? out.filter((x) => x.rack === s.rack) : [s]);
  }
  return chain;
}
function readRacks(d) {
  const fx = readFx(d);
  const ids = [...new Set(fx.map((s) => s.rack).filter((r) => !!r))];
  return ids.map((id) => {
    const m = d.get(`rack:${id}`);
    const members = new Set(fx.filter((s) => s.rack === id).map((s) => s.key));
    const macros = Array.from({ length: MACROS }, (_, n) => ({
      v: peer.or(peer.unit, m.get(`mv:${n}`), 0),
      name: peer.or(peer.str, m.get(`mn:${n}`), null),
      maps: []
    }));
    for (const k of m.keys()) {
      if (!k.startsWith("map:")) continue;
      const a = k.indexOf(":", 4), b = k.indexOf(":", a + 1);
      const n = Number(k.slice(4, a)), slot = k.slice(a + 1, b), r = peer.or(peer.range, m.get(k), null);
      if (a <= 4 || b < 0 || !macros[n] || !members.has(slot) || !r) continue;
      macros[n].maps.push({ slot, param: k.slice(b + 1), min: r[0], max: r[1] });
    }
    return {
      id,
      name: peer.or(peer.str, m.get("name"), "Rack"),
      bypass: !!m.get("bypass"),
      folded: !!m.get("folded"),
      showMacros: m.get("macros") !== false,
      showDevices: m.get("devices") !== false,
      macroCount: Math.max(0, Math.min(MACROS, Math.round(peer.or(peer.num, m.get("mc"), 0)))),
      macros,
      preset: peer.or(peer.presetRef, m.get("preset"), null)
    };
  });
}
export {
  AUTO_PTS_MAX,
  CC_POINTS_MAX,
  DEFAULT_FADE_FRAMES,
  GAIN_PTS_MAX,
  MACROS,
  MAIN_OUT,
  MAX_CUTS,
  MAX_FX_INFO,
  MAX_FX_STATE,
  MAX_REPEATS,
  MAX_RETURNS,
  MIDI_BPM,
  MIDI_WARP,
  Model,
  NOTES_MAX,
  NOTES_PER_CLIP_MAX,
  NOTE_LEN_MAX,
  PPQ,
  Points,
  SEND_OFF_DB,
  Sorted,
  TRACK_ROLES,
  WARP_MODES,
  autoClamp,
  autoRef,
  autoValueAt,
  bendOf,
  clipColor,
  fadeGain,
  fitsTrack,
  fxOff,
  gainLineDb,
  holdsClips,
  instrumentOf,
  isCcLane,
  isWarped,
  macroValue,
  markersOf,
  newId,
  noteValue,
  notesIn,
  playedIn,
  presetOf,
  procAt,
  readCcPts,
  readNote,
  readWarp,
  returnLetter,
  samePreset,
  sendKey,
  shapeCode,
  takeNotes,
  tidyGainPts,
  versionLabel,
  warpValue
};
