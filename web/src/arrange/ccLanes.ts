// Controller lanes on MIDI clips (Leo 2026-11-28, pick 2: "pitch bend, mod wheel and CC lanes under the roll").
// A clip keeps one key per lane, `cc:<lane>` = points [source tick, 0..1] sorted by tick: straight lines between
// points, flat before the first and after the last. Lanes: "pb" pitch bend (0.5 is the middle), "at" channel
// pressure, "1".."119" control changes. They play only through the track's instrument (the test tone ignores
// them): Engine.fill samples each lane into controller changes where its 7-bit (14-bit for pitch bend) value
// changes, at most one every 2 ms, and the engine chases each lane's value when playback jumps.

export type CcPt = [tick: number, v: number];
export type CcLanes = Record<string, CcPt[]>;

export const CC_POINTS_MAX = 4000;

/** The lanes the roll offers by name, in its picker's order; any other CC is "CC <n>". */
export const CC_NAMED: { id: string; name: string }[] = [
  { id: "pb", name: "Pitch Bend" },
  { id: "1", name: "Mod Wheel" },
  { id: "11", name: "Expression" },
  { id: "64", name: "Sustain" },
  { id: "7", name: "Volume" },
  { id: "10", name: "Pan" },
  { id: "74", name: "Brightness" },
  { id: "2", name: "Breath" },
  { id: "at", name: "Pressure" },
];

export const ccName = (id: string) => CC_NAMED.find((x) => x.id === id)?.name ?? `CC ${id}`;
const SHORT: Record<string, string> = { pb: "Bend", "1": "Mod", "11": "Expr", "64": "Sustain", "7": "Volume", "10": "Pan", "74": "Bright", "2": "Breath", at: "Press" };
/** The name on the roll's lane (44 px). */
export const ccShort = (id: string) => SHORT[id] ?? `CC ${id}`;
/** A lane id is pb, at or a control change 0-119 (120-127 are channel mode messages). */
export const isCcLane = (id: string) => id === "pb" || id === "at" || (/^\d{1,3}$/.test(id) && +id >= 0 && +id <= 119);
/** Where a new lane starts: pitch bend in the middle, Volume and Expression full, Pan centered, the rest at 0. */
export const ccRest = (id: string) => (id === "pb" || id === "10" ? 0.5 : id === "7" || id === "11" ? 1 : 0);
/** Shown value: pitch bend −100..100, the rest 0..127. */
export const ccShown = (id: string, v: number) => (id === "pb" ? `${Math.round((v - 0.5) * 200)}` : `${Math.round(v * 127)}`);

/** A lane's points as stored, cleaned: finite, ticks ≥ 0, values clamped, sorted, at most CC_POINTS_MAX. */
export function readCcPts(v: unknown): CcPt[] | null {
  if (!Array.isArray(v)) return null;
  const pts: CcPt[] = [];
  for (const p of v) {
    if (!Array.isArray(p) || p.length < 2 || !Number.isFinite(p[0]) || !Number.isFinite(p[1]) || p[0] < 0) continue;
    pts.push([p[0], Math.min(1, Math.max(0, p[1]))]);
    if (pts.length >= CC_POINTS_MAX) break;
  }
  pts.sort((a, b) => a[0] - b[0]);
  return pts.length ? pts : null;
}

/** A lane's value at a source tick. */
export function ccAt(pts: CcPt[], t: number): number {
  if (!pts.length) return 0;
  if (t <= pts[0][0]) return pts[0][1];
  for (let i = 1; i < pts.length; i++) {
    if (t < pts[i][0]) {
      const [t0, v0] = pts[i - 1], [t1, v1] = pts[i];
      return t1 > t0 ? v0 + ((v1 - v0) * (t - t0)) / (t1 - t0) : v1;
    }
  }
  return pts[pts.length - 1][1];
}

const steps = (id: string) => (id === "pb" ? 16383 : 127);
/** The MIDI bytes for a lane's value. */
export function ccBytes(id: string, v: number): [status: number, d1: number, d2: number] {
  const q = Math.round(Math.min(1, Math.max(0, v)) * steps(id));
  if (id === "pb") return [0xe0, q & 0x7f, q >> 7];
  if (id === "at") return [0xd0, q, 0];
  return [0xb0, +id, q];
}

export type CcEvent = { t: number; st: number; d1: number; d2: number };

/**
 * A lane's controller changes for lane-local source ticks [a, b): its value at a, then one where the quantized
 * value changes, no two closer than minDt ticks (the last step of a line always lands on its value).
 */
function laneEvents(id: string, pts: CcPt[], a: number, b: number, minDt: number, out: CcEvent[]) {
  if (b <= a || !pts.length) return;
  const n = steps(id), q = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * n);
  let last = -1, lastAt = -1;
  const put = (t: number, v: number) => {
    const k = q(v);
    if (k === last) return;
    last = k;
    const [st, d1, d2] = ccBytes(id, v);
    // Too close to this lane's last change: the newer value takes its place.
    if (lastAt >= 0 && t - out[lastAt].t < minDt) { out[lastAt] = { ...out[lastAt], d1, d2 }; return; }
    lastAt = out.push({ t, st, d1, d2 }) - 1;
  };
  put(a, ccAt(pts, a));
  for (let i = 1; i < pts.length; i++) {
    const [t0, v0] = pts[i - 1], [t1, v1] = pts[i];
    if (t1 <= a || t0 >= b) continue;
    if (t1 === t0 || v0 === v1) { if (t1 >= a && t1 < b) put(t1, v1); continue; }
    const k = Math.abs(q(v1) - q(v0)), m = Math.max(1, Math.min(k, Math.floor((t1 - t0) / minDt)));
    for (let j = 1; j <= m; j++) {
      const t = t0 + ((t1 - t0) * j) / m;
      if (t > a && t < b) put(t, v0 + ((v1 - v0) * j) / m);
    }
  }
}

/**
 * Every lane's changes in a clip's source ticks [a, b), in tick order, the clip's loop (`ml`) applied as for its
 * notes: each pass starts with each lane's value there. minDt: the closest two changes of a lane may be, in ticks.
 */
export function ccEvents(c: { cc?: CcLanes; ml?: [number, number] }, a: number, b: number, minDt: number): CcEvent[] {
  const out: CcEvent[] = [];
  if (!c.cc) return out;
  for (const [id, pts] of Object.entries(c.cc)) {
    if (!c.ml) { laneEvents(id, pts, a, b, minDt, out); continue; }
    const [ls, ll] = c.ml;
    if (ll <= 0) continue;
    // Before the loop starts (a clip trimmed to start ahead of it) the lane plays as written.
    if (a < ls) laneEvents(id, pts, a, Math.min(b, ls), minDt, out);
    for (let k = Math.max(0, Math.floor((a - ls) / ll)); ls + k * ll < b; k++) {
      const w0 = Math.max(a, ls + k * ll), w1 = Math.min(b, ls + (k + 1) * ll), off = k * ll;
      const part: CcEvent[] = [];
      laneEvents(id, pts, w0 - off, w1 - off, minDt, part);
      for (const e of part) out.push({ ...e, t: e.t + off });
    }
  }
  return out.sort((x, y) => x.t - y.t);
}

/**
 * A drawn stroke thinned to the points that matter (Ramer-Douglas-Peucker): a point stays when the line without
 * it would be off by more than tol in value. Sorted by tick, one point a tick.
 */
export function thinCc(pts: CcPt[], tol = 0.5 / 127): CcPt[] {
  const p = [...pts].sort((a, b) => a[0] - b[0]).filter((x, i, a) => i === a.length - 1 || a[i + 1][0] !== x[0]);
  if (p.length < 3) return p;
  const keep = new Uint8Array(p.length);
  keep[0] = keep[p.length - 1] = 1;
  const stack: [number, number][] = [[0, p.length - 1]];
  while (stack.length) {
    const [i, j] = stack.pop()!;
    let far = -1, worst = tol;
    for (let k = i + 1; k < j; k++) {
      const u = (p[k][0] - p[i][0]) / (p[j][0] - p[i][0]), d = Math.abs(p[i][1] + (p[j][1] - p[i][1]) * u - p[k][1]);
      if (d > worst) { worst = d; far = k; }
    }
    if (far >= 0) { keep[far] = 1; stack.push([i, far], [far, j]); }
  }
  return p.filter((_, i) => keep[i]);
}
