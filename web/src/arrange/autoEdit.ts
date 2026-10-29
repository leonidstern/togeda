// Automation lanes on the timeline (automation.md section 6): their rows
// under each track and Main, drawing them, and editing points with the
// pointer and keys. Recording (Touch, Latch) is in ./automation.ts; main.tsx
// passes what this needs and routes the lane rows' events here.

import { AUTO_H, AutoRecorder, fmtAuto, fromFrac, lanePts, replaceRange, TARGETS, targetName, toFrac, type AutoMode } from "./automation";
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
};

type Drag = {
  node: string; target: AutoTarget; row: number; kind: "points" | "range" | "slide";
  x0: number; y0: number; tick0: number; moved: boolean; free: boolean;
  orig: Map<string, AutoPt>; preview: Map<string, { tick: number; v: number }>;
  add?: { tick: number; v: number }; // a click on empty lane space adds a point there
};

const GRAB = 6; // px around a point
const ONLINE = 5; // px from the line

export function createAutoEdit(d: AutoDeps) {
  const { model, st } = d;
  let drag: Drag | null = null;
  let hover: string | null = null;

  const nodeOf = (track: string) => (track === "master" ? model.masterId() : track);
  /** Main and a VCA have a volume lane only. */
  const volOnly = (track: string) => track === "master" || !!model.track(track)?.vca;
  const rowLane = (r: Row | undefined) => {
    if (!r || r.kind !== "auto" || !r.laneId) return null;
    const node = nodeOf(r.trackId);
    return node ? { node, target: r.laneId as AutoTarget, track: r.trackId } : null;
  };
  /** The lanes a track shows: the ones I picked (Volume at first), then any other lane with points. */
  function shown(track: string): AutoTarget[] {
    const node = nodeOf(track);
    const out = [...(st.autoShown.get(track) ?? ["vol"])];
    for (const t of volOnly(track) ? (["vol"] as AutoTarget[]) : TARGETS)
      if (!out.includes(t) && node && model.autoLane(node, t)?.pts.length) out.push(t);
    return volOnly(track) ? out.filter((t) => t === "vol") : out;
  }
  /** Adds a track's lane rows after its own; returns the y below them. */
  function addRows(rows: Row[], y: number, track: string, color: string): number {
    if (!st.autoShow) return y;
    for (const target of shown(track)) {
      rows.push({ key: `${track}/auto:${target}`, kind: "auto", trackId: track, laneId: target, y, h: AUTO_H, color });
      y += AUTO_H;
    }
    return y;
  }

  /** A lane's points as drawn: the model's, with a drag's preview on top. */
  function points(node: string, target: AutoTarget): { id: string; tick: number; v: number }[] {
    const pts = lanePts(model, node, target).map((p) => ({ id: p.id, tick: p.tick, v: p.v, sub: p.sub }));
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
        range: sel && sel.e > sel.s ? { s: sel.s, e: sel.e } : null, rec: d.rec.recording(l.node, l.target), hover });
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
    if (p) {
      const cur = st.autoSel?.node === l.node && st.autoSel.target === l.target ? st.autoSel : null;
      const ids = ev.shiftKey ? [...new Set([...(cur?.ids ?? []), p.id])] : cur?.ids.includes(p.id) ? cur.ids : [p.id];
      st.autoSel = { node: l.node, target: l.target, s: cur?.s ?? 0, e: ev.shiftKey || cur?.ids.includes(p.id) ? cur?.e ?? 0 : 0, ids };
      const all = lanePts(model, l.node, l.target);
      drag = { ...base, kind: "points", orig: new Map(all.filter((q) => ids.includes(q.id)).map((q) => [q.id, q])) };
      d.invalidate(false);
      return true;
    }
    const s = st.autoSel;
    if (s && s.node === l.node && s.target === l.target && s.e > s.s && tick > s.s && tick < s.e && s.ids.length) {
      // Inside a time selection: drag its points sideways.
      const all = lanePts(model, l.node, l.target);
      drag = { ...base, kind: "slide", orig: new Map(all.filter((q) => s.ids.includes(q.id)).map((q) => [q.id, q])) };
      return true;
    }
    if (onLine(r, l.node, l.target, tick, y)) {
      // On the line: a new point there, which the same press drags.
      const t = d.snap(tick, ev.shiftKey), pts = lanePts(model, l.node, l.target);
      const v = pts.length ? autoValueAt(pts, l.target, t) : d.staticValue(l.track, l.target);
      const before = new Set(pts.map((q) => q.id));
      if (!model.editAuto(l.node, l.target, { put: [{ tick: t, v }] })) { d.toast("Too many automation points on this lane"); return true; }
      const added = lanePts(model, l.node, l.target).find((q) => !before.has(q.id));
      if (added) {
        st.autoSel = { node: l.node, target: l.target, s: 0, e: 0, ids: [added.id] };
        drag = { ...base, kind: "points", orig: new Map([[added.id, added]]) };
      }
      return true;
    }
    // Empty lane space: a drag selects a time range, a click adds a point at that height.
    st.autoSel = { node: l.node, target: l.target, s: tick, e: tick, ids: [] };
    drag = { ...base, kind: "range", orig: new Map(), add: { tick: d.snap(tick, ev.shiftKey), v: fromFrac(l.target, fracAt(r, y)) } };
    d.invalidate(false);
    return true;
  }

  function move(tick: number, x: number, y: number, shift: boolean): string | null {
    if (!drag) return null;
    const g = drag, r = d.rows()[g.row];
    if (!r) return null;
    if (!g.moved && Math.hypot(x - g.x0, y - g.y0) < 3) return null;
    g.moved = true;
    if (g.kind === "range") {
      const a = d.snap(Math.min(g.tick0, tick), shift), b = d.snap(Math.max(g.tick0, tick), shift);
      const ids = lanePts(model, g.node, g.target).filter((p) => p.tick >= a && p.tick <= b).map((p) => p.id);
      st.autoSel = { node: g.node, target: g.target, s: a, e: b, ids };
      d.invalidate(false);
      return `Selected ${fmtTicks(b - a)} · ${ids.length} point${ids.length === 1 ? "" : "s"}`;
    }
    const all = lanePts(model, g.node, g.target);
    const dt = d.snap(g.tick0 + (tick - g.tick0), shift) - d.snap(g.tick0, shift);
    const df = g.kind === "slide" ? 0 : (g.y0 - y) / Math.max(1, autoBox(r).bottom - autoBox(r).top) * (shift ? 0.1 : 1);
    const one = g.orig.size === 1 ? [...g.orig.values()][0] : null;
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
    const q = one ? g.preview.get(one.id) : null;
    return q ? `${targetName(g.target)} ${fmtAuto(g.target, q.v)} at ${fmtTicks(q.tick, true)}` : `Moving ${g.orig.size} points`;
  }

  function up() {
    const g = drag;
    drag = null;
    if (!g) return;
    if (g.kind === "range") {
      if (!g.moved && g.add) {
        // A click: a point at that height (AUT-52).
        st.autoSel = null;
        if (!model.editAuto(g.node, g.target, { put: [{ tick: g.add.tick, v: g.add.v }] })) d.toast("Too many automation points on this lane");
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
    const name = targetName(l.target);
    if (!d.canEdit()) return `${name} automation`;
    if (p) return `${name} point ${fmtAuto(l.target, p.v)} at ${fmtTicks(p.tick, true)}: drag to move it (Shift: fine) · double-click or Option-click: remove it`;
    if (onLine(r, l.node, l.target, tick, y)) return `${name} line: click to add a point · drag to add one and move it`;
    return `${name} lane: click to add a point at this height · drag to select a time range · right-click for more`;
  }

  function clearSel() { st.autoSel = null; d.invalidate(false); }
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
    d.toast(`${targetName(s.target)} ${fmtAuto(s.target, v)} written to the selection`);
    return true;
  }
  const hasSelection = () => !!st.autoSel && (st.autoSel.e > st.autoSel.s || st.autoSel.ids.length > 0);

  /** A lane row's right-click menu. */
  function menu(track: string, target: AutoTarget, tick: number | null): MenuEntry[] {
    const node = nodeOf(track);
    if (!node) return [];
    const lane = model.autoLane(node, target), edit = d.canEdit();
    const sel = st.autoSel?.node === node && st.autoSel.target === target ? st.autoSel : null;
    const mode = st.autoMode.get(track) ?? "read";
    const items: MenuEntry[] = [];
    if (tick !== null) items.push({ id: "auto-add", label: "Add Point Here", disabled: !edit, run: () => {
      const pts = lanePts(model, node, target), t = d.snap(tick);
      model.editAuto(node, target, { put: [{ tick: t, v: pts.length ? autoValueAt(pts, target, t) : d.staticValue(track, target) }] });
    } });
    items.push(
      { id: "auto-write-sel", label: `Write Current ${targetName(target)} to Selection`, disabled: !edit || !sel || sel.e <= sel.s, run: () => { st.autoSel = sel; writeToSelection(); } },
      { id: "auto-delete", label: "Delete Selected Points", disabled: !edit || !sel || (!sel.ids.length && sel.e <= sel.s), run: () => { st.autoSel = sel; deleteSelected(); } },
      { id: "auto-clear", label: "Clear Lane", danger: true, disabled: !edit || !lane?.pts.length, run: () => { model.editAuto(node, target, { remove: lane!.pts.map((p) => p.id) }); clearSel(); } },
      "-",
      { id: "auto-mode", label: "Automation Mode", items: (["off", "read", "touch", "latch"] as const).map((m) => ({
        id: `auto-mode-${m}`, label: modeLabel(m), checked: m === "off" ? lane?.read === false : lane?.read !== false && mode === m,
        disabled: !edit, run: () => setMode(track, m) })) },
      "-",
    );
    if (!volOnly(track))
      for (const t of TARGETS) if (t !== target) {
        const on = shown(track).includes(t);
        items.push({ id: `auto-show-${t}`, label: on ? `Hide ${targetName(t)} Lane` : `Show ${targetName(t)} Lane`, run: () => setShown(track, t, !on) });
      }
    if (shown(track).length > 1 && !lane?.pts.length) items.push({ id: "auto-hide", label: "Hide This Lane", run: () => setShown(track, target, false) });
    return items;
  }

  /** Off is shared (everyone hears the static value); Read, Touch and Latch are Read for everyone, and Touch or Latch records for me. */
  function setMode(track: string, m: "off" | AutoMode) {
    const node = nodeOf(track);
    if (!node || !d.canEdit()) return;
    const lane = model.autoLane(node, "vol"), pan = model.autoLane(node, "pan");
    const read = m !== "off";
    for (const t of volOnly(track) ? (["vol"] as AutoTarget[]) : TARGETS) {
      const l = t === "vol" ? lane : pan;
      if ((l?.read !== false) !== read && (l || !read)) model.setAutoRead(node, t, read);
    }
    if (m === "off" || m === "read") st.autoMode.delete(track); else st.autoMode.set(track, m);
    d.invalidate();
  }
  function setShown(track: string, target: AutoTarget, on: boolean) {
    const cur = shown(track).filter((t) => t !== target);
    st.autoShown.set(track, on ? [...cur, target] : cur.length ? cur : ["vol"]);
    st.autoShow = true;
    d.invalidate();
  }
  function setTarget(track: string, from: AutoTarget, to: AutoTarget) {
    const cur = shown(track);
    st.autoShown.set(track, cur.includes(to) ? cur.filter((t) => t !== from) : cur.map((t) => (t === from ? to : t)));
    d.invalidate();
  }

  return { addRows, draw, down, move, up, cancel, dragging, dblclick, hoverText, deleteSelected, writeToSelection, hasSelection,
    clearSel, menu, setMode, setShown, setTarget, shown, nodeOf, rowLane };

  function fmtTicks(t: number, pos = false): string {
    if (pos) return model.barsText(t);
    const tpb = model.ticksPerBar(), beat = tpb / model.sig()[0];
    const bars = Math.floor(t / tpb), beats = Math.floor((t - bars * tpb) / beat), six = Math.floor((t - bars * tpb - beats * beat) / (beat / 4));
    return pos ? `${bars + 1}.${beats + 1}.${six + 1}` : `${bars}.${beats}.${six}`;
  }
}

export const modeLabel = (m: "off" | AutoMode) => (m === "off" ? "Off" : m === "read" ? "Read" : m === "touch" ? "Touch" : "Latch");
