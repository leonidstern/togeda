// Automation lanes on the timeline (automation.md section 6): the first on
// its track's own row (Live's A), others in rows under the track; drawing
// them, and editing points with the pointer and keys. Recording (Touch, Latch) is in ./automation.ts; main.tsx
// passes what this needs and routes the lane rows' events here.

import { AUTO_H, AutoRecorder, canHold, fmtAuto, fromFrac, fxTarget, isHeld, lanePts, parseFxTarget, replaceRange, TARGETS, targetName, toFrac, toggleHold, type AutoMode } from "./automation";
import { autoBox, contentY, pinShift, RULER_H, type AutoDraw, type Row, type View } from "./canvas";
import { autoValueAt, type AutoPt, type AutoTarget, type Model } from "./model";
import type { LocalState, MenuEntry } from "./ui/ctx";

export type AutoDeps = {
  model: Model; st: LocalState; rec: AutoRecorder;
  rows: () => Row[]; view: () => View;
  snap: (tick: number, free?: boolean) => number;
  canEdit: () => boolean; invalidate: (model?: boolean) => void; toast: (text: string) => void;
  playhead: () => number;
  /** The value a control has when its lane doesn't play: the track's (or Main's) volume or pan. */
  staticValue: (track: string, target: AutoTarget) => number;
  /** The value I hear from a control now: a held control's, else its lane's or its static one. */
  heardValue: (track: string, target: AutoTarget) => number;
  /** A track's plug-ins and the parameters each can automate (the project's saved list, else the plug-in host's). */
  fxParams: (track: string) => { key: string; name: string; params: { id: string; name: string }[] }[];
};

type Drag = {
  // points: the selected points; segment: the two around a stretch of line, up or down only (Live, Ardour);
  // inside: pressed in the lane's time selection, which turns into slide (sideways) or raise (up or down, Ardour);
  // draw: Option-drag draws the line freehand (Pro Tools' Pencil, Ardour's freehand line).
  node: string; target: AutoTarget; row: number; kind: "points" | "range" | "slide" | "segment" | "inside" | "raise" | "draw";
  x0: number; y0: number; tick0: number; moved: boolean; free: boolean;
  orig: Map<string, AutoPt>; preview: Map<string, { tick: number; v: number }>;
  add?: { tick: number; v: number }; // a click on empty lane space or the line adds a point there
  /** The value where the press was (the point's or the line's): the readout's change and the 0 dB stop count from it. */
  grab?: number;
  /** A raise: the lane as it will be, drawn while dragging. */
  shape?: { id: string; tick: number; v: number; sub: number }[];
  raise?: { s: number; e: number; df: number };
  /** A freehand line: one value per screen pixel column, as drawn so far. */
  drawn?: Map<number, { tick: number; v: number }>;
  last?: { x: number; f: number };
};

const GRAB = 6; // px around a point
const ONLINE = 5; // px from the line
const SEL_EDGE = 4; // px either side of a time selection's edge
const UNITY_STOP = 4; // px: a volume drag stops at 0 dB within this (Ardour); Shift skips it
const DRAW_TOL = 0.75; // px: a drawn line keeps the points it needs to stay this close to what was drawn

/** The fewest points that keep a drawn line within `tol` px of itself (Ramer-Douglas-Peucker). */
function simplify<T>(pts: T[], at: (p: T) => [number, number], tol: number): T[] {
  if (pts.length < 3) return pts;
  const keep = new Uint8Array(pts.length);
  keep[0] = keep[pts.length - 1] = 1;
  const stack: [number, number][] = [[0, pts.length - 1]];
  while (stack.length) {
    const [a, b] = stack.pop()!;
    const [ax, ay] = at(pts[a]), [bx, by] = at(pts[b]);
    const dx = bx - ax, dy = by - ay, len = Math.hypot(dx, dy) || 1;
    let far = -1, fd = tol;
    for (let i = a + 1; i < b; i++) {
      const [x, y] = at(pts[i]);
      const dist = Math.abs(dy * (x - ax) - dx * (y - ay)) / len;
      if (dist > fd) { fd = dist; far = i; }
    }
    if (far >= 0) { keep[far] = 1; stack.push([a, far], [far, b]); }
  }
  return pts.filter((_, i) => keep[i]);
}

/** A change of value in words: "+1.5 dB", "12 right"; "" when it can't be said (from or to −inf). */
function fmtDelta(target: AutoTarget, from: number, to: number): string {
  const dv = to - from;
  if (target === "vol") return from <= -60 || to <= -60 ? "" : `${dv < 0 ? "−" : "+"}${Math.abs(dv).toFixed(1)} dB`;
  const n = Math.round(Math.abs(dv) * 50);
  return n === 0 ? "no change" : `${n} ${dv < 0 ? "left" : "right"}`;
}

export function createAutoEdit(d: AutoDeps) {
  const { model, st } = d;
  let drag: Drag | null = null;
  let hover: string | null = null;
  /** The lane whose line is under the pointer ("node/target"): drawn brighter (Ardour), so a press is seen to grab it. */
  let hoverLine: string | null = null;

  const nodeOf = (track: string) => (track === "master" ? model.masterId() : track);
  /** A VCA has a volume lane only; Main has volume and its plug-ins' lanes, no pan. */
  const volOnly = (track: string) => !!model.track(track)?.vca;
  const noPan = (track: string) => track === "master" || volOnly(track);
  /** Volume and Pan, as the track has them. */
  const ownTargets = (track: string): AutoTarget[] => (noPan(track) ? ["vol"] : TARGETS);
  /** The track's plug-in lanes with points, for plug-ins still on it. */
  const fxWithPoints = (track: string): AutoTarget[] => {
    const node = nodeOf(track), keys = new Set(d.fxParams(track).map((f) => f.key));
    if (!node) return [];
    return [...model.autoLanes().values()].filter((l) => l.node === node && l.pts.length && keys.has(parseFxTarget(l.target)?.slot ?? "")).map((l) => l.target as AutoTarget);
  };
  const rowLane = (r: Row | undefined) => {
    if (!r || r.kind !== "auto" || !r.laneId) return null;
    const node = nodeOf(r.trackId);
    return node ? { node, target: r.laneId as AutoTarget, track: r.trackId } : null;
  };
  /**
   * The lanes a track shows: the first on the track itself, the rest in their own lanes under it (Live's
   * "Show in New Lane"). Until I pick, Volume, or Pan when only Pan has points. Lanes with points don't open
   * by themselves: showing automation never changes a track's height (Leo 2026-10-29).
   */
  function shown(track: string): AutoTarget[] {
    if (volOnly(track)) return ["vol"];
    const keys = new Set(d.fxParams(track).map((f) => f.key));
    // A plug-in lane goes with its plug-in.
    const picked = st.autoShown.get(track)?.filter((t) => { const fx = parseFxTarget(t); return !fx || keys.has(fx.slot); });
    if (picked?.length) return picked;
    if (track === "master") return ["vol"];
    const node = nodeOf(track), has = (t: AutoTarget) => !!(node && model.autoLane(node, t)?.pts.length);
    return [!has("vol") && has("pan") ? "pan" : "vol"];
  }
  /** Draws a track's first lane on its own row and adds rows for its other lanes after it; returns the y below them. */
  function addRows(rows: Row[], y: number, track: string, color: string): number {
    if (!st.autoShow) return y;
    const own = rows.find((r) => r.key === track);
    for (const [i, target] of shown(track).entries()) {
      const key = `${track}/auto:${target}`;
      if (i === 0 && own) { rows.push({ key, kind: "auto", trackId: track, laneId: target, y: own.y, h: own.h, color, over: true }); continue; }
      rows.push({ key, kind: "auto", trackId: track, laneId: target, y, h: AUTO_H, color });
      y += AUTO_H;
    }
    return y;
  }

  /** A lane's points as drawn: the model's, with a drag's preview on top. */
  function points(node: string, target: AutoTarget): { id: string; tick: number; v: number }[] {
    const pts = lanePts(model, node, target).map((p) => ({ id: p.id, tick: p.tick, v: p.v, sub: p.sub }));
    if (drag?.shape && drag.node === node && drag.target === target) return drag.shape;
    if (drag && drag.node === node && drag.target === target && drag.preview.size) {
      for (const p of pts) { const q = drag.preview.get(p.id); if (q) { p.tick = q.tick; p.v = q.v; } }
      pts.sort((a, b) => a.tick - b.tick || a.sub - b.sub);
    }
    return pts;
  }
  function draw(rows: Row[]): AutoDraw[] {
    const out: AutoDraw[] = [];
    rows.forEach((r, row) => {
      const l = rowLane(r);
      if (!l) return;
      const lane = model.autoLane(l.node, l.target);
      const sel = st.autoSel?.node === l.node && st.autoSel.target === l.target ? st.autoSel : null;
      const pts = points(l.node, l.target).map((p) => ({ id: p.id, tick: p.tick, f: toFrac(l.target, p.v) }));
      out.push({ row, read: lane?.read !== false, color: r.color, pts, base: toFrac(l.target, d.staticValue(l.track, l.target)), sel: new Set(sel?.ids ?? []),
        range: sel && sel.e > sel.s ? { s: sel.s, e: sel.e } : null, rec: d.rec.recording(l.node, l.target), hover,
        hoverLine: !drag && hoverLine === `${l.node}/${l.target}` });
    });
    return out;
  }

  // ---------- Geometry ----------

  const localY = (y: number) => contentY(d.view(), y);
  const xOf = (tick: number) => (tick - st.scrollTick) * st.pxPerTick;
  const fracAt = (r: Row, y: number) => { const { top, bottom } = autoBox(r); return (bottom - localY(y)) / (bottom - top); };
  const yOf = (r: Row, f: number) => { const { top, bottom } = autoBox(r); return bottom - f * (bottom - top) - st.scrollY + RULER_H + pinShift(d.view(), r.y); };
  function pointAt(r: Row, node: string, target: AutoTarget, x: number, y: number): AutoPt | null {
    let best: AutoPt | null = null, bd = GRAB;
    for (const p of lanePts(model, node, target)) {
      const dist = Math.hypot(xOf(p.tick) - x, yOf(r, toFrac(target, p.v)) - y);
      if (dist <= bd) { bd = dist; best = p; }
    }
    return best;
  }
  const onLine = (r: Row, node: string, target: AutoTarget, tick: number, y: number) => {
    const pts = lanePts(model, node, target);
    const v = pts.length ? autoValueAt(pts, target, tick) : d.staticValue(trackOfNode(node), target);
    return Math.abs(yOf(r, toFrac(target, v)) - y) <= ONLINE;
  };
  const trackOfNode = (node: string) => (node === model.masterId() ? "master" : node);

  // ---------- Pointer ----------

  /** A press on a lane row. */
  function down(row: number, tick: number, x: number, y: number, ev: { shiftKey: boolean; altKey: boolean; detail: number }): boolean {
    const r = d.rows()[row], l = rowLane(r);
    if (!r || !l) return false;
    st.selectedTrack = l.track;
    if (!d.canEdit()) return true;
    const p = pointAt(r, l.node, l.target, x, y);
    if (p && ev.altKey) { model.editAuto(l.node, l.target, { remove: [p.id] }); clearSel(); return true; } // Option-click removes (as in Live)
    const base = { node: l.node, target: l.target, row, x0: x, y0: y, tick0: tick, moved: false, free: ev.shiftKey, preview: new Map() };
    if (ev.altKey) {
      // Option-drag anywhere but on a point: draw the line freehand; an Option-click adds a point at that height.
      const f = Math.max(0, Math.min(1, fracAt(r, y)));
      st.autoSel = null;
      drag = { ...base, kind: "draw", orig: new Map(), drawn: new Map([[Math.round(x + st.scrollTick * st.pxPerTick), { tick: Math.max(0, tick), v: fromFrac(l.target, f) }]]),
        last: { x: Math.round(x + st.scrollTick * st.pxPerTick), f }, add: { tick: d.snap(tick, ev.shiftKey), v: fromFrac(l.target, f) } };
      d.invalidate(false);
      return true;
    }
    const all = lanePts(model, l.node, l.target);
    const valueAt = (t: number) => (all.length ? autoValueAt(all, l.target, t) : d.staticValue(l.track, l.target));
    if (p) {
      const cur = st.autoSel?.node === l.node && st.autoSel.target === l.target ? st.autoSel : null;
      const ids = ev.shiftKey ? [...new Set([...(cur?.ids ?? []), p.id])] : cur?.ids.includes(p.id) ? cur.ids : [p.id];
      st.autoSel = { node: l.node, target: l.target, s: cur?.s ?? 0, e: ev.shiftKey || cur?.ids.includes(p.id) ? cur?.e ?? 0 : 0, ids };
      drag = { ...base, kind: "points", orig: new Map(all.filter((q) => ids.includes(q.id)).map((q) => [q.id, q])), grab: p.v };
      d.invalidate(false);
      return true;
    }
    const s = selOn(l.node, l.target);
    if (s) {
      // The selection's edge: drag it to change the selection (Pro Tools' Selector at the edge).
      const edge = selEdgeAt(s, x);
      if (edge) {
        drag = { ...base, kind: "range", tick0: edge === "s" ? s.e : s.s, orig: new Map(), moved: true };
        return true;
      }
      if (tick > s.s && tick < s.e) {
        // Inside it: sideways moves its points, up or down raises or lowers all of it (Ardour), decided by the first move.
        const line = onLine(r, l.node, l.target, tick, y);
        drag = { ...base, kind: "inside", orig: new Map(all.filter((q) => s.ids.includes(q.id)).map((q) => [q.id, q])), grab: valueAt(tick),
          add: s.ids.length ? undefined : { tick: d.snap(tick, ev.shiftKey), v: line ? valueAt(d.snap(tick, ev.shiftKey)) : fromFrac(l.target, fracAt(r, y)) } };
        return true;
      }
    }
    if (onLine(r, l.node, l.target, tick, y)) {
      const t = d.snap(tick, ev.shiftKey);
      const v = valueAt(t);
      if (all.length) {
        // On the line: a click adds a point there; a drag moves this stretch of the line up or down (Live, Ardour).
        const prev = [...all].reverse().find((q) => q.tick <= tick), next = all.find((q) => q.tick > tick);
        const ends = [prev, next].filter((q): q is AutoPt => !!q);
        st.autoSel = null;
        drag = { ...base, kind: "segment", orig: new Map(ends.map((q) => [q.id, q])), add: { tick: t, v }, grab: valueAt(tick) };
        d.invalidate(false);
        return true;
      }
      // A lane with no points yet: a new point there, which the same press drags.
      const before = new Set(all.map((q) => q.id));
      if (!model.editAuto(l.node, l.target, { put: [{ tick: t, v }] })) { d.toast("Too many automation points on this lane"); return true; }
      const added = lanePts(model, l.node, l.target).find((q) => !before.has(q.id));
      if (added) {
        st.autoSel = { node: l.node, target: l.target, s: 0, e: 0, ids: [added.id] };
        drag = { ...base, kind: "points", orig: new Map([[added.id, added]]), grab: added.v };
      }
      return true;
    }
    // Empty lane space: a drag selects a time range, a click adds a point at that height.
    st.autoSel = { node: l.node, target: l.target, s: tick, e: tick, ids: [] };
    drag = { ...base, kind: "range", orig: new Map(), add: { tick: d.snap(tick, ev.shiftKey), v: fromFrac(l.target, fracAt(r, y)) } };
    d.invalidate(false);
    return true;
  }
  /** My time selection on this lane, if it has length. */
  const selOn = (node: string, target: AutoTarget) => {
    const s = st.autoSel;
    return s && s.node === node && s.target === target && s.e > s.s ? s : null;
  };
  const selEdgeAt = (s: { s: number; e: number }, x: number): "s" | "e" | null =>
    Math.abs(x - xOf(s.s)) <= SEL_EDGE ? "s" : Math.abs(x - xOf(s.e)) <= SEL_EDGE ? "e" : null;

  function move(tick: number, x: number, y: number, shift: boolean): string | null {
    if (!drag) return null;
    const g = drag, r = d.rows()[g.row];
    if (!r) return null;
    if (!g.moved && Math.hypot(x - g.x0, y - g.y0) < 3) return null;
    if (!g.moved && g.kind === "inside") {
      if (Math.abs(y - g.y0) > Math.abs(x - g.x0)) g.kind = "raise";
      else if (g.orig.size) g.kind = "slide";
      else { g.kind = "range"; g.add = undefined; } // no points to move: a new selection
    }
    g.moved = true;
    if (g.kind === "draw") return drawTo(g, r, x, y);
    if (g.kind === "range") {
      const a = d.snap(Math.min(g.tick0, tick), shift), b = d.snap(Math.max(g.tick0, tick), shift);
      const ids = lanePts(model, g.node, g.target).filter((p) => p.tick >= a && p.tick <= b).map((p) => p.id);
      st.autoSel = { node: g.node, target: g.target, s: a, e: b, ids };
      d.invalidate(false);
      return `Selected ${fmtTicks(b - a)} · ${ids.length} point${ids.length === 1 ? "" : "s"}`;
    }
    const all = lanePts(model, g.node, g.target);
    const box = autoBox(r), boxH = Math.max(1, box.bottom - box.top);
    let df = g.kind === "slide" ? 0 : (g.y0 - y) / boxH * (shift ? 0.1 : 1);
    // Volume stops at 0 dB on the way through (Ardour), within a few px; Shift goes past it.
    let unity = false;
    if (g.target === "vol" && !shift && g.grab !== undefined && g.kind !== "slide") {
      const f0 = toFrac("vol", g.grab), z = toFrac("vol", 0);
      if (Math.abs((f0 + df - z) * boxH) < UNITY_STOP) { df = z - f0; unity = true; }
    }
    const name = targetName(g.target, g.node);
    const now = g.grab !== undefined ? fromFrac(g.target, toFrac(g.target, g.grab) + df) : 0;
    const change = g.grab !== undefined ? fmtDelta(g.target, g.grab, now) : "";
    const value = `${name} ${fmtAuto(g.target, now)}${change ? ` (${change})` : ""}`;
    const stop = unity ? " · stops at 0 dB, Shift: past it" : "";
    if (g.kind === "raise") {
      const sel = selOn(g.node, g.target);
      if (!sel) return null;
      const track = trackOfNode(g.node);
      const valueAt = (t: number) => (all.length ? autoValueAt(all, g.target, t) : d.staticValue(track, g.target));
      const up = (v: number) => fromFrac(g.target, toFrac(g.target, v) + df);
      const outside = all.filter((p) => p.tick < sel.s || p.tick > sel.e).map((p) => ({ id: p.id, tick: p.tick, v: p.v, sub: p.sub }));
      const inside = all.filter((p) => p.tick > sel.s && p.tick < sel.e).map((p) => ({ id: p.id, tick: p.tick, v: up(p.v), sub: p.sub }));
      g.raise = { s: sel.s, e: sel.e, df };
      g.shape = [...outside,
        { id: "raise-s0", tick: sel.s, v: valueAt(sel.s - 0.001), sub: 0 }, { id: "raise-s1", tick: sel.s, v: up(valueAt(sel.s + 0.001)), sub: 1 },
        ...inside,
        { id: "raise-e0", tick: sel.e, v: up(valueAt(sel.e - 0.001)), sub: 2 }, { id: "raise-e1", tick: sel.e, v: valueAt(sel.e + 0.001), sub: 3 },
      ].sort((a, b) => a.tick - b.tick || a.sub - b.sub);
      d.invalidate(false);
      return `${value} from ${fmtTicks(sel.s, true)} to ${fmtTicks(sel.e, true)}${stop}`;
    }
    let dt = g.kind === "segment" ? 0 : d.snap(g.tick0 + (tick - g.tick0), shift) - d.snap(g.tick0, shift);
    // The group moves by one shared delta that stops at tick zero, so no point is left behind.
    if (dt < 0) { let first = Infinity; for (const p of g.orig.values()) first = Math.min(first, p.tick); if (first !== Infinity) dt = Math.max(dt, -first); }
    const one = g.orig.size === 1 && g.kind === "points" ? [...g.orig.values()][0] : null;
    g.preview.clear();
    for (const p of g.orig.values()) {
      let t = Math.max(0, p.tick + dt);
      if (one) {
        // One point stays between its neighbours (AUT-52).
        const i = all.findIndex((q) => q.id === p.id);
        t = Math.max(all[i - 1]?.tick ?? 0, Math.min(all[i + 1]?.tick ?? Infinity, t));
      }
      g.preview.set(p.id, { tick: t, v: fromFrac(g.target, toFrac(g.target, p.v) + df) });
    }
    if (g.kind === "slide" && st.autoSel) st.autoSel = { ...st.autoSel, s: st.autoSel.s, e: st.autoSel.e };
    d.invalidate(false);
    if (g.kind === "slide") return `Moving ${g.orig.size} point${g.orig.size === 1 ? "" : "s"} by ${fmtTicks(Math.abs(dt))}`;
    if (g.kind === "segment") return `${value} · this stretch of the line${stop}`;
    const q = one ? g.preview.get(one.id) : null;
    return q ? `${value} at ${fmtTicks(q.tick, true)}${stop}` : `${g.orig.size} points: ${change || "no change"}${stop}`;
  }

  const r0 = (g: Drag) => d.rows()[g.row];
  /** A freehand stroke reaches x, y: every pixel column passed gets a value (a fast move fills the gap in a straight line). */
  function drawTo(g: Drag, r: Row, x: number, y: number): string {
    // Columns count from the song's start, so a stroke that scrolls the view (edge scroll) keeps its place.
    const drawn = g.drawn!, last = g.last!;
    const cx = Math.round(x + st.scrollTick * st.pxPerTick), f = Math.max(0, Math.min(1, fracAt(r, y)));
    const tickAt = (px: number) => Math.max(0, px / st.pxPerTick);
    const step = cx >= last.x ? 1 : -1;
    for (let c = last.x + step; step > 0 ? c <= cx : c >= cx; c += step) {
      const k = cx === last.x ? 1 : (c - last.x) / (cx - last.x);
      drawn.set(c, { tick: tickAt(c), v: fromFrac(g.target, last.f + (f - last.f) * k) });
    }
    if (cx === last.x) drawn.set(cx, { tick: tickAt(cx), v: fromFrac(g.target, f) });
    g.last = { x: cx, f };
    // What the lane will be: the line outside the stroke kept, the stroke inside it.
    const cols = [...drawn.values()].sort((a, b) => a.tick - b.tick);
    const s = cols[0].tick, e = cols.at(-1)!.tick, all = lanePts(model, g.node, g.target), track = trackOfNode(g.node);
    const outer = (t: number) => (all.length ? autoValueAt(all, g.target, t) : d.staticValue(track, g.target));
    g.shape = [...all.filter((p) => p.tick < s || p.tick > e).map((p) => ({ id: p.id, tick: p.tick, v: p.v, sub: p.sub })),
      { id: "draw-s", tick: s, v: outer(s - 0.001), sub: 0 },
      ...cols.map((q) => ({ id: "", tick: q.tick, v: q.v, sub: 1 })), // no dots on the stroke while drawing
      { id: "draw-e", tick: e, v: outer(e + 0.001), sub: 3 },
    ].sort((a, b) => a.tick - b.tick || a.sub - b.sub);
    d.invalidate(false);
    return `Drawing ${targetName(g.target, g.node)} ${fmtAuto(g.target, fromFrac(g.target, f))} at ${fmtTicks(tickAt(cx), true)} · from ${fmtTicks(s, true)} to ${fmtTicks(e, true)}`;
  }

  function up() {
    const g = drag;
    drag = null;
    if (!g) return;
    if (g.kind === "range" || (g.kind === "inside" && !g.moved) || (g.kind === "segment" && !g.moved)) {
      if (!g.moved && g.add) {
        // A click: a point at that height, or on the line (AUT-52).
        st.autoSel = null;
        if (!model.editAuto(g.node, g.target, { put: [{ tick: g.add.tick, v: g.add.v }] })) d.toast("Too many automation points on this lane");
      }
      d.invalidate(false);
      return;
    }
    if (g.kind === "draw") {
      if (!g.moved && g.add) {
        if (!model.editAuto(g.node, g.target, { put: [{ tick: g.add.tick, v: g.add.v }] })) d.toast("Too many automation points on this lane");
      } else if (g.drawn && g.drawn.size > 1) {
        const cols = [...g.drawn.entries()].sort((a, b) => a[0] - b[0]);
        const box = autoBox(r0(g)), boxH = box.bottom - box.top;
        const kept = simplify(cols, ([x, q]) => [x, toFrac(g.target, q.v) * boxH], DRAW_TOL).map(([, q]) => q);
        const s = kept[0].tick, e = kept.at(-1)!.tick, track = trackOfNode(g.node);
        if (!replaceRange(model, g.node, g.target, s, e, kept, true, d.staticValue(track, g.target))) d.toast("Too many automation points on this lane");
      }
      d.invalidate(false);
      return;
    }
    if (g.kind === "raise") {
      // The stretch moves up or down; points at its edges keep the line outside where it was (Ardour's guard points).
      const r = g.raise;
      if (r && r.df !== 0) {
        const all = lanePts(model, g.node, g.target), track = trackOfNode(g.node);
        const valueAt = (t: number) => (all.length ? autoValueAt(all, g.target, t) : d.staticValue(track, g.target));
        const up = (v: number) => fromFrac(g.target, toFrac(g.target, v) + r.df);
        const pts = [{ tick: r.s, v: up(valueAt(r.s + 0.001)) },
          ...all.filter((p) => p.tick > r.s && p.tick < r.e).map((p) => ({ tick: p.tick, v: up(p.v) })),
          { tick: r.e, v: up(valueAt(r.e - 0.001)) }];
        replaceRange(model, g.node, g.target, r.s, r.e, pts, true, d.staticValue(track, g.target));
        if (st.autoSel) st.autoSel = { ...st.autoSel, ids: [] };
      }
      d.invalidate(false);
      return;
    }
    if (!g.moved || !g.preview.size) { d.invalidate(false); return; }
    const put = [...g.preview].map(([id, q]) => ({ id, tick: q.tick, v: q.v, sub: g.orig.get(id)?.sub ?? 0 }));
    model.editAuto(g.node, g.target, { put });
    if (g.kind === "slide" && st.autoSel) {
      const dt = put[0] ? put[0].tick - (g.orig.get(put[0].id)?.tick ?? put[0].tick) : 0;
      st.autoSel = { ...st.autoSel, s: st.autoSel.s + dt, e: st.autoSel.e + dt };
    }
  }
  function cancel() { drag = null; d.invalidate(false); }
  const dragging = () => drag !== null;

  /** Double-click: removes the point under the pointer. */
  function dblclick(row: number, x: number, y: number): boolean {
    const r = d.rows()[row], l = rowLane(r);
    if (!r || !l) return false;
    const p = pointAt(r, l.node, l.target, x, y);
    if (p && d.canEdit()) { model.editAuto(l.node, l.target, { remove: [p.id] }); clearSel(); }
    return true;
  }
  /** Hover: the point under the pointer grows, and the info bar says what a press does. */
  function hoverText(row: number, tick: number, x: number, y: number): string {
    const r = d.rows()[row], l = rowLane(r);
    if (!r || !l) return "";
    const p = pointAt(r, l.node, l.target, x, y);
    const h = p?.id ?? null;
    if (h !== hover) { hover = h; d.invalidate(false); }
    const name = targetName(l.target, l.node);
    if (!d.canEdit()) return `${name} automation`;
    if (p) return `${name} point ${fmtAuto(l.target, p.v)} at ${fmtTicks(p.tick, true)}: drag to move it (Shift: fine) · double-click or Option-click: remove it`;
    const s = selOn(l.node, l.target);
    if (s && selEdgeAt(s, x)) return `${name} selection's edge: drag to change the selection`;
    if (s && tick > s.s && tick < s.e) return `${name} selection: drag up or down to raise or lower all of it · sideways to move its points · Shift: fine`;
    if (onLine(r, l.node, l.target, tick, y))
      return lanePts(model, l.node, l.target).length ? `${name} line: click to add a point · drag up or down to move this stretch of the line · Option-drag: draw` : `${name} line: click to add a point · drag to add one and move it · Option-drag: draw`;
    return `${name} lane: click to add a point at this height · drag to select a time range · Option-drag: draw the line · right-click for more`;
  }

  /** The pointer's shape over a lane: the selection's edge, inside it (it moves either way), or the line (up or down). */
  function cursorAt(row: number, tick: number, x: number, y: number, alt = false): string | null {
    const r = d.rows()[row], l = rowLane(r);
    const line = !!r && !!l && !pointAt(r, l.node, l.target, x, y) && onLine(r, l.node, l.target, tick, y) ? `${l.node}/${l.target}` : null;
    if (line !== hoverLine) { hoverLine = line; d.invalidate(false); }
    if (!r || !l || !d.canEdit() || pointAt(r, l.node, l.target, x, y)) return null;
    if (alt) return "crosshair";
    const s = selOn(l.node, l.target);
    if (s && selEdgeAt(s, x)) return "ew-resize";
    if (s && tick > s.s && tick < s.e) return "move";
    return lanePts(model, l.node, l.target).length && onLine(r, l.node, l.target, tick, y) ? "ns-resize" : null;
  }

  function clearSel() { st.autoSel = null; d.invalidate(false); }
  /** The pointer left the lanes: nothing under it is lit. */
  function unhover() {
    if (hover === null && hoverLine === null) return;
    hover = hoverLine = null;
    d.invalidate(false);
  }
  /** Delete: the selected points, or every point in the time selection; the line joins its neighbours. */
  function deleteSelected(): boolean {
    const s = st.autoSel;
    if (!s || !d.canEdit()) return false;
    const ids = s.e > s.s ? lanePts(model, s.node, s.target).filter((p) => p.tick >= s.s && p.tick <= s.e).map((p) => p.id) : s.ids;
    if (!ids.length) return false;
    model.editAuto(s.node, s.target, { remove: ids });
    st.autoSel = s.e > s.s ? { ...s, ids: [] } : null;
    return true;
  }
  /**
   * Write to Selection (Pro Tools): the value I hear from the control now,
   * flat across the time selection, with the line outside it kept.
   */
  function writeToSelection(): boolean {
    const s = st.autoSel;
    if (!s || s.e <= s.s || !d.canEdit()) return false;
    const track = trackOfNode(s.node);
    const v = d.heardValue(track, s.target);
    replaceRange(model, s.node, s.target, s.s, s.e, [{ tick: s.s, v }, { tick: s.e, v }], true, d.staticValue(track, s.target));
    st.autoSel = { ...s, ids: [] };
    d.toast(`${targetName(s.target, s.node)} ${fmtAuto(s.target, v)} written to the selection`);
    return true;
  }
  const hasSelection = () => !!st.autoSel && (st.autoSel.e > st.autoSel.s || st.autoSel.ids.length > 0);

  /** A lane row's right-click menu. */
  function menu(track: string, target: AutoTarget, tick: number | null): MenuEntry[] {
    const node = nodeOf(track);
    if (!node) return [];
    const lane = model.autoLane(node, target);
    const sel = st.autoSel?.node === node && st.autoSel.target === target ? st.autoSel : null;
    const mode = st.autoMode.get(track) ?? "read";
    const items: MenuEntry[] = [];
    // The points first, the mode, the lanes, and Clear Lane last. Automation Follows Edit is a setting (Edit › Automation).
    if (tick !== null) items.push({ id: "auto-add", label: "Add Point Here", edit: true, run: () => {
      const pts = lanePts(model, node, target), t = d.snap(tick);
      model.editAuto(node, target, { put: [{ tick: t, v: pts.length ? autoValueAt(pts, target, t) : d.staticValue(track, target) }] });
    } });
    items.push(
      { id: "auto-delete", label: "Delete Selected Points", edit: true, disabled: !sel || (!sel.ids.length && sel.e <= sel.s), run: () => { st.autoSel = sel; deleteSelected(); } },
      { id: "auto-hold", label: "Hold Until Next Point", checked: !!sel?.ids.length && sel.ids.every((id) => isHeld(lanePts(model, node, target), id)),
        edit: true, disabled: !sel?.ids.length || !sel.ids.some((id) => canHold(lanePts(model, node, target), id)), run: () => { toggleHold(model, node, target, sel!.ids); } },
      { id: "auto-write-sel", label: `Write Current ${targetName(target, node)} to Selection`, edit: true, disabled: !sel || sel.e <= sel.s, run: () => { st.autoSel = sel; writeToSelection(); } },
      "-",
      { id: "auto-mode", label: "Automation Mode", items: (["off", "read", "touch", "latch"] as const).map((m) => ({
        id: `auto-mode-${m}`, label: modeLabel(m), checked: m === "off" ? lane?.read === false : lane?.read !== false && mode === m,
        edit: true, run: () => setMode(track, m) })) },
      "-",
    );
    // The lane on the track opens the others under it; a lane under the track can go (its points stay).
    const list = shown(track), onTrack = list[0] === target;
    if (onTrack && !volOnly(track)) {
      for (const t of [...new Set([...ownTargets(track), ...fxWithPoints(track)])]) if (t !== target) {
        const on = list.includes(t);
        items.push({ id: `auto-show-${t}`, label: on ? `Hide ${targetName(t, node)} Lane` : `Show ${targetName(t, node)} in Own Lane`, run: () => setShown(track, t, !on) });
      }
      // Any plug-in parameter (Pro Tools' plug-in automation): a lane of its own under the track.
      const fx = d.fxParams(track);
      if (fx.length) items.push({ id: "auto-fx", label: "Show Plug-in Lane", items: fx.map((f) => ({
        id: `auto-fx-${f.key}`, label: f.name, disabled: !f.params.length,
        items: f.params.length ? f.params.slice(0, 300).map((p) => {
          const t = fxTarget(f.key, p.id) as AutoTarget, on = list.includes(t);
          return { id: `auto-fx-${f.key}-${p.id}`, label: p.name, checked: on, run: () => setShown(track, t, !on) };
        }) : undefined,
        run: () => {},
      })) });
    }
    if (!onTrack) items.push({ id: "auto-hide", label: "Hide This Lane", run: () => setShown(track, target, false) });
    items.push("-", { id: "auto-clear", label: "Clear Lane", danger: true, edit: true, disabled: !lane?.pts.length, run: () => { model.editAuto(node, target, { remove: lane!.pts.map((p) => p.id) }); clearSel(); } });
    return items;
  }

  /** Off is shared (everyone hears the static value); Read, Touch and Latch are Read for everyone, and Touch or Latch records for me. */
  function setMode(track: string, m: "off" | AutoMode) {
    const node = nodeOf(track);
    if (!node || !d.canEdit()) return;
    const read = m !== "off";
    // Every lane of the track: Volume, Pan and its plug-ins'.
    for (const t of [...new Set([...ownTargets(track), ...fxWithPoints(track)])]) {
      const l = model.autoLane(node, t);
      if ((l?.read !== false) !== read && (l || !read)) model.setAutoRead(node, t, read);
    }
    if (m === "off" || m === "read") st.autoMode.delete(track); else st.autoMode.set(track, m);
    d.invalidate();
  }
  function setShown(track: string, target: AutoTarget, on: boolean) {
    const cur = shown(track).filter((t) => t !== target);
    st.autoShown.set(track, on ? [...cur, target] : cur.length ? cur : [target]);
    st.autoShow = true;
    d.invalidate();
  }
  function setTarget(track: string, from: AutoTarget, to: AutoTarget) {
    // Picking a lane that is already shown swaps the two, so the one on the track and the one under it trade places.
    st.autoShown.set(track, shown(track).map((t) => (t === from ? to : t === to ? from : t)));
    d.invalidate();
  }

  return { addRows, draw, down, move, up, cancel, dragging, dblclick, hoverText, cursorAt, unhover, deleteSelected, writeToSelection, hasSelection,
    clearSel, menu, setMode, setShown, setTarget, shown, nodeOf, rowLane };

  function fmtTicks(t: number, pos = false): string {
    if (pos) return model.barsText(t);
    const tpb = model.ticksPerBar(), beat = tpb / model.sig()[0];
    const bars = Math.floor(t / tpb), beats = Math.floor((t - bars * tpb) / beat), six = Math.floor((t - bars * tpb - beats * beat) / (beat / 4));
    return pos ? `${bars + 1}.${beats + 1}.${six + 1}` : `${bars}.${beats}.${six}`;
  }
}

export const modeLabel = (m: "off" | AutoMode) => (m === "off" ? "Off" : m === "read" ? "Read" : m === "touch" ? "Touch" : "Latch");
