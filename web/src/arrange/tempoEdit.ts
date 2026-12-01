// The tempo track (gap plan step 4b): one row at the top of the arrangement,
// as Logic's global Tempo and Signature tracks and Pro Tools' Tempo and Meter
// rulers. Its upper strip holds the time signatures, the rest the tempo line:
// steps jump, ramps glide in a straight line (./tempomap.ts). Double-click
// adds a tempo change, a drag moves one (Shift: fine), double-click or
// Option-click removes it, and the right-click menu switches Step or Ramp and
// adds signature changes. main.tsx passes what this needs, as for
// ./autoEdit.ts.

import { askText } from "../ui/ask";
import { RULER_H, tempoBox, type Row, type TempoDraw } from "./canvas";
import type { Model } from "./model";
import { MAX_BPM, MIN_BPM, TempoMap } from "./tempomap";
import type { LocalState, MenuEntry } from "./ui/ctx";
import { C, solid } from "../palette";

export type TempoDeps = {
  model: Model; st: LocalState;
  rows: () => Row[];
  snap: (tick: number, free?: boolean) => number;
  canEdit: () => boolean; invalidate: (model?: boolean) => void; toast: (text: string) => void;
  /** The page's own items at the menu's end (Protect Track). */
  extra?: () => MenuEntry[];
};

/** The tempo track's height: the signature strip, then the tempo line. */
export const TEMPO_H = 64;
const GRAB = 6; // px around a point

type Drag = { id: string; x0: number; y0: number; tick0: number; bpm0: number; lo: number; hi: number; moved: boolean; tick: number; bpm: number };

const fmtBpm = (b: number) => String(Number(b.toFixed(2)));

export function createTempoEdit(d: TempoDeps) {
  const { model, st } = d;
  let drag: Drag | null = null;
  let hover: string | null = null;

  /** Shown when I turned it on, or, until I choose, when the song has tempo or signature changes. */
  const shown = () => st.tempoShow ?? (!model.tempoMap().steady || !model.tempoMap().oneSig);
  function toggle() { st.tempoShow = !shown(); if (!st.tempoShow) st.tempoSel = null; d.invalidate(); }

  /** The tempo row, after the picture's: returns the y below it. */
  function addRow(rows: Row[], y: number): number {
    if (!shown()) return y;
    rows.push({ key: "tempo", kind: "tempo", trackId: "tempo", y, h: TEMPO_H, color: solid(C.text) });
    return y + TEMPO_H;
  }

  /** The map as drawn: the model's, with a drag's point where the drag has it. */
  function shownMap(): TempoMap {
    const m = model.tempoMap();
    if (!drag?.moved) return m;
    const g = drag;
    return new TempoMap(m.bpm0, m.points.map((p) => (p.id === g.id ? { ...p, tick: g.tick, bpm: g.bpm } : p)), m.rate, m.sig0, m.sigs);
  }
  /** The tempo range the row shows: the song's, with room above and below, held still while dragging. */
  function range(m: TempoMap): { lo: number; hi: number } {
    if (drag) return { lo: drag.lo, hi: drag.hi };
    const all = [m.bpm0, ...m.points.map((p) => p.bpm)];
    const a = Math.min(...all), b = Math.max(...all), pad = Math.max(8, (b - a) * 0.2);
    return { lo: Math.max(MIN_BPM, a - pad), hi: Math.min(MAX_BPM, b + pad) };
  }

  function draw(rows: Row[]): TempoDraw | null {
    const row = rows.findIndex((r) => r.kind === "tempo");
    if (row < 0) return null;
    const m = shownMap(), { lo, hi } = range(m);
    return {
      row, lo, hi, bpm0: m.bpm0,
      pts: m.points.map((p) => ({ id: p.id, tick: p.tick, bpm: p.bpm, ramp: p.ramp })),
      sigs: m.sigStarts().map((s, i) => ({ id: i ? m.sigs[i - 1].id : "", tick: s.tick, label: `${s.n}/${s.d}` })),
      sel: st.tempoSel, hover, label: (b) => fmtBpm(b),
    };
  }

  // ---------- Geometry ----------

  const xOf = (tick: number) => (tick - st.scrollTick) * st.pxPerTick;
  const toLocal = (y: number) => y - RULER_H + st.scrollY;
  const yOf = (r: Row, bpm: number, lo: number, hi: number) => {
    const { top, bottom } = tempoBox(r);
    return bottom - ((bpm - lo) / (hi - lo)) * (bottom - top) - st.scrollY + RULER_H;
  };
  const bpmAtY = (r: Row, y: number, lo: number, hi: number) => {
    const { top, bottom } = tempoBox(r);
    return lo + ((bottom - toLocal(y)) / (bottom - top)) * (hi - lo);
  };
  const inSigStrip = (r: Row, y: number) => toLocal(y) < tempoBox(r).top - 2;
  function pointAt(r: Row, x: number, y: number) {
    const m = model.tempoMap(), { lo, hi } = range(m);
    let best: (typeof m.points)[number] | null = null, bd = GRAB;
    for (const p of m.points) {
      const dist = Math.hypot(xOf(p.tick) - x, yOf(r, p.bpm, lo, hi) - y);
      if (dist <= bd) { bd = dist; best = p; }
    }
    return best;
  }
  function sigAt(x: number) {
    const m = model.tempoMap();
    // Where hit areas overlap, the marker whose start is nearest the pointer.
    let best: (typeof m.sigs)[number] | null = null, bd = Infinity;
    for (const s of m.sigs) {
      const sx = xOf(m.tickOfBar(s.bar));
      if (x < sx - 2 || x > sx + 30) continue;
      const dist = Math.abs(x - sx);
      if (dist < bd) { bd = dist; best = s; }
    }
    return best;
  }

  // ---------- Pointer ----------

  function down(row: number, tick: number, x: number, y: number, ev: { shiftKey: boolean; altKey: boolean }): boolean {
    const r = d.rows()[row];
    if (!r || r.kind !== "tempo") return false;
    if (!d.canEdit()) return true;
    const p = pointAt(r, x, y);
    if (p && ev.altKey) { remove([p.id]); return true; } // Option-click removes (as on automation lanes)
    if (p) {
      st.tempoSel = p.id;
      const { lo, hi } = range(model.tempoMap());
      drag = { id: p.id, x0: x, y0: y, tick0: tick, bpm0: p.bpm, lo, hi, moved: false, tick: p.tick, bpm: p.bpm };
      d.invalidate(false);
      return true;
    }
    st.tempoSel = null;
    d.invalidate(false);
    return true;
  }
  function move(tick: number, x: number, y: number, shift: boolean): string | null {
    const g = drag, r = d.rows().find((q) => q.kind === "tempo");
    if (!g || !r) return null;
    if (!g.moved && Math.hypot(x - g.x0, y - g.y0) < 3) return null;
    g.moved = true;
    const m = model.tempoMap(), i = m.points.findIndex((p) => p.id === g.id), p = m.points[i];
    if (!p) return null;
    // Sideways on the grid (Shift: free), and it stays between its neighbours; up and down by the row's scale (Shift: fine).
    // Straight up or down changes only the tempo: a point left off the grid (Shift-drag) keeps its tick.
    const t = Math.abs(x - g.x0) < 1 ? p.tick : d.snap(p.tick + (tick - g.tick0), shift);
    g.tick = Math.max((m.points[i - 1]?.tick ?? 0) + 1, Math.min((m.points[i + 1]?.tick ?? Infinity) - 1, t));
    const { top, bottom } = tempoBox(r);
    const db = ((g.y0 - y) / Math.max(1, bottom - top)) * (g.hi - g.lo) * (shift ? 0.1 : 1);
    g.bpm = Math.min(MAX_BPM, Math.max(MIN_BPM, Math.round((g.bpm0 + db) * 100) / 100));
    d.invalidate(false);
    return `Tempo ${fmtBpm(g.bpm)} BPM at ${model.barsText(g.tick)}`;
  }
  function up() {
    const g = drag;
    drag = null;
    if (g?.moved) model.editTempo([{ id: g.id, tick: g.tick, bpm: g.bpm }]);
    d.invalidate(!!g?.moved);
  }
  function cancel() { drag = null; d.invalidate(false); }
  const dragging = () => drag !== null;

  /** Double-click: on a point removes it; on the tempo line or under it adds a step there, at that height; on a signature edits it. */
  function dblclick(row: number, tick: number, x: number, y: number) {
    const r = d.rows()[row];
    if (!r || !d.canEdit()) return;
    const p = pointAt(r, x, y);
    if (p) { remove([p.id]); return; }
    if (inSigStrip(r, y)) { const s = sigAt(x); void editSig(s ? s.bar : barFor(tick)); return; }
    const m = model.tempoMap(), { lo, hi } = range(m), t = Math.max(1, d.snap(tick));
    const [id] = model.editTempo([{ tick: t, bpm: Math.round(bpmAtY(r, y, lo, hi)) }]);
    st.tempoSel = id ?? null;
  }
  function hoverText(row: number, tick: number, x: number, y: number): string {
    const r = d.rows()[row];
    if (!r) return "";
    const p = pointAt(r, x, y), h = p?.id ?? null;
    if (h !== hover) { hover = h; d.invalidate(false); }
    const m = model.tempoMap();
    if (inSigStrip(r, y)) {
      const s = sigAt(x), [n, dd] = m.sigAt(tick);
      if (!d.canEdit()) return `Time signature ${n}/${dd}`;
      return s ? `Time signature ${s.n}/${s.d} from bar ${s.bar + 1}: double-click to change it · right-click to delete it`
        : `Time signature ${n}/${dd}: double-click to add a change at bar ${barFor(tick) + 1}`;
    }
    if (!d.canEdit()) return `Tempo ${fmtBpm(m.bpmAt(tick))} BPM`;
    if (p) return `Tempo ${fmtBpm(p.bpm)} BPM at ${model.barsText(p.tick)}, ${p.ramp ? "a ramp from the change before" : "a step"}: drag to move it (Shift: fine) · double-click or Option-click: remove it · right-click: Step or Ramp`;
    return `Tempo ${fmtBpm(m.bpmAt(tick))} BPM: double-click to add a tempo change here · right-click for more`;
  }

  // ---------- Edits ----------

  function remove(ids: string[]) {
    if (!ids.length || !d.canEdit()) return;
    model.editTempo([], ids);
    if (st.tempoSel && ids.includes(st.tempoSel)) st.tempoSel = null;
    d.invalidate();
  }
  /** Delete with a tempo change selected removes it. */
  function deleteSelected(): boolean {
    const id = st.tempoSel;
    if (!id || !model.tempoMap().points.some((p) => p.id === id)) return false;
    remove([id]);
    return true;
  }
  /** The bar a signature change at `tick` goes on: the bar it is in (the next whole one past the first). */
  const barFor = (tick: number) => Math.max(1, Math.floor(model.tempoMap().barAt(tick) + 0.5));

  async function addTempo(tick: number) {
    const t = Math.max(1, d.snap(tick)), m = model.tempoMap();
    const v = await askText({ title: `Tempo Change at ${model.barsText(t)}`, label: "Tempo in BPM", value: fmtBpm(m.bpmAt(t)), ok: "Add" });
    const b = v === null ? NaN : parseFloat(v.replace(",", "."));
    if (!Number.isFinite(b)) return;
    if (b < MIN_BPM || b > MAX_BPM) { d.toast(`A tempo is ${MIN_BPM} to ${MAX_BPM} BPM.`); return; }
    const [id] = model.editTempo([{ tick: t, bpm: b }]);
    st.tempoSel = id ?? null;
    d.invalidate();
  }
  async function editTempo(id: string) {
    const p = model.tempoMap().points.find((x) => x.id === id);
    if (!p) return;
    const v = await askText({ title: `Tempo at ${model.barsText(p.tick)}`, label: "Tempo in BPM", value: fmtBpm(p.bpm) });
    const b = v === null ? NaN : parseFloat(v.replace(",", "."));
    if (!Number.isFinite(b)) return;
    if (b < MIN_BPM || b > MAX_BPM) { d.toast(`A tempo is ${MIN_BPM} to ${MAX_BPM} BPM.`); return; }
    model.editTempo([{ id, bpm: b }]);
  }
  /** Add or change the signature from bar `bar` (0-based); bar 0 is the song's own. */
  async function editSig(bar: number) {
    const m = model.tempoMap(), cur = m.sigs.find((s) => s.bar === bar), [n0, d0] = cur ? [cur.n, cur.d] : m.sigAt(m.tickOfBar(bar));
    const v = await askText({ title: bar === 0 ? "Time Signature" : `Time Signature from Bar ${bar + 1}`, label: "Signature, as 7/8", value: `${n0}/${d0}`, ok: cur || bar === 0 ? "OK" : "Add" });
    if (v === null) return;
    const g = /^\s*(\d{1,2})\s*\/\s*(\d{1,2})\s*$/.exec(v);
    const n = g ? +g[1] : 0, dd = g ? +g[2] : 0;
    if (!g || n < 1 || n > 32 || ![1, 2, 4, 8, 16, 32].includes(dd)) { d.toast("Type a signature as 4/4 or 7/8: 1 to 32 beats of 1, 2, 4, 8, 16 or 32."); return; }
    if (bar === 0) model.setSig(n, dd);
    else model.editSigs([{ id: cur?.id, bar, n, d: dd }]);
    d.invalidate();
  }

  /** Add Tempo Change at <bar>…: the tempo track's menu and the ruler's. */
  const addItem = (tick: number): MenuEntry => ({ id: "tempo-add", label: `Add Tempo Change at ${model.barsText(Math.max(1, d.snap(tick)))}…`, edit: true, run: () => void addTempo(tick) });
  /** The tempo track's menu: the point or signature under the pointer, adding, the track, then clearing. */
  function menu(tick: number, x: number, y: number): MenuEntry[] {
    const r = d.rows().find((q) => q.kind === "tempo");
    const m = model.tempoMap();
    const p = r ? pointAt(r, x, y) : null, s = r && inSigStrip(r, y) ? sigAt(x) : null;
    const items: MenuEntry[] = [];
    if (p) {
      st.tempoSel = p.id;
      items.push(
        { id: "tempo-step", label: "Step", checked: !p.ramp, edit: true, run: () => model.editTempo([{ id: p.id, ramp: false }]) },
        { id: "tempo-ramp", label: "Ramp from the Change Before", checked: p.ramp, edit: true, run: () => model.editTempo([{ id: p.id, ramp: true }]) },
        "-",
        { id: "tempo-edit", label: "Edit Tempo…", edit: true, run: () => void editTempo(p.id) },
        { id: "tempo-delete", label: "Delete Tempo Change", danger: true, edit: true, run: () => remove([p.id]) },
        "-");
    } else if (s) {
      items.push(
        { id: "sig-edit", label: "Edit Time Signature…", edit: true, run: () => void editSig(s.bar) },
        { id: "sig-delete", label: "Delete Time Signature Change", danger: true, edit: true, run: () => { model.editSigs([], [s.id]); d.invalidate(); } },
        "-");
    }
    const bar = barFor(tick);
    items.push(
      addItem(tick),
      { id: "sig-add", label: `Add Time Signature Change at Bar ${bar + 1}…`, edit: true, run: () => void editSig(bar) },
      "-",
      ...(d.extra ? d.extra() : []),
      { id: "tempo-hide", label: "Hide Tempo Track", run: toggle },
      "-",
      { id: "tempo-clear", label: "Clear Tempo Changes", danger: true, edit: true, disabled: m.steady, run: () => { model.editTempo([], m.points.map((q) => q.id)); st.tempoSel = null; d.invalidate(); } },
    );
    return items;
  }

  return { addRow, draw, down, move, up, cancel, dragging, dblclick, hoverText, deleteSelected, menu, addItem, toggle, shown, addTempo, editSig };
}
export type TempoEdit = ReturnType<typeof createTempoEdit>;
