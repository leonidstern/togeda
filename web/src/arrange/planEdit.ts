// The Plan row (Leo 2026-11-30, the Plan row mockup with the critics' recs 1-5): one row under the ruler that
// holds the person's intent for the song in words, for an agent to write the parts to (./plan.ts keeps it).
// Along its top the sections (the project's markers) with their vibe words, under them the marks written on
// phrase lines ("hats in", orange "not heard" when the mix didn't do it), then one tension line: drag a point up
// or down (Shift: fine), sideways onto another phrase line (Shift: any bar); double-click adds one, Option-click
// removes it; orange under it where the mix missed it. A drag across the row selects bars on phrase lines; the
// right-click menu asks Claude about them or locks them from Claude. While Claude works on an ask, its bars glow
// in its color with where the edit will land. main.tsx passes what this needs, as for ./tempoEdit.ts.

import { askText, askWords } from "../ui/ask";
import { PIN, RULER_H, planBox, type PlanDraw, type Row } from "./canvas";
import type { Model } from "./model";
import { addExample, energyBars, LINE_KINDS, LINES, type LineKind, phraseCeilIn, phraseFloorIn, setLinePoints, locksIn, notesWords, wordOf, misses, PHRASES, readPagePlan, setLock, writePlan, type EnergyMark, type PagePlan } from "./plan";
import type { LocalState, MenuEntry } from "./ui/ctx";
import { C } from "../palette";

export type PlanDeps = {
  model: Model; st: LocalState;
  rows: () => Row[];
  canEdit: () => boolean; invalidate: (model?: boolean) => void; toast: (text: string) => void;
  playhead: () => number; playing: () => boolean;
  /** Claude's color (its cursor's and avatar's). */
  agentColor: () => string;
  /** Asks Claude about bars `from`-`to` (a comment on those bars sent to the agent); the thread's id, or null. */
  ask: (from: number, to: number) => Promise<string | null>;
  /** Whether an agent still works on a thread. */
  working: (thread: string) => boolean;
  /** Opens the Words list in Notes (what the person's words mean). */
  words: () => void;
};

/** The Plan row's height: sections, marks, then the tension line. */
export const PLAN_H = 100; // 88 + a second line for vibe words that don't fit beside the name (critics' rec 4)
const GRAB = 6;
/** An ask's usual time (measured on a Mac Studio 2026-11-30: 17-30 s on Sonnet): for "lands at bar". */
const ASK_S = 25;

type Drag = { i: number; x0: number; y0: number; level0: number; bar0: number; moved: boolean; bar: number; level: number };
type Sel = { a: number; b: number; x0: number; moved: boolean };
export type PlanAsk = { thread: string; from: number; to: number; at: number };

const fmt = (l: number) => String(Math.round(l * 10) / 10);

export function createPlanEdit(d: PlanDeps) {
  const { model, st } = d;
  let drag: Drag | null = null;
  let sel: Sel | null = null;
  let hover: number | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;

  const plan = (): PagePlan => readPagePlan(model);
  /** Shown when I turned it on, or, until I choose, when the project has a plan. */
  const shown = () => st.planShow ?? model.meta.get("scorePlan") !== undefined;
  function toggle() { st.planShow = !shown(); if (!st.planShow) st.planSel = null; d.invalidate(); }

  function addRow(rows: Row[], y: number): number {
    if (!shown()) return y;
    rows.push({ key: "plan", kind: "plan", trackId: "plan", y, h: PLAN_H, color: C.text });
    return y + PLAN_H;
  }

  // ---------- Bars and ticks ----------

  const map = () => model.tempoMap();
  const tickOf = (bar: number) => map().tickOfBar(bar - 1);
  const barOf = (tick: number) => Math.floor(map().barAt(Math.max(0, tick)) + 1e-9) + 1;
  /** Phrase lines from each section's start (rec 6). */
  const starts = () => model.markers().map((m) => barOf(m.tick));
  const pFloor = (bar: number) => phraseFloorIn(bar, starts(), plan().phrase);
  const pCeil = (bar: number) => phraseCeilIn(bar, starts(), plan().phrase);
  /**
   * Whether the project changed since the mix was heard (critics' rec 7): the doc's heads when a new `heard` first
   * shows here, against the heads now. A reload counts the heard as fresh.
   */
  let heardBase: { at: number; heads: string } | null = null;
  const heads = () => JSON.stringify(model.doc.frontiers());
  function heardState(): { at: number; stale: boolean } | null {
    const h = plan().heard;
    if (!h) { heardBase = null; return null; }
    if (!heardBase || heardBase.at !== h.at) heardBase = { at: h.at, heads: heads() };
    return { at: h.at, stale: heads() !== heardBase.heads };
  }
  /** The song's last bar: the clips' end, or the plan's last point or mark (rec 10: the line stops there). */
  function songBar(p: PagePlan): number {
    let end = 0;
    for (const c of model.clips()) end = Math.max(end, model.clipEnd(c));
    return Math.max(1, end > 0 ? barOf(end - 1) : 0, ...p.energy.map((e) => e.to ?? e.from), ...p.marks.map((m) => m.bar));
  }
  /** The last bar to draw: past the clips, the plan's points and marks, and a phrase or two beyond. */
  function lastBar(p: PagePlan): number {
    let end = 0;
    for (const c of model.clips()) end = Math.max(end, model.clipEnd(c));
    const bars = Math.max(barOf(end), ...p.energy.map((e) => e.to ?? e.from), ...p.marks.map((m) => m.bar), ...p.locks.map((l) => l.to), p.phrase);
    return pCeil(bars + 1) + p.phrase - 1;
  }
  /** The energy marks as the line's points: a mark with a level (a build has none of its own). */
  const points = (p: PagePlan) => p.energy.map((e, i) => ({ i, e })).filter((x) => x.e.level !== "build");

  function shownEnergy(p: PagePlan): EnergyMark[] {
    if (!drag?.moved) return p.energy;
    const g = drag;
    return p.energy.map((e, i) => (i === g.i ? { ...e, from: g.bar, level: g.level } : e)).sort((a, b) => a.from - b.from);
  }

  function draw(rows: Row[]): PlanDraw | null {
    const row = rows.findIndex((r) => r.kind === "plan");
    if (row < 0) return null;
    const p = plan(), n = songBar(p), energy = shownEnergy(p);
    const { level, build } = energyBars(energy, n);
    const builds: { s: number; e: number }[] = [];
    build.forEach((on, i) => { if (!on) return; const last = builds[builds.length - 1]; if (last && last.e === tickOf(i + 1)) last.e = tickOf(i + 2); else builds.push({ s: tickOf(i + 1), e: tickOf(i + 2) }); });
    const line: [number, number][] = [];
    if (energy.length) for (let b = 1; b <= n; b++) {
      const lv = level[b - 1];
      if (!Number.isFinite(lv)) continue;
      const prev = line[line.length - 1];
      if (!prev || prev[1] !== lv) line.push([tickOf(b), lv]);
      line.push([tickOf(b + 1), lv]);
    }
    const heard = p.heard ? p.heard.tension.flatMap((v, i): [number, number][] => (v === null ? [] : [[tickOf(i + 1), v], [tickOf(i + 2), v]])) : null;
    const phraseTicks: number[] = [];
    for (let b = 1, last = lastBar(p); b <= last; b++) if (pFloor(b) === b) phraseTicks.push(tickOf(b));
    const sections = model.markers().map((m, i, all) => ({ s: m.tick, e: all[i + 1]?.tick ?? tickOf(n + 1), name: m.name, vibe: p.vibes[m.id] ?? "" }));
    const work = (st.planAsks as PlanAsk[]).filter((a) => d.working(a.thread)).map((a) => {
      const secs = Math.round((Date.now() - a.at) / 1000), left = Math.max(1, ASK_S - secs);
      let land: number | null = null;
      if (d.playing()) {
        const now = d.playhead(), [sn, sd] = model.sigAt(now), bps = map().bpmAt(now) / 60 / ((sn * 4) / sd);
        land = tickOf(pCeil(barOf(now) + Math.ceil(left * bps) + 1));
      }
      return { s: tickOf(a.from), e: tickOf(a.to + 1), color: d.agentColor(), land,
        label: land !== null ? `Claude working · lands at bar ${barOf(land)} · about ${left} s` : `Claude working · ${secs} s` };
    });
    keepTicking(work.length > 0);
    return {
      row, sections, phraseTicks, heard,
      stale: heardState()?.stale ?? false,
      look: { color: d.agentColor(), low: LINES[p.line].low, high: LINES[p.line].high, builds },
      marks: p.marks.map((m) => ({ tick: tickOf(m.bar), text: m.text, miss: p.heard?.marks[String(m.bar)] === false })),
      line, pts: points({ ...p, energy }).map(({ i, e }) => ({ i, tick: tickOf(e.from), level: e.level as number })),
      misses: misses(energyBars(p.energy, n).level, p.heard).map((m) => ({ s: tickOf(m.from), e: tickOf(m.to + 1) })),
      locks: p.locks.map((l) => ({ s: tickOf(l.from), e: tickOf(l.to + 1) })),
      examples: p.examples.map((x) => ({ s: tickOf(x.from), e: tickOf(x.to + 1), word: x.word })),
      work, sel: st.planSel ? { s: tickOf(st.planSel.from), e: tickOf(st.planSel.to + 1) } : null,
      hover, drag: drag?.moved ? drag.i : null,
    };
  }
  /** Redraws once a second while an ask runs (its seconds and where it lands). */
  function keepTicking(on: boolean) {
    if (on && !timer) timer = setInterval(() => d.invalidate(false), 1000);
    if (!on && timer) { clearInterval(timer); timer = null; }
  }

  // ---------- Geometry ----------

  const xOf = (tick: number) => (tick - st.scrollTick) * st.pxPerTick;
  const toLocal = (y: number) => y - RULER_H + st.scrollY;
  const levelY = (r: Row, lv: number) => { const b = planBox(r); return b.bottom - (lv / 10) * (b.bottom - b.top) - st.scrollY + RULER_H; };
  const levelAt = (r: Row, y: number) => { const b = planBox(r); return ((b.bottom - toLocal(y)) / (b.bottom - b.top)) * 10; };
  const zone = (r: Row, y: number): "secs" | "marks" | "line" => { const b = planBox(r), ly = toLocal(y); return ly < b.secs + 1 ? "secs" : ly < b.top - 1 ? "marks" : "line"; };
  function pointAt(r: Row, x: number, y: number) {
    const p = plan();
    let best: number | null = null, bd = GRAB;
    for (const { i, e } of points(p)) {
      const dist = Math.hypot(xOf(tickOf(e.from)) - x, levelY(r, e.level as number) - y);
      if (dist <= bd) { bd = dist; best = i; }
    }
    return best;
  }
  const snapBar = (bar: number, free: boolean) => (free ? bar : pFloor(bar));
  const sectionAt = (tick: number) => [...model.markers()].reverse().find((m) => m.tick <= tick) ?? null;
  /** The mark whose pin is under x (the square and a few px round it). */
  const pinAt = (x: number) => plan().marks.find((m) => { const px = xOf(tickOf(m.bar)); return x >= px - 3 && x <= px + PIN + 3; }) ?? null;
  const markAt = (bar: number) => { const p = plan(); return p.marks.find((m) => m.bar === pFloor(bar) || m.bar === bar) ?? null; };

  // ---------- Pointer ----------

  function down(row: number, tick: number, x: number, y: number, ev: { shiftKey: boolean; altKey: boolean }): boolean {
    const r = d.rows()[row];
    if (!r || r.kind !== "plan") return false;
    const i = zone(r, y) === "line" ? pointAt(r, x, y) : null;
    if (i !== null && d.canEdit()) {
      if (ev.altKey) { removePoint(i); return true; }
      const e = plan().energy[i];
      drag = { i, x0: x, y0: y, level0: e.level as number, bar0: e.from, moved: false, bar: e.from, level: e.level as number };
      st.planSel = null;
      d.invalidate(false);
      return true;
    }
    // A mark's pin opens it (its words, to change for an editor).
    const pin = !ev.shiftKey && zone(r, y) === "marks" ? pinAt(x) : null;
    if (pin) { if (d.canEdit()) void editMark(pin.bar); else d.toast(`Bar ${pin.bar}: ${pin.text}`); return true; }
    // Anything else selects bars, on phrase lines (Shift: any bar).
    const bar = barOf(tick);
    const a = ev.shiftKey ? bar : pFloor(bar), b = ev.shiftKey ? bar : pCeil(bar + 1) - 1;
    sel = { a, b, x0: x, moved: false };
    st.planSel = { from: a, to: b };
    d.invalidate(false);
    return true;
  }
  function move(tick: number, x: number, y: number, shift: boolean): string | null {
    const r = d.rows().find((q) => q.kind === "plan");
    if (!r) return null;
    if (drag) {
      const g = drag;
      if (!g.moved && Math.hypot(x - g.x0, y - g.y0) < 3) return null;
      g.moved = true;
      const p = plan(), prev = p.energy[g.i - 1]?.from ?? 0, next = p.energy[g.i + 1]?.from ?? Infinity;
      if (Math.abs(x - g.x0) >= 4) g.bar = Math.max(prev + 1, Math.min(next - 1, Math.max(1, snapBar(barOf(tick), shift))));
      const b = planBox(r), dl = ((g.y0 - y) / Math.max(1, b.bottom - b.top)) * 10 * (shift ? 0.2 : 1);
      g.level = Math.max(0, Math.min(10, Math.round((g.level0 + dl) * 2) / 2));
      d.invalidate(false);
      return `${LINES[plan().line].label} ${fmt(g.level)} from bar ${g.bar}`;
    }
    if (sel) {
      if (!sel.moved && Math.abs(x - sel.x0) < 3) return null;
      sel.moved = true;
      const bar = barOf(tick);
      const lo = Math.min(sel.a, bar), hi = Math.max(sel.b, bar);
      st.planSel = shift ? { from: lo, to: hi } : { from: pFloor(lo), to: pCeil(hi + 1) - 1 };
      d.invalidate(false);
      return `Bars ${st.planSel.from}-${st.planSel.to} selected: right-click to ask Claude about them or lock them`;
    }
    return null;
  }
  function up() {
    const g = drag;
    drag = null;
    sel = null;
    if (g?.moved) setEnergy(plan().energy.map((e, i) => (i === g.i ? { ...e, from: g.bar, level: g.level } : e)));
    d.invalidate(!!g?.moved);
  }
  function cancel() { drag = null; sel = null; d.invalidate(false); }
  const dragging = () => drag !== null || sel !== null;

  /** Double-click: a section's name edits its vibe words, the marks strip a mark, the line adds or removes a point. */
  function dblclick(row: number, tick: number, x: number, y: number, shift = false) {
    const r = d.rows()[row];
    if (!r || !d.canEdit()) return;
    const z = zone(r, y), bar = barOf(tick);
    if (z === "secs") { const m = sectionAt(tick); if (m) void editVibe(m.id, m.name); else d.toast("Add a section (a marker) first: its vibe words go on it."); return; }
    if (z === "marks") { void editMark(bar, shift); return; }
    const i = pointAt(r, x, y);
    if (i !== null) { removePoint(i); return; }
    const at = snapBar(bar, false), lv = Math.max(0, Math.min(10, Math.round(levelAt(r, y) * 2) / 2));
    setEnergy([...plan().energy.filter((e) => e.from !== at), { from: at, level: lv }]);
  }
  function hoverText(row: number, tick: number, x: number, y: number): string {
    const r = d.rows()[row];
    if (!r) return "";
    const z = zone(r, y), i = z === "line" ? pointAt(r, x, y) : null;
    if (i !== hover) { hover = i; d.invalidate(false); }
    const p = plan(), bar = barOf(tick), lock = locksIn(p.locks, bar, bar)[0];
    const locked = lock ? ` · bars ${lock.from}-${lock.to} are locked from Claude` : "";
    if (z === "secs") {
      const m = sectionAt(tick);
      if (!m) return `Plan · sections are the project's markers: add one, then double-click here for its vibe words${locked}`;
      const v = p.vibes[m.id];
      return `Plan · ${m.name}${v ? `: ${v}` : ""}${d.canEdit() ? " · double-click to change its vibe words" : ""}${locked}`;
    }
    if (z === "marks") {
      const m = markAt(bar), miss = m && p.heard?.marks[String(m.bar)] === false;
      if (m) return `Plan · bar ${m.bar}: "${m.text}"${miss ? ", not heard in the mix when Claude last checked" : ""}${d.canEdit() ? " · double-click to change it" : ""}${locked}`;
      return `Plan · what changes at bar ${pFloor(bar)}${d.canEdit() ? ": double-click to write it (hats in, filter opens; Shift: this bar)" : ""}${locked}`;
    }
    const n = lastBar(p), want = energyBars(p.energy, n).level[bar - 1], got = p.heard?.tension[bar - 1];
    const heard = got !== null && got !== undefined ? `, heard ${fmt(got)}` : "";
    const L = LINES[p.line].label;
    if (i !== null) return `${L} ${fmt(p.energy[i].level as number)} from bar ${p.energy[i].from}${heard}: drag to change it (Shift: fine, or any bar) · double-click or Option-click: remove it${locked}`;
    const lv = Number.isFinite(want) ? `${L} ${fmt(want)} planned (0 ${LINES[p.line].low}, 10 ${LINES[p.line].high})${heard}` : `No ${L.toLowerCase()} planned here`;
    return `Plan · bar ${bar} · ${lv}${d.canEdit() ? " · double-click to add a point · drag across bars to select them, then right-click to ask Claude" : ""}${locked}`;
  }

  // ---------- Edits ----------

  function setEnergy(energy: EnergyMark[]) {
    if (!d.canEdit()) return;
    const kind = plan().line;
    writePlan(model, (p) => { setLinePoints(p, kind, [...energy].sort((a, b) => a.from - b.from)); });
    d.invalidate();
  }
  function removePoint(i: number) { setEnergy(plan().energy.filter((_, j) => j !== i)); }
  async function editVibe(id: string, name: string) {
    const v = await askText({ title: `Vibe Words for ${name}`, label: "A few words: dark, dry · wide, bright", value: plan().vibes[id] ?? "", max: 60 });
    if (v === null) return;
    writePlan(model, (p) => { const vb = { ...((p.vibes as Record<string, string>) ?? {}) }; if (v.trim()) vb[id] = v.trim(); else delete vb[id]; p.vibes = vb; });
    d.invalidate();
  }
  /** A mark at the phrase line, or with Shift at that very bar (critics' rec 9: a fill on bar 16). */
  async function editMark(bar: number, free = false) {
    const cur = free ? plan().marks.find((m) => m.bar === bar) ?? null : markAt(bar), at = cur?.bar ?? (free ? bar : pFloor(bar));
    const v = await askText({ title: `What Changes at Bar ${at}`, label: "hats in, filter opens, kick out", value: cur?.text ?? "", max: 60 });
    if (v === null && cur) return;
    writePlan(model, (p) => {
      const ms = ((p.marks as { bar: number; text: string }[]) ?? []).filter((m) => m.bar !== at);
      if (v?.trim()) ms.push({ bar: at, text: v.trim() });
      p.marks = ms.sort((a, b) => a.bar - b.bar);
    });
    d.invalidate();
  }
  /** What the line means (tension, density, brightness, space, novelty); what the mix did is heard again. */
  function setLine(k: LineKind) {
    writePlan(model, (p) => { if (k === "tension") delete p.line; else p.line = k; delete p.heard; });
    d.invalidate();
  }
  function setPhrase(n: number) {
    writePlan(model, (p) => { p.phrase = n; });
    d.invalidate();
  }
  function lock(from: number, to: number, on: boolean) {
    writePlan(model, (p) => { p.locks = setLock(readPagePlan(model).locks, from, to, on); });
    d.invalidate();
  }
  async function askAbout(from: number, to: number) {
    const thread = await d.ask(from, to);
    if (!thread) return;
    st.planAsks = [...(st.planAsks as PlanAsk[]).filter((a) => d.working(a.thread)), { thread, from, to, at: Date.now() }];
    d.invalidate(false);
  }

  /** The Plan row's menu: the selected bars (or the phrase under the pointer), the point, mark or section there, the phrase, the row. */
  function menu(tick: number, x: number, y: number): MenuEntry[] {
    const r = d.rows().find((q) => q.kind === "plan"), p = plan(), bar = barOf(tick);
    const s = st.planSel && bar >= st.planSel.from && bar <= st.planSel.to ? st.planSel
      : { from: pFloor(bar), to: pCeil(bar + 1) - 1 };
    const bars = `Bars ${s.from}-${s.to}`, locked = locksIn(p.locks, s.from, s.to).length > 0;
    const i = r && zone(r, y) === "line" ? pointAt(r, x, y) : null, m = r && zone(r, y) === "marks" ? markAt(bar) : null, sec = sectionAt(tick);
    const items: MenuEntry[] = [
      { id: "plan-ask", label: `Ask Claude about ${bars}…`, edit: true, run: () => void askAbout(s.from, s.to) },
      locked ? { id: "plan-unlock", label: `Unlock ${bars} for Claude`, edit: true, run: () => lock(s.from, s.to, false) }
        : { id: "plan-lock", label: `Lock ${bars} from Claude`, edit: true, run: () => lock(s.from, s.to, true) },
      { id: "plan-means", label: `This Is What a Word Means…`, edit: true, run: () => void teach(s.from, s.to) },
      ...p.examples.filter((x) => x.from === s.from && x.to === s.to).map((x): MenuEntry => ({ id: `plan-forget-${x.word}`, label: `Forget "${x.word}" Here`, edit: true,
        run: () => writePlan(model, (q) => { q.examples = p.examples.filter((k) => k !== x); }) })),
      "-",
    ];
    if (i !== null) items.push({ id: "plan-point-delete", label: `Delete ${LINES[p.line].label} Point`, edit: true, run: () => removePoint(i) });
    items.push(m ? { id: "plan-mark", label: `Edit "${m.text}"…`, edit: true, run: () => void editMark(m.bar) }
      : { id: "plan-mark", label: `Write What Changes at Bar ${pFloor(bar)}…`, edit: true, run: () => void editMark(bar) });
    if (m) items.push({ id: "plan-mark-delete", label: `Delete "${m.text}"`, edit: true, run: () => writePlan(model, (q) => { q.marks = p.marks.filter((k) => k.bar !== m.bar); }) });
    if (sec) items.push({ id: "plan-vibe", label: `Vibe Words for ${sec.name}…`, edit: true, run: () => void editVibe(sec.id, sec.name) });
    items.push("-",
      { id: "plan-line", label: "Line", items: LINE_KINDS.map((k) => ({ id: `plan-line-${k}`, label: LINES[k].label, checked: p.line === k, edit: true, run: () => setLine(k) })) },
      { id: "plan-phrase", label: "Phrase", items: PHRASES.map((n) => ({ id: `plan-phrase-${n}`, label: `${n} Bars`, checked: p.phrase === n, edit: true, run: () => setPhrase(n) })) },
      { id: "plan-words", label: "Edit What Words Mean…", run: d.words },
      { id: "plan-hide", label: "Hide Plan", run: toggle });
    return items;
  }

  /**
   * "This Is What <word> Means" (Leo 2026-11-30, words rec 1): the bars as an example of a word, picked from the
   * words already in the plan and the Notes' Words list, or typed; `togeda words` measures them.
   */
  async function teach(from: number, to: number) {
    const p = plan(), have = new Set<string>();
    for (const v of Object.values(p.vibes)) for (const w of v.split(/[,·]/)) if (wordOf(w)) have.add(wordOf(w));
    for (const w of notesWords(model.notes())) have.add(w.word);
    for (const x of p.examples) have.add(x.word);
    const w = await askWords({ title: `Bars ${from}-${to} Are What This Word Means`, words: [...have].slice(0, 8), label: "Or type the word", ok: "Keep" });
    if (!w || !wordOf(w)) return;
    writePlan(model, (q) => { q.examples = addExample(plan().examples, w, from, to); });
    d.toast(`Bars ${from}-${to} now show what "${wordOf(w)}" means. Claude measures them before its next ask.`);
    d.invalidate(true);
  }

  /** Delete with bars selected on the row clears the selection only (the plan stays). */
  function clearSel(): boolean { if (!st.planSel) return false; st.planSel = null; d.invalidate(false); return true; }

  return { addRow, draw, down, move, up, cancel, dragging, dblclick, hoverText, menu, toggle, shown, setPhrase, setLine, heardState, askAbout, lock, clearSel, plan };
}
export type PlanEdit = ReturnType<typeof createPlanEdit>;
