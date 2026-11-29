// Comparing two cuts of the picture, frame by frame, and finding the 2-pop's
// flash (picture research 2026-10-29, picks 1 and 3). Works on the frame
// fingerprints ./video-worker.ts keeps (16×9 brightness per frame), so the
// files are read once and nothing leaves the computer.
//
// The comparison finds, for each stretch of the new cut, the stretch of the
// old cut it shows: from a frame in the middle of a stretch it looks for the
// old frames that look the same, then walks out frame by frame while they
// still agree. What's left over is looked at the same way, until every frame
// of the new cut is either matched (a run) or new picture. Old frames no run
// shows were taken out. The runs that keep their order are the cut's spine;
// the others moved. Brightness is evened out first, so a regrade between cuts
// still matches.

import type { Model } from "./model";
import type { Prints } from "./video-worker";

/** A fingerprint's bytes (video-worker.ts PRINT: 16×9); not imported, so the command line can load this without the worker. */
const PRINT = 16 * 9;

/** A stretch of the new cut, frames [n0, n0 + len), showing old frames [o0, o0 + len). */
export type Run = { n0: number; o0: number; len: number; moved: boolean };
export type Comparison = {
  runs: Run[];
  /** New frames no old frame looks like: new picture. */
  added: { n0: number; len: number }[];
  /** Old frames the new cut doesn't show. */
  removed: { o0: number; len: number }[];
  oldFrames: number; newFrames: number;
};

/** Fingerprints by frame number (from the picture's first frame), evened out for brightness, with each frame's mean. */
type Frames = { n: number; norm: Uint8Array; mean: Uint8Array; coarse: Uint8Array; has: Uint8Array; motion: Float32Array };

const COARSE = 6; // 3×2 regions
/**
 * Two frames are the same picture (re-encoded, regraded) below CLOSE; up to
 * SAME only when nothing nearer fits (./same), so a slow shot doesn't match
 * itself a few frames off. Different shots are well above SAME.
 */
const CLOSE = 4.5, SAME = 12;

function frames(p: Prints, fps: number): Frames {
  const count = p.at.length;
  let n = 0;
  for (let i = 0; i < count; i++) n = Math.max(n, Math.round(p.at[i] * fps) + 1);
  n = Math.min(n, 60 * 60 * 24 * 61);
  const norm = new Uint8Array(n * PRINT), mean = new Uint8Array(n), coarse = new Uint8Array(n * COARSE), has = new Uint8Array(n);
  for (let i = 0; i < count; i++) {
    const f = Math.round(p.at[i] * fps);
    if (f < 0 || f >= n) continue;
    const src = p.data.subarray(i * PRINT, (i + 1) * PRINT);
    let sum = 0;
    for (let k = 0; k < PRINT; k++) sum += src[k];
    const m = sum / PRINT;
    let vr = 0;
    for (let k = 0; k < PRINT; k++) vr += (src[k] - m) ** 2;
    // Not stretched past a sixteenth of the range: in a flat frame (fog, a dark room) grain and compression would read as picture.
    const sd = Math.max(16, Math.sqrt(vr / PRINT));
    const o = f * PRINT;
    for (let k = 0; k < PRINT; k++) norm[o + k] = Math.max(0, Math.min(255, Math.round(128 + ((src[k] - m) / sd) * 40)));
    mean[f] = Math.round(m);
    has[f] = 1;
    // 3×2 regions of the evened-out picture, for a quick first look.
    for (let r = 0; r < COARSE; r++) {
      const rx = r % 3, ry = Math.floor(r / 3);
      let s = 0, c = 0;
      for (let y = ry * 4; y < Math.min(9, ry * 4 + 5); y++) for (let x = Math.floor((rx * 16) / 3); x < Math.floor(((rx + 1) * 16) / 3); x++) { s += norm[o + y * 16 + x]; c++; }
      coarse[f * COARSE + r] = Math.round(s / c);
    }
  }
  // A frame the reader skipped borrows the one before, so a gap never reads as a change.
  for (let f = 1; f < n; f++) if (!has[f] && has[f - 1]) {
    norm.copyWithin(f * PRINT, (f - 1) * PRINT, f * PRINT);
    coarse.copyWithin(f * COARSE, (f - 1) * COARSE, f * COARSE);
    mean[f] = mean[f - 1];
    has[f] = 2;
  }
  const F: Frames = { n, norm, mean, coarse, has, motion: new Float32Array(n) };
  // How much each frame differs from the closer of its neighbours.
  for (let f = 0; f < n; f++) F.motion[f] = Math.min(f > 0 ? dist(F, f, F, f - 1) : 255, f + 1 < n ? dist(F, f, F, f + 1) : 255);
  return F;
}
/**
 * New frame i shows old frame j: they look the same, or alike and closer than
 * the old frames either side (a heavily compressed copy of a slow shot).
 */
function same(a: Frames, i: number, b: Frames, j: number): boolean {
  const d = dist(a, i, b, j);
  if (d < CLOSE) return true;
  if (d >= SAME) return false;
  return d < a.motion[i] * 0.5 || d <= Math.min(dist(a, i, b, j - 1), dist(a, i, b, j + 1)) + 0.25;
}

function dist(a: Frames, i: number, b: Frames, j: number): number {
  if (i < 0 || j < 0 || i >= a.n || j >= b.n || !a.has[i] || !b.has[j]) return 255;
  let d = 0;
  const oa = i * PRINT, ob = j * PRINT;
  for (let k = 0; k < PRINT; k++) d += Math.abs(a.norm[oa + k] - b.norm[ob + k]);
  return d / PRINT + 0.15 * Math.abs(a.mean[i] - b.mean[j]);
}

/** How far new frames [from, to) around `mid` agree with old frames `delta` on: the matched stretch. One frame that differs ends it (a flash is a change). */
function walk(a: Frames, b: Frames, mid: number, delta: number, from: number, to: number): [number, number, number] {
  let s = mid, e = mid + 1;
  while (s > from && same(a, s - 1, b, s - 1 + delta)) s--;
  while (e < to && same(a, e, b, e + delta)) e++;
  // How alike they are on the way, at up to 24 frames: the closer of two shifts that match as far is the right one.
  let d = 0, k = 0;
  for (let j = s; j < e; j += Math.max(1, Math.floor((e - s) / 24))) { d += dist(a, j, b, j + delta); k++; }
  return [s, e, d / k];
}

/**
 * Compares the cut the audio follows (`old`) with a new one. `newCuts` (cut
 * marks of the new cut, in seconds) only decide where to start looking.
 */
export function compareCuts(oldPrints: Prints, newPrints: Prints, fps: number, newCuts: number[] = []): Comparison {
  const A = frames(newPrints, fps), B = frames(oldPrints, fps);
  const runs: { n0: number; o0: number; len: number }[] = [];
  const added: { n0: number; len: number }[] = [];
  // Ranges of the new cut still to place, leftmost first.
  const bounds = [0, ...newCuts.map((t) => Math.round(t * fps)).filter((f) => f > 0 && f < A.n), A.n];
  const todo: [number, number][] = [];
  for (let i = 0; i + 1 < bounds.length; i++) if (bounds[i + 1] > bounds[i]) todo.push([bounds[i], bounds[i + 1]]);
  const deltaNear = (at: number) => {
    let best: { d: number; gap: number } | null = null;
    for (const r of runs) {
      const gap = at < r.n0 ? r.n0 - at : at >= r.n0 + r.len ? at - (r.n0 + r.len) + 1 : 0;
      if (!best || gap < best.gap) best = { d: r.o0 - r.n0, gap };
    }
    return best?.d ?? 0;
  };
  let guard = 0;
  while (todo.length && guard++ < 20000) {
    todo.sort((x, y) => x[0] - y[0]);
    const [from, to] = todo.shift()!;
    const mid = Math.floor((from + to) / 2);
    if (!A.has[mid]) { added.push({ n0: from, len: to - from }); continue; }
    // Old frames that look like the middle one: a quick look by region, then the whole fingerprint.
    const cands: { j: number; d: number }[] = [];
    const ca = mid * COARSE;
    for (let j = 0; j < B.n; j++) {
      if (!B.has[j]) continue;
      let ok = true;
      for (let r = 0; r < COARSE && ok; r++) ok = Math.abs(A.coarse[ca + r] - B.coarse[j * COARSE + r]) < 14;
      if (!ok) continue;
      if (same(A, mid, B, j)) cands.push({ j, d: dist(A, mid, B, j) });
    }
    if (!cands.length) { splitAdded(from, to, mid); continue; }
    cands.sort((x, y) => x.d - y.d);
    const near = deltaNear(mid);
    // The longest match wins; a still or black frame matches anywhere, so the neighbours' shift wins when it matches about as far.
    const tried = cands.slice(0, 300);
    const keep = cands.find((c) => c.j - mid === near);
    if (keep && !tried.includes(keep)) tried.push(keep);
    type Got = { delta: number; s: number; e: number; d: number };
    const walks: Got[] = tried.map((c) => { const delta = c.j - mid, [s, e, d] = walk(A, B, mid, delta, from, to); return { delta, s, e, d }; });
    const longest = Math.max(...walks.map((w) => w.e - w.s));
    // Of the shifts that match about as far as the longest, the closest match; the neighbours' shift when it is as close (a still frame matches anywhere).
    const far = walks.filter((w) => w.e - w.s >= longest * 0.9);
    const closest = Math.min(...far.map((w) => w.d));
    const kept = far.find((w) => w.delta === near && w.d <= closest + 0.5);
    const pick = kept ?? far.reduce((x, y) => (y.d < x.d - 1e-9 || (Math.abs(y.d - x.d) <= 1e-9 && Math.abs(y.delta - near) < Math.abs(x.delta - near)) ? y : x));
    const len = pick.e - pick.s;
    if (len < Math.min(3, to - from)) { splitAdded(from, to, mid); continue; }
    runs.push({ n0: pick.s, o0: pick.s + pick.delta, len });
    if (pick.s > from) todo.push([from, pick.s]);
    if (pick.e < to) todo.push([pick.e, to]);

    /** Nothing matched around `mid`: one frame each side is new picture, and the rest is looked at again. */
    function splitAdded(f0: number, f1: number, m: number) {
      // Looked at in halves first, so one new shot in a long stretch doesn't make all of it new.
      if (f1 - f0 > 8) {
        const a = Math.max(f0, m - 1), b = Math.min(f1, m + 2);
        added.push({ n0: a, len: b - a });
        if (a > f0) todo.push([f0, a]);
        if (b < f1) todo.push([b, f1]);
      } else added.push({ n0: f0, len: f1 - f0 });
    }
  }
  // Past the cap, what's left is looked at no more: it counts as new picture, so every frame of the new cut is a run or added.
  for (const [f0, f1] of todo) if (f1 > f0) added.push({ n0: f0, len: f1 - f0 });
  runs.sort((x, y) => x.n0 - y.n0);
  // Within a shot the shift can't change: runs a frame or two apart with shifts a frame or two apart (a compressed
  // copy of a slow shot) are one run at the longest one's shift; the few frames between them aren't new picture.
  const merged: (typeof runs[number] & { best: number })[] = [];
  for (const r of runs) {
    const last = merged[merged.length - 1], d = r.o0 - r.n0;
    // The frames between must still look like the old ones at the shift that wins: a flash between two matches is a change.
    const gapFits = () => {
      const use = r.len > last.best ? d : last.o0 - last.n0;
      for (let f = last.n0 + last.len; f < r.n0; f++) if (dist(A, f, B, f + use) >= SAME) return false;
      return true;
    };
    if (last && r.n0 - (last.n0 + last.len) <= 4 && Math.abs(d - (last.o0 - last.n0)) <= 2 && gapFits()) {
      const end = r.n0 + r.len;
      if (r.len > last.best) { last.best = r.len; last.o0 = last.n0 + d; }
      last.len = end - last.n0;
    } else merged.push({ ...r, best: r.len });
  }
  // A slow or still shot matches a frame or two off. A shot that starts (or ends) on a cut in the new picture
  // starts on one in the old, so the shift that lines up the cuts wins.
  const cutAt = (F: Frames, f: number) => f <= 0 || f >= F.n || dist(F, f, F, f - 1) >= SAME;
  for (const r of merged) {
    const score = (k: number) => r.o0 + k < 0 ? -1 : (cutAt(A, r.n0) && cutAt(B, r.o0 + k) ? 1 : 0) + (cutAt(A, r.n0 + r.len) && cutAt(B, r.o0 + k + r.len) ? 1 : 0);
    let shift = 0, top = score(0);
    for (const k of [-1, 1, -2, 2]) { const s = score(k); if (s > top) { top = s; shift = k; } }
    r.o0 += shift;
  }
  for (let i = added.length - 1; i >= 0; i--) {
    const a = added[i];
    if (merged.some((r) => a.n0 >= r.n0 && a.n0 + a.len <= r.n0 + r.len)) added.splice(i, 1);
  }
  // The spine: the most frames whose old places keep their order without overlapping; the rest moved.
  const best = new Float64Array(merged.length), prev = new Int32Array(merged.length).fill(-1);
  for (let i = 0; i < merged.length; i++) {
    best[i] = merged[i].len;
    for (let j = 0; j < i; j++) {
      if (merged[j].o0 + merged[j].len <= merged[i].o0 && best[j] + merged[i].len > best[i]) { best[i] = best[j] + merged[i].len; prev[i] = j; }
    }
  }
  const spine = new Set<number>();
  let at = merged.length ? best.indexOf(Math.max(...best)) : -1;
  while (at >= 0) { spine.add(at); at = prev[at]; }
  const out: Run[] = merged.map((r, i) => ({ n0: r.n0, o0: r.o0, len: r.len, moved: !spine.has(i) }));
  // Added stretches side by side are one.
  added.sort((x, y) => x.n0 - y.n0);
  const adds: { n0: number; len: number }[] = [];
  for (const a of added) {
    const last = adds[adds.length - 1];
    if (last && last.n0 + last.len >= a.n0) last.len = Math.max(last.len, a.n0 + a.len - last.n0);
    else adds.push({ ...a });
  }
  // Old frames no run shows.
  const shown = new Uint8Array(B.n);
  for (const r of out) shown.fill(1, Math.max(0, r.o0), Math.min(B.n, r.o0 + r.len));
  const removed: { o0: number; len: number }[] = [];
  for (let f = 0; f < B.n; f++) {
    if (shown[f]) continue;
    const s = f;
    while (f < B.n && !shown[f]) f++;
    removed.push({ o0: s, len: f - s });
  }
  return { runs: out, added: adds, removed, oldFrames: B.n, newFrames: A.n };
}

/** No changes: one run showing every old frame where it was. */
export function unchanged(c: Comparison): boolean {
  return c.runs.length === 1 && c.runs[0].n0 === 0 && c.runs[0].o0 === 0 && !c.added.length && !c.removed.length;
}

/**
 * The 2-pop's flash: a single frame unlike the frames on both sides of it,
 * which look like each other, within `range` frames of `near` (frames from
 * the picture's first). Plain brightness, as a white flash between two black
 * frames is all brightness. Null when there's none.
 */
export function findFlash(p: Prints, fps: number, near: number, range: number): number | null {
  const rows = new Map<number, number>();
  for (let i = 0; i < p.at.length; i++) rows.set(Math.round(p.at[i] * fps), i);
  const d = (f: number, g: number) => {
    const a = rows.get(f), b = rows.get(g);
    if (a === undefined || b === undefined) return -1;
    let sum = 0;
    for (let k = 0; k < PRINT; k++) sum += Math.abs(p.data[a * PRINT + k] - p.data[b * PRINT + k]);
    return sum / PRINT;
  };
  let best: { f: number; score: number } | null = null;
  for (let f = Math.max(1, near - range); f <= near + range; f++) {
    const before = d(f - 1, f), after = d(f, f + 1), around = d(f - 1, f + 1);
    if (before < 0 || after < 0 || around < 0) continue;
    const a = Math.min(before, after);
    if (a < 30 || around > a * 0.5) continue;
    if (!best || a > best.score) best = { f, score: a };
  }
  return best?.f ?? null;
}

/**
 * Conform (Add New Cut): every clip, automation point, section and comment
 * moves with the picture it was on, from comparison `c` of the cut before
 * with the one playing now. Taken-out picture takes its audio with it; new
 * picture gets silence; moved shots take theirs along. No undo step of its
 * own: the window wraps it in one, `togeda conform` in its run.
 */
export function applyConform(model: Model, c: Comparison) {
  const fps = model.videoRate().fps, at = model.videoAt(), rate = model.rate();
  const secOf = (tick: number) => model.ticksToFrames(tick) / rate;
  const tickOf = (sec: number) => model.framesToTicks(sec * rate);
  // The first whole tick at or after a second: where an edit put on a frame lands (pictureEdit.ts tickAt).
  const tickAt = (sec: number) => Math.ceil(tickOf(sec) - 1e-6);
  const F = (f: number) => tickAt(at + f / fps);
  const spine = c.runs.filter((r) => !r.moved).sort((a, b) => a.n0 - b.n0);
  const moved = c.runs.filter((r) => r.moved).sort((a, b) => a.n0 - b.n0);
  // Comments and sections on a moved shot go where the shot goes.
  const onMoved = <T,>(list: T[], tick: (x: T) => number) => moved.flatMap((r) => {
    const s = F(r.o0), e = F(r.o0 + r.len), to = F(r.n0);
    return list.flatMap((x) => { const t = tick(x); return t >= s && t < e ? [{ x, tick: to + (t - s) }] : []; });
  });
  const notes = onMoved(model.timeComments(), (x) => x.s + model.commentShift(x.id)).map((m) => ({ id: m.x.id, tick: m.tick }));
  const marks = onMoved(model.markers(), (x) => x.tick);
  const end = Math.max(model.songEndTick(), F(c.oldFrames), F(c.newFrames), ...model.markers().map((m) => m.tick)) + tickOf(60);
  // 1. Moved shots' audio waits past the end of the song.
  let hold = end;
  const holds: { n0: number; len: number; at: number; ticks: number }[] = [];
  for (const r of moved) {
    const s = F(r.o0), e = F(r.o0 + r.len);
    model.copySongRange(s, e, hold);
    holds.push({ n0: r.n0, len: r.len, at: hold, ticks: e - s });
    hold += e - s;
  }
  const holdStart = end;
  // 2. From the end back: the old picture's frames between the shots that kept their order go, the new picture's come in.
  let net = 0;
  for (let i = spine.length; i >= 0; i--) {
    const oldA = i === 0 ? 0 : spine[i - 1].o0 + spine[i - 1].len, oldB = i === spine.length ? c.oldFrames : spine[i].o0;
    const newA = i === 0 ? 0 : spine[i - 1].n0 + spine[i - 1].len, newB = i === spine.length ? c.newFrames : spine[i].n0;
    const pos = F(oldA);
    if (oldB > oldA) { const e = F(oldB); model.deleteTime(pos, e); net -= e - pos; }
    if (newB > newA) { const len = tickAt(secOf(pos) + (newB - newA) / fps) - pos; model.insertTime(pos, len); net += len; }
  }
  // 3. Moved shots into their places: in at the new picture's frames, and the room made for them in step 2 goes.
  let drift = net;
  for (const h of holds) {
    const to = F(h.n0), room = F(h.n0 + h.len) - to;
    model.copySongRange(h.at + drift, h.at + drift + h.ticks, to);
    model.deleteTime(to + h.ticks, to + h.ticks + room);
    drift += h.ticks - room;
  }
  // 4. The waiting area goes, and the comments on moved shots land with them.
  if (holds.length) model.deleteTime(holdStart + drift, hold + drift);
  if (notes.length) model.placeComments(notes);
  for (const m of marks) model.setMarker(m.x.id, { tick: m.tick });
}
